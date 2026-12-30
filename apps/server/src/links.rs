//! Links between tickets (`ticket_links`), such as "LIFE-3 blocks LIFE-2".

use serde_json::{Value, json};
use sqlx::{FromRow, SqliteConnection, SqlitePool};

use crate::{
    db::{Error, Kind, Result, TicketRef, find_key, key_sql, new_id},
    writes::argument,
};

pub struct LinkType {
    /// Stored in `ticket_links.type`, read from the `from` side.
    pub name: &'static str,
    pub label: &'static str,
    /// The same link read from the `to` side; equal to `name` for a symmetric type.
    pub inverse: &'static str,
    pub inverse_label: &'static str,
}

/// Every link type. The table doesn't check `type`, so adding a type is one entry here and
/// one in the web's `linkTypes`.
pub const TYPES: &[LinkType] = &[
    LinkType {
        name: "blocks",
        label: "blocks",
        inverse: "blocked_by",
        inverse_label: "is blocked by",
    },
    LinkType {
        name: "depends_on",
        label: "depends on",
        inverse: "required_by",
        inverse_label: "is required by",
    },
    LinkType {
        name: "relates_to",
        label: "relates to",
        inverse: "relates_to",
        inverse_label: "relates to",
    },
];

/// Every type name a link can be created or read with: each stored name, then its inverse.
pub fn names() -> Vec<&'static str> {
    let mut names = Vec::new();
    for link in TYPES {
        names.push(link.name);
        if link.inverse != link.name {
            names.push(link.inverse);
        }
    }
    names
}

/// The type `name` reads as from one side: its stored type and whether `from` and `to` swap.
fn parse(name: &str) -> Result<(&'static LinkType, bool)> {
    TYPES
        .iter()
        .find_map(|link| {
            (link.name == name)
                .then_some((link, false))
                .or_else(|| (link.inverse == name).then_some((link, true)))
        })
        .ok_or_else(|| Error::choice("type", name, " for links", &names()))
}

/// One end of a new link: a ticket's key.
async fn end(conn: &mut SqliteConnection, data: &Value, field: &str) -> Result<TicketRef> {
    let key: String = argument(data, field, "a key such as LIFE-3")?;
    find_key(conn, &key).await
}

/// Links `from` to `to` with `type`, any name from `names()`; both ends are keys. An inverse name
/// is stored the other way round; a symmetric link with the smaller UUID first. Linking again is
/// a no-op. Returns the link as `from` reads it.
pub async fn create(pool: &SqlitePool, data: Value) -> Result<Value> {
    let name: String = argument(&data, "type", "a string")?;
    let (link, swap) = parse(&name)?;
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    let (from, to) = (
        end(&mut tx, &data, "from").await?,
        end(&mut tx, &data, "to").await?,
    );
    if from == to {
        return Err(Error::invalid("A ticket cannot link to itself"));
    }
    let (mut a, mut b) = if swap { (&to, &from) } else { (&from, &to) };
    if link.inverse == link.name && b.id < a.id {
        (a, b) = (b, a);
    }
    let id: String = sqlx::query_scalar(
        "INSERT INTO ticket_links (id, type, from_id, to_id) VALUES (?, ?, ?, ?)
         ON CONFLICT (type, from_id, to_id) DO UPDATE SET id = id RETURNING id",
    )
    .bind(new_id())
    .bind(link.name)
    .bind(&a.id)
    .bind(&b.id)
    .fetch_one(&mut *tx)
    .await?;
    let created = of(&mut tx, &from.id)
        .await?
        .into_iter()
        .find(|row| row["id"] == id)
        .expect("the new link reads from its own side");
    tx.commit().await?;
    Ok(created)
}

pub async fn delete(pool: &SqlitePool, id: &str) -> Result<()> {
    let deleted = sqlx::query("DELETE FROM ticket_links WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await?
        .rows_affected();
    if deleted == 0 {
        return Err(Error::missing(&format!("link {id}")));
    }
    Ok(())
}

#[derive(FromRow)]
struct Row {
    id: String,
    #[sqlx(rename = "type")]
    link_type: String,
    reverse: bool,
    kind: Kind,
    key: String,
    name: String,
    status: String,
}

/// The links of the ticket with UUID `ticket` as it reads them, ordered by type (as in
/// `names()`) and then creation: `{id, type, label, item: {kind, key, name, status}}`, where
/// `type` is the stored one or its inverse.
pub async fn of(conn: &mut SqliteConnection, ticket: &str) -> Result<Vec<Value>> {
    let sql = format!(
        "SELECT l.id, l.type, l.reverse, t.type AS kind, {} AS key, t.name, t.status FROM (
             SELECT id, type, 0 AS reverse, to_id AS other FROM ticket_links WHERE from_id = ?1
             UNION ALL
             SELECT id, type, 1, from_id FROM ticket_links WHERE to_id = ?1
         ) l JOIN tickets t ON t.id = l.other ORDER BY l.id",
        key_sql("t")
    );
    let rows = sqlx::query_as::<_, Row>(&sql)
        .bind(ticket)
        .fetch_all(conn)
        .await?;
    let order = names();
    let mut links = rows
        .into_iter()
        .filter_map(|row| {
            // Rows of a type this version doesn't know are left out.
            let link = TYPES.iter().find(|link| link.name == row.link_type)?;
            let (name, label) = if row.reverse {
                (link.inverse, link.inverse_label)
            } else {
                (link.name, link.label)
            };
            let rank = order.iter().position(|n| *n == name);
            Some((
                rank,
                json!({
                    "id": row.id, "type": name, "label": label,
                    "item": { "kind": row.kind, "key": row.key, "name": row.name, "status": row.status },
                }),
            ))
        })
        .collect::<Vec<_>>();
    // Stable: within a type, rows stay in id (creation) order.
    links.sort_by_key(|(rank, _)| *rank);
    Ok(links.into_iter().map(|(_, link)| link).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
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

    /// Creates a ticket and returns its `(key, id)`.
    async fn item(pool: &SqlitePool, kind: Kind, data: Value) -> (String, String) {
        let item = crate::writes::create(pool, kind, crate::writes::in_life(data))
            .await
            .unwrap();
        let key = item["key"].as_str().unwrap().to_owned();
        let id = find_key(&mut pool.acquire().await.unwrap(), &key)
            .await
            .unwrap()
            .id;
        (key, id)
    }

    /// The links of the ticket with UUID `id` as "type KEY" lines.
    async fn read(pool: &SqlitePool, id: &str) -> Vec<String> {
        of(&mut pool.acquire().await.unwrap(), id)
            .await
            .unwrap()
            .iter()
            .map(|link| {
                format!(
                    "{} {}",
                    link["type"].as_str().unwrap(),
                    link["item"]["key"].as_str().unwrap()
                )
            })
            .collect()
    }

    async fn count(pool: &SqlitePool) -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM ticket_links")
            .fetch_one(pool)
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn links_read_from_both_sides_and_store_once() {
        let pool = pool().await;
        let goal = item(&pool, Kind::Goal, json!({ "name": "Goal" })).await; // LIFE-1
        let project = item(&pool, Kind::Task, json!({ "name": "Project" })).await; // LIFE-2
        let task = item(&pool, Kind::Task, json!({ "name": "Task" })).await; // LIFE-3
        let other = item(&pool, Kind::Task, json!({ "name": "Other" })).await; // LIFE-4
        let routine = item(
            &pool,
            Kind::Routine,
            json!({ "name": "R", "parent": "LIFE-1" }),
        )
        .await; // LIFE-5
        let link = async |name: &str, from: &str, to: &str| {
            create(&pool, json!({ "type": name, "from": from, "to": to })).await
        };

        let created = link("blocks", "LIFE-3", "life-2").await.unwrap();
        assert_eq!(
            (&created["type"], &created["label"], &created["item"]["key"]),
            (&json!("blocks"), &json!("blocks"), &json!("LIFE-2"))
        );
        // Created from the other side: stored as other depends_on goal.
        let created = link("required_by", "LIFE-1", "LIFE-4").await.unwrap();
        assert_eq!(created["label"], "is required by");
        let stored: (String, String, String) =
            sqlx::query_as("SELECT type, from_id, to_id FROM ticket_links WHERE id = ?")
                .bind(created["id"].as_str())
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(
            stored,
            ("depends_on".into(), other.1.clone(), goal.1.clone())
        );
        link("blocked_by", "LIFE-1", "LIFE-2").await.unwrap();
        link("relates_to", "LIFE-4", "LIFE-3").await.unwrap();
        // Routines link like any other ticket.
        link("relates_to", "LIFE-5", "LIFE-3").await.unwrap();

        // A symmetric link from either side, or any link again, is the same row.
        let again = link("relates_to", "LIFE-3", "LIFE-4").await.unwrap();
        let before = count(&pool).await;
        let other_side = link("relates_to", "LIFE-4", "LIFE-3").await.unwrap();
        assert_eq!(other_side["id"], again["id"]);
        link("blocks", "LIFE-3", "LIFE-2").await.unwrap();
        assert_eq!(count(&pool).await, before);
        let (low, high): (String, String) =
            sqlx::query_as("SELECT from_id, to_id FROM ticket_links WHERE id = ?")
                .bind(again["id"].as_str())
                .fetch_one(&pool)
                .await
                .unwrap();
        assert!(low < high, "a symmetric link stores the smaller UUID first");

        assert_eq!(
            read(&pool, &task.1).await,
            ["blocks LIFE-2", "relates_to LIFE-4", "relates_to LIFE-5"]
        );
        assert_eq!(
            read(&pool, &project.1).await,
            ["blocks LIFE-1", "blocked_by LIFE-3"]
        );
        assert_eq!(
            read(&pool, &goal.1).await,
            ["blocked_by LIFE-2", "required_by LIFE-4"]
        );
        assert_eq!(
            read(&pool, &other.1).await,
            ["depends_on LIFE-1", "relates_to LIFE-3"]
        );
        assert_eq!(read(&pool, &routine.1).await, ["relates_to LIFE-3"]);

        let error = |result: Result<Value>| result.unwrap_err().1;
        assert_eq!(
            error(link("blocks", "LIFE-3", "LIFE-3").await),
            "A ticket cannot link to itself"
        );
        assert_eq!(
            error(link("duplicates", "LIFE-3", "LIFE-4").await),
            "Invalid type 'duplicates' for links; allowed: blocks, blocked_by, depends_on, required_by, relates_to"
        );
        assert_eq!(
            error(link("blocks", "LIFE-3", "LIFE-99").await),
            "LIFE-99 not found"
        );

        assert!(delete(&pool, created["id"].as_str().unwrap()).await.is_ok());
        assert_eq!(read(&pool, &goal.1).await, ["blocked_by LIFE-2"]);
        assert!(delete(&pool, &new_id()).await.is_err());
    }

    #[tokio::test]
    async fn deleting_a_ticket_deletes_its_links_both_ways() {
        let pool = pool().await;
        for name in ["Goal", "Project", "Task", "Other"] {
            let kind = match name {
                "Goal" => Kind::Goal,
                _ => Kind::Task,
            };
            item(&pool, kind, json!({ "name": name })).await;
        }
        for (name, from, to) in [
            ("blocks", "LIFE-3", "LIFE-2"),
            ("depends_on", "LIFE-4", "LIFE-3"),
            ("relates_to", "LIFE-1", "LIFE-2"),
            ("blocks", "LIFE-4", "LIFE-1"),
            ("depends_on", "LIFE-2", "LIFE-4"),
        ] {
            create(&pool, json!({ "type": name, "from": from, "to": to }))
                .await
                .unwrap();
        }
        let delete = async |key: &str| {
            let ticket = find_key(&mut pool.acquire().await.unwrap(), key)
                .await
                .unwrap();
            crate::writes::delete(&pool, ticket.kind, &ticket.id)
                .await
                .unwrap();
        };
        delete("LIFE-3").await;
        assert_eq!(count(&pool).await, 3);
        delete("LIFE-2").await;
        assert_eq!(count(&pool).await, 1);
        delete("LIFE-1").await;
        assert_eq!(count(&pool).await, 0);
    }
}
