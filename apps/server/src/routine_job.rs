use std::time::Duration;

use chrono::{Local, NaiveDate, TimeDelta, TimeZone};
use sqlx::SqlitePool;

use crate::{
    db::{Result, Routine},
    logic::local_date,
};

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
        let routines: Vec<Routine> =
            sqlx::query_as("SELECT * FROM routines WHERE status = 'building'")
                .fetch_all(&mut *tx)
                .await?;
        for routine in routines {
            let first = last
                .succ_opt()
                .unwrap()
                .max(local_date(&routine.item.created_at));
            for date in first.iter_days().take_while(|date| *date <= yesterday) {
                if routine.schedule.scheduled(date) {
                    sqlx::query(
                        "INSERT INTO routine_ticks (routine_id, date, value, manual)
                         VALUES (?, ?, 'fail', 0) ON CONFLICT (routine_id, date) DO NOTHING",
                    )
                    .bind(routine.item.id)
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
    use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};

    #[tokio::test]
    async fn job_initializes_and_catches_up_only_eligible_days() {
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(SqliteConnectOptions::new().in_memory(true))
            .await
            .unwrap();
        sqlx::migrate!().run(&pool).await.unwrap();
        for sql in [
            "INSERT INTO goals (id, name) VALUES (1, 'Goal')",
            "INSERT INTO routines (id, name, parent_goal_id, status, weekdays, created_at) VALUES
                (1, 'Scheduled', 1, 'building', 3, '2026-12-01T12:00:00Z'),
                (2, 'Unscheduled', 1, 'building', 4, '2026-12-01T12:00:00Z'),
                (3, 'Checked', 1, 'building', 1, '2026-12-01T12:00:00Z'),
                (4, 'Paused', 1, 'paused', 127, '2026-12-01T12:00:00Z'),
                (5, 'Created later', 1, 'building', 127, '2026-12-10T12:00:00Z')",
            "INSERT INTO routine_ticks (routine_id, date, value, manual)
                VALUES (3, '2026-12-07', 'success', 1)",
        ] {
            sqlx::query(sql).execute(&pool).await.unwrap();
        }

        let date = |day| NaiveDate::from_ymd_opt(2026, 12, day).unwrap();
        process_ended_days(&pool, date(7)).await.unwrap();
        process_ended_days(&pool, date(9)).await.unwrap();
        process_ended_days(&pool, date(9)).await.unwrap();
        let ticks: Vec<(i64, NaiveDate, String, bool)> = sqlx::query_as(
            "SELECT routine_id, date, value, manual FROM routine_ticks ORDER BY routine_id, date",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
        assert_eq!(
            ticks,
            [
                (1, date(7), "fail".into(), false),
                (1, date(8), "fail".into(), false),
                (3, date(7), "success".into(), true),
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
