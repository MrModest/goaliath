use chrono::{Days, SecondsFormat, TimeDelta, Utc};
use serde_json::{Value, json};
use sqlx::{SqliteConnection, SqlitePool};

use crate::{
    db::{Kind, Result, TicketRef},
    logic::{Schedule, monday, today},
    writes::{insert, replace_labels},
};

async fn new_id(
    conn: &mut SqliteConnection,
    kind: Kind,
    body: Value,
    owner: Option<&TicketRef>,
) -> Result<String> {
    Ok(insert(conn, kind, body, owner).await?.0)
}

/// A seeded ticket: its key for parents in later bodies, and its reference for direct writes.
struct Seeded {
    key: Value,
    ticket: TicketRef,
}

async fn new_ticket(conn: &mut SqliteConnection, kind: Kind, body: Value) -> Result<Seeded> {
    let (id, entity) = insert(conn, kind, body, None).await?;
    Ok(Seeded {
        key: entity["key"].clone(),
        ticket: TicketRef::new(kind, id),
    })
}

pub async fn demo(pool: &SqlitePool) -> Result<()> {
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    let has_goals: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM tickets WHERE type = 'goal')")
            .fetch_one(&mut *tx)
            .await?;
    if has_goals {
        return Ok(());
    }

    let today = today();
    let stamp =
        |age| (Utc::now() - TimeDelta::days(age)).to_rfc3339_opts(SecondsFormat::Secs, true);
    // Life holds most of the demo; the Homelab goal and its tree live in a realm of their own.
    let homelab = crate::db::new_id();
    sqlx::query(
        "INSERT INTO realms (id, prefix, name, color, position) VALUES (?, 'HMLB', 'HomeLab', 'green', 1)",
    )
    .bind(&homelab)
    .execute(&mut *tx)
    .await?;
    sqlx::query("INSERT INTO key_sequences (realm, last_number) VALUES (?, 0)")
        .bind(&homelab)
        .execute(&mut *tx)
        .await?;
    let list_id = new_id(
        &mut tx,
        Kind::BacklogList,
        json!({ "name": "Before Christmas", "realm": "LIFE" }),
        None,
    )
    .await?;

    let mut goals = Vec::new();
    for (name, status, pinned) in [
        ("Get citizenship", "in_progress", false),
        ("Settle into the flat", "in_progress", true),
        ("Homelab", "in_progress", false),
        ("Health & sleep", "in_progress", true),
        ("Family time", "in_progress", false),
        ("Learn to cook", "in_progress", false),
        ("Trip to Japan with the family", "formalized", false),
        ("Learn to swim properly", "backlog", false),
        ("Fix up the balcony", "backlog", false),
        ("Piano basics", "paused", false),
    ] {
        let realm = if name == "Homelab" { "HMLB" } else { "LIFE" };
        let body = json!({ "name": name, "status": status, "pinned": pinned, "realm": realm });
        goals.push(new_ticket(&mut tx, Kind::Goal, body).await?);
    }
    let mut parents = Vec::new();
    for (name, parent, status, pinned) in [
        ("Pass telc B1 test", &goals[0], "in_progress", true),
        ("Documents", &goals[0], "blocked", false),
        ("Furnish the hall", &goals[1], "in_progress", false),
        ("Public proxy", &goals[2], "in_progress", true),
        ("Remove wisdom teeth", &goals[3], "in_progress", false),
        ("Plant boxes", &goals[8], "backlog", false),
    ] {
        let body =
            json!({ "name": name, "parent": parent.key, "status": status, "pinned": pinned });
        parents.push(new_ticket(&mut tx, Kind::Task, body).await?);
    }
    let body = json!({
        "name": "Develop German enough", "parent": parents[0].key, "status": "in_progress",
    });
    parents.push(new_ticket(&mut tx, Kind::Task, body).await?);
    let body = json!({ "name": "Spring cleaning", "parent": null, "realm": "LIFE", "status": "backlog", "pinned": true });
    parents.push(new_ticket(&mut tx, Kind::Task, body).await?);

    let mut tasks = Vec::new();
    for (name, parent, status, pinned, christmas) in [
        (
            "Collect all the requirements",
            Some(&goals[0]),
            "in_progress",
            true,
            false,
        ),
        (
            "Find a German tutor",
            Some(&parents[6]),
            "in_progress",
            true,
            false,
        ),
        (
            "Register for the telc B1 exam",
            Some(&parents[0]),
            "todo",
            true,
            true,
        ),
        (
            "Book a mock exam at the VHS",
            Some(&parents[0]),
            "paused",
            true,
            false,
        ),
        (
            "Translate the marriage certificate",
            Some(&parents[1]),
            "blocked",
            true,
            false,
        ),
        ("Hang the mirror", Some(&parents[2]), "todo", true, true),
        (
            "Assemble the hall cabinet",
            Some(&parents[2]),
            "done",
            true,
            false,
        ),
        (
            "Configure Caddy + WireGuard on the VPS",
            Some(&parents[3]),
            "in_progress",
            true,
            false,
        ),
        (
            "Get X-ray done",
            Some(&parents[4]),
            "in_progress",
            true,
            false,
        ),
        ("See the surgeon", Some(&parents[4]), "backlog", false, true),
        ("Chores", None, "in_progress", true, true),
        (
            "Plan a zoo day over the holidays",
            Some(&goals[4]),
            "backlog",
            false,
            true,
        ),
        (
            "Try a new soup recipe",
            Some(&goals[5]),
            "done",
            false,
            false,
        ),
        ("Wash the windows", Some(&parents[7]), "todo", true, false),
    ] {
        let body = json!({
            "name": name, "parent": parent.map(|p| &p.key), "status": status, "pinned": pinned,
            "realm": parent.is_none().then_some("LIFE"),
            "deadline": (name == "Register for the telc B1 exam").then(|| today + Days::new(10)),
            "backlog_list_id": christmas.then_some(&list_id),
        });
        tasks.push(new_ticket(&mut tx, Kind::Task, body).await?);
    }

    let mut environments = Vec::new();
    for name in ["Home", "Computer", "Phone", "Town"] {
        let existing: Option<String> =
            sqlx::query_scalar("SELECT id FROM environments WHERE name = ? ORDER BY id LIMIT 1")
                .bind(name)
                .fetch_optional(&mut *tx)
                .await?;
        let id = match existing {
            Some(id) => id,
            None => new_id(&mut tx, Kind::Environment, json!({ "name": name }), None).await?,
        };
        environments.push(id);
    }
    for (task, text, status, env, due, pin_age) in [
        (
            0,
            "Read the citizenship office checklist",
            "done",
            1,
            None,
            None,
        ),
        (
            0,
            "List which documents need an apostille",
            "wip",
            1,
            None,
            Some(3),
        ),
        (
            0,
            "Ask the office about the current processing time",
            "todo",
            2,
            None,
            Some(12),
        ),
        (
            1,
            "Agree with Lena on a regular schedule",
            "wip",
            2,
            None,
            Some(6),
        ),
        (
            1,
            "Send Lena the list of practice books I have",
            "todo",
            1,
            Some(4),
            None,
        ),
        (
            2,
            "Fill in the online registration form",
            "todo",
            1,
            None,
            Some(2),
        ),
        (5, "Find the wall studs", "todo", 0, None, None),
        (
            7,
            "Set up the WireGuard peer on the home server",
            "wip",
            1,
            None,
            Some(1),
        ),
        (8, "Find the referral letter", "done", 0, Some(0), None),
        (
            8,
            "Call the clinic to confirm the X-ray appointment",
            "todo",
            2,
            Some(-2),
            None,
        ),
        (8, "Print the referral letter", "todo", 0, Some(0), None),
        (9, "Wisdom teeth consultation", "todo", 3, Some(3), None),
        (
            10,
            "Pick up the parcel, post office closes at 13:00",
            "todo",
            3,
            Some(0),
            None,
        ),
        (10, "Buy milk on the way home", "todo", 3, None, Some(0)),
        (
            10,
            "Send the residence permit to the bank",
            "todo",
            1,
            Some(26),
            None,
        ),
    ] {
        let due = due.map(|offset| today + TimeDelta::days(offset));
        let id = new_id(&mut tx, Kind::Step, json!({
            "text": text, "status": status, "environment_ids": [environments[env]], "due": due, "pinned": pin_age.is_some(),
        }), Some(&tasks[task].ticket)).await?;
        if let Some(age) = pin_age {
            sqlx::query("UPDATE steps SET pinned_at = ? WHERE id = ?")
                .bind(stamp(age))
                .bind(&id)
                .execute(&mut *tx)
                .await?;
        }
    }

    for (i, (name, parent, days, every, time, pinned)) in [
        (
            "Workout 20 min",
            &goals[3],
            vec![1, 3, 6],
            1,
            Some("09:00"),
            true,
        ),
        (
            "In bed by 23:30",
            &goals[3],
            (1..=7).collect::<Vec<_>>(),
            1,
            Some("23:30"),
            true,
        ),
        (
            "Learn new words with Anki",
            &parents[6],
            (1..=7).collect(),
            1,
            Some("13:00"),
            true,
        ),
        (
            "Lessons with the tutor",
            &parents[6],
            vec![2, 4],
            1,
            Some("17:30"),
            true,
        ),
        ("Date night, just us", &goals[4], vec![6], 2, None, true),
        ("Cook something new", &goals[5], vec![7], 1, None, false),
    ]
    .into_iter()
    .enumerate()
    {
        let anchor = monday(today);
        let body = json!({
            "name": name, "parent": parent.key, "weekdays": days, "every_n_weeks": every,
            "anchor_date": anchor, "time": time, "pinned": pinned,
        });
        let id = new_ticket(&mut tx, Kind::Routine, body).await?.ticket.id;
        sqlx::query("UPDATE tickets SET created_at = ? WHERE id = ?")
            .bind(stamp(42))
            .bind(&id)
            .execute(&mut *tx)
            .await?;
        let schedule = Schedule {
            weekdays: days.iter().fold(0, |mask, day| mask | (1 << (day - 1))),
            every_n_weeks: every,
            anchor_date: anchor,
        };
        for age in 0..35 {
            let day = today - Days::new(age);
            if !schedule.scheduled(day) || (age == 0 && i != 2) {
                continue;
            }
            let value = match (age + i as u64) % 13 {
                5 => "fail",
                7 | 9 => continue,
                _ => "success",
            };
            sqlx::query("INSERT INTO routine_ticks (id, ticket_id, date, value, ticked_at) VALUES (?, ?, ?, ?, ?)")
                .bind(crate::db::new_id()).bind(&id).bind(day).bind(value).bind(stamp(age as i64))
                .execute(&mut *tx).await?;
        }
    }
    for (owner, body) in [
        (
            &tasks[0],
            "Double-check the requirements when the office sends the appointment letter.",
        ),
        (
            &tasks[1],
            "Lena can do **Tuesdays or Thursdays** after work.",
        ),
        (
            &parents[0],
            "Use the official model test to get a baseline.",
        ),
    ] {
        insert(
            &mut tx,
            Kind::Comment,
            json!({ "body": body }),
            Some(&owner.ticket),
        )
        .await?;
    }
    for (item, labels) in [
        (&goals[0], &["paperwork"][..]),
        (&goals[3], &["health"]),
        (&parents[4], &["health"]),
        (&tasks[0], &["paperwork", "deep-work"]),
        (&tasks[2], &["paperwork", "quick-win"]),
        (&tasks[4], &["paperwork"]),
        (&tasks[5], &["quick-win"]),
        (&tasks[7], &["deep-work"]),
        (&tasks[8], &["health"]),
    ] {
        let labels = labels.iter().map(|label| label.to_string()).collect();
        replace_labels(&mut tx, &item.ticket.id, "labels", labels).await?;
    }
    // Goals scope everything under them; tasks add their own.
    for (item, space) in [
        (&goals[0], "paperwork"),
        (&goals[2], "homelab"),
        (&goals[3], "health"),
        (&tasks[7], "networking"),
        (&tasks[10], "household"),
    ] {
        replace_labels(&mut tx, &item.ticket.id, "spaces", vec![space.into()]).await?;
    }
    // Stored as links::create would: directed types from-to, relates_to smaller UUID first.
    for (link_type, from, to) in [
        ("blocks", &tasks[8], &tasks[9]),
        ("blocks", &parents[1], &tasks[0]),
        ("blocks", &tasks[4], &goals[0]),
        ("depends_on", &tasks[0], &parents[0]),
        ("depends_on", &tasks[3], &tasks[1]),
        ("relates_to", &parents[7], &tasks[5]),
        ("relates_to", &goals[1], &parents[7]),
        // Links can cross realms.
        ("relates_to", &goals[2], &goals[1]),
    ] {
        let (mut from, mut to) = (&from.ticket.id, &to.ticket.id);
        if link_type == "relates_to" && to < from {
            (from, to) = (to, from);
        }
        sqlx::query("INSERT INTO ticket_links (id, type, from_id, to_id) VALUES (?, ?, ?, ?)")
            .bind(crate::db::new_id())
            .bind(link_type)
            .bind(from)
            .bind(to)
            .execute(&mut *tx)
            .await?;
    }
    // Preparation before the exam.
    for children in [
        [&tasks[0], &parents[1], &parents[0]],
        [&parents[6], &tasks[3], &tasks[2]],
    ] {
        for (position, child) in children.into_iter().enumerate() {
            sqlx::query("UPDATE tickets SET position = ? WHERE id = ?")
                .bind(position as i64)
                .bind(&child.ticket.id)
                .execute(&mut *tx)
                .await?;
        }
    }
    tx.commit().await?;
    Ok(())
}
