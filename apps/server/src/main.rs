//! Goaliath's throwaway prototype backend.
mod db;
mod links;
mod logic;
mod mcp;
mod pages;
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

use db::{Error, Kind, ParentRef, Result};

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
        .map_err(|_| Error::expected("id", "an integer"))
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

fn board_goals(value: &str) -> Result<BTreeSet<i64>> {
    if value.is_empty() {
        return Ok(BTreeSet::new());
    }
    value
        .split(',')
        .map(|id| {
            id.parse::<i64>().ok().filter(|&id| id > 0).ok_or_else(|| {
                Error::expected("goals", "a comma-separated list of positive integers")
            })
        })
        .collect()
}

#[test]
fn board_goal_query_accepts_unique_positive_ids() {
    assert!(board_goals("").unwrap().is_empty());
    assert_eq!(board_goals("4,1,4").unwrap(), BTreeSet::from([1, 4]));
    for invalid in ["1,", "1,x", "0", "-1"] {
        assert!(board_goals(invalid).is_err());
    }
}

fn comment_kind(kind: &str) -> Result<Kind> {
    match kind {
        "goals" => Ok(Kind::Goal),
        "projects" => Ok(Kind::Project),
        "tasks" => Ok(Kind::Task),
        "routines" => Ok(Kind::Routine),
        _ => Err(Error::choice(
            "kind",
            kind,
            " for comments",
            &["goals", "projects", "tasks", "routines"],
        )),
    }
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
            get(async |State(pool): State<SqlitePool>| pages::sidebar(&pool).await.map(Json)),
        )
        .route(
            "/focus",
            get(async |State(pool): State<SqlitePool>, params: Params| {
                let params = query(params)?;
                let env = query_field(&params, "env", "an integer")?;
                let show_done =
                    query_field::<bool>(&params, "show_done", "a boolean")?.unwrap_or_default();
                pages::focus(&pool, env, show_done, false).await.map(Json)
            }),
        )
        .route(
            "/board",
            get(async |State(pool): State<SqlitePool>, params: Params| {
                let params = query(params)?;
                let pinned = query_field(&params, "pinned", "a boolean")?.unwrap_or(true);
                let goals =
                    board_goals(params.get("goals").map(String::as_str).unwrap_or_default())?;
                let space = params
                    .get("space")
                    .map(String::as_str)
                    .filter(|s| !s.is_empty());
                pages::board(&pool, pinned, &goals, space).await.map(Json)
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
                pages::backlog(&pool, space).await.map(Json)
            }),
        )
        .route(
            "/items",
            get(async |State(pool): State<SqlitePool>| pages::all_items(&pool).await.map(Json)),
        )
        .route(
            "/goals",
            get(async |State(pool): State<SqlitePool>| pages::goals(&pool).await.map(Json)),
        )
        .route(
            "/parents",
            get(async |State(pool): State<SqlitePool>, params: Params| {
                let mut params = query(params)?;
                let search = pages::ParentSearch {
                    q: params.remove("q").unwrap_or_default(),
                    kinds: params.remove("kinds"),
                    exclude_project: query_field(&params, "exclude_project", "an integer")?,
                    limit: query_field(&params, "limit", "a non-negative integer")?,
                };
                pages::search_parents(&pool, search).await.map(Json)
            }),
        )
        .route(
            "/projects",
            get(async |State(pool): State<SqlitePool>| pages::projects(&pool).await.map(Json)),
        )
        .route(
            "/routines",
            get(async |State(pool): State<SqlitePool>| pages::routines(&pool).await.map(Json)),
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
                pages::search_spaces(&pool, params.get("q").map_or("", String::as_str), limit)
                    .await
                    .map(Json)
            }),
        )
        .route(
            "/tasks/search",
            get(async |State(pool): State<SqlitePool>, params: Params| {
                pages::search_tasks(
                    &pool,
                    query(params)?.get("q").map_or("", String::as_str),
                    None,
                )
                .await
                .map(Json)
            }),
        )
        .route(
            "/{kind}/{id}/comments",
            get(
                async |State(pool): State<SqlitePool>, params: RoutePath<(String, i64)>| {
                    let (kind, id) = path(params)?;
                    db::comments(&pool, comment_kind(&kind)?, id)
                        .await
                        .map(Json)
                },
            )
            .post(
                async |State(pool): State<SqlitePool>,
                       params: RoutePath<(String, i64)>,
                       data: Body|
                       -> Result<_> {
                    let (kind, id) = path(params)?;
                    let comment =
                        writes::add_comment(&pool, comment_kind(&kind)?, id, body(data)?).await?;
                    Ok((StatusCode::CREATED, Json(comment)))
                },
            ),
        )
        .route(
            "/tasks/{id}/steps",
            post(
                async |State(pool): State<SqlitePool>,
                       id: RoutePath<i64>,
                       data: Body|
                       -> Result<_> {
                    let step = writes::add_step(&pool, path(id)?, body(data)?).await?;
                    Ok((StatusCode::CREATED, Json(step)))
                },
            ),
        )
        .route(
            "/tasks/{id}/steps/order",
            put(
                async |State(pool): State<SqlitePool>,
                       id: RoutePath<i64>,
                       data: Body|
                       -> Result<_> {
                    writes::reorder_steps(&pool, path(id)?, body(data)?).await?;
                    Ok(StatusCode::NO_CONTENT)
                },
            ),
        )
        .route(
            "/{kind}/{id}/children/order",
            put(
                async |State(pool): State<SqlitePool>,
                       params: RoutePath<(String, i64)>,
                       data: Body|
                       -> Result<_> {
                    let (kind, id) = path(params)?;
                    let kind = match kind.as_str() {
                        "goals" => Kind::Goal,
                        "projects" => Kind::Project,
                        _ => return Err(Error::missing("Route")),
                    };
                    writes::reorder_children(&pool, ParentRef { kind, id }, &body(data)?).await?;
                    Ok(StatusCode::NO_CONTENT)
                },
            ),
        )
        .route(
            "/routines/{id}/ticks/{date}",
            put(
                async |State(pool): State<SqlitePool>,
                       params: RoutePath<(i64, String)>,
                       data: Body| {
                    let (id, date) = path(params)?;
                    let value: String = writes::argument(&body(data)?, "value", "a string")?;
                    writes::tick(&pool, id, Some(writes::date("date", &date)?), &value)
                        .await
                        .map(|result| Json(result.tick))
                },
            )
            .delete(
                async |State(pool): State<SqlitePool>, params: RoutePath<(i64, String)>| {
                    let (id, date) = path(params)?;
                    writes::tick(&pool, id, Some(writes::date("date", &date)?), "skip")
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
                async |State(pool): State<SqlitePool>, id: RoutePath<i64>| -> Result<_> {
                    links::delete(&pool, path(id)?).await?;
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
        ("/goals", Kind::Goal),
        ("/projects", Kind::Project),
        ("/tasks", Kind::Task),
        ("/steps", Kind::Step),
        ("/routines", Kind::Routine),
        ("/environments", Kind::Environment),
        ("/backlog/lists", Kind::BacklogList),
        ("/comments", Kind::Comment),
    ] {
        let id_route = format!("{route}/{{id}}");
        if !matches!(kind, Kind::Step | Kind::Comment) {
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
        if matches!(
            kind,
            Kind::Goal | Kind::Project | Kind::Task | Kind::Routine
        ) {
            router = router.route(
                &id_route,
                get(
                    move |State(pool): State<SqlitePool>, id: RoutePath<i64>| async move {
                        pages::detail(&pool, kind, path(id)?).await.map(Json)
                    },
                ),
            );
        }
        router = router.route(
            &id_route,
            patch(
                move |State(pool): State<SqlitePool>, id: RoutePath<i64>, data: Body| async move {
                    writes::update(&pool, kind, path(id)?, body(data)?)
                        .await
                        .map(Json)
                },
            )
            .delete(
                move |State(pool): State<SqlitePool>, id: RoutePath<i64>| async move {
                    writes::delete(&pool, kind, path(id)?).await?;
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
    db::migrate(&pool).await?;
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
