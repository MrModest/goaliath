//! Goaliath's throwaway prototype backend.
mod db;
mod links;
mod logic;
mod mcp;
mod pages;
mod realms;
mod routine_job;
mod search;
mod seed;
mod writes;

use std::{
    collections::{BTreeSet, HashMap},
    env,
    path::PathBuf,
    str::FromStr,
};

use axum::{
    Json, Router,
    extract::{
        Path, Query, State,
        rejection::{JsonRejection, PathRejection, QueryRejection},
    },
    http::{StatusCode, header},
    middleware,
    response::{IntoResponse, Response},
    routing::{any, get, get_service, patch, post, put},
};
use serde_json::Value;
use sqlx::{
    SqlitePool,
    sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous},
};
use tower_http::{
    compression::CompressionLayer,
    cors::CorsLayer,
    services::{ServeDir, ServeFile},
};

use db::{Error, Kind, Result, TICKETS, TicketRef};

pub const VERSION: &str = include_str!("../../../version.txt").trim_ascii();

type Body = std::result::Result<Json<Value>, JsonRejection>;
type RoutePath<T> = std::result::Result<Path<T>, PathRejection>;
type Params = std::result::Result<Query<HashMap<String, String>>, QueryRejection>;

fn body(value: Body) -> Result<Value> {
    let Json(value) = value.map_err(|_| Error::expected("body", "a valid JSON object"))?;
    if !value.is_object() {
        return Err(Error::expected("body", "an object"));
    }
    Ok(value)
}

fn path<T>(value: RoutePath<T>) -> Result<T> {
    value
        .map(|Path(value)| value)
        .map_err(|_| Error::invalid("Invalid path: expected a key such as LIFE-3 or a UUID"))
}

fn uuid_path(value: RoutePath<String>) -> Result<String> {
    let Path(id) = value.map_err(|_| Error::invalid("Invalid path: expected a UUID"))?;
    uuid::Uuid::parse_str(&id)
        .map(|uuid| uuid.to_string())
        .map_err(|_| Error::invalid(format!("Invalid ID '{id}'; expected a UUID")))
}

fn query(value: Params) -> Result<HashMap<String, String>> {
    value
        .map(|Query(value)| value)
        .map_err(|_| Error::invalid("Invalid query parameters"))
}

fn query_field<T: FromStr>(
    params: &HashMap<String, String>,
    key: &str,
    expected: &str,
) -> Result<Option<T>> {
    params
        .get(key)
        .map(|value| value.parse().map_err(|_| Error::expected(key, expected)))
        .transpose()
}

/// The goal keys in `goals`, a comma-separated list such as `LIFE-1,HMLB-4`, uppercased. Each
/// must name a goal: an old, retired or unknown key is a 400, as a filter that silently
/// matches nothing would hide the mistake.
async fn board_goals(pool: &SqlitePool, value: &str) -> Result<BTreeSet<String>> {
    let mut goals = BTreeSet::new();
    if value.is_empty() {
        return Ok(goals);
    }
    let mut conn = pool.acquire().await?;
    for key in value.split(',') {
        let (prefix, number) = db::parse_key(key.trim()).ok_or_else(|| {
            Error::expected(
                "goals",
                "a comma-separated list of keys such as LIFE-1,HMLB-4",
            )
        })?;
        let key = format!("{prefix}-{number}");
        match db::resolve(&mut conn, &key, "goals", &[Kind::Goal]).await {
            Ok(_) => goals.insert(key),
            Err(error) if error.0 == StatusCode::NOT_FOUND => {
                return Err(Error::invalid(format!(
                    "goals has an unknown key: {key} not found"
                )));
            }
            Err(error) => return Err(error),
        };
    }
    Ok(goals)
}

/// The optional `realm` filter, a realm prefix; blank means every realm.
fn realm(params: &HashMap<String, String>) -> Option<&str> {
    params
        .get("realm")
        .map(String::as_str)
        .filter(|s| !s.is_empty())
}

#[tokio::test]
async fn board_goal_query_takes_goal_keys_and_refuses_the_rest() {
    use serde_json::json;

    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .unwrap();
    db::migrate(&pool).await.unwrap();
    realms::create(&pool, json!({ "prefix": "HMLB", "name": "HomeLab" }))
        .await
        .unwrap();
    for realm in ["LIFE", "HMLB"] {
        writes::create(&pool, Kind::Goal, json!({ "name": "G", "realm": realm }))
            .await
            .unwrap();
    }
    writes::create(&pool, Kind::Task, json!({ "name": "T", "realm": "LIFE" }))
        .await
        .unwrap();
    assert!(board_goals(&pool, "").await.unwrap().is_empty());
    assert_eq!(
        board_goals(&pool, "LIFE-1,life-1,HMLB-1").await.unwrap(),
        BTreeSet::from(["HMLB-1".into(), "LIFE-1".into()])
    );
    realms::update(&pool, "HMLB", json!({ "prefix": "LAB" }))
        .await
        .unwrap();
    // Malformed, old type prefix, retired prefix, unknown prefix, unknown number, not a goal.
    for invalid in [
        "LIFE-1,", "LIFE-1,x", "4", "LIFE-", "LIFE-0", "T-31", "HMLB-1", "XYZ-1", "LIFE-9",
        "LIFE-2",
    ] {
        let error = board_goals(&pool, invalid).await.unwrap_err();
        assert_eq!(error.0, StatusCode::BAD_REQUEST, "{invalid}: {}", error.1);
    }
}

#[tokio::test]
async fn board_filter_matches_both_ancestor_goals() {
    use serde_json::json;

    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .unwrap();
    db::migrate(&pool).await.unwrap();
    let outer = writes::create(&pool, Kind::Goal, json!({"name": "Outer", "realm": "LIFE"}))
        .await
        .unwrap();
    let inner = writes::create(
        &pool,
        Kind::Goal,
        json!({"name": "Inner", "parent": outer["key"]}),
    )
    .await
    .unwrap();
    let task = writes::create(
        &pool,
        Kind::Task,
        json!({"name": "Nested task", "parent": inner["key"], "status": "todo"}),
    )
    .await
    .unwrap();

    for goal in [outer, inner] {
        let goals = board_goals(&pool, goal["key"].as_str().unwrap())
            .await
            .unwrap();
        let board = pages::board(&pool, false, &goals, None, None)
            .await
            .unwrap();
        assert_eq!(board["columns"][0]["task_count"], 1);
        assert_eq!(board["columns"][0]["items"][0]["task"]["key"], task["key"]);
    }
}

/// The ticket `key` names, of any type.
async fn ticket(pool: &SqlitePool, key: &str) -> Result<TicketRef> {
    db::find_key(&mut *pool.acquire().await?, key).await
}

async fn missing() -> Error {
    Error::missing("Route")
}

fn api() -> Router<SqlitePool> {
    let mut router = Router::new()
        .route(
            "/version",
            get(async || Json(serde_json::json!({ "version": VERSION }))),
        )
        .route(
            "/sidebar",
            get(async |State(pool): State<SqlitePool>, params: Params| {
                pages::sidebar(&pool, realm(&query(params)?))
                    .await
                    .map(Json)
            }),
        )
        .route(
            "/realms",
            get(async |State(pool): State<SqlitePool>| {
                realms::list(&mut *pool.acquire().await?).await.map(Json)
            })
            .post(
                async |State(pool): State<SqlitePool>, data: Body| -> Result<_> {
                    let realm = realms::create(&pool, body(data)?).await?;
                    Ok((StatusCode::CREATED, Json(realm)))
                },
            ),
        )
        .route(
            "/realms/{prefix}",
            patch(
                async |State(pool): State<SqlitePool>, prefix: RoutePath<String>, data: Body| {
                    realms::update(&pool, &path(prefix)?, body(data)?)
                        .await
                        .map(Json)
                },
            )
            .delete(
                async |State(pool): State<SqlitePool>, prefix: RoutePath<String>| -> Result<_> {
                    realms::delete(&pool, &path(prefix)?).await?;
                    Ok(StatusCode::NO_CONTENT)
                },
            ),
        )
        .route(
            "/focus",
            get(async |State(pool): State<SqlitePool>, params: Params| {
                let params = query(params)?;
                let env = params
                    .get("env")
                    .map(String::as_str)
                    .filter(|s| !s.is_empty());
                let show_done =
                    query_field::<bool>(&params, "show_done", "a boolean")?.unwrap_or_default();
                pages::focus(&pool, env, show_done, false, realm(&params))
                    .await
                    .map(Json)
            }),
        )
        .route(
            "/board",
            get(async |State(pool): State<SqlitePool>, params: Params| {
                let params = query(params)?;
                let pinned = query_field(&params, "pinned", "a boolean")?.unwrap_or(true);
                let goals = board_goals(
                    &pool,
                    params.get("goals").map(String::as_str).unwrap_or_default(),
                )
                .await?;
                let space = params
                    .get("space")
                    .map(String::as_str)
                    .filter(|s| !s.is_empty());
                pages::board(&pool, pinned, &goals, space, realm(&params))
                    .await
                    .map(Json)
            }),
        )
        .route(
            "/backlog",
            get(async |State(pool): State<SqlitePool>, params: Params| {
                let params = query(params)?;
                let space = params
                    .get("space")
                    .map(String::as_str)
                    .filter(|s| !s.is_empty());
                pages::backlog(&pool, space, realm(&params)).await.map(Json)
            }),
        )
        .route(
            "/items",
            get(async |State(pool): State<SqlitePool>, params: Params| {
                pages::all_items(&pool, realm(&query(params)?))
                    .await
                    .map(Json)
            }),
        )
        .route(
            "/goals",
            get(async |State(pool): State<SqlitePool>, params: Params| {
                pages::goals(&pool, realm(&query(params)?)).await.map(Json)
            }),
        )
        .route(
            "/links/targets",
            get(async |State(pool): State<SqlitePool>, params: Params| {
                let params = query(params)?;
                let q = params.get("q").map_or("", String::as_str);
                let limit = query_field(&params, "limit", "a non-negative integer")?;
                pages::search_link_targets(&pool, q, limit, realm(&params))
                    .await
                    .map(Json)
            }),
        )
        .route(
            "/parents",
            get(async |State(pool): State<SqlitePool>, params: Params| {
                let mut params = query(params)?;
                let search = pages::ParentSearch {
                    q: params.remove("q").unwrap_or_default(),
                    kinds: params.remove("kinds"),
                    exclude: params.remove("exclude"),
                    limit: query_field(&params, "limit", "a non-negative integer")?,
                    realm: params.remove("realm").filter(|s| !s.is_empty()),
                };
                pages::search_parents(&pool, search).await.map(Json)
            }),
        )
        .route(
            "/routines",
            get(async |State(pool): State<SqlitePool>, params: Params| {
                pages::routines(&pool, realm(&query(params)?))
                    .await
                    .map(Json)
            }),
        )
        .route(
            "/environments",
            get(async |State(pool): State<SqlitePool>| db::environments(&pool).await.map(Json)),
        )
        .route(
            "/labels",
            get(async |State(pool): State<SqlitePool>, params: Params| {
                let params = query(params)?;
                let limit = query_field(&params, "limit", "an integer")?;
                pages::search_labels(&pool, params.get("q").map_or("", String::as_str), limit)
                    .await
                    .map(Json)
            }),
        )
        .route(
            "/spaces",
            get(async |State(pool): State<SqlitePool>, params: Params| {
                let params = query(params)?;
                let limit = query_field(&params, "limit", "an integer")?;
                let q = params.get("q").map_or("", String::as_str);
                pages::search_spaces(&pool, q, limit, realm(&params))
                    .await
                    .map(Json)
            }),
        )
        .route(
            "/tasks/search",
            get(async |State(pool): State<SqlitePool>, params: Params| {
                let params = query(params)?;
                let q = params.get("q").map_or("", String::as_str);
                pages::search_tasks(&pool, q, None, realm(&params))
                    .await
                    .map(Json)
            }),
        )
        .route(
            "/tickets",
            post(
                async |State(pool): State<SqlitePool>, data: Body| -> Result<_> {
                    let mut data = body(data)?;
                    let kind = data.as_object_mut().unwrap().remove("kind");
                    let kind: String =
                        writes::argument(&serde_json::json!({ "kind": kind }), "kind", "a string")?;
                    let kind = Kind::parse(&kind, " for tickets", TICKETS)?;
                    let ticket = writes::create(&pool, kind, data).await?;
                    Ok((StatusCode::CREATED, Json(ticket)))
                },
            ),
        )
        .route(
            "/tickets/{key}",
            get(
                async |State(pool): State<SqlitePool>, key: RoutePath<String>| {
                    let ticket = ticket(&pool, &path(key)?).await?;
                    pages::detail(&pool, &ticket).await.map(Json)
                },
            )
            .patch(
                async |State(pool): State<SqlitePool>, key: RoutePath<String>, data: Body| {
                    let ticket = ticket(&pool, &path(key)?).await?;
                    writes::update_ticket(&pool, &ticket, body(data)?)
                        .await
                        .map(Json)
                },
            )
            .delete(
                async |State(pool): State<SqlitePool>, key: RoutePath<String>| -> Result<_> {
                    let ticket = ticket(&pool, &path(key)?).await?;
                    writes::delete_ticket(&pool, &ticket).await?;
                    Ok(StatusCode::NO_CONTENT)
                },
            ),
        )
        .route(
            "/tickets/{key}/comments",
            get(
                async |State(pool): State<SqlitePool>, key: RoutePath<String>| {
                    let ticket = ticket(&pool, &path(key)?).await?;
                    db::comments(&pool, &ticket).await.map(Json)
                },
            )
            .post(
                async |State(pool): State<SqlitePool>,
                       key: RoutePath<String>,
                       data: Body|
                       -> Result<_> {
                    let ticket = ticket(&pool, &path(key)?).await?;
                    let comment = writes::add_comment(&pool, &ticket, body(data)?).await?;
                    Ok((StatusCode::CREATED, Json(comment)))
                },
            ),
        )
        .route(
            "/tickets/{key}/steps",
            post(
                async |State(pool): State<SqlitePool>,
                       key: RoutePath<String>,
                       data: Body|
                       -> Result<_> {
                    let mut conn = pool.acquire().await?;
                    let task = db::resolve(&mut conn, &path(key)?, "steps", &[Kind::Task]).await?;
                    drop(conn);
                    let step = writes::add_step(&pool, &task, body(data)?).await?;
                    Ok((StatusCode::CREATED, Json(step)))
                },
            ),
        )
        .route(
            "/tickets/{key}/steps/order",
            put(
                async |State(pool): State<SqlitePool>,
                       key: RoutePath<String>,
                       data: Body|
                       -> Result<_> {
                    let mut conn = pool.acquire().await?;
                    let task = db::resolve(&mut conn, &path(key)?, "steps", &[Kind::Task]).await?;
                    drop(conn);
                    writes::reorder_steps(&pool, &task, body(data)?).await?;
                    Ok(StatusCode::NO_CONTENT)
                },
            ),
        )
        .route(
            "/tickets/{key}/children/order",
            put(
                async |State(pool): State<SqlitePool>,
                       key: RoutePath<String>,
                       data: Body|
                       -> Result<_> {
                    let parent = ticket(&pool, &path(key)?).await?;
                    writes::reorder_children(&pool, &parent, &body(data)?).await?;
                    Ok(StatusCode::NO_CONTENT)
                },
            ),
        )
        .route(
            "/tickets/{key}/ticks/{date}",
            put(
                async |State(pool): State<SqlitePool>,
                       params: RoutePath<(String, String)>,
                       data: Body| {
                    let (key, date) = path(params)?;
                    let value: String = writes::argument(&body(data)?, "value", "a string")?;
                    writes::tick(&pool, &key, Some(writes::date("date", &date)?), &value)
                        .await
                        .map(|result| Json(result.tick))
                },
            )
            .delete(
                async |State(pool): State<SqlitePool>, params: RoutePath<(String, String)>| {
                    let (key, date) = path(params)?;
                    writes::tick(&pool, &key, Some(writes::date("date", &date)?), "skip")
                        .await
                        .map(|result| Json(result.tick))
                },
            ),
        )
        .route(
            "/links",
            post(
                async |State(pool): State<SqlitePool>, data: Body| -> Result<_> {
                    let link = links::create(&pool, body(data)?).await?;
                    Ok((StatusCode::CREATED, Json(link)))
                },
            ),
        )
        .route(
            "/links/{id}",
            axum::routing::delete(
                async |State(pool): State<SqlitePool>, id: RoutePath<String>| -> Result<_> {
                    links::delete(&pool, &uuid_path(id)?).await?;
                    Ok(StatusCode::NO_CONTENT)
                },
            ),
        )
        .route(
            "/backlog/move",
            post(
                async |State(pool): State<SqlitePool>, data: Body| -> Result<_> {
                    writes::move_backlog(&pool, body(data)?).await?;
                    Ok(StatusCode::NO_CONTENT)
                },
            ),
        )
        .fallback(missing);

    for (route, kind) in [
        ("/steps", Kind::Step),
        ("/environments", Kind::Environment),
        ("/backlog/lists", Kind::BacklogList),
        ("/comments", Kind::Comment),
    ] {
        if matches!(kind, Kind::Environment | Kind::BacklogList) {
            router = router.route(
                route,
                post(
                    move |State(pool): State<SqlitePool>, data: Body| async move {
                        let item = writes::create(&pool, kind, body(data)?).await?;
                        Ok::<_, Error>((StatusCode::CREATED, Json(item)))
                    },
                ),
            );
        }
        router = router.route(
            &format!("{route}/{{id}}"),
            patch(
                move |State(pool): State<SqlitePool>, id: RoutePath<String>, data: Body| async move {
                    writes::update(&pool, kind, &uuid_path(id)?, body(data)?)
                        .await
                        .map(Json)
                },
            )
            .delete(
                move |State(pool): State<SqlitePool>, id: RoutePath<String>| async move {
                    writes::delete(&pool, kind, &uuid_path(id)?).await?;
                    Ok::<_, Error>(StatusCode::NO_CONTENT)
                },
            ),
        );
    }
    router.method_not_allowed_fallback(async || -> Response {
        Error(StatusCode::METHOD_NOT_ALLOWED, "Method not allowed".into()).into_response()
    })
}

#[tokio::main]
async fn main() -> std::result::Result<(), Box<dyn std::error::Error>> {
    if env::args()
        .skip(1)
        .any(|arg| arg == "--version" || arg == "-V")
    {
        println!("goaliath {VERSION}");
        return Ok(());
    }
    let addr = env::var("GOALIATH_ADDR").unwrap_or_else(|_| "0.0.0.0:3000".into());
    let filename = env::var_os("GOALIATH_DB").unwrap_or_else(|| "./goaliath.db".into());
    let pool = SqlitePoolOptions::new()
        .max_connections(5)
        .connect_with(
            SqliteConnectOptions::new()
                .filename(filename)
                .create_if_missing(true)
                .foreign_keys(true)
                .journal_mode(SqliteJournalMode::Wal)
                .synchronous(SqliteSynchronous::Normal),
        )
        .await?;
    if let Err(error) = db::migrate(&pool).await {
        eprintln!("{error}");
        std::process::exit(1);
    }
    if env::args().skip(1).any(|arg| arg == "--seed-demo") {
        seed::demo(&pool)
            .await
            .map_err(|error| std::io::Error::other(error.1))?;
    }

    routine_job::process_ended_days(&pool, logic::today())
        .await
        .map_err(|error| std::io::Error::other(error.1))?;
    tokio::spawn(routine_job::run(pool.clone()));

    let mcp = mcp::service(pool.clone(), search::start(&pool));
    let mut app = Router::new()
        .nest("/api", api())
        .route_service("/mcp", mcp.clone())
        .route_service("/mcp/", mcp)
        .route("/mcp/{*path}", any(missing))
        .with_state(pool);
    if let Some(dir) = env::var_os("GOALIATH_STATIC_DIR").map(PathBuf::from) {
        // Missing hashed assets must 404, not fall back to index.html (stale tabs after a redeploy).
        app = app
            .nest_service(
                "/assets",
                get_service(
                    ServeDir::new(dir.join("assets"))
                        .precompressed_br()
                        .precompressed_gzip(),
                )
                .layer(middleware::map_response(
                    |mut response: Response| async move {
                        if response.status().is_success() {
                            response.headers_mut().insert(
                                header::CACHE_CONTROL,
                                "public, max-age=31536000, immutable".parse().unwrap(),
                            );
                        }
                        response
                    },
                )),
            )
            .fallback_service(
                get_service(
                    ServeDir::new(&dir)
                        .precompressed_br()
                        .precompressed_gzip()
                        .fallback(
                            ServeFile::new(dir.join("index.html"))
                                .precompressed_br()
                                .precompressed_gzip(),
                        ),
                )
                .layer(middleware::map_response(
                    |mut response: Response| async move {
                        response
                            .headers_mut()
                            .insert(header::CACHE_CONTROL, "no-cache".parse().unwrap());
                        response
                    },
                )),
            );
    }
    let listener = tokio::net::TcpListener::bind(&addr).await?;
    println!("Goaliath listening on {}", listener.local_addr()?);
    axum::serve(
        listener,
        app.layer(CompressionLayer::new())
            .layer(CorsLayer::permissive()),
    )
    .await?;
    Ok(())
}
