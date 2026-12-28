use std::time::Duration;

use chrono::{Local, NaiveDate, TimeDelta, TimeZone};
use sqlx::SqlitePool;

use crate::{
    db::{Result, new_id},
    logic::{Schedule, local_date},
};

#[derive(sqlx::FromRow)]
struct Building {
    id: String,
    created_at: String,
    #[sqlx(flatten)]
    schedule: Schedule,
}

pub async fn process_ended_days(pool: &SqlitePool, today: NaiveDate) -> Result<()> {
    let yesterday = today.pred_opt().unwrap();
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    let last_processed: Option<NaiveDate> =
        sqlx::query_scalar("SELECT value FROM meta WHERE key = 'routine_last_processed'")
            .fetch_optional(&mut *tx)
            .await?;

    if let Some(last) = last_processed {
        if last >= yesterday {
            return Ok(());
        }
        let routines: Vec<Building> = sqlx::query_as(
            "SELECT t.id, t.created_at, s.weekdays, s.every_n_weeks, s.anchor_date
             FROM tickets t JOIN routine_schedules s ON s.ticket_id = t.id
             WHERE t.type = 'routine' AND t.status = 'building'",
        )
        .fetch_all(&mut *tx)
        .await?;
        for routine in routines {
            let first = last
                .succ_opt()
                .unwrap()
                .max(local_date(&routine.created_at));
            for date in first.iter_days().take_while(|date| *date <= yesterday) {
                if routine.schedule.scheduled(date) {
                    sqlx::query(
                        "INSERT INTO routine_ticks (id, ticket_id, date, value)
                         VALUES (?, ?, ?, 'fail') ON CONFLICT (ticket_id, date) DO NOTHING",
                    )
                    .bind(new_id())
                    .bind(&routine.id)
                    .bind(date)
                    .execute(&mut *tx)
                    .await?;
                }
            }
        }
    }

    sqlx::query(
        "INSERT INTO meta (key, value) VALUES ('routine_last_processed', ?)
         ON CONFLICT (key) DO UPDATE SET value = excluded.value",
    )
    .bind(yesterday)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

pub async fn run(pool: SqlitePool) {
    loop {
        let today = Local::now().date_naive();
        if let Err(error) = process_ended_days(&pool, today).await {
            eprintln!("Routine end-of-day job failed: {}", error.1);
            tokio::time::sleep(Duration::from_secs(60)).await;
            continue;
        }

        let mut local_time = today.succ_opt().unwrap().and_hms_opt(0, 0, 0).unwrap();
        // Some time zones advance their clocks at midnight.
        let wake = loop {
            if let Some(wake) = Local.from_local_datetime(&local_time).earliest() {
                break wake;
            }
            local_time += TimeDelta::minutes(1);
        };
        tokio::time::sleep((wake - Local::now()).to_std().unwrap_or_default()).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Kind;
    use serde_json::json;
    use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};

    #[tokio::test]
    async fn job_initializes_and_catches_up_only_eligible_days() {
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(SqliteConnectOptions::new().in_memory(true))
            .await
            .unwrap();
        crate::db::migrate(&pool).await.unwrap();
        let goal = crate::writes::create(
            &pool,
            Kind::Goal,
            json!({ "name": "Goal", "realm": "LIFE" }),
        )
        .await
        .unwrap();
        for (name, status, weekdays) in [
            ("Scheduled", "building", json!([1, 2])),
            ("Unscheduled", "building", json!([3])),
            ("Checked", "building", json!([1])),
            ("Paused", "paused", json!([1, 2, 3, 4, 5, 6, 7])),
            ("Created later", "building", json!([1, 2, 3, 4, 5, 6, 7])),
        ] {
            let routine = crate::writes::create(
                &pool,
                Kind::Routine,
                json!({ "name": name, "parent": goal["key"], "status": status, "weekdays": weekdays }),
            )
            .await
            .unwrap();
            let created = if name == "Created later" {
                "2026-12-10T12:00:00Z"
            } else {
                "2026-12-01T12:00:00Z"
            };
            sqlx::query("UPDATE tickets SET created_at = ? WHERE number = ?")
                .bind(created)
                .bind(
                    crate::db::parse_key(routine["key"].as_str().unwrap())
                        .unwrap()
                        .1,
                )
                .execute(&pool)
                .await
                .unwrap();
        }
        sqlx::query(
            "INSERT INTO routine_ticks (id, ticket_id, date, value)
             SELECT ?, id, '2026-12-07', 'success' FROM tickets WHERE name = 'Checked'",
        )
        .bind(new_id())
        .execute(&pool)
        .await
        .unwrap();

        let date = |day| NaiveDate::from_ymd_opt(2026, 12, day).unwrap();
        process_ended_days(&pool, date(7)).await.unwrap();
        process_ended_days(&pool, date(9)).await.unwrap();
        process_ended_days(&pool, date(9)).await.unwrap();
        let ticks: Vec<(String, NaiveDate, String)> = sqlx::query_as(
            "SELECT t.name, k.date, k.value FROM routine_ticks k JOIN tickets t ON t.id = k.ticket_id
             ORDER BY t.number, k.date",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
        assert_eq!(
            ticks,
            [
                ("Scheduled".into(), date(7), "fail".into()),
                ("Scheduled".into(), date(8), "fail".into()),
                ("Checked".into(), date(7), "success".into()),
            ]
        );
        let last: NaiveDate =
            sqlx::query_scalar("SELECT value FROM meta WHERE key = 'routine_last_processed'")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(last, date(8));
    }
}
