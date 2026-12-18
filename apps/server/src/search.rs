//! Semantic search over a separate, disposable embeddings cache, plus the text outline and parent chains.
use std::{
    collections::HashMap,
    env,
    ffi::{c_char, c_int},
    hash::{DefaultHasher, Hash, Hasher},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, Once, OnceLock},
    time::Duration,
};

use axum::http::StatusCode;
use fastembed::{EmbeddingModel, TextEmbedding, TextInitOptions};
use serde_json::{Value, json};
use sqlx::{
    ConnectOptions, SqliteConnection, SqlitePool,
    sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions},
};

use crate::db::{Data, Error, Item, Key, Kind, ParentRef, Result, key_number};

pub const KINDS: &[Kind] = &[
    Kind::Goal,
    Kind::Project,
    Kind::Task,
    Kind::Routine,
    Kind::Step,
    Kind::Comment,
];
const TERMS_URL: &str = "https://ai.google.dev/gemma/terms";
/// Bump when the cache schema or the model changes: an older embeddings.db is dropped and rebuilt.
const CACHE_VERSION: i64 = 2;
const MAX_TOKENS: usize = 2048;
const BATCH: usize = 16;
const DOCUMENT_PROMPT: &str = "title: none | text: ";
const QUERY_PROMPT: &str = "task: search result | query: ";
pub const DEFAULT_MIN_SCORE: f64 = 0.35;

fn closed(status: &str) -> bool {
    matches!(status, "done" | "cancelled" | "accomplished" | "skip")
}

fn snippet(text: &str, max: usize) -> String {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match text.char_indices().nth(max) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text,
    }
}

pub struct Comment {
    body: String,
    owner: ParentRef,
}

async fn comments(conn: &mut SqliteConnection) -> Result<HashMap<i64, Comment>> {
    type Row = (
        i64,
        String,
        Option<i64>,
        Option<i64>,
        Option<i64>,
        Option<i64>,
    );
    let rows: Vec<Row> =
        sqlx::query_as("SELECT id, body, goal_id, project_id, task_id, routine_id FROM comments")
            .fetch_all(conn)
            .await?;
    Ok(rows
        .into_iter()
        .map(|(id, body, goal, project, task, routine)| {
            let owner = [
                (Kind::Goal, goal),
                (Kind::Project, project),
                (Kind::Task, task),
                (Kind::Routine, routine),
            ]
            .into_iter()
            .find_map(|(kind, id)| Some(ParentRef { kind, id: id? }))
            .expect("a comment has exactly one owner");
            (id, Comment { body, owner })
        })
        .collect())
}

#[derive(Clone, Copy)]
struct Node<'a> {
    kind: Kind,
    id: i64,
    /// Goals, projects and tasks only.
    key: Option<Key>,
    name: &'a str,
    status: &'a str,
    parent: Option<ParentRef>,
    labels: &'a [String],
    /// Own spaces only; see `View::spaces` for the effective set.
    spaces: &'a [String],
    description: &'a str,
}

fn item_node<'a>(
    kind: Kind,
    key: Option<Key>,
    item: &'a Item,
    parent: Option<ParentRef>,
    labels: &'a [String],
    spaces: &'a [String],
) -> Node<'a> {
    Node {
        kind,
        id: item.id,
        key,
        name: &item.name,
        status: &item.status,
        parent,
        labels,
        spaces,
        description: &item.description,
    }
}

fn has_space(spaces: &[String], space: &str) -> bool {
    spaces
        .iter()
        .any(|name| name.to_lowercase() == space.to_lowercase())
}

struct Doc {
    kind: Kind,
    id: i64,
    input: String,
    hash: i64,
}

// ponytail: std's hasher may change between Rust releases; that only re-embeds the cache once.
fn hash(text: &str) -> i64 {
    let mut hasher = DefaultHasher::new();
    text.hash(&mut hasher);
    hasher.finish() as i64
}

/// Documents to embed, and stored keys that no longer exist.
fn diff(docs: &[Doc], mut stored: HashMap<(String, i64), i64>) -> (Vec<&Doc>, Vec<(String, i64)>) {
    let stale = docs
        .iter()
        .filter(|doc| stored.remove(&(doc.kind.name().to_owned(), doc.id)) != Some(doc.hash))
        .collect();
    (stale, stored.into_keys().collect())
}

/// A read-only view of the main database snapshot that resolves any item and its ancestors.
struct View<'a> {
    data: &'a Data,
    steps: HashMap<i64, &'a crate::db::Step>,
    comments: HashMap<i64, Comment>,
}

impl<'a> View<'a> {
    fn new(data: &'a Data, comments: HashMap<i64, Comment>) -> Self {
        let steps = data.steps.values().flatten().map(|s| (s.id, s)).collect();
        Self {
            data,
            steps,
            comments,
        }
    }

    fn node(&self, kind: Kind, id: i64) -> Option<Node<'_>> {
        let data = self.data;
        match kind {
            Kind::Goal => data
                .goals
                .get(&id)
                .map(|g| item_node(kind, Some(g.key()), &g.item, None, &g.labels, &g.spaces)),
            Kind::Project => data.projects.get(&id).map(|p| {
                let parent = p.parent.get();
                item_node(kind, Some(p.key()), &p.item, parent, &p.labels, &p.spaces)
            }),
            Kind::Task => data.tasks.get(&id).map(|t| {
                let parent = t.parent.get();
                item_node(kind, Some(t.key()), &t.item, parent, &t.labels, &t.spaces)
            }),
            Kind::Routine => data
                .routines
                .get(&id)
                .map(|r| item_node(kind, None, &r.item, r.parent.get(), &[], &[])),
            Kind::Step => self.steps.get(&id).map(|s| Node {
                kind,
                id,
                key: None,
                name: &s.text,
                status: &s.status,
                parent: Some(ParentRef {
                    kind: Kind::Task,
                    id: s.task_id,
                }),
                labels: &[],
                spaces: &[],
                description: "",
            }),
            Kind::Comment => self.comments.get(&id).map(|c| Node {
                kind,
                id,
                key: None,
                name: &c.body,
                status: "",
                parent: Some(c.owner),
                labels: &[],
                spaces: &[],
                description: "",
            }),
            _ => None,
        }
    }

    /// Ancestors from the root down to `parent`. Search hits and get_hierarchy both use it.
    fn path(&self, mut parent: Option<ParentRef>) -> Vec<Node<'_>> {
        let mut path = Vec::new();
        while let Some(node) = parent.and_then(|p| self.node(p.kind, p.id)) {
            parent = node.parent;
            path.push(node);
        }
        path.reverse();
        path
    }

    /// Effective spaces: the node's own plus every ancestor's on `path`, sorted case-insensitively.
    fn spaces(&self, node: &Node, path: &[Node]) -> Vec<String> {
        let mut spaces = (path.iter().chain([node]))
            .flat_map(|n| n.spaces.iter().cloned())
            .collect::<Vec<_>>();
        spaces.sort_by_key(|name| name.to_lowercase());
        spaces.dedup();
        spaces
    }

    /// Whether any visible descendant sets `space` itself.
    fn space_below(&self, node: &Node, space: &str, done: bool) -> bool {
        (self.children(node, false).iter())
            .filter(|child| done || !closed(child.status))
            .any(|child| has_space(child.spaces, space) || self.space_below(child, space, done))
    }

    /// Direct children in their shared manual order (ties: projects, tasks, routines, then id).
    fn children(&self, node: &Node, steps: bool) -> Vec<Node<'_>> {
        let data = self.data;
        let parent = Some(ParentRef {
            kind: node.kind,
            id: node.id,
        });
        match node.kind {
            Kind::Goal | Kind::Project => {
                let mut children = (data.projects.values())
                    .filter(|p| p.parent.get() == parent)
                    .map(|p| ((p.position, 0, p.item.id), Kind::Project))
                    .chain(
                        (data.tasks.values())
                            .filter(|t| t.parent.get() == parent)
                            .map(|t| ((t.position, 1, t.item.id), Kind::Task)),
                    )
                    .chain(
                        (data.routines.values())
                            .filter(|r| r.parent.get() == parent)
                            .map(|r| ((r.position, 2, r.item.id), Kind::Routine)),
                    )
                    .collect::<Vec<_>>();
                children.sort_by_key(|&(key, _)| key);
                (children.into_iter())
                    .filter_map(|((_, _, id), kind)| self.node(kind, id))
                    .collect()
            }
            Kind::Task if steps => (data.steps(node.id).iter())
                .filter_map(|s| self.node(Kind::Step, s.id))
                .collect(),
            _ => Vec::new(),
        }
    }

    /// One outline line, indented two spaces per level: `<key> <name> [status] (id <id>)` for
    /// goals, projects and tasks, `<prefix><id> <name> [status]` for routines (R, with their
    /// schedule) and steps (S), and `C<id> comment: <body>` for comments.
    fn line(&self, node: &Node, depth: usize) -> String {
        let indent = "  ".repeat(depth);
        let (id, name, status) = (node.id, node.name, node.status);
        if let Some(key) = node.key {
            return format!("{indent}{key} {name} [{status}] (id {id})");
        }
        match node.kind {
            Kind::Routine => {
                let schedule = self.data.routines[&id].schedule.text();
                format!("{indent}R{id} {name} ({schedule}) [{status}]")
            }
            Kind::Step => format!("{indent}S{id} {name} [{status}]"),
            _ => format!("{indent}C{id} comment: {}", snippet(name, 80)),
        }
    }

    /// Writes `node` and its subtree. With `space`, a node outside the space is kept only as
    /// context for descendants inside it, marked "(outside space)"; a node in it keeps its whole
    /// subtree, which inherits the space.
    fn outline(
        &self,
        out: &mut String,
        node: Node,
        depth: usize,
        done: bool,
        steps: bool,
        space: Option<&str>,
    ) {
        let space = space.filter(|space| !has_space(node.spaces, space));
        if let Some(space) = space
            && !self.space_below(&node, space, done)
        {
            return;
        }
        out.push_str(&self.line(&node, depth));
        if space.is_some() {
            out.push_str(" (outside space)");
        }
        out.push('\n');
        for child in self.children(&node, steps) {
            if done || !closed(child.status) {
                self.outline(out, child, depth + 1, done, steps, space);
            }
        }
    }

    /// The embedded text: kind, name, ancestors, labels and description.
    fn text(&self, node: &Node) -> String {
        let kind = node.kind.name();
        let name = node.name.trim().trim_end_matches('.');
        let mut text = format!("{}{}: {name}", kind[..1].to_uppercase(), &kind[1..]);
        let path = self.path(node.parent);
        if !path.is_empty() {
            let names = path.iter().map(|n| n.name.trim()).collect::<Vec<_>>();
            text += &format!(". In: {}", names.join(" › "));
        }
        if !node.labels.is_empty() {
            text += &format!(". Labels: {}", node.labels.join(", "));
        }
        let spaces = self.spaces(node, &path);
        if !spaces.is_empty() {
            text += &format!(". Spaces: {}", spaces.join(", "));
        }
        text.push('.');
        if !node.description.trim().is_empty() {
            text += &format!(" {}", node.description.trim());
        }
        text
    }

    fn documents(&self) -> Vec<Doc> {
        let data = self.data;
        let keys = (data.goals.keys().map(|&id| (Kind::Goal, id)))
            .chain(data.projects.keys().map(|&id| (Kind::Project, id)))
            .chain(data.tasks.keys().map(|&id| (Kind::Task, id)))
            .chain(data.routines.keys().map(|&id| (Kind::Routine, id)))
            .chain(self.steps.keys().map(|&id| (Kind::Step, id)))
            .chain(self.comments.keys().map(|&id| (Kind::Comment, id)));
        keys.filter_map(|(kind, id)| self.node(kind, id))
            .map(|node| {
                let input = format!("{DOCUMENT_PROMPT}{}", self.text(&node));
                Doc {
                    kind: node.kind,
                    id: node.id,
                    hash: hash(&input),
                    input,
                }
            })
            .collect()
    }

    /// Goals, projects and tasks whose key (`T-3`, any case) appears in `query`, in query order.
    fn keyed(&self, query: &str) -> Vec<ParentRef> {
        let data = self.data;
        let mut found = Vec::new();
        for number in query
            .split(|c: char| !c.is_ascii_alphanumeric() && c != '-')
            .filter_map(key_number)
        {
            let reference = (data.goals.values().find(|g| g.number == number))
                .map(|g| (Kind::Goal, g.item.id))
                .or_else(|| {
                    (data.projects.values().find(|p| p.number == number))
                        .map(|p| (Kind::Project, p.item.id))
                })
                .or_else(|| {
                    (data.tasks.values().find(|t| t.number == number))
                        .map(|t| (Kind::Task, t.item.id))
                })
                .map(|(kind, id)| ParentRef { kind, id });
            if let Some(reference) = reference.filter(|r| !found.contains(r)) {
                found.push(reference);
            }
        }
        found
    }

    /// Exact key matches first with score 1 and `exact: true`, whatever the filters, then the
    /// ranked `(kind, id, score)` rows as hits, dropping deleted, filtered and closed items.
    #[allow(clippy::too_many_arguments)]
    fn hits(
        &self,
        exact: &[ParentRef],
        ranked: Vec<(String, i64, f64)>,
        kinds: &[Kind],
        include_done: bool,
        limit: usize,
        min_score: Option<f64>,
        space: Option<&str>,
    ) -> Vec<Value> {
        let min_score = min_score.unwrap_or(DEFAULT_MIN_SCORE).clamp(0.0, 1.0);
        let exact_hits = exact.iter().filter_map(|r| {
            let mut hit = self.hit(self.node(r.kind, r.id)?, 1.0)?;
            hit["exact"] = json!(true);
            Some(hit)
        });
        let ranked = ranked
            .into_iter()
            .take_while(|&(_, _, score)| min_score == 0.0 || score >= min_score)
            .filter_map(|(kind, id, score)| {
                let kind = Kind::parse(&kind, "", KINDS).ok()?;
                if !kinds.is_empty() && !kinds.contains(&kind)
                    || exact.contains(&ParentRef { kind, id })
                {
                    return None;
                }
                let node = self.node(kind, id)?;
                let path = self.path(node.parent);
                if !include_done && (closed(node.status) || path.iter().any(|n| closed(n.status))) {
                    return None;
                }
                if space.is_some_and(|space| !has_space(&self.spaces(&node, &path), space)) {
                    return None;
                }
                self.hit(node, score)
            });
        exact_hits.chain(ranked).take(limit).collect()
    }

    fn hit(&self, node: Node, score: f64) -> Option<Value> {
        let reference = |n: &Node| {
            let mut item = json!({ "kind": n.kind, "id": n.id, "name": n.name });
            if let Some(key) = n.key {
                item["key"] = json!(key);
            }
            item
        };
        let (kind, id) = (node.kind, node.id);
        let mut path = self.path(node.parent);
        let spaces = self.spaces(&node, &path);
        let mut hit = json!({ "kind": kind, "id": id });
        if let Some(key) = node.key {
            hit["key"] = json!(key);
        }
        match kind {
            Kind::Comment => {
                hit["text"] = json!(snippet(node.name, 160));
                hit["parent"] = reference(&path.pop()?);
            }
            Kind::Step => {
                hit["text"] = json!(snippet(node.name, 160));
                hit["status"] = json!(node.status);
            }
            _ => {
                hit["name"] = json!(node.name);
                hit["status"] = json!(node.status);
            }
        }
        hit["path"] = path.iter().map(reference).collect();
        hit["spaces"] = json!(spaces);
        hit["score"] = json!((score * 1000.0).round() / 1000.0);
        Some(hit)
    }
}

pub async fn outline(
    pool: &SqlitePool,
    root: Option<ParentRef>,
    include_done: bool,
    steps: bool,
    space: Option<&str>,
) -> Result<String> {
    let data = Data::load(&mut *pool.acquire().await?).await?;
    let view = View::new(&data, HashMap::new());
    let mut out = String::new();
    if let Some(root) = root {
        let node = (view.node(root.kind, root.id)).ok_or_else(|| root.kind.missing(root.id))?;
        let inherited = view.spaces(&node, &view.path(node.parent));
        let space = space.filter(|space| !has_space(&inherited, space));
        view.outline(&mut out, node, 0, include_done, steps, space);
        return Ok(out);
    }
    for &id in data.goals.keys() {
        let goal = view.node(Kind::Goal, id).unwrap();
        if include_done || !closed(goal.status) {
            view.outline(&mut out, goal, 0, include_done, steps, space);
        }
    }
    let mut loose = (data.tasks.values())
        .filter(|t| t.parent.get().is_none() && (include_done || !closed(&t.item.status)))
        .collect::<Vec<_>>();
    loose.sort_by_key(|t| (t.position, t.item.id));
    let roots = (data.projects.values())
        .filter(|p| p.parent.get().is_none() && (include_done || !closed(&p.item.status)))
        .map(|p| (Kind::Project, p.item.id));
    let loose = roots.chain(loose.into_iter().map(|t| (Kind::Task, t.item.id)));
    let mut section = String::new();
    for (kind, id) in loose {
        let node = view.node(kind, id).unwrap();
        view.outline(&mut section, node, 1, include_done, steps, space);
    }
    if !section.is_empty() {
        out.push_str("No goal\n");
        out.push_str(&section);
    }
    Ok(out)
}

pub async fn hierarchy(pool: &SqlitePool, kind: Kind, id: i64) -> Result<String> {
    let mut conn = pool.acquire().await?;
    let data = Data::load(&mut conn).await?;
    let view = View::new(&data, comments(&mut conn).await?);
    let node = view.node(kind, id).ok_or_else(|| kind.missing(id))?;
    let mut chain = view.path(node.parent);
    chain.push(node);
    let lines = chain
        .iter()
        .enumerate()
        .map(|(depth, n)| view.line(n, depth));
    Ok(lines.collect::<Vec<_>>().join("\n"))
}

#[derive(Default)]
enum State {
    #[default]
    Disabled,
    Loading,
    Indexing(usize, usize),
    Ready,
    Failed(String),
}

/// The embedding model and the vector cache, filled in by a background task.
#[derive(Default)]
pub struct Index {
    state: Mutex<State>,
    model: OnceLock<Mutex<TextEmbedding>>,
    cache: OnceLock<SqlitePool>,
}

fn internal(message: String) -> Error {
    Error(StatusCode::INTERNAL_SERVER_ERROR, message)
}

fn blob(vector: &[f32]) -> Vec<u8> {
    vector
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect()
}

fn register_sqlite_vec() {
    static ONCE: Once = Once::new();
    type Init = unsafe extern "C" fn(
        *mut libsqlite3_sys::sqlite3,
        *mut *mut c_char,
        *const libsqlite3_sys::sqlite3_api_routines,
    ) -> c_int;
    // SAFETY: sqlite-vec is built with SQLITE_CORE against sqlx's bundled SQLite and exports a
    // standard extension entry point; its Rust binding just declares it without arguments.
    ONCE.call_once(|| unsafe {
        let init =
            std::mem::transmute::<*const (), Init>(sqlite_vec::sqlite3_vec_init as *const ());
        libsqlite3_sys::sqlite3_auto_extension(Some(init));
    });
}

/// Starts loading the model and indexing in the background when the Gemma terms are accepted.
pub fn start(pool: &SqlitePool) -> Arc<Index> {
    let index = Arc::<Index>::default();
    if env::var("GOALIATH_ACCEPT_GEMMA_TERMS").as_deref() != Ok("true") {
        return index;
    }
    index.set(State::Loading);
    let options = pool.connect_options();
    let dir = options.get_filename().parent().unwrap_or(Path::new(""));
    let path = |var, default| env::var_os(var).map_or_else(|| dir.join(default), PathBuf::from);
    let models = path("GOALIATH_MODELS_DIR", "models");
    let cache = path("GOALIATH_EMBEDDINGS_DB", "embeddings.db");
    let (task, pool) = (index.clone(), pool.clone());
    tokio::spawn(async move {
        if let Err(Error(_, message)) = task.clone().run(pool, models, &cache).await {
            eprintln!("Semantic search stopped: {message}");
            task.set(State::Failed(message));
        }
    });
    index
}

impl Index {
    fn set(&self, state: State) {
        *self.state.lock().unwrap() = state;
    }

    async fn load(&self, models: PathBuf, cache: &Path) -> Result<()> {
        register_sqlite_vec();
        let db = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(
                SqliteConnectOptions::new()
                    .filename(cache)
                    .create_if_missing(true)
                    .journal_mode(SqliteJournalMode::Wal),
            )
            .await?;
        let version: i64 = sqlx::query_scalar("PRAGMA user_version")
            .fetch_one(&db)
            .await?;
        if version != CACHE_VERSION {
            sqlx::raw_sql(&format!(
                "DROP TABLE IF EXISTS docs;
                 CREATE TABLE docs (
                     kind TEXT NOT NULL, id INTEGER NOT NULL, hash INTEGER NOT NULL, vector BLOB NOT NULL,
                     PRIMARY KEY (kind, id)
                 ) WITHOUT ROWID;
                 PRAGMA user_version = {CACHE_VERSION};"
            ))
            .execute(&db)
            .await?;
        }
        let model = tokio::task::spawn_blocking(move || {
            TextEmbedding::try_new(
                TextInitOptions::new(EmbeddingModel::EmbeddingGemma300MQ4)
                    .with_cache_dir(models)
                    .with_max_length(MAX_TOKENS)
                    .with_show_download_progress(false),
            )
        })
        .await
        // ONNX Runtime panics when ORT_DYLIB_PATH can't be loaded.
        .map_err(|error| {
            internal(format!(
                "could not load ONNX Runtime (ORT_DYLIB_PATH): {error}"
            ))
        })?
        .map_err(|error| internal(format!("could not load EmbeddingGemma: {error}")))?;
        let _ = self.cache.set(db);
        let _ = self.model.set(Mutex::new(model));
        Ok(())
    }

    async fn run(self: Arc<Self>, pool: SqlitePool, models: PathBuf, cache: &Path) -> Result<()> {
        self.load(models, cache).await?;
        // A connection of its own: PRAGMA data_version changes when any other connection commits.
        let mut conn = pool.connect_options().connect().await?;
        let mut seen = None;
        loop {
            let version: i64 = sqlx::query_scalar("PRAGMA data_version")
                .fetch_one(&mut conn)
                .await?;
            if seen != Some(version) {
                seen = Some(version);
                if let Err(Error(_, message)) = self.sync(&mut conn).await {
                    eprintln!("Semantic search sync failed: {message}");
                    seen = None;
                }
            }
            tokio::time::sleep(Duration::from_millis(1500)).await;
        }
    }

    /// Embeds new or changed documents and deletes vectors of items that are gone.
    async fn sync(self: &Arc<Self>, conn: &mut SqliteConnection) -> Result<()> {
        let docs = {
            let data = Data::load(conn).await?;
            View::new(&data, comments(conn).await?).documents()
        };
        let cache = self.cache.get().unwrap();
        let stored = sqlx::query_as::<_, (String, i64, i64)>("SELECT kind, id, hash FROM docs")
            .fetch_all(cache)
            .await?;
        let stored = stored.into_iter().map(|(k, id, h)| ((k, id), h)).collect();
        let (stale, gone) = diff(&docs, stored);
        for (kind, id) in gone {
            sqlx::query("DELETE FROM docs WHERE kind = ? AND id = ?")
                .bind(kind)
                .bind(id)
                .execute(cache)
                .await?;
        }
        let mut done = docs.len() - stale.len();
        for batch in stale.chunks(BATCH) {
            if !matches!(*self.state.lock().unwrap(), State::Ready) {
                self.set(State::Indexing(done, docs.len()));
            }
            let vectors = self
                .embed(batch.iter().map(|d| d.input.clone()).collect())
                .await?;
            for (doc, vector) in batch.iter().zip(vectors) {
                sqlx::query(
                    "INSERT OR REPLACE INTO docs (kind, id, hash, vector) VALUES (?, ?, ?, ?)",
                )
                .bind(doc.kind.name())
                .bind(doc.id)
                .bind(doc.hash)
                .bind(blob(&vector))
                .execute(cache)
                .await?;
            }
            done += batch.len();
        }
        self.set(State::Ready);
        Ok(())
    }

    async fn embed(self: &Arc<Self>, texts: Vec<String>) -> Result<Vec<Vec<f32>>> {
        let index = self.clone();
        tokio::task::spawn_blocking(move || {
            let model = index.model.get().expect("model is loaded");
            model.lock().unwrap().embed(texts, Some(BATCH))
        })
        .await
        .expect("embedding panicked")
        .map_err(|error| internal(format!("Embedding failed: {error}")))
    }

    fn unavailable(&self) -> Option<Error> {
        let message = match &*self.state.lock().unwrap() {
            State::Ready => return None,
            State::Disabled => format!(
                "Semantic search is disabled: set GOALIATH_ACCEPT_GEMMA_TERMS=true to accept the Gemma terms ({TERMS_URL}) and enable it."
            ),
            State::Loading => {
                "Semantic search is warming up: the model is downloading or loading. Try again shortly.".into()
            }
            State::Indexing(done, total) => format!(
                "Semantic search index is warming up ({done}/{total} documents). Try again shortly."
            ),
            State::Failed(error) => format!("Semantic search is unavailable: {error}"),
        };
        Some(Error(StatusCode::SERVICE_UNAVAILABLE, message))
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn search(
        self: &Arc<Self>,
        pool: &SqlitePool,
        query: &str,
        kinds: &[Kind],
        limit: usize,
        include_done: bool,
        min_score: Option<f64>,
        space: Option<&str>,
    ) -> Result<Value> {
        let mut conn = pool.acquire().await?;
        let data = Data::load(&mut conn).await?;
        let view = View::new(&data, comments(&mut conn).await?);
        // Keys resolve from the main database, so they work while the model is off or warming up.
        let exact = view.keyed(query);
        let ranked = match self.unavailable() {
            Some(_) if !exact.is_empty() => Vec::new(),
            Some(error) => return Err(error),
            None => {
                let vector = self.embed(vec![format!("{QUERY_PROMPT}{query}")]).await?;
                // ponytail: brute-force cosine over every vector; a vec0 KNN table if this grows past ~100k docs.
                sqlx::query_as(
                    "SELECT kind, id, 1 - vec_distance_cosine(vector, ?) AS score FROM docs ORDER BY score DESC",
                )
                .bind(blob(&vector[0]))
                .fetch_all(self.cache.get().unwrap())
                .await?
            }
        };
        Ok(json!(view.hits(
            &exact,
            ranked,
            kinds,
            include_done,
            limit,
            min_score,
            space
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::writes;

    async fn pool() -> SqlitePool {
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(
                SqliteConnectOptions::new()
                    .in_memory(true)
                    .foreign_keys(true),
            )
            .await
            .unwrap();
        crate::db::migrate(&pool).await.unwrap();
        pool
    }

    async fn create(pool: &SqlitePool, kind: Kind, data: Value) -> i64 {
        writes::create(pool, kind, data).await.unwrap()["id"]
            .as_i64()
            .unwrap()
    }

    async fn step(pool: &SqlitePool, task: i64, text: &str) -> i64 {
        writes::add_step(pool, task, json!({ "text": text }))
            .await
            .unwrap()["id"]
            .as_i64()
            .unwrap()
    }

    /// G1 Get citizenship > P1 Pass telc B1 > P2 Develop German > T1 Find a tutor > S1, S2;
    /// G1 > R1 Lessons; T2 Loose task (no parent); a comment on T1.
    struct Tree {
        goal: i64,
        outer: i64,
        inner: i64,
        task: i64,
        steps: [i64; 2],
        routine: i64,
        loose: i64,
        comment: i64,
    }

    async fn tree(pool: &SqlitePool) -> Tree {
        let goal = create(
            pool,
            Kind::Goal,
            json!({ "name": "Get citizenship", "status": "in_progress" }),
        )
        .await;
        let parent = |kind, id| json!({ "kind": kind, "id": id });
        let outer = create(
            pool,
            Kind::Project,
            json!({ "name": "Pass telc B1", "parent": parent("goal", goal), "labels": ["exam"] }),
        )
        .await;
        let inner = create(
            pool,
            Kind::Project,
            json!({ "name": "Develop German", "parent": parent("project", outer) }),
        )
        .await;
        let task = create(
            pool,
            Kind::Task,
            json!({
                "name": "Find a tutor", "parent": parent("project", inner), "status": "in_progress",
                "labels": ["paperwork"], "description": "Ask around at the *Volkshochschule*.",
            }),
        )
        .await;
        let steps = [
            step(pool, task, "Agree with Lena on a schedule").await,
            step(pool, task, "Pay the deposit").await,
        ];
        let routine = create(
            pool,
            Kind::Routine,
            json!({ "name": "Lessons", "parent": parent("goal", goal), "weekdays": [2, 4] }),
        )
        .await;
        let loose = create(pool, Kind::Task, json!({ "name": "Loose task" })).await;
        let comment = writes::add_comment(
            pool,
            Kind::Task,
            task,
            json!({ "body": "Lena replied:\nTuesdays work best for her, Thursdays only after six in the evening." }),
        )
        .await
        .unwrap()["id"]
            .as_i64()
            .unwrap();
        Tree {
            goal,
            outer,
            inner,
            task,
            steps,
            routine,
            loose,
            comment,
        }
    }

    async fn view_data(pool: &SqlitePool) -> (Data, HashMap<i64, Comment>) {
        let mut conn = pool.acquire().await.unwrap();
        let data = Data::load(&mut conn).await.unwrap();
        (data, comments(&mut conn).await.unwrap())
    }

    #[tokio::test]
    async fn search_is_gated_on_the_gemma_terms() {
        let pool = pool().await;
        let error = Arc::<Index>::default()
            .search(&pool, "dentist", &[], 10, false, None, None)
            .await
            .unwrap_err();
        assert_eq!(
            error.1,
            "Semantic search is disabled: set GOALIATH_ACCEPT_GEMMA_TERMS=true to accept the Gemma terms (https://ai.google.dev/gemma/terms) and enable it."
        );
        let index = Index::default();
        index.set(State::Indexing(3, 40));
        assert_eq!(
            index.unavailable().unwrap().1,
            "Semantic search index is warming up (3/40 documents). Try again shortly."
        );
    }

    #[tokio::test]
    async fn keys_find_items_while_semantic_search_is_off() {
        let pool = pool().await;
        let tree = tree(&pool).await;
        writes::update(&pool, Kind::Task, tree.task, json!({ "status": "done" }))
            .await
            .unwrap();
        let warming = Arc::new(Index::default());
        warming.set(State::Indexing(0, 9));
        for index in [Arc::<Index>::default(), warming] {
            // Goal G-1, projects P-2 and P-3, task T-4. A wrong prefix still resolves by number.
            let hits = index
                .search(&pool, "what about t-4 and G-1?", &[], 10, false, None, None)
                .await
                .unwrap();
            let hits = hits.as_array().unwrap();
            assert_eq!(hits.len(), 2);
            assert_eq!(hits[0]["id"], tree.task, "closed items still match by key");
            assert_eq!(hits[0]["key"], "T-4");
            assert_eq!(hits[0]["exact"], true);
            assert_eq!(hits[0]["score"], 1.0);
            assert_eq!(hits[0]["path"][2]["key"], "P-3");
            assert_eq!(hits[1]["key"], "G-1");
            let hits = (index.search(&pool, "P-4", &[], 10, false, None, None).await).unwrap();
            assert_eq!(hits[0]["key"], "T-4");
            let error = index
                .search(&pool, "T-999", &[], 10, false, None, None)
                .await
                .unwrap_err();
            assert!(error.1.starts_with("Semantic search "), "{}", error.1);
        }
    }

    #[tokio::test]
    async fn documents_carry_context_and_diff_by_hash() {
        let pool = pool().await;
        let t = tree(&pool).await;
        let (data, comments) = view_data(&pool).await;
        let view = View::new(&data, comments);
        let docs = view.documents();
        let input = |kind: Kind, id| {
            docs.iter()
                .find(|d| d.kind == kind && d.id == id)
                .unwrap()
                .input
                .as_str()
        };
        assert_eq!(
            input(Kind::Task, t.task),
            "title: none | text: Task: Find a tutor. In: Get citizenship › Pass telc B1 › Develop German. Labels: paperwork. Ask around at the *Volkshochschule*."
        );
        assert_eq!(
            input(Kind::Step, t.steps[0]),
            "title: none | text: Step: Agree with Lena on a schedule. In: Get citizenship › Pass telc B1 › Develop German › Find a tutor."
        );
        assert_eq!(
            input(Kind::Goal, t.goal),
            "title: none | text: Goal: Get citizenship."
        );
        assert!(input(Kind::Comment, t.comment).starts_with(
            "title: none | text: Comment: Lena replied:\nTuesdays work best for her, Thursdays only after six in the evening. In: Get citizenship › Pass telc B1 › Develop German › Find a tutor."
        ));
        assert_eq!(docs.len(), 9);

        let key = |d: &Doc| (d.kind.name().to_owned(), d.id);
        let mut stored: HashMap<_, _> = docs.iter().map(|d| (key(d), d.hash)).collect();
        let (stale, gone) = diff(&docs, stored.clone());
        assert!(stale.is_empty() && gone.is_empty());
        stored.insert(("task".into(), t.task), 1);
        stored.remove(&("goal".into(), t.goal));
        stored.insert(("step".into(), 999), 1);
        let (stale, gone) = diff(&docs, stored);
        let mut stale = stale.iter().map(|d| key(d)).collect::<Vec<_>>();
        stale.sort();
        assert_eq!(stale, [("goal".into(), t.goal), ("task".into(), t.task)]);
        assert_eq!(gone, [("step".to_owned(), 999)]);
    }

    #[tokio::test]
    async fn hits_hide_done_items_unless_asked() {
        let pool = pool().await;
        let t = tree(&pool).await;
        writes::update(&pool, Kind::Step, t.steps[1], json!({ "status": "skip" }))
            .await
            .unwrap();
        writes::update(&pool, Kind::Task, t.loose, json!({ "status": "done" }))
            .await
            .unwrap();
        let (data, comments) = view_data(&pool).await;
        let view = View::new(&data, comments);
        let ranked = || {
            vec![
                ("step".into(), t.steps[1], 0.9),
                ("task".into(), t.loose, 0.8),
                ("comment".into(), t.comment, 0.71234),
                ("step".into(), 999, 0.7),
                ("step".into(), t.steps[0], 0.6),
            ]
        };
        let ids = |hits: Vec<Value>| {
            hits.iter()
                .map(|h| h["id"].as_i64().unwrap())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            ids(view.hits(&[], ranked(), &[], false, 10, None, None)),
            [t.comment, t.steps[0]]
        );
        assert_eq!(
            ids(view.hits(&[], ranked(), &[], true, 10, None, None)),
            [t.steps[1], t.loose, t.comment, t.steps[0]]
        );
        assert_eq!(
            ids(view.hits(&[], ranked(), &[Kind::Step], true, 1, None, None)),
            [t.steps[1]]
        );
        let comment = &view.hits(&[], ranked(), &[Kind::Comment], false, 10, None, None)[0];
        assert_eq!(
            comment,
            &json!({
                "kind": "comment", "id": t.comment, "score": 0.712,
                "text": "Lena replied: Tuesdays work best for her, Thursdays only after six in the evening.",
                "parent": { "kind": "task", "id": t.task, "key": "T-4", "name": "Find a tutor" },
                "path": [
                    { "kind": "goal", "id": t.goal, "key": "G-1", "name": "Get citizenship" },
                    { "kind": "project", "id": t.outer, "key": "P-2", "name": "Pass telc B1" },
                    { "kind": "project", "id": t.inner, "key": "P-3", "name": "Develop German" },
                ],
                "spaces": [],
            })
        );

        // A closed ancestor hides its descendants too.
        writes::update(
            &pool,
            Kind::Project,
            t.inner,
            json!({ "status": "cancelled" }),
        )
        .await
        .unwrap();
        let (data, comments) = view_data(&pool).await;
        let view = View::new(&data, comments);
        assert!(
            view.hits(&[], ranked(), &[], false, 10, None, None)
                .is_empty()
        );
    }

    #[tokio::test]
    async fn hits_filter_by_unrounded_score_and_allow_a_raw_override() {
        let pool = pool().await;
        let t = tree(&pool).await;
        let (data, comments) = view_data(&pool).await;
        let view = View::new(&data, comments);
        let ranked = || {
            vec![
                ("goal".into(), t.goal, 1.0),
                ("task".into(), t.task, DEFAULT_MIN_SCORE),
                ("task".into(), t.loose, DEFAULT_MIN_SCORE - 0.0001),
                ("step".into(), t.steps[0], -0.1),
            ]
        };
        let scores = |min_score| {
            view.hits(&[], ranked(), &[], true, 10, min_score, None)
                .into_iter()
                .map(|hit| hit["score"].as_f64().unwrap())
                .collect::<Vec<_>>()
        };
        assert_eq!(scores(None), [1.0, DEFAULT_MIN_SCORE]);
        assert_eq!(
            scores(Some(0.3)),
            [1.0, DEFAULT_MIN_SCORE, DEFAULT_MIN_SCORE]
        );
        let raw = [1.0, DEFAULT_MIN_SCORE, DEFAULT_MIN_SCORE, -0.1];
        assert_eq!(scores(Some(0.0)), raw);
        assert_eq!(scores(Some(-1.0)), raw);
        assert_eq!(scores(Some(2.0)), [1.0]);
        assert!(
            view.hits(&[], ranked(), &[Kind::Step], true, 10, None, None)
                .is_empty()
        );
    }

    /// Spaces on the tree: G (paperwork) > P outer > P inner (+german) > T (+tutoring, german);
    /// the loose task has its own (household); the goal's other branch (routine) inherits.
    async fn spaced_tree(pool: &SqlitePool) -> Tree {
        let t = tree(pool).await;
        for (kind, id, spaces) in [
            (Kind::Goal, t.goal, json!(["paperwork"])),
            (Kind::Project, t.inner, json!(["German"])),
            (Kind::Task, t.task, json!(["tutoring", "german"])),
            (Kind::Task, t.loose, json!(["household"])),
        ] {
            writes::update(pool, kind, id, json!({ "spaces": spaces }))
                .await
                .unwrap();
        }
        t
    }

    #[tokio::test]
    async fn spaces_are_inherited_as_a_union_and_filter_hits() {
        let pool = pool().await;
        let t = spaced_tree(&pool).await;
        let (data, comments) = view_data(&pool).await;
        let view = View::new(&data, comments);
        let docs = view.documents();
        let input = |kind: Kind, id| {
            &docs
                .iter()
                .find(|d| d.kind == kind && d.id == id)
                .unwrap()
                .input
        };
        assert_eq!(
            input(Kind::Task, t.task),
            "title: none | text: Task: Find a tutor. In: Get citizenship › Pass telc B1 › Develop German. Labels: paperwork. Spaces: German, paperwork, tutoring. Ask around at the *Volkshochschule*."
        );
        assert!(input(Kind::Step, t.steps[0]).ends_with("Spaces: German, paperwork, tutoring."));
        assert_eq!(
            input(Kind::Task, t.loose),
            "title: none | text: Task: Loose task. Spaces: household."
        );

        let ranked = || {
            vec![
                ("goal".into(), t.goal, 0.9),
                ("routine".into(), t.routine, 0.85),
                ("task".into(), t.task, 0.8),
                ("comment".into(), t.comment, 0.75),
                ("task".into(), t.loose, 0.7),
                ("project".into(), t.outer, 0.6),
            ]
        };
        let hits = |space, limit| {
            view.hits(&[], ranked(), &[], false, limit, None, Some(space))
                .iter()
                .map(|h| {
                    (
                        h["kind"].as_str().unwrap().to_owned(),
                        h["id"].as_i64().unwrap(),
                    )
                })
                .collect::<Vec<_>>()
        };
        let key = |kind: &str, id| (kind.to_owned(), id);
        assert_eq!(
            hits("PAPERWORK", 10),
            [
                key("goal", t.goal),
                key("routine", t.routine),
                key("task", t.task),
                key("comment", t.comment),
                key("project", t.outer),
            ],
            "the whole goal subtree inherits paperwork"
        );
        assert_eq!(
            hits("german", 10),
            [key("task", t.task), key("comment", t.comment)]
        );
        assert_eq!(
            hits("tutoring", 1),
            [key("task", t.task)],
            "limit applies after the filter"
        );
        assert_eq!(hits("household", 10), [key("task", t.loose)]);
        assert!(hits("homelab", 10).is_empty());
        let task = &view.hits(&[], ranked(), &[Kind::Task], false, 1, None, None)[0];
        assert_eq!(task["spaces"], json!(["German", "paperwork", "tutoring"]));

        let item = crate::pages::detail(&pool, Kind::Task, t.task)
            .await
            .unwrap();
        assert_eq!(
            item["spaces"],
            json!(["German", "tutoring"]),
            "own, first casing kept"
        );
        assert_eq!(
            item["effective_spaces"],
            json!(["German", "paperwork", "tutoring"])
        );
        assert_eq!(
            item["inherited_spaces"],
            json!([
                { "name": "German", "from": { "kind": "project", "id": t.inner, "key": "P-3", "name": "Develop German" } },
                { "name": "paperwork", "from": { "kind": "goal", "id": t.goal, "key": "G-1", "name": "Get citizenship", "color": "violet" } },
            ])
        );
        let loose = crate::pages::detail(&pool, Kind::Task, t.loose)
            .await
            .unwrap();
        assert_eq!(loose["effective_spaces"], json!(["household"]));
        assert_eq!(loose["inherited_spaces"], json!([]));
    }

    #[tokio::test]
    async fn outline_keeps_only_subtrees_in_a_space() {
        let pool = pool().await;
        let t = spaced_tree(&pool).await;
        let (g, o, i, k, l) = (t.goal, t.outer, t.inner, t.task, t.loose);
        let outline = |space, root| outline(&pool, root, false, false, Some(space));
        assert_eq!(
            outline("german", None).await.unwrap(),
            format!(
                "G-1 Get citizenship [in_progress] (id {g}) (outside space)
  P-2 Pass telc B1 [backlog] (id {o}) (outside space)
    P-3 Develop German [backlog] (id {i})
      T-4 Find a tutor [in_progress] (id {k})
"
            )
        );
        assert_eq!(
            outline("Household", None).await.unwrap(),
            format!("No goal\n  T-5 Loose task [backlog] (id {l})\n")
        );
        assert_eq!(outline("homelab", None).await.unwrap(), "");
        let all = outline("paperwork", None).await.unwrap();
        assert!(all.starts_with(&format!("G-1 Get citizenship [in_progress] (id {g})\n")));
        assert!(!all.contains("outside space") && !all.contains("No goal"));
        // A root that inherits the space shows its whole subtree.
        let root = Some(ParentRef {
            kind: Kind::Project,
            id: o,
        });
        assert!(
            !outline("paperwork", root)
                .await
                .unwrap()
                .contains("outside space")
        );
    }

    #[tokio::test]
    async fn outline_follows_manual_order() {
        let pool = pool().await;
        let t = tree(&pool).await;
        writes::update(&pool, Kind::Step, t.steps[1], json!({ "status": "done" }))
            .await
            .unwrap();
        let done = create(
            &pool,
            Kind::Goal,
            json!({ "name": "Old goal", "status": "done" }),
        )
        .await;
        writes::reorder_children(
            &pool,
            ParentRef {
                kind: Kind::Goal,
                id: t.goal,
            },
            &json!({ "items": [
                { "kind": "routine", "id": t.routine }, { "kind": "project", "id": t.outer },
            ] }),
        )
        .await
        .unwrap();
        let (g, o, i, k, r, l) = (t.goal, t.outer, t.inner, t.task, t.routine, t.loose);
        assert_eq!(
            outline(&pool, None, false, false, None).await.unwrap(),
            format!(
                "G-1 Get citizenship [in_progress] (id {g})
  R{r} Lessons (Tue, Thu) [building]
  P-2 Pass telc B1 [backlog] (id {o})
    P-3 Develop German [backlog] (id {i})
      T-4 Find a tutor [in_progress] (id {k})
No goal
  T-5 Loose task [backlog] (id {l})
"
            )
        );
        let [s0, s1] = t.steps;
        assert_eq!(
            outline(
                &pool,
                Some(ParentRef {
                    kind: Kind::Project,
                    id: i
                }),
                false,
                true,
                None
            )
            .await
            .unwrap(),
            format!(
                "P-3 Develop German [backlog] (id {i})
  T-4 Find a tutor [in_progress] (id {k})
    S{s0} Agree with Lena on a schedule [todo]
"
            )
        );
        let all = outline(&pool, None, true, true, None).await.unwrap();
        assert!(all.contains(&format!("    S{s1} Pay the deposit [done]\n")));
        assert!(all.contains(&format!("G-6 Old goal [done] (id {done})\n")));
        let missing = outline(
            &pool,
            Some(ParentRef {
                kind: Kind::Task,
                id: 999,
            }),
            false,
            false,
            None,
        );
        assert_eq!(missing.await.unwrap_err().1, "task 999 not found");
    }

    #[tokio::test]
    async fn hierarchy_shows_the_parent_chain() {
        let pool = pool().await;
        let t = tree(&pool).await;
        let (g, o, i, k, r) = (t.goal, t.outer, t.inner, t.task, t.routine);
        let chain = format!(
            "G-1 Get citizenship [in_progress] (id {g})
  P-2 Pass telc B1 [backlog] (id {o})
    P-3 Develop German [backlog] (id {i})
      T-4 Find a tutor [in_progress] (id {k})"
        );
        let get = async |kind, id| hierarchy(&pool, kind, id).await;
        assert_eq!(
            get(Kind::Step, t.steps[0]).await.unwrap(),
            format!(
                "{chain}\n        S{} Agree with Lena on a schedule [todo]",
                t.steps[0]
            )
        );
        assert_eq!(
            get(Kind::Task, t.loose).await.unwrap(),
            format!("T-5 Loose task [backlog] (id {})", t.loose)
        );
        assert_eq!(
            get(Kind::Routine, r).await.unwrap(),
            format!(
                "G-1 Get citizenship [in_progress] (id {g})\n  R{r} Lessons (Tue, Thu) [building]"
            )
        );
        assert_eq!(
            get(Kind::Comment, t.comment).await.unwrap(),
            format!(
                "{chain}\n        C{} comment: Lena replied: Tuesdays work best for her, Thursdays only after six in the evenin…",
                t.comment
            )
        );
        assert_eq!(
            get(Kind::Step, 999).await.unwrap_err().1,
            "step 999 not found"
        );
    }

    /// Downloads EmbeddingGemma (~200 MB) into GOALIATH_MODELS_DIR or ../../data/models.
    /// Run with `cargo test --release -- --ignored real_model`.
    #[tokio::test]
    #[ignore]
    async fn real_model_calibrates_relevance_on_demo_data() {
        let pool = pool().await;
        crate::seed::demo(&pool).await.unwrap();
        let models =
            env::var_os("GOALIATH_MODELS_DIR").map_or("../../data/models".into(), PathBuf::from);
        let cache = env::temp_dir().join(format!("goaliath-embeddings-{}.db", std::process::id()));
        let index = Arc::<Index>::default();
        index.load(models, &cache).await.unwrap();
        index
            .sync(&mut pool.acquire().await.unwrap())
            .await
            .unwrap();
        let positives = [
            ("dentist", "See the surgeon"),
            ("Zahnarzt", "Wisdom teeth consultation"),
            ("wisdom tooth extraction", "Remove wisdom teeth"),
            ("dental radiograph", "Get X-ray done"),
            ("learn German", "Develop German enough"),
            (
                "Anmeldung zur Deutschprüfung",
                "Register for the telc B1 exam",
            ),
            ("German language teacher", "Find a German tutor"),
            ("clean the house", "Spring cleaning"),
            ("Fenster putzen", "Wash the windows"),
            ("bank paperwork", "Send the residence permit to the bank"),
            (
                "marriage certificate translation",
                "Translate the marriage certificate",
            ),
            ("Einbürgerung", "Get citizenship"),
            ("mount a mirror", "Hang the mirror"),
            (
                "take the kids to see animals",
                "Plan a zoo day over the holidays",
            ),
            ("Reise nach Japan", "Trip to Japan with the family"),
            ("new soup recipe", "Try a new soup recipe"),
            ("learn how to swim", "Learn to swim properly"),
            ("grow plants on the balcony", "Plant boxes"),
            ("get to bed before midnight", "In bed by 23:30"),
            (
                "collect a package",
                "Pick up the parcel, post office closes at 13:00",
            ),
        ];
        let negatives = [
            "buy a car",
            "learn guitar",
            "tax return",
            "birthday party",
            "fix the bike",
            "renew car insurance",
            "replace the printer cartridge",
            "adopt a dog",
            "buy concert tickets",
            "book a ski lesson",
        ];
        for (query, expected) in positives {
            let hits = index
                .search(&pool, query, &[], 10, true, None, None)
                .await
                .unwrap();
            assert!(
                hits.as_array()
                    .unwrap()
                    .iter()
                    .any(|hit| hit["name"] == expected || hit["text"] == expected),
                "{query:?} missed {expected:?}: {hits}"
            );
        }
        for query in negatives {
            let hits = index
                .search(&pool, query, &[], 10, true, None, None)
                .await
                .unwrap();
            assert!(hits.as_array().unwrap().len() <= 1, "{query:?}: {hits}");
        }
        let _ = std::fs::remove_file(cache);
    }
}
