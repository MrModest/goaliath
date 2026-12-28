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

use crate::db::{Data, Error, Kind, Result, TICKETS, Ticket, TicketRef, parse_key, realm_filter};

pub const KINDS: &[Kind] = &[
    Kind::Goal,
    Kind::Task,
    Kind::Routine,
    Kind::Step,
    Kind::Comment,
];
const TERMS_URL: &str = "https://ai.google.dev/gemma/terms";
/// Bump when the cache schema or the model changes: an older embeddings.db is dropped and rebuilt.
const CACHE_VERSION: i64 = 4;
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
    owner: TicketRef,
}

async fn comments(conn: &mut SqliteConnection) -> Result<HashMap<String, Comment>> {
    let rows: Vec<(String, String, String, Kind)> = sqlx::query_as(
        "SELECT c.id, c.body, c.ticket_id, t.type FROM ticket_comments c
         JOIN tickets t ON t.id = c.ticket_id",
    )
    .fetch_all(conn)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(id, body, ticket, kind)| {
            let owner = TicketRef { kind, id: ticket };
            (id, Comment { body, owner })
        })
        .collect())
}

#[derive(Clone)]
struct Node<'a> {
    kind: Kind,
    id: &'a str,
    /// Tickets only.
    key: Option<&'a str>,
    name: &'a str,
    status: &'a str,
    parent: Option<TicketRef>,
    labels: &'a [String],
    /// Own spaces only; see `View::spaces` for the effective set.
    spaces: &'a [String],
    description: &'a str,
}

fn ticket_node(ticket: &Ticket) -> Node<'_> {
    Node {
        kind: ticket.kind,
        id: &ticket.id,
        key: Some(&ticket.key),
        name: &ticket.name,
        status: &ticket.status,
        parent: ticket.parent.get(),
        labels: &ticket.labels,
        spaces: &ticket.spaces,
        description: &ticket.description,
    }
}

fn has_space(spaces: &[String], space: &str) -> bool {
    spaces
        .iter()
        .any(|name| name.to_lowercase() == space.to_lowercase())
}

struct Doc {
    kind: Kind,
    id: String,
    input: String,
    hash: i64,
}

// ponytail: std's hasher may change between Rust releases; that only re-embeds the cache once.
fn hash(text: &str) -> i64 {
    let mut hasher = DefaultHasher::new();
    text.hash(&mut hasher);
    hasher.finish() as i64
}

type DocKey = (String, String);

/// Documents to embed, and stored keys that no longer exist.
fn diff(docs: &[Doc], mut stored: HashMap<DocKey, i64>) -> (Vec<&Doc>, Vec<DocKey>) {
    let stale = docs
        .iter()
        .filter(|doc| {
            stored.remove(&(doc.kind.name().to_owned(), doc.id.clone())) != Some(doc.hash)
        })
        .collect();
    (stale, stored.into_keys().collect())
}

/// A read-only view of the main database snapshot that resolves any row and its ancestors.
struct View<'a> {
    data: &'a Data,
    steps: HashMap<&'a str, &'a crate::db::Step>,
    comments: HashMap<String, Comment>,
}

impl<'a> View<'a> {
    fn new(data: &'a Data, comments: HashMap<String, Comment>) -> Self {
        let steps = data
            .steps
            .values()
            .flatten()
            .map(|s| (s.id.as_str(), s))
            .collect();
        Self {
            data,
            steps,
            comments,
        }
    }

    fn node(&self, kind: Kind, id: &str) -> Option<Node<'_>> {
        match kind {
            Kind::Step => self.steps.get(id).map(|s| Node {
                kind,
                id: &s.id,
                key: None,
                name: &s.text,
                status: &s.status,
                parent: Some(TicketRef {
                    kind: Kind::Task,
                    id: s.ticket_id.clone(),
                }),
                labels: &[],
                spaces: &[],
                description: "",
            }),
            Kind::Comment => self.comments.get_key_value(id).map(|(id, c)| Node {
                kind,
                id,
                key: None,
                name: &c.body,
                status: "",
                parent: Some(c.owner.clone()),
                labels: &[],
                spaces: &[],
                description: "",
            }),
            _ => self.data.get(kind, id).map(ticket_node),
        }
    }

    /// Ancestors from the root down to `parent`. Search hits and get_hierarchy both use it.
    fn path(&self, mut parent: Option<TicketRef>) -> Vec<Node<'_>> {
        let mut path = Vec::<Node>::new();
        while let Some(node) = parent.and_then(|p| self.node(p.kind, &p.id)) {
            // The server refuses cycles; this only guards against raw SQL.
            if path.iter().any(|n| n.id == node.id) {
                break;
            }
            parent = node.parent.clone();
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

    /// Direct children in their shared manual order (ties: by type, then id), then a task's
    /// steps when `steps` is set.
    fn children(&self, node: &Node, steps: bool) -> Vec<Node<'_>> {
        if node.key.is_none() {
            return Vec::new();
        }
        let mut children = (self.data.tickets())
            .filter(|t| t.parent.parent_id.as_deref() == Some(node.id))
            .collect::<Vec<_>>();
        children.sort_by_key(|t| (t.position, TICKETS.iter().position(|k| *k == t.kind), &t.id));
        let mut children = children.into_iter().map(ticket_node).collect::<Vec<_>>();
        if node.kind == Kind::Task && steps {
            children.extend(
                (self.data.steps(node.id).iter()).filter_map(|s| self.node(Kind::Step, &s.id)),
            );
        }
        children
    }

    /// One outline line, indented two spaces per level: `<key> <name> [status]` for tickets
    /// (routines add their schedule), `S <id> <text> [status]` for steps and
    /// `C <id> comment: <body>` for comments.
    fn line(&self, node: &Node, depth: usize) -> String {
        let indent = "  ".repeat(depth);
        let (id, name, status) = (node.id, node.name, node.status);
        match (node.kind, node.key) {
            (Kind::Routine, Some(key)) => {
                let schedule = self.data.routines[id].schedule.text();
                format!("{indent}{key} {name} ({schedule}) [{status}]")
            }
            (_, Some(key)) => format!("{indent}{key} {name} [{status}]"),
            (Kind::Step, _) => format!("{indent}S {id} {name} [{status}]"),
            _ => format!("{indent}C {id} comment: {}", snippet(name, 80)),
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
        let path = self.path(node.parent.clone());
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
        let tickets = self.data.tickets().map(ticket_node);
        let steps = self.steps.keys().filter_map(|id| self.node(Kind::Step, id));
        let comments = self
            .comments
            .keys()
            .filter_map(|id| self.node(Kind::Comment, id));
        tickets
            .chain(steps)
            .chain(comments)
            .map(|node| {
                let input = format!("{DOCUMENT_PROMPT}{}", self.text(&node));
                Doc {
                    kind: node.kind,
                    id: node.id.to_owned(),
                    hash: hash(&input),
                    input,
                }
            })
            .collect()
    }

    /// Tickets whose key (`LIFE-3`, any case) appears in `query`, in query order. A word that
    /// only looks like a key, such as COVID-19, stays free text.
    fn keyed(&self, query: &str) -> Vec<TicketRef> {
        let mut found = Vec::new();
        for (prefix, number) in query
            .split(|c: char| !c.is_ascii_alphanumeric() && c != '-')
            .filter_map(parse_key)
        {
            let key = format!("{prefix}-{number}");
            let reference = (self.data.tickets().find(|t| t.key == key)).map(Ticket::reference);
            if let Some(reference) = reference.filter(|r| !found.contains(r)) {
                found.push(reference);
            }
        }
        found
    }

    /// Exact key matches first with score 1 and `exact: true`, whatever the filters, then the
    /// ranked `(kind, id, score)` rows as hits, dropping deleted, filtered and closed rows.
    #[allow(clippy::too_many_arguments)]
    fn hits(
        &self,
        exact: &[TicketRef],
        ranked: Vec<(String, String, f64)>,
        kinds: &[Kind],
        include_done: bool,
        limit: usize,
        min_score: Option<f64>,
        space: Option<&str>,
        realm: Option<&str>,
    ) -> Vec<Value> {
        let min_score = min_score.unwrap_or(DEFAULT_MIN_SCORE).clamp(0.0, 1.0);
        let exact_hits = exact.iter().filter_map(|r| {
            let mut hit = self.hit(self.node(r.kind, &r.id)?, 1.0)?;
            hit["exact"] = json!(true);
            Some(hit)
        });
        let ranked = ranked
            .into_iter()
            .take_while(|&(_, _, score)| min_score == 0.0 || score >= min_score)
            .filter_map(|(kind, id, score)| {
                let kind = Kind::parse(&kind, "", KINDS).ok()?;
                if !kinds.is_empty() && !kinds.contains(&kind)
                    || exact.iter().any(|r| r.kind == kind && r.id == id)
                {
                    return None;
                }
                let node = self.node(kind, &id)?;
                let path = self.path(node.parent.clone());
                if !include_done && (closed(node.status) || path.iter().any(|n| closed(n.status))) {
                    return None;
                }
                if space.is_some_and(|space| !has_space(&self.spaces(&node, &path), space)) {
                    return None;
                }
                if realm.is_some_and(|realm| self.realm(&node, &path) != Some(realm)) {
                    return None;
                }
                self.hit(node, score)
            });
        exact_hits.chain(ranked).take(limit).collect()
    }

    /// The realm UUID of a ticket, or of the ticket a step or comment belongs to (the end of
    /// `path`).
    fn realm(&self, node: &Node, path: &[Node]) -> Option<&str> {
        let ticket = if node.key.is_some() {
            node
        } else {
            path.last()?
        };
        let ticket = self.data.get(ticket.kind, ticket.id)?;
        Some(&ticket.realm_id)
    }

    /// Top-level goals, then tasks and routines without a parent under "No goal", of the realm
    /// with UUID `realm` or of every loaded one.
    fn forest(
        &self,
        out: &mut String,
        realm: Option<&str>,
        done: bool,
        steps: bool,
        space: Option<&str>,
    ) {
        let visible = |t: &&Ticket| {
            t.parent.parent_id.is_none()
                && (done || !closed(&t.status))
                && realm.is_none_or(|realm| t.realm_id == realm)
        };
        for goal in self.data.goals.values().filter(visible) {
            self.outline(out, ticket_node(goal), 0, done, steps, space);
        }
        let mut loose = (self.data.tasks.values())
            .chain(self.data.routines.values().map(|r| &r.ticket))
            .filter(visible)
            .collect::<Vec<_>>();
        loose.sort_by_key(|t| (t.kind == Kind::Routine, t.position, &t.id));
        let mut section = String::new();
        for ticket in loose {
            self.outline(&mut section, ticket_node(ticket), 1, done, steps, space);
        }
        if !section.is_empty() {
            out.push_str("No goal\n");
            out.push_str(&section);
        }
    }

    fn hit(&self, node: Node, score: f64) -> Option<Value> {
        let reference = |n: &Node| json!({ "kind": n.kind, "key": n.key, "name": n.name });
        let mut path = self.path(node.parent.clone());
        let spaces = self.spaces(&node, &path);
        let mut hit = json!({ "kind": node.kind });
        match (node.kind, node.key) {
            (Kind::Comment, _) => {
                hit["id"] = json!(node.id);
                hit["text"] = json!(snippet(node.name, 160));
                hit["parent"] = reference(&path.pop()?);
            }
            (Kind::Step, _) => {
                hit["id"] = json!(node.id);
                hit["text"] = json!(snippet(node.name, 160));
                hit["status"] = json!(node.status);
            }
            (_, key) => {
                hit["key"] = json!(key);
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

/// The outline of the whole hierarchy or of `root`'s subtree. Without `root` or `realm` (a
/// prefix), each realm gets a block that starts with a `Realm <prefix> <name>` line.
pub async fn outline(
    pool: &SqlitePool,
    root: Option<TicketRef>,
    include_done: bool,
    steps: bool,
    space: Option<&str>,
    realm: Option<&str>,
) -> Result<String> {
    let mut conn = pool.acquire().await?;
    let realm = realm_filter(&mut conn, realm).await?;
    let data = Data::load_in(&mut conn, realm.as_deref().filter(|_| root.is_none())).await?;
    let view = View::new(&data, HashMap::new());
    let mut out = String::new();
    if let Some(root) = root {
        let node = (view.node(root.kind, &root.id)).ok_or_else(|| root.kind.missing(&root.id))?;
        let inherited = view.spaces(&node, &view.path(node.parent.clone()));
        let space = space.filter(|space| !has_space(&inherited, space));
        view.outline(&mut out, node, 0, include_done, steps, space);
        return Ok(out);
    }
    if realm.is_some() {
        view.forest(&mut out, None, include_done, steps, space);
        return Ok(out);
    }
    for realm in crate::realms::list(&mut conn).await? {
        out.push_str(&format!("Realm {} {}\n", realm.prefix, realm.name));
        view.forest(&mut out, Some(&realm.id), include_done, steps, space);
    }
    Ok(out)
}

/// The parent chain of a ticket, step or comment, ending with it. With `kind` None, `id` is a
/// step's or comment's UUID.
pub async fn hierarchy(pool: &SqlitePool, kind: Option<Kind>, id: &str) -> Result<String> {
    let mut conn = pool.acquire().await?;
    let data = Data::load(&mut conn).await?;
    let view = View::new(&data, comments(&mut conn).await?);
    let node = match kind {
        Some(kind) => view.node(kind, id).ok_or_else(|| kind.missing(id))?,
        None => (view.node(Kind::Step, id))
            .or_else(|| view.node(Kind::Comment, id))
            .ok_or_else(|| Error::missing(&format!("step or comment {id}")))?,
    };
    let mut chain = view.path(node.parent.clone());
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
                     kind TEXT NOT NULL, id TEXT NOT NULL, hash INTEGER NOT NULL, vector BLOB NOT NULL,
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
        let stored = sqlx::query_as::<_, (String, String, i64)>("SELECT kind, id, hash FROM docs")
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
                .bind(&doc.id)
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
        realm: Option<&str>,
    ) -> Result<Value> {
        let mut conn = pool.acquire().await?;
        let realm = realm_filter(&mut conn, realm).await?;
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
            space,
            realm.as_deref()
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{db::find_key, writes};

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

    async fn create(pool: &SqlitePool, kind: Kind, data: Value) -> TicketRef {
        let key = writes::create(pool, kind, writes::in_life(data))
            .await
            .unwrap()["key"]
            .clone();
        find_key(&mut pool.acquire().await.unwrap(), key.as_str().unwrap())
            .await
            .unwrap()
    }

    async fn step(pool: &SqlitePool, task: &TicketRef, text: &str) -> String {
        let step = writes::add_step(pool, task, json!({ "text": text }))
            .await
            .unwrap();
        step["id"].as_str().unwrap().to_owned()
    }

    /// LIFE-1 Get citizenship > LIFE-2 Pass telc B1 > LIFE-3 Develop German > LIFE-4 Find a tutor > two
    /// steps; LIFE-1 > LIFE-5 Lessons; LIFE-6 Loose task (no parent); a comment on LIFE-4.
    struct Tree {
        goal: TicketRef,
        outer: TicketRef,
        inner: TicketRef,
        task: TicketRef,
        steps: [String; 2],
        routine: TicketRef,
        loose: TicketRef,
        comment: String,
    }

    async fn tree(pool: &SqlitePool) -> Tree {
        let goal = create(
            pool,
            Kind::Goal,
            json!({ "name": "Get citizenship", "status": "in_progress" }),
        )
        .await;
        let outer = create(
            pool,
            Kind::Task,
            json!({ "name": "Pass telc B1", "parent": "LIFE-1", "labels": ["exam"] }),
        )
        .await;
        let inner = create(
            pool,
            Kind::Task,
            json!({ "name": "Develop German", "parent": "LIFE-2" }),
        )
        .await;
        let task = create(
            pool,
            Kind::Task,
            json!({
                "name": "Find a tutor", "parent": "LIFE-3", "status": "in_progress",
                "labels": ["paperwork"], "description": "Ask around at the *Volkshochschule*.",
            }),
        )
        .await;
        let steps = [
            step(pool, &task, "Agree with Lena on a schedule").await,
            step(pool, &task, "Pay the deposit").await,
        ];
        let routine = create(
            pool,
            Kind::Routine,
            json!({ "name": "Lessons", "parent": "LIFE-1", "weekdays": [2, 4] }),
        )
        .await;
        let loose = create(pool, Kind::Task, json!({ "name": "Loose task" })).await;
        let comment = writes::add_comment(
            pool,
            &task,
            json!({ "body": "Lena replied:\nTuesdays work best for her, Thursdays only after six in the evening." }),
        )
        .await
        .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_owned();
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

    async fn view_data(pool: &SqlitePool) -> (Data, HashMap<String, Comment>) {
        let mut conn = pool.acquire().await.unwrap();
        let data = Data::load(&mut conn).await.unwrap();
        (data, comments(&mut conn).await.unwrap())
    }

    async fn update(pool: &SqlitePool, ticket: &TicketRef, data: Value) {
        writes::update(pool, ticket.kind, &ticket.id, data)
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn search_is_gated_on_the_gemma_terms() {
        let pool = pool().await;
        let error = Arc::<Index>::default()
            .search(&pool, "dentist", &[], 10, false, None, None, None)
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
    async fn keys_find_tickets_while_semantic_search_is_off() {
        let pool = pool().await;
        let tree = tree(&pool).await;
        update(&pool, &tree.task, json!({ "status": "done" })).await;
        let warming = Arc::new(Index::default());
        warming.set(State::Indexing(0, 9));
        for index in [Arc::<Index>::default(), warming] {
            // Keys match in any case; a word that only looks like a key, or an old type key,
            // is free text.
            let hits = index
                .search(
                    &pool,
                    "what about life-4, COVID-19, T-5, LIFE-5 and LIFE-1?",
                    &[],
                    10,
                    false,
                    None,
                    None,
                    None,
                )
                .await
                .unwrap();
            let hits = hits.as_array().unwrap();
            assert_eq!(hits.len(), 3);
            assert_eq!(
                hits[0]["key"], "LIFE-4",
                "closed tickets still match by key"
            );
            assert_eq!(hits[0]["kind"], "task");
            assert!(hits[0].get("id").is_none());
            assert_eq!(hits[0]["exact"], true);
            assert_eq!(hits[0]["score"], 1.0);
            assert_eq!(
                hits[0]["path"][2],
                json!({ "kind": "task", "key": "LIFE-3", "name": "Develop German" })
            );
            assert_eq!(hits[1]["key"], "LIFE-5");
            assert_eq!(hits[2]["key"], "LIFE-1");
            let hits = (index
                .search(&pool, "life-4", &[], 10, false, None, None, None)
                .await)
                .unwrap();
            assert_eq!(hits[0]["key"], "LIFE-4");
            let error = index
                .search(&pool, "LIFE-999", &[], 10, false, None, None, None)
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
        let input = |kind: Kind, id: &str| {
            docs.iter()
                .find(|d| d.kind == kind && d.id == id)
                .unwrap()
                .input
                .as_str()
        };
        assert_eq!(
            input(Kind::Task, &t.task.id),
            "title: none | text: Task: Find a tutor. In: Get citizenship › Pass telc B1 › Develop German. Labels: paperwork. Ask around at the *Volkshochschule*."
        );
        assert_eq!(
            input(Kind::Step, &t.steps[0]),
            "title: none | text: Step: Agree with Lena on a schedule. In: Get citizenship › Pass telc B1 › Develop German › Find a tutor."
        );
        assert_eq!(
            input(Kind::Goal, &t.goal.id),
            "title: none | text: Goal: Get citizenship."
        );
        assert_eq!(
            input(Kind::Routine, &t.routine.id),
            "title: none | text: Routine: Lessons. In: Get citizenship."
        );
        assert!(input(Kind::Comment, &t.comment).starts_with(
            "title: none | text: Comment: Lena replied:\nTuesdays work best for her, Thursdays only after six in the evening. In: Get citizenship › Pass telc B1 › Develop German › Find a tutor."
        ));
        assert_eq!(docs.len(), 9);

        let key = |d: &Doc| (d.kind.name().to_owned(), d.id.clone());
        let mut stored: HashMap<_, _> = docs.iter().map(|d| (key(d), d.hash)).collect();
        let (stale, gone) = diff(&docs, stored.clone());
        assert!(stale.is_empty() && gone.is_empty());
        stored.insert(("task".into(), t.task.id.clone()), 1);
        stored.remove(&("goal".into(), t.goal.id.clone()));
        let missing = crate::db::new_id();
        stored.insert(("step".into(), missing.clone()), 1);
        let (stale, gone) = diff(&docs, stored);
        let mut stale = stale.iter().map(|d| key(d)).collect::<Vec<_>>();
        stale.sort();
        assert_eq!(
            stale,
            [
                ("goal".into(), t.goal.id.clone()),
                ("task".into(), t.task.id.clone())
            ]
        );
        assert_eq!(gone, [("step".to_owned(), missing)]);
    }

    #[tokio::test]
    async fn hits_hide_done_rows_unless_asked() {
        let pool = pool().await;
        let t = tree(&pool).await;
        writes::update(&pool, Kind::Step, &t.steps[1], json!({ "status": "skip" }))
            .await
            .unwrap();
        update(&pool, &t.loose, json!({ "status": "done" })).await;
        let (data, comments) = view_data(&pool).await;
        let view = View::new(&data, comments);
        let ranked = || {
            vec![
                ("step".into(), t.steps[1].clone(), 0.9),
                ("task".into(), t.loose.id.clone(), 0.8),
                ("comment".into(), t.comment.clone(), 0.71234),
                ("step".into(), crate::db::new_id(), 0.7),
                ("step".into(), t.steps[0].clone(), 0.6),
            ]
        };
        let ids = |hits: Vec<Value>| {
            hits.iter()
                .map(|h| {
                    h.get("id")
                        .unwrap_or(&h["key"])
                        .as_str()
                        .unwrap()
                        .to_owned()
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(
            ids(view.hits(&[], ranked(), &[], false, 10, None, None, None)),
            [t.comment.clone(), t.steps[0].clone()]
        );
        assert_eq!(
            ids(view.hits(&[], ranked(), &[], true, 10, None, None, None)),
            [
                t.steps[1].clone(),
                "LIFE-6".into(),
                t.comment.clone(),
                t.steps[0].clone()
            ]
        );
        assert_eq!(
            ids(view.hits(&[], ranked(), &[Kind::Step], true, 1, None, None, None)),
            [t.steps[1].clone()]
        );
        let comment = &view.hits(&[], ranked(), &[Kind::Comment], false, 10, None, None, None)[0];
        assert_eq!(
            comment,
            &json!({
                "kind": "comment", "id": t.comment, "score": 0.712,
                "text": "Lena replied: Tuesdays work best for her, Thursdays only after six in the evening.",
                "parent": { "kind": "task", "key": "LIFE-4", "name": "Find a tutor" },
                "path": [
                    { "kind": "goal", "key": "LIFE-1", "name": "Get citizenship" },
                    { "kind": "task", "key": "LIFE-2", "name": "Pass telc B1" },
                    { "kind": "task", "key": "LIFE-3", "name": "Develop German" },
                ],
                "spaces": [],
            })
        );

        // A closed ancestor hides its descendants too.
        update(&pool, &t.inner, json!({ "status": "cancelled" })).await;
        let (data, comments) = view_data(&pool).await;
        let view = View::new(&data, comments);
        assert!(
            view.hits(&[], ranked(), &[], false, 10, None, None, None)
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
                ("goal".into(), t.goal.id.clone(), 1.0),
                ("task".into(), t.task.id.clone(), DEFAULT_MIN_SCORE),
                (
                    "task".into(),
                    t.loose.id.clone(),
                    DEFAULT_MIN_SCORE - 0.0001,
                ),
                ("step".into(), t.steps[0].clone(), -0.1),
            ]
        };
        let scores = |min_score| {
            view.hits(&[], ranked(), &[], true, 10, min_score, None, None)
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
            view.hits(&[], ranked(), &[Kind::Step], true, 10, None, None, None)
                .is_empty()
        );
    }

    /// Spaces on the tree: G (paperwork) > T outer > T inner (+german) > T (+tutoring, german);
    /// the loose task has its own (household); the routine inherits the goal's and adds its own.
    async fn spaced_tree(pool: &SqlitePool) -> Tree {
        let t = tree(pool).await;
        for (ticket, spaces) in [
            (&t.goal, json!(["paperwork"])),
            (&t.inner, json!(["German"])),
            (&t.task, json!(["tutoring", "german"])),
            (&t.loose, json!(["household"])),
            (&t.routine, json!(["evenings"])),
        ] {
            update(pool, ticket, json!({ "spaces": spaces })).await;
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
        let input = |kind: Kind, id: &str| {
            &docs
                .iter()
                .find(|d| d.kind == kind && d.id == id)
                .unwrap()
                .input
        };
        assert_eq!(
            input(Kind::Task, &t.task.id),
            "title: none | text: Task: Find a tutor. In: Get citizenship › Pass telc B1 › Develop German. Labels: paperwork. Spaces: German, paperwork, tutoring. Ask around at the *Volkshochschule*."
        );
        assert!(input(Kind::Step, &t.steps[0]).ends_with("Spaces: German, paperwork, tutoring."));
        assert_eq!(
            input(Kind::Task, &t.loose.id),
            "title: none | text: Task: Loose task. Spaces: household."
        );

        let ranked = || {
            vec![
                ("goal".into(), t.goal.id.clone(), 0.9),
                ("routine".into(), t.routine.id.clone(), 0.85),
                ("task".into(), t.task.id.clone(), 0.8),
                ("comment".into(), t.comment.clone(), 0.75),
                ("task".into(), t.loose.id.clone(), 0.7),
                ("task".into(), t.outer.id.clone(), 0.6),
            ]
        };
        let hits = |space, limit| {
            view.hits(&[], ranked(), &[], false, limit, None, Some(space), None)
                .iter()
                .map(|h| {
                    h.get("key")
                        .unwrap_or(&json!("comment"))
                        .as_str()
                        .unwrap()
                        .to_owned()
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(
            hits("PAPERWORK", 10),
            ["LIFE-1", "LIFE-5", "LIFE-4", "comment", "LIFE-2"],
            "the whole goal subtree inherits paperwork"
        );
        assert_eq!(hits("german", 10), ["LIFE-4", "comment"]);
        assert_eq!(
            hits("tutoring", 1),
            ["LIFE-4"],
            "limit applies after the filter"
        );
        assert_eq!(hits("household", 10), ["LIFE-6"]);
        assert_eq!(
            hits("evenings", 10),
            ["LIFE-5"],
            "routines carry their own spaces"
        );
        assert!(hits("homelab", 10).is_empty());
        let task = &view.hits(&[], ranked(), &[Kind::Task], false, 1, None, None, None)[0];
        assert_eq!(task["spaces"], json!(["German", "paperwork", "tutoring"]));

        let item = crate::pages::detail(&pool, &t.task).await.unwrap();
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
                { "name": "German", "from": { "kind": "task", "key": "LIFE-3", "name": "Develop German" } },
                { "name": "paperwork", "from": { "kind": "goal", "key": "LIFE-1", "name": "Get citizenship" } },
            ])
        );
        let loose = crate::pages::detail(&pool, &t.loose).await.unwrap();
        assert_eq!(loose["effective_spaces"], json!(["household"]));
        assert_eq!(loose["inherited_spaces"], json!([]));
        let routine = crate::pages::detail(&pool, &t.routine).await.unwrap();
        assert_eq!(
            routine["effective_spaces"],
            json!(["evenings", "paperwork"])
        );
    }

    #[tokio::test]
    async fn outline_keeps_only_subtrees_in_a_space() {
        let pool = pool().await;
        let t = spaced_tree(&pool).await;
        // With a realm, the outline has no realm header.
        let outline = |space, root| outline(&pool, root, false, false, Some(space), Some("life"));
        assert_eq!(
            outline("german", None).await.unwrap(),
            "LIFE-1 Get citizenship [in_progress] (outside space)
  LIFE-2 Pass telc B1 [backlog] (outside space)
    LIFE-3 Develop German [backlog]
      LIFE-4 Find a tutor [in_progress]
"
        );
        assert_eq!(
            outline("Household", None).await.unwrap(),
            "No goal\n  LIFE-6 Loose task [backlog]\n"
        );
        assert_eq!(outline("homelab", None).await.unwrap(), "");
        let all = outline("paperwork", None).await.unwrap();
        assert!(all.starts_with("LIFE-1 Get citizenship [in_progress]\n"));
        assert!(!all.contains("outside space") && !all.contains("No goal"));
        // A root that inherits the space shows its whole subtree.
        assert!(
            !outline("paperwork", Some(t.outer.clone()))
                .await
                .unwrap()
                .contains("outside space")
        );
    }

    #[tokio::test]
    async fn outline_follows_manual_order() {
        let pool = pool().await;
        let t = tree(&pool).await;
        writes::update(&pool, Kind::Step, &t.steps[1], json!({ "status": "done" }))
            .await
            .unwrap();
        create(
            &pool,
            Kind::Goal,
            json!({ "name": "Old goal", "status": "done" }),
        )
        .await;
        let routine = create(
            &pool,
            Kind::Routine,
            json!({ "name": "Stretch", "parent": "LIFE-3" }),
        )
        .await;
        writes::reorder_children(&pool, &t.goal, &json!({ "keys": ["LIFE-5", "LIFE-2"] }))
            .await
            .unwrap();
        assert_eq!(
            outline(&pool, None, false, false, None, None)
                .await
                .unwrap(),
            "Realm LIFE Life
LIFE-1 Get citizenship [in_progress]
  LIFE-5 Lessons (Tue, Thu) [building]
  LIFE-2 Pass telc B1 [backlog]
    LIFE-3 Develop German [backlog]
      LIFE-4 Find a tutor [in_progress]
      LIFE-8 Stretch (every day) [building]
No goal
  LIFE-6 Loose task [backlog]
"
        );
        // A routine that lost its parent (raw SQL only) shows up under "No goal".
        sqlx::query("UPDATE tickets SET parent_id = NULL WHERE id = ?")
            .bind(&routine.id)
            .execute(&pool)
            .await
            .unwrap();
        let [s0, s1] = &t.steps;
        assert_eq!(
            outline(&pool, Some(t.inner.clone()), false, true, None, None)
                .await
                .unwrap(),
            format!(
                "LIFE-3 Develop German [backlog]
  LIFE-4 Find a tutor [in_progress]
    S {s0} Agree with Lena on a schedule [todo]
"
            )
        );
        let all = outline(&pool, None, true, true, None, None).await.unwrap();
        assert!(all.contains(&format!("    S {s1} Pay the deposit [done]\n")));
        assert!(all.contains("LIFE-7 Old goal [done]\n"));
        assert!(
            all.ends_with("  LIFE-8 Stretch (every day) [building]\n"),
            "{all}"
        );
    }

    #[tokio::test]
    async fn hierarchy_shows_the_parent_chain() {
        let pool = pool().await;
        let t = tree(&pool).await;
        let chain = "LIFE-1 Get citizenship [in_progress]
  LIFE-2 Pass telc B1 [backlog]
    LIFE-3 Develop German [backlog]
      LIFE-4 Find a tutor [in_progress]";
        let get = async |kind, id: &str| hierarchy(&pool, kind, id).await;
        assert_eq!(
            get(None, &t.steps[0]).await.unwrap(),
            format!(
                "{chain}\n        S {} Agree with Lena on a schedule [todo]",
                t.steps[0]
            )
        );
        assert_eq!(
            get(Some(Kind::Task), &t.loose.id).await.unwrap(),
            "LIFE-6 Loose task [backlog]"
        );
        assert_eq!(
            get(Some(Kind::Routine), &t.routine.id).await.unwrap(),
            "LIFE-1 Get citizenship [in_progress]\n  LIFE-5 Lessons (Tue, Thu) [building]"
        );
        assert_eq!(
            get(None, &t.comment).await.unwrap(),
            format!(
                "{chain}\n        C {} comment: Lena replied: Tuesdays work best for her, Thursdays only after six in the evenin…",
                t.comment
            )
        );
        let missing = crate::db::new_id();
        assert_eq!(
            get(None, &missing).await.unwrap_err().1,
            format!("step or comment {missing} not found")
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
                .search(&pool, query, &[], 10, true, None, None, None)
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
                .search(&pool, query, &[], 10, true, None, None, None)
                .await
                .unwrap();
            assert!(hits.as_array().unwrap().len() <= 1, "{query:?}: {hits}");
        }
        let _ = std::fs::remove_file(cache);
    }

    #[tokio::test]
    async fn realms_filter_hits_and_split_the_outline() {
        let pool = pool().await;
        crate::realms::create(&pool, json!({ "prefix": "HMLB", "name": "HomeLab" }))
            .await
            .unwrap();
        crate::realms::create(&pool, json!({ "prefix": "WORK", "name": "Work" }))
            .await
            .unwrap();
        let life = create(&pool, Kind::Goal, json!({ "name": "Get citizenship" })).await;
        let lab = create(
            &pool,
            Kind::Goal,
            json!({ "name": "Rack", "realm": "HMLB" }),
        )
        .await;
        let nas = create(
            &pool,
            Kind::Task,
            json!({ "name": "NAS", "parent": "HMLB-1" }),
        )
        .await;

        let (data, comments) = view_data(&pool).await;
        let view = View::new(&data, comments);
        let ranked = || {
            vec![
                ("goal".into(), life.id.clone(), 0.9),
                ("goal".into(), lab.id.clone(), 0.8),
                ("task".into(), nas.id.clone(), 0.7),
            ]
        };
        let hmlb = crate::db::realm_id(&mut pool.acquire().await.unwrap(), "HMLB")
            .await
            .unwrap();
        let keys = |hits: Vec<Value>| {
            (hits.iter())
                .map(|h| h["key"].as_str().unwrap().to_owned())
                .collect::<Vec<_>>()
        };
        let in_lab = |exact: &[TicketRef]| {
            keys(view.hits(exact, ranked(), &[], false, 10, None, None, Some(&hmlb)))
        };
        assert_eq!(in_lab(&[]), ["HMLB-1", "HMLB-2"]);
        assert_eq!(
            in_lab(std::slice::from_ref(&life)),
            ["LIFE-1", "HMLB-1", "HMLB-2"],
            "a key in the query wins over the realm filter"
        );
        assert_eq!(
            keys(view.hits(&[], ranked(), &[], false, 10, None, None, None)).len(),
            3
        );

        assert_eq!(
            outline(&pool, None, false, false, None, None)
                .await
                .unwrap(),
            "Realm LIFE Life
LIFE-1 Get citizenship [backlog]
Realm HMLB HomeLab
HMLB-1 Rack [backlog]
  HMLB-2 NAS [backlog]
Realm WORK Work
"
        );
        assert_eq!(
            outline(&pool, None, false, false, None, Some("hmlb"))
                .await
                .unwrap(),
            "HMLB-1 Rack [backlog]
  HMLB-2 NAS [backlog]
"
        );
        let error = outline(&pool, None, false, false, None, Some("NOPE"))
            .await
            .unwrap_err();
        assert_eq!(error.0.as_u16(), 404);
    }
}
