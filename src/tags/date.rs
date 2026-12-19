//! Dates as tags write them: `2004`, `2004-06` or `2004-06-05`, perhaps with a time or other text
//! after it. A part that is not known while a later one is has an `X` for each digit, as in
//! ISO 8601-2: `XXXX-05` is May of an unknown year.

/// A part of a date.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DatePart {
    /// The year, with four digits.
    Year,
    /// The month as a number.
    Month,
    /// The day of the month.
    Day,
}

impl DatePart {
    /// Every part, in the order dates have them.
    pub const ALL: [Self; 3] = [Self::Year, Self::Month, Self::Day];

    /// The function that finds the part in a date as it is written there. It returns an empty text
    /// for a part that is not known, and `None` if the date has no place for it.
    #[must_use]
    pub fn read(self) -> fn(&str) -> Option<&str> {
        match self {
            Self::Year => |date| read(date, Self::Year),
            Self::Month => |date| read(date, Self::Month),
            Self::Day => |date| read(date, Self::Day),
        }
    }

    /// The function that puts another part into a date, or removes it, and keeps everything else
    /// in it. It returns why the date cannot have this part as an error, as a sentence.
    #[must_use]
    pub fn write(self) -> fn(&str, &str) -> Result<String, &'static str> {
        match self {
            Self::Year => |date, year| write(date, Self::Year, year),
            Self::Month => |date, month| write(date, Self::Month, month),
            Self::Day => |date, day| write(date, Self::Day, day),
        }
    }

    /// What the part is when it is not known.
    const fn unknown(self) -> &'static str {
        match self {
            Self::Year => "XXXX",
            Self::Month | Self::Day => "XX",
        }
    }

    /// The length of the part at the start of a text, if there is one.
    fn length(self, text: &str) -> Option<usize> {
        let digits = text.bytes().take_while(u8::is_ascii_digit).count();
        let complete = match self {
            Self::Year => digits == 4,
            Self::Month | Self::Day => matches!(digits, 1 | 2),
        };
        let unknown = self.unknown();
        let placeholder = text.starts_with(unknown).then_some(unknown.len());
        complete.then_some(digits).or(placeholder)
    }

    /// Check a part that a user has entered, and write it with all its digits.
    fn entered(self, text: &str) -> Result<String, &'static str> {
        let digits = text.bytes().all(|byte| byte.is_ascii_digit());
        match self {
            _ if text.is_empty() => Ok(String::new()),
            Self::Year if digits && text.len() == 4 => Ok(text.to_owned()),
            Self::Year => Err("Enter the year with four digits, such as 2004."),
            Self::Month | Self::Day if digits && text.len() <= 2 => Ok(format!("{text:0>2}")),
            Self::Month => Err("Enter the month as a number from 1 to 12."),
            Self::Day => Err("Enter the day as a number from 1 to 31."),
        }
    }
}

/// A date divided into its parts: `2004-XX-05T07:00` is `2004`, `XX`, `05` and `T07:00`.
struct Parts<'a> {
    /// The parts that are written, from the year on.
    written: Vec<&'a str>,
    /// What follows them, whatever it is.
    rest: &'a str,
}

impl<'a> Parts<'a> {
    /// Find the parts. An empty text is a date without any. Other text has none, such as
    /// `May 2004`, and neither has a range of years.
    fn of(date: &'a str) -> Option<Self> {
        let mut parts = Self {
            written: Vec::new(),
            rest: date,
        };
        for part in DatePart::ALL {
            let text = match part {
                DatePart::Year => Some(parts.rest),
                DatePart::Month | DatePart::Day => parts.rest.strip_prefix('-'),
            };
            let Some((text, length)) = text.and_then(|text| Some((text, part.length(text)?)))
            else {
                break;
            };
            let (part, rest) = text.split_at(length);
            parts.written.push(part);
            parts.rest = rest;
        }
        // Only a month shows that other text does not belong to the year.
        (parts.written.len() > 1 || parts.rest.is_empty()).then_some(parts)
    }

    /// A part as it is written, empty if it is not known.
    fn known(&self, part: DatePart) -> &'a str {
        let written = self.written.get(part as usize).copied();
        written.filter(|text| *text != part.unknown()).unwrap_or("")
    }

    /// Whether there is a place for a part: it is written, or can follow.
    fn has_place(&self, part: DatePart) -> bool {
        (part as usize) < self.written.len() || !self.rest.starts_with('-')
    }
}

fn read(date: &str, part: DatePart) -> Option<&str> {
    let parts = Parts::of(date).filter(|parts| parts.has_place(part))?;
    Some(parts.known(part))
}

fn write(date: &str, part: DatePart, text: &str) -> Result<String, &'static str> {
    let parts = Parts::of(date)
        .filter(|parts| parts.has_place(part))
        .ok_or("This date is not written like 2004-06-05. Change the whole date instead.")?;
    let entered = part.entered(text.trim())?;
    let known = DatePart::ALL.map(|other| {
        if other == part {
            &entered
        } else {
            parts.known(other)
        }
    });
    let count = known.iter().rposition(|part| !part.is_empty());
    let count = count.map_or(0, |last| last + 1);
    if count < parts.written.len() && !parts.rest.is_empty() {
        return Err("Other text follows in this date. Change the whole date to remove both.");
    }
    let known = DatePart::ALL.into_iter().zip(known).take(count);
    let known = known.map(|(part, text)| match text {
        "" => part.unknown(),
        text => text,
    });
    Ok(known.collect::<Vec<_>>().join("-") + parts.rest)
}

/// Whether a date has a placeholder for a part that is not known.
pub(super) fn has_unknown(date: &str) -> bool {
    let parts = Parts::of(date).map(|parts| parts.written);
    parts.is_some_and(|parts| parts.iter().any(|part| part.starts_with('X')))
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
    let parts = Parts::of(date)?;
    let [year, month, day] = DatePart::ALL.map(|part| parts.known(part).parse::<u16>().ok());
    let days = match month {
        Some(4 | 6 | 9 | 11) => 30,
        Some(2) if year.is_none_or(leap) => 29,
        Some(2) => 28,
        None | Some(1..=12) => 31,
        Some(_) => return Some("The month has to be from 01 to 12"),
    };
    let day = day?;
    (!(1..=days).contains(&day)).then_some("The month does not have this day")
}

const fn leap(year: u16) -> bool {
    year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400))
}

#[cfg(test)]
mod tests {
    use super::{DatePart::*, *};

    #[test]
    fn finds_the_parts_where_a_date_has_them() {
        let all = |year, month, day| [Some(year), Some(month), Some(day)];
        for (date, expected) in [
            ("", all("", "", "")),
            ("2004", all("2004", "", "")),
            ("2004-06", all("2004", "06", "")),
            ("2004-6-5", all("2004", "6", "5")),
            ("2004-06-05", all("2004", "06", "05")),
            ("2004-06-05T07:00:00Z", all("2004", "06", "05")),
            ("2004-06 (reissue)", all("2004", "06", "")),
            ("2004-06; 2005", all("2004", "06", "")),
            ("XXXX-05", all("", "05", "")),
            ("XXXX-XX-17", all("", "", "17")),
            ("2004-XX-17", all("2004", "", "17")),
            ("2004-XX", all("2004", "", "")),
            ("XXXX", all("", "", "")),
            ("2004-06-xx", [Some("2004"), Some("06"), None]),
            ("2004-06-051", [Some("2004"), Some("06"), None]),
            ("May 2004", [None; 3]),
            ("2004 reissue", [None; 3]),
            ("20040605", [None; 3]),
            ("2004-2005", [None; 3]),
            ("2004-", [None; 3]),
            ("2004-xx-05", [None; 3]),
            ("200X-05", [None; 3]),
            ("2004; 2005", [None; 3]),
        ] {
            assert_eq!(
                DatePart::ALL.map(|part| part.read()(date)),
                expected,
                "{date}"
            );
        }
    }

    #[test]
    fn another_part_keeps_the_rest() {
        for (date, part, text, expected) in [
            ("2004-06-05", Month, "09", "2004-09-05"),
            ("2004-06-05", Month, " 9 ", "2004-09-05"),
            ("2004-06-05", Year, "1999", "1999-06-05"),
            ("2004-06-05", Day, "7", "2004-06-07"),
            ("2004-06", Month, "12", "2004-12"),
            ("2004", Month, "9", "2004-09"),
            ("2004-06", Month, "", "2004"),
            ("2004", Month, "", "2004"),
            ("2004-6-5", Month, "7", "2004-07-5"),
            ("2004-06-05T07:00:00Z", Month, "7", "2004-07-05T07:00:00Z"),
            ("2004-06 (reissue)", Month, "7", "2004-07 (reissue)"),
            ("2004-06 (reissue)", Day, "7", "2004-06-07 (reissue)"),
            ("2004-06-xx", Year, "2005", "2005-06-xx"),
            // Impossible dates are kept for the user to see and correct.
            ("2004-01-31", Month, "2", "2004-02-31"),
            ("2004-01-31", Month, "13", "2004-13-31"),
            // A part can be missing before another one.
            ("", Month, "5", "XXXX-05"),
            ("", Day, "17", "XXXX-XX-17"),
            ("XXXX-XX-17", Month, "5", "XXXX-05-17"),
            ("XXXX-05-17", Year, "2004", "2004-05-17"),
            ("2004-06-05", Year, "", "XXXX-06-05"),
            ("2004-06-05", Month, "", "2004-XX-05"),
            ("2004-XX-05T07:00", Month, "6", "2004-06-05T07:00"),
            ("2004-XX-05", Day, "", "2004"),
            ("XXXX-05", Month, "", ""),
            ("2004", Year, "", ""),
            ("2004-XX", Year, "2005", "2005"),
        ] {
            let result = part.write()(date, text);
            assert_eq!(result.as_deref(), Ok(expected), "{date}: {part:?} {text}");
        }
        for (date, part, text) in [
            ("2004-06 (reissue)", Month, ""),
            ("2004-06-05T07:00:00Z", Day, ""),
            ("2004-06-xx", Day, "5"),
            ("2004-06", Month, "June"),
            ("2004-06", Month, "07-05"),
            ("2004-06", Month, "2005"),
            ("2004-06", Month, "٧"),
            ("2004-06", Year, "99"),
            ("2004-06", Year, "XXXX"),
            ("2004-06", Day, "105"),
            ("May 2004", Month, "6"),
            ("2004 reissue", Year, "2005"),
        ] {
            let result = part.write()(date, text);
            assert!(result.is_err(), "{date}: {part:?} {text} gives {result:?}");
        }
    }

    #[test]
    fn knows_dates_with_missing_parts() {
        for date in [
            "XXXX-05",
            "XXXX-XX-17",
            "2004-XX-05",
            "2004-XX",
            "XXXX",
            "2004-06-XX",
        ] {
            assert!(has_unknown(date), "{date}");
        }
        for date in [
            "",
            "2004",
            "2004-06-05",
            "2004-06 (X)",
            "XXXX songs",
            "May XXXX",
        ] {
            assert!(!has_unknown(date), "{date}");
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
            "XXXX-02-29",
            "2004-XX-31",
            "",
        ] {
            assert_eq!(error(date), None, "{date}");
        }
        for date in ["2004-13", "2004-00", "2004-00-00", "2004-99-05", "XXXX-13"] {
            assert_eq!(error(date), Some("The month has to be from 01 to 12"));
        }
        for date in [
            "2004-02-31",
            "2005-02-29",
            "1900-02-29",
            "2004-04-31",
            "2004-06-00",
            "2004-01-32T07:00:00Z",
            "XXXX-02-30",
            "2004-XX-32",
        ] {
            assert_eq!(error(date), Some("The month does not have this day"));
        }
    }
}
