//! Realms: each owns a forest of tickets and its backlog lists, and gives their keys a prefix.
use axum::http::StatusCode;
use serde_json::{Map, Value};
use sqlx::{FromRow, SqliteConnection, SqlitePool};

use crate::db::{Error, RETIRED_TYPE_PREFIXES, Result, new_id, prefix_shape, realm_id};

/// The palette a realm's colour comes from, in the order new realms take them.
pub const COLORS: &[&str] = &[
    "lavender", "blue", "green", "amber", "red", "teal", "pink", "slate",
];

#[derive(FromRow, serde::Serialize)]
pub struct Realm {
    #[serde(skip)]
    pub id: String,
    pub prefix: String,
    pub name: String,
    pub color: String,
    pub position: i64,
    pub ticket_count: i64,
}

const SELECT: &str = "SELECT id, prefix, name, color, position,
    (SELECT count(*) FROM tickets WHERE realm_id = realms.id) AS ticket_count FROM realms";

/// Every realm in display order.
pub async fn list(conn: &mut SqliteConnection) -> Result<Vec<Realm>> {
    Ok(sqlx::query_as(&format!("{SELECT} ORDER BY position, id"))
        .fetch_all(conn)
        .await?)
}

async fn get(conn: &mut SqliteConnection, id: &str) -> Result<Realm> {
    Ok(sqlx::query_as(&format!("{SELECT} WHERE id = ?"))
        .bind(id)
        .fetch_one(conn)
        .await?)
}

/// A free prefix from `value`, uppercased. Shared by create and update.
async fn new_prefix(conn: &mut SqliteConnection, value: &Value) -> Result<String> {
    let prefix = value
        .as_str()
        .ok_or_else(|| Error::expected("prefix", "a string"))?
        .trim()
        .to_ascii_uppercase();
    if !prefix_shape(&prefix) {
        return Err(Error::expected("prefix", "1 to 10 letters A to Z"));
    }
    if RETIRED_TYPE_PREFIXES.contains(&prefix.as_str()) {
        return Err(Error::invalid(format!(
            "Prefix {prefix} is reserved: G, T, R and P were the type prefixes of old keys"
        )));
    }
    let used: Option<String> = sqlx::query_scalar("SELECT name FROM realms WHERE prefix = ?")
        .bind(&prefix)
        .fetch_optional(&mut *conn)
        .await?;
    if let Some(name) = used {
        return Err(Error(
            StatusCode::CONFLICT,
            format!("Prefix {prefix} is already used by {name}"),
        ));
    }
    let retired: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM retired_prefixes WHERE prefix = ?)")
            .bind(&prefix)
            .fetch_one(&mut *conn)
            .await?;
    if retired {
        return Err(Error(
            StatusCode::CONFLICT,
            format!(
                "Prefix {prefix} was used before and is retired, so old keys never name another ticket"
            ),
        ));
    }
    Ok(prefix)
}

fn name(value: &Value) -> Result<String> {
    let name = value
        .as_str()
        .ok_or_else(|| Error::expected("name", "a string"))?
        .trim();
    if name.is_empty() {
        return Err(Error::invalid("name must not be empty"));
    }
    Ok(name.to_owned())
}

fn color(value: &Value) -> Result<String> {
    let color = value
        .as_str()
        .ok_or_else(|| Error::expected("color", "a string"))?;
    if !COLORS.contains(&color) {
        return Err(Error::choice("color", color, " for realm", COLORS));
    }
    Ok(color.to_owned())
}

fn object(data: Value, allowed: &[&str]) -> Result<Map<String, Value>> {
    let Value::Object(data) = data else {
        return Err(Error::expected("body", "an object"));
    };
    if let Some(field) = data.keys().find(|key| !allowed.contains(&key.as_str())) {
        return Err(Error::invalid(format!("Unknown field {field}")));
    }
    Ok(data)
}

/// The first palette colour no realm uses yet, or the least used one.
async fn next_color(conn: &mut SqliteConnection) -> Result<&'static str> {
    let used: Vec<String> = sqlx::query_scalar("SELECT color FROM realms")
        .fetch_all(conn)
        .await?;
    Ok(COLORS
        .iter()
        .min_by_key(|color| used.iter().filter(|used| used == color).count())
        .unwrap())
}

/// Creates a realm from `{prefix, name, color?}` at the end of the list, with its own key
/// sequence starting at zero.
pub async fn create(pool: &SqlitePool, data: Value) -> Result<Realm> {
    let data = object(data, &["prefix", "name", "color"])?;
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    let name = name(data.get("name").ok_or_else(|| Error::required("name"))?)?;
    let prefix = new_prefix(
        &mut tx,
        data.get("prefix")
            .ok_or_else(|| Error::required("prefix"))?,
    )
    .await?;
    let color = match data.get("color").filter(|c| !c.is_null()) {
        Some(value) => color(value)?,
        None => next_color(&mut tx).await?.to_owned(),
    };
    let id = new_id();
    sqlx::query(
        "INSERT INTO realms (id, prefix, name, color, position)
         VALUES (?, ?, ?, ?, (SELECT coalesce(max(position), -1) + 1 FROM realms))",
    )
    .bind(&id)
    .bind(&prefix)
    .bind(&name)
    .bind(&color)
    .execute(&mut *tx)
    .await?;
    sqlx::query("INSERT INTO key_sequences (realm, last_number) VALUES (?, 0)")
        .bind(&id)
        .execute(&mut *tx)
        .await?;
    let realm = get(&mut tx, &id).await?;
    tx.commit().await?;
    Ok(realm)
}

/// Patches a realm's name, colour, position (its new index; the others shift) or prefix. A new
/// prefix renames every key in the realm at once and retires the old prefix for good.
pub async fn update(pool: &SqlitePool, prefix: &str, data: Value) -> Result<Realm> {
    let data = object(data, &["prefix", "name", "color", "position"])?;
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    let id = realm_id(&mut tx, prefix).await?;
    if let Some(value) = data.get("name") {
        sqlx::query("UPDATE realms SET name = ? WHERE id = ?")
            .bind(name(value)?)
            .bind(&id)
            .execute(&mut *tx)
            .await?;
    }
    if let Some(value) = data.get("color") {
        sqlx::query("UPDATE realms SET color = ? WHERE id = ?")
            .bind(color(value)?)
            .bind(&id)
            .execute(&mut *tx)
            .await?;
    }
    if let Some(value) = data.get("prefix") {
        let current: String = sqlx::query_scalar("SELECT prefix FROM realms WHERE id = ?")
            .bind(&id)
            .fetch_one(&mut *tx)
            .await?;
        let same = value
            .as_str()
            .is_some_and(|p| p.trim().eq_ignore_ascii_case(&current));
        if !same {
            let prefix = new_prefix(&mut tx, value).await?;
            // The realms_prefix_change trigger retires the old prefix.
            sqlx::query("UPDATE realms SET prefix = ? WHERE id = ?")
                .bind(prefix)
                .bind(&id)
                .execute(&mut *tx)
                .await?;
        }
    }
    if let Some(value) = data.get("position") {
        let position = value
            .as_i64()
            .ok_or_else(|| Error::expected("position", "an integer"))?;
        let mut ids: Vec<String> =
            sqlx::query_scalar("SELECT id FROM realms WHERE id <> ? ORDER BY position, id")
                .bind(&id)
                .fetch_all(&mut *tx)
                .await?;
        ids.insert(position.clamp(0, ids.len() as i64) as usize, id.clone());
        for (position, id) in ids.iter().enumerate() {
            sqlx::query("UPDATE realms SET position = ? WHERE id = ?")
                .bind(position as i64)
                .bind(id)
                .execute(&mut *tx)
                .await?;
        }
    }
    let realm = get(&mut tx, &id).await?;
    tx.commit().await?;
    Ok(realm)
}

/// Deletes an empty realm with its backlog lists, unless it is the last one. Its prefix retires.
pub async fn delete(pool: &SqlitePool, prefix: &str) -> Result<()> {
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    let id = realm_id(&mut tx, prefix).await?;
    let realm = get(&mut tx, &id).await?;
    let conflict = |message: String| Err(Error(StatusCode::CONFLICT, message));
    if realm.ticket_count > 0 {
        let tickets = if realm.ticket_count == 1 {
            "ticket"
        } else {
            "tickets"
        };
        return conflict(format!(
            "{} still has {} {tickets}; move or delete them first",
            realm.prefix, realm.ticket_count
        ));
    }
    let realms: i64 = sqlx::query_scalar("SELECT count(*) FROM realms")
        .fetch_one(&mut *tx)
        .await?;
    if realms == 1 {
        return conflict(format!(
            "{} is the only realm; create another one first",
            realm.prefix
        ));
    }
    sqlx::query("DELETE FROM realms WHERE id = ?")
        .bind(&id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{Kind, find_key};
    use serde_json::json;
    use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};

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

    async fn prefixes(pool: &SqlitePool) -> Vec<String> {
        let realms = list(&mut pool.acquire().await.unwrap()).await.unwrap();
        realms.into_iter().map(|realm| realm.prefix).collect()
    }

    #[tokio::test]
    async fn prefixes_are_validated_unique_and_never_reused() {
        let pool = pool().await;
        for (body, status, message) in [
            (
                json!({ "prefix": "t", "name": "X" }),
                400,
                "Prefix T is reserved: G, T, R and P were the type prefixes of old keys",
            ),
            (
                json!({ "prefix": "A1", "name": "X" }),
                400,
                "prefix must be 1 to 10 letters A to Z",
            ),
            (
                json!({ "prefix": "", "name": "X" }),
                400,
                "prefix must be 1 to 10 letters A to Z",
            ),
            (
                json!({ "prefix": "ABCDEFGHIJK", "name": "X" }),
                400,
                "prefix must be 1 to 10 letters A to Z",
            ),
            (
                json!({ "prefix": "X", "name": " " }),
                400,
                "name must not be empty",
            ),
            (json!({ "prefix": "X" }), 400, "name is required"),
            (json!({ "name": "X" }), 400, "prefix is required"),
            (
                json!({ "prefix": "X", "name": "X", "icon": "y" }),
                400,
                "Unknown field icon",
            ),
            (
                json!({ "prefix": "life", "name": "Again" }),
                409,
                "Prefix LIFE is already used by Life",
            ),
        ] {
            let error = create(&pool, body.clone()).await.err().unwrap();
            assert_eq!(
                (error.0.as_u16(), error.1.as_str()),
                (status, message),
                "{body}"
            );
        }
        let error = create(
            &pool,
            json!({ "prefix": "X", "name": "X", "color": "purple" }),
        )
        .await
        .err()
        .unwrap();
        assert!(error.1.starts_with("Invalid color 'purple'"), "{}", error.1);

        // New realms take the next unused colour and go last.
        let work = create(&pool, json!({ "prefix": " work ", "name": " Work " }))
            .await
            .unwrap();
        assert_eq!(
            (
                &*work.prefix,
                &*work.name,
                &*work.color,
                work.position,
                work.ticket_count
            ),
            ("WORK", "Work", "blue", 1, 0)
        );
        let home = create(
            &pool,
            json!({ "prefix": "HOME", "name": "Home", "color": "lavender" }),
        )
        .await
        .unwrap();
        assert_eq!(home.color, "lavender");
        let next = create(&pool, json!({ "prefix": "NEXT", "name": "Next" }))
            .await
            .unwrap();
        assert_eq!(next.color, "green");

        // A new prefix renames every key at once; the old one never resolves or returns.
        let task =
            crate::writes::create(&pool, Kind::Task, json!({ "name": "T", "realm": "WORK" }))
                .await
                .unwrap();
        assert_eq!(task["key"], "WORK-1");
        let job = update(
            &pool,
            "work",
            json!({ "prefix": "job", "name": "Job", "color": "amber" }),
        )
        .await
        .unwrap();
        assert_eq!(
            (&*job.prefix, &*job.name, &*job.color, job.ticket_count),
            ("JOB", "Job", "amber", 1)
        );
        let mut conn = pool.acquire().await.unwrap();
        assert_eq!(find_key(&mut conn, "JOB-1").await.unwrap().kind, Kind::Task);
        let error = find_key(&mut conn, "WORK-1").await.unwrap_err();
        assert_eq!(
            error.1,
            "Invalid key 'WORK-1': no realm has the prefix WORK"
        );
        drop(conn);
        let error = create(&pool, json!({ "prefix": "WORK", "name": "Again" }))
            .await
            .err()
            .unwrap();
        assert_eq!(error.0, StatusCode::CONFLICT);
        assert!(error.1.contains("retired"), "{}", error.1);
        let error = update(&pool, "HOME", json!({ "prefix": "WORK" }))
            .await
            .err()
            .unwrap();
        assert_eq!(error.0, StatusCode::CONFLICT);
        let error = update(&pool, "HOME", json!({ "prefix": "JOB" }))
            .await
            .err()
            .unwrap();
        assert_eq!(error.1, "Prefix JOB is already used by Job");
        update(&pool, "job", json!({ "prefix": "Job" }))
            .await
            .unwrap();
        let error = update(&pool, "WORK", json!({ "name": "x" }))
            .await
            .err()
            .unwrap();
        assert_eq!(
            (error.0, error.1.as_str()),
            (StatusCode::NOT_FOUND, "realm WORK not found")
        );

        // position is the realm's new index.
        update(&pool, "NEXT", json!({ "position": 0 }))
            .await
            .unwrap();
        assert_eq!(prefixes(&pool).await, ["NEXT", "LIFE", "JOB", "HOME"]);
        update(&pool, "NEXT", json!({ "position": 99 }))
            .await
            .unwrap();
        assert_eq!(prefixes(&pool).await, ["LIFE", "JOB", "HOME", "NEXT"]);

        // Only an empty realm can go, with its lists, and never the last one. Its prefix retires.
        crate::writes::create(
            &pool,
            Kind::BacklogList,
            json!({ "name": "L", "realm": "JOB" }),
        )
        .await
        .unwrap();
        let error = delete(&pool, "JOB").await.err().unwrap();
        assert_eq!(
            (error.0, error.1.as_str()),
            (
                StatusCode::CONFLICT,
                "JOB still has 1 ticket; move or delete them first"
            )
        );
        sqlx::query("DELETE FROM tickets")
            .execute(&pool)
            .await
            .unwrap();
        delete(&pool, "job").await.unwrap();
        let lists: i64 = sqlx::query_scalar("SELECT count(*) FROM backlog_lists")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(lists, 0);
        let error = create(&pool, json!({ "prefix": "JOB", "name": "Again" }))
            .await
            .err()
            .unwrap();
        assert_eq!(error.0, StatusCode::CONFLICT);
        for prefix in ["HOME", "NEXT"] {
            delete(&pool, prefix).await.unwrap();
        }
        let error = delete(&pool, "LIFE").await.err().unwrap();
        assert_eq!(
            (error.0, error.1.as_str()),
            (
                StatusCode::CONFLICT,
                "LIFE is the only realm; create another one first"
            )
        );
    }
}
