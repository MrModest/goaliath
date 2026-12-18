//! Links between goals, projects and tasks (migration 0010), such as "T-3 blocks P-2".

use serde_json::{Value, json};
use sqlx::{FromRow, SqliteConnection, SqlitePool};

use crate::{
    db::{Error, Key, Kind, ParentRef, Result, exists},
    writes::argument,
};

/// The kinds a link can join, in any combination. The table doesn't check them (0010).
pub const KINDS: &[Kind] = &[Kind::Goal, Kind::Project, Kind::Task];

pub struct LinkType {
    /// Stored in `links.type`, read from the `from` side.
    pub name: &'static str,
    pub label: &'static str,
    /// The same link read from the `to` side; equal to `name` for a symmetric type.
    pub inverse: &'static str,
    pub inverse_label: &'static str,
}

/// Every link type. The table doesn't check `type` (0010), so adding a type is one entry here and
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

fn end(data: &Value, field: &str) -> Result<ParentRef> {
    let item: ParentRef = argument(data, field, "an object with kind and id")?;
    Kind::parse(item.kind.name(), &format!(" for link {field}"), KINDS)?;
    Ok(item)
}

/// Links `from` to `to` with `type`, any name from `names()`. An inverse name is stored the
/// other way round; a symmetric link with the smaller (kind, id) first. Linking again is a no-op.
/// Returns the link as `from` reads it.
pub async fn create(pool: &SqlitePool, data: Value) -> Result<Value> {
    let name: String = argument(&data, "type", "a string")?;
    let (link, swap) = parse(&name)?;
    let (from, to) = (end(&data, "from")?, end(&data, "to")?);
    if from == to {
        return Err(Error::invalid("An item cannot link to itself"));
    }
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    exists(&mut tx, from.kind, from.id).await?;
    exists(&mut tx, to.kind, to.id).await?;
    let (mut a, mut b) = if swap { (to, from) } else { (from, to) };
    if link.inverse == link.name && (b.kind.name(), b.id) < (a.kind.name(), a.id) {
        (a, b) = (b, a);
    }
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO links (type, from_kind, from_id, to_kind, to_id) VALUES (?, ?, ?, ?, ?)
         ON CONFLICT DO UPDATE SET id = id RETURNING id",
    )
    .bind(link.name)
    .bind(a.kind.name())
    .bind(a.id)
    .bind(b.kind.name())
    .bind(b.id)
    .fetch_one(&mut *tx)
    .await?;
    let created = of(&mut tx, from)
        .await?
        .into_iter()
        .find(|row| row["id"] == id)
        .expect("the new link reads from its own side");
    tx.commit().await?;
    Ok(created)
}

pub async fn delete(pool: &SqlitePool, id: i64) -> Result<()> {
    let deleted = sqlx::query("DELETE FROM links WHERE id = ?")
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
    id: i64,
    #[sqlx(rename = "type")]
    link_type: String,
    reverse: bool,
    kind: String,
    item_id: i64,
    number: i64,
    name: String,
    status: String,
}

/// `item`'s links as it reads them, ordered by type (as in `names()`) and then creation:
/// `{id, type, label, item: {kind, id, key, name, status}}`, where `type` is the stored one
/// or its inverse.
pub async fn of(conn: &mut SqliteConnection, item: ParentRef) -> Result<Vec<Value>> {
    let items = KINDS
        .iter()
        .map(|kind| {
            format!(
                "SELECT '{}' AS kind, id, number, name, status FROM {}",
                kind.name(),
                kind.table()
            )
        })
        .collect::<Vec<_>>()
        .join(" UNION ALL ");
    let sql = format!(
        "WITH items AS ({items})
         SELECT l.id, l.type, l.reverse, i.kind, i.id AS item_id, i.number, i.name, i.status FROM (
             SELECT id, type, 0 AS reverse, to_kind AS kind, to_id AS item_id FROM links
             WHERE from_kind = ?1 AND from_id = ?2
             UNION ALL
             SELECT id, type, 1, from_kind, from_id FROM links WHERE to_kind = ?1 AND to_id = ?2
         ) l JOIN items i ON i.kind = l.kind AND i.id = l.item_id ORDER BY l.id"
    );
    let rows = sqlx::query_as::<_, Row>(&sql)
        .bind(item.kind.name())
        .bind(item.id)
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
            let kind = Kind::parse(&row.kind, "", KINDS).ok()?;
            let rank = order.iter().position(|n| *n == name);
            Some((
                (rank, row.id),
                json!({
                    "id": row.id, "type": name, "label": label,
                    "item": {
                        "kind": kind, "id": row.item_id, "key": Key(kind, row.number),
                        "name": row.name, "status": row.status,
                    },
                }),
            ))
        })
        .collect::<Vec<_>>();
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

    async fn item(pool: &SqlitePool, kind: Kind, name: &str) -> Value {
        let item = crate::writes::create(pool, kind, json!({ "name": name }))
            .await
            .unwrap();
        json!({ "kind": kind, "id": item["id"] })
    }

    /// `item`'s links as "type KEY" lines.
    async fn read(pool: &SqlitePool, item: &Value) -> Vec<String> {
        let item: ParentRef = serde_json::from_value(item.clone()).unwrap();
        of(&mut pool.acquire().await.unwrap(), item)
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
        sqlx::query_scalar("SELECT count(*) FROM links")
            .fetch_one(pool)
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn links_read_from_both_sides_and_store_once() {
        let pool = pool().await;
        let goal = item(&pool, Kind::Goal, "Goal").await; // G-1
        let project = item(&pool, Kind::Project, "Project").await; // P-2
        let task = item(&pool, Kind::Task, "Task").await; // T-3
        let other = item(&pool, Kind::Task, "Other").await; // T-4
        let link = async |name: &str, from: &Value, to: &Value| {
            create(&pool, json!({ "type": name, "from": from, "to": to })).await
        };

        let created = link("blocks", &task, &project).await.unwrap();
        assert_eq!(
            (&created["type"], &created["label"], &created["item"]["key"]),
            (&json!("blocks"), &json!("blocks"), &json!("P-2"))
        );
        // Created from the other side: stored as other depends_on goal.
        let created = link("required_by", &goal, &other).await.unwrap();
        assert_eq!(created["label"], "is required by");
        let stored: (String, String) =
            sqlx::query_as("SELECT type, from_kind FROM links WHERE id = ?")
                .bind(created["id"].as_i64())
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(stored, ("depends_on".into(), "task".into()));
        link("blocked_by", &goal, &project).await.unwrap();
        link("relates_to", &other, &task).await.unwrap();

        // A symmetric link from either side, or any link again, is the same row.
        let again = link("relates_to", &task, &other).await.unwrap();
        let before = count(&pool).await;
        let other_side = link("relates_to", &other, &task).await.unwrap();
        assert_eq!(other_side["id"], again["id"]);
        link("blocks", &task, &project).await.unwrap();
        assert_eq!(count(&pool).await, before);

        assert_eq!(read(&pool, &task).await, ["blocks P-2", "relates_to T-4"]);
        assert_eq!(
            read(&pool, &project).await,
            ["blocks G-1", "blocked_by T-3"]
        );
        assert_eq!(
            read(&pool, &goal).await,
            ["blocked_by P-2", "required_by T-4"]
        );
        assert_eq!(
            read(&pool, &other).await,
            ["depends_on G-1", "relates_to T-3"]
        );

        let error = |result: Result<Value>| result.unwrap_err().1;
        assert_eq!(
            error(link("blocks", &task, &task).await),
            "An item cannot link to itself"
        );
        assert_eq!(
            error(link("duplicates", &task, &other).await),
            "Invalid type 'duplicates' for links; allowed: blocks, blocked_by, depends_on, required_by, relates_to"
        );
        let routine = json!({ "kind": "routine", "id": 1 });
        assert_eq!(
            error(link("blocks", &task, &routine).await),
            "Invalid kind 'routine' for link to; allowed: goal, project, task"
        );
        let missing = json!({ "kind": "task", "id": 99 });
        assert_eq!(
            error(link("blocks", &task, &missing).await),
            "task 99 not found"
        );

        assert!(delete(&pool, created["id"].as_i64().unwrap()).await.is_ok());
        assert_eq!(read(&pool, &goal).await, ["blocked_by P-2"]);
        assert!(delete(&pool, 99).await.is_err());
    }

    #[tokio::test]
    async fn deleting_an_item_deletes_its_links_both_ways() {
        let pool = pool().await;
        let goal = item(&pool, Kind::Goal, "Goal").await;
        let project = item(&pool, Kind::Project, "Project").await;
        let task = item(&pool, Kind::Task, "Task").await;
        let other = item(&pool, Kind::Task, "Other").await;
        for (name, from, to) in [
            ("blocks", &task, &project),
            ("depends_on", &other, &task),
            ("relates_to", &goal, &project),
            ("blocks", &other, &goal),
            ("depends_on", &project, &other),
        ] {
            create(&pool, json!({ "type": name, "from": from, "to": to }))
                .await
                .unwrap();
        }
        let id = |item: &Value| item["id"].as_i64().unwrap();
        let deleted = crate::writes::delete(&pool, Kind::Task, id(&task))
            .await
            .unwrap();
        assert_eq!(deleted["links"], 2);
        assert_eq!(count(&pool).await, 3);
        crate::writes::delete(&pool, Kind::Project, id(&project))
            .await
            .unwrap();
        assert_eq!(count(&pool).await, 1);
        crate::writes::delete(&pool, Kind::Goal, id(&goal))
            .await
            .unwrap();
        assert_eq!(count(&pool).await, 0);
    }
}
