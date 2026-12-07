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
    pub manual: bool,
    pub ticked_at: Option<String>,
}

pub struct Calendar<'a> {
    pub schedule: Schedule,
    pub created: NaiveDate,
    pub building: bool,
    pub today: NaiveDate,
    pub ticks: Option<&'a BTreeMap<NaiveDate, DayTick>>,
}

impl Calendar<'_> {
    pub fn day(&self, date: NaiveDate) -> DayTick {
        if let Some(tick) = self.ticks.and_then(|ticks| ticks.get(&date)) {
            return tick.clone();
        }
        let value = if date > self.today {
            "future"
        } else if !self.schedule.scheduled(date) || date < self.created || !self.building {
            "skipped"
        } else if date < self.today {
            "missed"
        } else {
            "pending"
        };
        DayTick {
            date,
            value: value.into(),
            manual: false,
            ticked_at: None,
        }
    }

    pub fn streak(&self) -> usize {
        let start = match self.day(self.today).value.as_str() {
            "pending" => self.today.pred_opt(),
            _ => Some(self.today),
        };
        let earliest = self
            .ticks
            .and_then(|ticks| ticks.first_key_value())
            .map_or(self.created, |(&date, _)| self.created.min(date));

        let mut count = 0;
        let mut current = start;
        while let Some(date) = current.filter(|date| *date >= earliest) {
            match self.day(date).value.as_str() {
                "check" => count += 1,
                "failed" | "missed" => break,
                _ => {}
            }
            current = date.pred_opt();
        }
        count
    }

    pub fn week(&self) -> Vec<DayTick> {
        self.days(monday(self.today), 7)
    }

    pub fn five_weeks(&self) -> Vec<DayTick> {
        self.days(monday(self.today) - Days::new(28), 35)
    }

    fn days(&self, start: NaiveDate, len: u64) -> Vec<DayTick> {
        (0..len)
            .map(|offset| self.day(start + Days::new(offset)))
            .collect()
    }
}

#[derive(Default, Serialize)]
pub struct Progress {
    pub done: usize,
    pub total: usize,
}

pub fn success(days: &[DayTick]) -> (Progress, Option<f64>) {
    let progress = Progress {
        done: days.iter().filter(|tick| tick.value == "check").count(),
        total: days
            .iter()
            .filter(|tick| matches!(tick.value.as_str(), "check" | "failed" | "missed"))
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
            created: date(2),
            building: true,
            today: date(7),
            ticks: None,
        }
    }

    fn tick(day: u32, value: &str) -> DayTick {
        DayTick {
            date: date(day),
            value: value.into(),
            manual: true,
            ticked_at: Some("2026-12-07T08:00:00Z".into()),
        }
    }

    #[test]
    fn effective_tick_precedence() {
        let ticks = BTreeMap::from([(date(1), tick(1, "failed"))]);
        let mut routine = calendar();
        routine.ticks = Some(&ticks);
        assert!(routine.day(date(1)).manual);
        assert_eq!(routine.day(date(1)).value, "failed");
        assert_eq!(routine.day(date(2)).value, "missed");
        assert_eq!(routine.day(date(3)).value, "skipped");
        assert_eq!(routine.day(date(7)).value, "pending");
        assert_eq!(routine.day(date(8)).value, "future");
        routine.building = false;
        assert_eq!(routine.day(date(7)).value, "skipped");
        routine.created = date(3);
        routine.building = true;
        assert_eq!(routine.day(date(2)).value, "skipped");
    }

    #[test]
    fn streak_skips_unscheduled_days_and_stops_at_miss() {
        let ticks = BTreeMap::from([(date(4), tick(4, "check")), (date(1), tick(1, "check"))]);
        let mut routine = calendar();
        routine.ticks = Some(&ticks);
        assert_eq!(routine.streak(), 1);
    }

    #[test]
    fn success_counts_misses_and_failures_in_calendar_window() {
        let ticks = BTreeMap::from([(date(4), tick(4, "check")), (date(3), tick(3, "failed"))]);
        let mut routine = calendar();
        routine.ticks = Some(&ticks);
        let days = routine.five_weeks();
        assert_eq!(days.len(), 35);
        assert_eq!(days[0].date, date(7) - Days::new(28));
        assert_eq!(days[34].date, date(13));
        let (progress, rate) = success(&days);
        assert_eq!(
            (progress.done, progress.total, rate),
            (1, 3, Some(1.0 / 3.0))
        );
        assert_eq!(success(&[]).1, None);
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
