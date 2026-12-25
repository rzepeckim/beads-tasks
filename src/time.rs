//! Timestamps and durations, independent of the UI.

/// Seconds since the Unix epoch for an RFC 3339 timestamp.
pub fn parse(iso: &str) -> Option<i64> {
    let number = |range: std::ops::Range<usize>| iso.get(range)?.parse::<i64>().ok();
    let (year, month, day) = (number(0..4)?, number(5..7)?, number(8..10)?);
    let (hour, minute, second) = (number(11..13)?, number(14..16)?, number(17..19)?);

    // Days from the civil date, with the year starting in March.
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let day_of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    let days = era * 146_097 + day_of_era - 719_468;

    let zone = iso
        .get(19..)?
        .trim_start_matches(|c: char| c == '.' || c.is_ascii_digit());
    let offset = match zone.get(..1) {
        Some(sign @ ("+" | "-")) => {
            let hours: i64 = zone.get(1..3)?.parse().ok()?;
            let minutes: i64 = zone.get(4..6)?.parse().ok()?;
            let seconds = hours * 3600 + minutes * 60;
            if sign == "+" { seconds } else { -seconds }
        }
        _ => 0,
    };
    Some(days * 86_400 + hour * 3600 + minute * 60 + second - offset)
}

/// The UTC form `bd` writes.
pub fn format(seconds: i64) -> String {
    let (days, time) = (seconds.div_euclid(86_400), seconds.rem_euclid(86_400));
    // Inverse of the day count in `parse`.
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month + 2) / 5 + 1;
    let month = if month < 10 { month + 3 } else { month - 9 };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        time / 3600,
        time / 60 % 60,
        time % 60
    )
}

pub fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// The two largest units, e.g. `3 d 4 h`, `2 h 5 min`, `14 min`.
pub fn duration(seconds: i64) -> String {
    let minutes = seconds.max(0) / 60;
    let (days, hours, rest) = (minutes / 1440, minutes / 60 % 24, minutes % 60);
    match (days, hours) {
        (0, 0) if rest == 0 => "<1 min".into(),
        (0, 0) => format!("{rest} min"),
        (0, _) => format!("{hours} h {rest} min"),
        _ => format!("{days} d {hours} h"),
    }
}

/// How long ago something happened, in the largest unit only.
pub fn ago(seconds: i64) -> String {
    let minutes = seconds.max(0) / 60;
    match minutes {
        0 => "just now".into(),
        1..60 => format!("{minutes} min ago"),
        60..1440 => format!("{} h ago", minutes / 60),
        _ => format!("{} d ago", minutes / 1440),
    }
}

/// A length of work as people type it, in minutes: `45`, `90m`, `1.5h`, `2d`.
/// A day has eight hours, as in the list of estimates.
pub fn parse_work(text: &str) -> Option<i64> {
    let text = text.trim().to_lowercase();
    let split = text
        .find(|c: char| !c.is_ascii_digit() && c != '.')
        .unwrap_or(text.len());
    let (number, unit) = text.split_at(split);
    let minutes = match unit.trim() {
        "" | "m" | "min" => 1.0,
        "h" | "hour" | "hours" => 60.0,
        "d" | "day" | "days" => 480.0,
        _ => return None,
    } * number.parse::<f64>().ok()?;
    (1.0..1_000_000.0)
        .contains(&minutes)
        .then_some(minutes.round() as i64)
}

/// A day as people type it: the number of days from today, or a date as it is.
pub fn parse_day(text: &str) -> Option<String> {
    let text = text.trim().to_lowercase();
    match text.as_str() {
        "today" => return Some("0".into()),
        "tomorrow" => return Some("1".into()),
        _ => {}
    }
    // Only a date that exists survives the way there and back.
    let midnight = format!("{text}T00:00:00Z").to_uppercase();
    if parse(&midnight).is_some_and(|at| format(at) == midnight) {
        return Some(text);
    }
    let ahead = text.trim_start_matches('+');
    let split = ahead
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(ahead.len());
    let (number, unit) = ahead.split_at(split);
    let days = match unit.trim() {
        "" | "d" | "day" | "days" => 1,
        "w" | "week" | "weeks" => 7,
        _ => return None,
    } * number.parse::<i64>().ok()?;
    (days < 3660).then(|| days.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_utc_offsets_and_fractions() {
        assert_eq!(parse("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(parse("2024-02-29T12:30:05Z"), Some(1_709_209_805));
        assert_eq!(parse("2024-02-29T13:30:05.123+01:00"), Some(1_709_209_805));
        assert_eq!(parse(""), None);
    }

    #[test]
    fn format_is_the_inverse_of_parse() {
        for stamp in [
            "1970-01-01T00:00:00Z",
            "2024-02-29T12:30:05Z",
            "2026-12-31T23:59:59Z",
        ] {
            assert_eq!(format(parse(stamp).unwrap()), stamp);
        }
    }

    #[test]
    fn formats_durations() {
        assert_eq!(duration(20), "<1 min");
        assert_eq!(duration(14 * 60), "14 min");
        assert_eq!(duration(2 * 3600 + 5 * 60), "2 h 5 min");
        assert_eq!(duration(3 * 86_400 + 4 * 3600), "3 d 4 h");
    }

    #[test]
    fn reads_typed_work_and_days() {
        let work = ["45", "90m", "1.5h", "2d", "0", "h", "3x"].map(parse_work);
        assert_eq!(
            work,
            [Some(45), Some(90), Some(90), Some(960), None, None, None]
        );
        let day = |text| parse_day(text);
        assert_eq!(day("Tomorrow").as_deref(), Some("1"));
        assert_eq!(day("+3d").as_deref(), Some("3"));
        assert_eq!(day("2 weeks").as_deref(), Some("14"));
        assert_eq!(day("2027-02-28").as_deref(), Some("2027-02-28"));
        assert_eq!(day("2027-02-30"), None);
        assert_eq!(day("soon"), None);
    }

    #[test]
    fn past_moments_are_rounded_down() {
        // A clock slightly ahead of this one is not the future.
        assert_eq!(ago(-5), "just now");
        assert_eq!(ago(59 * 60 + 59), "59 min ago");
        assert_eq!(ago(3600), "1 h ago");
        assert_eq!(ago(47 * 3600), "1 d ago");
    }
}
