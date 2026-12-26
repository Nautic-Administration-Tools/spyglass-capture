//! Dates as people say them, and the periods of the date filter.
use spyglass_core::naming::Stamp;

const DAY: i64 = 86_400_000;
const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum When {
    #[default]
    Any,
    Today,
    Week,
    Month,
    Year,
}

impl When {
    pub const ALL: [(Self, &'static str); 5] = [
        (Self::Any, "Any date"),
        (Self::Today, "Today"),
        (Self::Week, "Last 7 days"),
        (Self::Month, "Last 30 days"),
        (Self::Year, "Last 12 months"),
    ];

    /// The start of the period: always a midnight here, so that whole days are shown.
    pub fn start_ms(self, now_ms: i64, local_minutes: fn(i64) -> i32) -> Option<i64> {
        let days = match self {
            Self::Any => return None,
            Self::Today => 0,
            Self::Week => 6,
            Self::Month => 29,
            Self::Year => 364,
        };
        let there = |ms: i64| i64::from(local_minutes(ms)) * 60_000;
        let midnight = day(now_ms + there(now_ms)) - days;
        let guess = midnight * DAY - there(now_ms);
        // The clock may have changed since that day.
        Some(midnight * DAY - there(guess))
    }
}

fn day(local_ms: i64) -> i64 {
    local_ms.div_euclid(DAY)
}

/// "Today 10:14", "Yesterday 09:30" or "3 June 2026, 10:14".
pub fn text(time_ms: i64, now_ms: i64, local_minutes: fn(i64) -> i32) -> String {
    let local = |ms: i64| ms + i64::from(local_minutes(ms)) * 60_000;
    let stamp = Stamp::from_unix_ms(time_ms, local_minutes(time_ms));
    let clock = format!("{:02}:{:02}", stamp.hour, stamp.minute);
    match day(local(now_ms)) - day(local(time_ms)) {
        0 => format!("Today {clock}"),
        1 => format!("Yesterday {clock}"),
        _ => {
            let month = MONTHS[usize::from(stamp.month.clamp(1, 12)) - 1];
            format!("{} {month} {}, {clock}", stamp.day, stamp.year)
        }
    }
}

/// The local day, as a number that grows by one at each midnight.
pub fn day_of(time_ms: i64, local_minutes: fn(i64) -> i32) -> i64 {
    day(time_ms + i64::from(local_minutes(time_ms)) * 60_000)
}

/// "Today", "Yesterday" or "3 June 2026".
pub fn day_name(time_ms: i64, now_ms: i64, local_minutes: fn(i64) -> i32) -> String {
    match day_of(now_ms, local_minutes) - day_of(time_ms, local_minutes) {
        0 => "Today".into(),
        1 => "Yesterday".into(),
        _ => {
            let stamp = Stamp::from_unix_ms(time_ms, local_minutes(time_ms));
            format!("{} {}", stamp.day, month_name(time_ms, local_minutes))
        }
    }
}

/// "December 2026".
pub fn month_name(time_ms: i64, local_minutes: fn(i64) -> i32) -> String {
    let stamp = Stamp::from_unix_ms(time_ms, local_minutes(time_ms));
    let month = MONTHS[usize::from(stamp.month.clamp(1, 12)) - 1];
    format!("{month} {}", stamp.year)
}

pub fn file_size(bytes: u64) -> String {
    match bytes {
        0..1_000 => format!("{bytes} bytes"),
        1_000..1_000_000 => format!("{} KB", bytes.div_ceil(1_000)),
        _ => format!("{:.1} MB", bytes as f64 / 1_000_000.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 24 December 2026, 10:14 in a place one hour east of Greenwich.
    const NOW: i64 = 1_798_103_640_000;
    fn east(_: i64) -> i32 {
        60
    }

    #[test]
    fn dates_read_as_people_say_them() {
        assert_eq!(text(NOW, NOW, east), "Today 10:14");
        assert_eq!(text(NOW - 10 * 3_600_000, NOW, east), "Today 00:14");
        assert_eq!(text(NOW - 11 * 3_600_000, NOW, east), "Yesterday 23:14");
        assert_eq!(text(NOW - 3 * DAY, NOW, east), "21 December 2026, 10:14");
        assert_eq!(file_size(214_300), "215 KB");
        assert_eq!(file_size(3_080_000), "3.1 MB");
    }

    #[test]
    fn periods_start_at_midnight_here() {
        assert_eq!(When::Any.start_ms(NOW, east), None);
        let today = When::Today.start_ms(NOW, east).unwrap();
        assert_eq!(text(today, NOW, east), "Today 00:00");
        assert_eq!(text(today - 1, NOW, east), "Yesterday 23:59");
        let week = When::Week.start_ms(NOW, east).unwrap();
        assert_eq!(text(week, NOW, east), "18 December 2026, 00:00");
    }
}
