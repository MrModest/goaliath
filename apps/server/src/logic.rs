use std::collections::BTreeMap;

use chrono::{Datelike, Days, Local, NaiveDate};
use serde::Serialize;

#[derive(Clone, Copy, sqlx::FromRow, Serialize)]
pub struct Schedule {
    #[serde(serialize_with = "serialize_weekdays")]
    pub weekdays: i64,
    pub every_n_weeks: i64,
    pub anchor_date: NaiveDate,
}

fn serialize_weekdays<S: serde::Serializer>(mask: &i64, serializer: S) -> Result<S::Ok, S::Error> {
    (1..=7)
        .filter(|day| mask & (1 << (day - 1)) != 0)
        .collect::<Vec<_>>()
        .serialize(serializer)
}

pub fn monday(date: NaiveDate) -> NaiveDate {
    date - Days::new(date.weekday().num_days_from_monday().into())
}

impl Schedule {
    pub fn scheduled(self, date: NaiveDate) -> bool {
        let weeks = (monday(date) - monday(self.anchor_date)).num_weeks();
        self.weekdays & (1 << date.weekday().num_days_from_monday()) != 0
            && weeks.rem_euclid(self.every_n_weeks) == 0
    }

    pub fn text(self) -> String {
        if self.weekdays == 0 {
            return "not scheduled".into();
        }
        if self.weekdays == 127 && self.every_n_weeks == 1 {
            return "every day".into();
        }
        let days = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"]
            .into_iter()
            .enumerate()
            .filter(|(i, _)| self.weekdays & (1 << i) != 0)
            .map(|(_, day)| day)
            .collect::<Vec<_>>()
            .join(", ");
        match self.every_n_weeks {
            1 => days,
            2 => format!("every other {days}"),
            n => format!("every {n} weeks on {days}"),
        }
    }
}

pub fn today() -> NaiveDate {
    Local::now().date_naive()
}

pub fn local_date(timestamp: &str) -> NaiveDate {
    chrono::DateTime::parse_from_rfc3339(timestamp)
        .expect("database timestamps are RFC3339")
        .with_timezone(&Local)
        .date_naive()
}

#[derive(sqlx::FromRow, Serialize, Clone)]
pub struct DayTick {
    pub date: NaiveDate,
    pub value: String,
    pub ticked_at: Option<String>,
}

pub struct Calendar<'a> {
    pub schedule: Schedule,
    pub today: NaiveDate,
    pub ticks: Option<&'a BTreeMap<NaiveDate, DayTick>>,
}

impl Calendar<'_> {
    pub fn day(&self, date: NaiveDate) -> DayTick {
        let value = if date > self.today {
            "future"
        } else if let Some(tick) = self.ticks.and_then(|ticks| ticks.get(&date)) {
            return tick.clone();
        } else if date == self.today && self.schedule.scheduled(date) {
            "pending"
        } else {
            "skip"
        };
        DayTick {
            date,
            value: value.into(),
            ticked_at: None,
        }
    }

    pub fn streak(&self) -> usize {
        self.ticks.map_or(0, |ticks| {
            ticks
                .range(..=self.today)
                .rev()
                .take_while(|(_, tick)| tick.value == "success")
                .count()
        })
    }

    pub fn week(&self) -> Vec<DayTick> {
        self.days(monday(self.today), 7)
    }

    pub fn five_weeks(&self) -> Vec<DayTick> {
        self.days(monday(self.today) - Days::new(28), 35)
    }

    /// Stored ticks from `start` through today: no skips, no pending, no future dates.
    fn days(&self, start: NaiveDate, len: u64) -> Vec<DayTick> {
        let end = self.today.min(start + Days::new(len - 1));
        self.ticks
            .into_iter()
            .flat_map(|ticks| ticks.range(start..=end).map(|(_, tick)| tick.clone()))
            .collect()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct Progress {
    pub done: usize,
    pub total: usize,
}

pub fn success(days: &[DayTick]) -> (Progress, Option<f64>) {
    let progress = Progress {
        done: days.iter().filter(|tick| tick.value == "success").count(),
        total: days
            .iter()
            .filter(|tick| matches!(tick.value.as_str(), "success" | "fail"))
            .count(),
    };
    let rate = (progress.total != 0).then(|| progress.done as f64 / progress.total as f64);
    (progress, rate)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, day).unwrap()
    }

    fn calendar() -> Calendar<'static> {
        Calendar {
            schedule: Schedule {
                weekdays: 0b0010101,
                every_n_weeks: 1,
                anchor_date: date(7),
            },
            today: date(7),
            ticks: None,
        }
    }

    fn tick(day: u32, value: &str) -> DayTick {
        DayTick {
            date: date(day),
            value: value.into(),
            ticked_at: Some("2026-12-07T08:00:00Z".into()),
        }
    }

    #[test]
    fn history_is_sparse_and_independent_of_schedule() {
        let ticks = BTreeMap::from([
            (date(1), tick(1, "success")),
            (date(2), tick(2, "fail")),
            (date(4), tick(4, "success")),
            (date(8), tick(8, "fail")),
        ]);
        let mut routine = calendar();
        routine.ticks = Some(&ticks);
        let listed = |days: Vec<DayTick>| {
            days.into_iter()
                .map(|day| (day.date, day.value))
                .collect::<Vec<_>>()
        };

        assert_eq!(routine.day(date(3)).value, "skip");
        assert_eq!(routine.day(date(8)).value, "future");
        assert_eq!(routine.day(date(7)).value, "pending");
        assert!(routine.week().is_empty());
        let history = [
            (date(1), "success".into()),
            (date(2), "fail".into()),
            (date(4), "success".into()),
        ];
        let before = routine.five_weeks();
        assert_eq!(listed(before[..3].to_vec()), history);
        assert_eq!(before.len(), 3);
        let (progress, rate) = success(&before);
        assert_eq!(
            (progress.done, progress.total, rate),
            (2, 3, Some(2.0 / 3.0))
        );
        assert_eq!(success(&[]).1, None);
        assert_eq!(routine.streak(), 1);

        routine.schedule.weekdays = 0;
        routine.schedule.every_n_weeks = 2;
        assert_eq!(listed(routine.five_weeks()), history);
        assert!(routine.week().is_empty());
        assert_eq!(routine.streak(), 1);

        let mut ticks = ticks.clone();
        ticks.insert(date(7), tick(7, "success"));
        routine.ticks = Some(&ticks);
        assert_eq!(listed(routine.week()), [(date(7), "success".into())]);
        assert_eq!(routine.five_weeks().len(), 4);
        assert_eq!(routine.streak(), 2);
    }

    #[test]
    fn schedule_text_and_weeks_before_anchor() {
        let mut schedule = Schedule {
            weekdays: 32,
            every_n_weeks: 2,
            anchor_date: date(18),
        };
        assert_eq!(schedule.text(), "every other Sat");
        assert!(schedule.scheduled(date(5)));
        assert!(!schedule.scheduled(date(12)));
        schedule.every_n_weeks = 3;
        assert_eq!(schedule.text(), "every 3 weeks on Sat");
        schedule.weekdays = 0;
        assert_eq!(schedule.text(), "not scheduled");
        schedule.weekdays = 127;
        schedule.every_n_weeks = 1;
        assert_eq!(schedule.text(), "every day");
    }
}
