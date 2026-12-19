//! The month of a date as tags write it: `2004`, `2004-06` or `2004-06-05`, perhaps with a time or
//! other text after it.

/// A date around its month: `2004-06-05` is `2004`, `06` and `-05`.
struct Parts<'a> {
    year: &'a str,
    /// One or two digits, or empty when the year is all there is.
    month: &'a str,
    /// What follows the month, whatever it is.
    rest: &'a str,
}

/// Find the month of a date, or the place for one after a year. Other text has neither, such as
/// `May 2004`, and neither has a range of years.
fn split(date: &str) -> Option<Parts<'_>> {
    let digits = |text: &str| text.bytes().take_while(u8::is_ascii_digit).count();
    if digits(date) != 4 {
        return None;
    }
    let (year, rest) = date.split_at(4);
    if rest.is_empty() {
        return Some(Parts {
            year,
            month: "",
            rest,
        });
    }
    let rest = rest.strip_prefix('-')?;
    let length = digits(rest);
    let (month, rest) = rest.split_at(length);
    matches!(length, 1 | 2).then_some(Parts { year, month, rest })
}

/// The month in a date as it is written there, empty for a year alone. `None` if the text has no
/// place for a month.
#[must_use]
pub fn month(date: &str) -> Option<&str> {
    split(date).map(|parts| parts.month)
}

/// Put another month into a date, or remove it, and keep everything else in it.
///
/// # Errors
/// Returns why the date cannot have this month, as a sentence.
pub fn with_month(date: &str, month: &str) -> Result<String, &'static str> {
    let Parts { year, rest, .. } =
        split(date).ok_or("The date has to start with a year, such as 2004, to have a month.")?;
    let month = month.trim();
    if month.is_empty() {
        return if rest.is_empty() {
            Ok(year.to_owned())
        } else {
            Err("A date with a day needs its month. Change the whole date to remove them.")
        };
    }
    if month.len() > 2 || !month.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err("Enter the month as a number from 1 to 12.");
    }
    Ok(format!("{year}-{month:0>2}{rest}"))
}

/// Whether a text is a year, a year and month, or a whole date, with nothing else in it.
pub(super) fn is_complete(date: &str) -> bool {
    let lengths = date.split('-').map(str::len);
    let digits = |byte: u8| byte == b'-' || byte.is_ascii_digit();
    matches!(date.len(), 4 | 7 | 10)
        && lengths.eq([4, 2, 2].into_iter().take(date.len() / 3))
        && date.bytes().all(digits)
}

/// Why no calendar has a date, if it is written as one. Other text is left alone.
pub(super) fn error(date: &str) -> Option<&'static str> {
    let Parts { year, month, rest } = split(date)?;
    if month.is_empty() {
        return None;
    }
    let days = match month.parse().ok()? {
        4 | 6 | 9 | 11 => 30,
        2 if leap(year.parse().ok()?) => 29,
        2 => 28,
        1..=12 => 31,
        _ => return Some("The month has to be from 01 to 12"),
    };
    let day = rest.strip_prefix('-')?;
    let digits = day.bytes().take_while(u8::is_ascii_digit).count();
    if digits > 2 {
        return None;
    }
    let day: u8 = day[..digits].parse().ok()?;
    (!(1..=days).contains(&day)).then_some("The month does not have this day")
}

const fn leap(year: u16) -> bool {
    year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_month_where_a_date_has_one() {
        for (date, expected) in [
            ("2004", Some("")),
            ("2004-06", Some("06")),
            ("2004-6-5", Some("6")),
            ("2004-06-05", Some("06")),
            ("2004-06-05T07:00:00Z", Some("06")),
            ("2004-06 (reissue)", Some("06")),
            ("", None),
            ("May 2004", None),
            ("2004 reissue", None),
            ("20040605", None),
            ("2004-2005", None),
            ("2004-", None),
            ("2004-xx-05", None),
            ("2004; 2005", None),
        ] {
            assert_eq!(month(date), expected, "{date}");
        }
    }

    #[test]
    fn another_month_keeps_the_rest() {
        for (date, month, expected) in [
            ("2004-06-05", "09", "2004-09-05"),
            ("2004-06-05", " 9 ", "2004-09-05"),
            ("2004-06", "12", "2004-12"),
            ("2004", "9", "2004-09"),
            ("2004-06", "", "2004"),
            ("2004", "", "2004"),
            ("2004-6-5", "7", "2004-07-5"),
            ("2004-06-05T07:00:00Z", "7", "2004-07-05T07:00:00Z"),
            ("2004-06 (reissue)", "7", "2004-07 (reissue)"),
            // Impossible dates are kept for the user to see and correct.
            ("2004-01-31", "2", "2004-02-31"),
            ("2004-01-31", "13", "2004-13-31"),
        ] {
            assert_eq!(with_month(date, month).as_deref(), Ok(expected), "{date}");
        }
        for (date, month) in [
            ("2004-06-05", ""),
            ("2004-06 (reissue)", ""),
            ("2004-06", "June"),
            ("2004-06", "07-05"),
            ("2004-06", "2005"),
            ("2004-06", "٧"),
            ("", "6"),
            ("May 2004", "6"),
        ] {
            assert!(with_month(date, month).is_err(), "{date} with {month}");
        }
    }

    #[test]
    fn names_dates_no_calendar_has() {
        for date in [
            "2004-02-29",
            "2000-02-29",
            "2004-12-31",
            "2004-4-30",
            "2004-06-05T07:00:00Z",
            "2004",
            "2004-06",
            "2004-06-xx",
            "1999-2001",
            "May 2004",
            "2004-06-051",
            "",
        ] {
            assert_eq!(error(date), None, "{date}");
        }
        for date in ["2004-13", "2004-00", "2004-00-00", "2004-99-05"] {
            assert_eq!(error(date), Some("The month has to be from 01 to 12"));
        }
        for date in [
            "2004-02-31",
            "2005-02-29",
            "1900-02-29",
            "2004-04-31",
            "2004-06-00",
            "2004-01-32T07:00:00Z",
        ] {
            assert_eq!(error(date), Some("The month does not have this day"));
        }
    }
}
