//! Dates as tags write them: `2004`, `2004-06` or `2004-06-05`, perhaps with a time or other text
//! after it. A part that is not known while a later one is has an `X` for each digit, as in
//! ISO 8601-2: `XXXX-05` is May of an unknown year. Users only see such a date by its parts.

use crate::{tr, tr_mark};
use std::borrow::Cow;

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
            Self::Year => Err(tr!("Enter the year with four digits, such as 2004.")),
            Self::Month | Self::Day if digits && text.len() <= 2 => Ok(format!("{text:0>2}")),
            Self::Month => Err(tr!("Enter the month as a number from 1 to 12.")),
            Self::Day => Err(tr!("Enter the day as a number from 1 to 31.")),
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
        .ok_or_else(|| {
            tr!("This date is not written like 2004-06-05. Change the whole date instead.")
        })?;
    let entered = part.entered(text.trim())?;
    let known = DatePart::ALL.map(|other| {
        if other == part {
            &entered
        } else {
            parts.known(other)
        }
    });
    if count(known) < parts.written.len() && !parts.rest.is_empty() {
        return Err(tr!(
            "Other text follows in this date. Change the whole date to remove both."
        ));
    }
    Ok(join(known) + parts.rest)
}

/// How many parts a date has up to the last known one.
fn count(known: [&str; 3]) -> usize {
    let last = known.iter().rposition(|part| !part.is_empty());
    last.map_or(0, |last| last + 1)
}

/// Write the parts of a date up to the last known one, with all their digits.
fn join(known: [&str; 3]) -> String {
    let parts = DatePart::ALL.into_iter().zip(known).take(count(known));
    let parts = parts.map(|(part, text)| match text {
        "" => part.unknown().to_owned(),
        text => format!("{text:0>2}"),
    });
    parts.collect::<Vec<_>>().join("-")
}

/// What to show of a date as a whole: the parts before the first one that is not known, or all of
/// it if there is none.
pub(crate) fn shown(date: &str) -> &str {
    let mut end = 0;
    for part in Parts::of(date).iter().flat_map(|parts| &parts.written) {
        if part.starts_with('X') {
            return date[..end].trim_end_matches('-');
        }
        end += part.len() + 1;
    }
    date
}

/// What some programs write between the parts of a date.
const SEPARATORS: [char; 6] = ['-', '/', '.', ':', '_', ' '];

/// A date with hyphens, if it has its year first with other separators or none, a month or a day
/// without its zero, or a space before the time: `2004/6/5 07:00` is `2004-06-05T07:00`, and
/// `20040605`, as `yt-dlp` writes it, is `2004-06-05`. Any other text stays the same, such as
/// `05/06/2004`, which does not say which of the numbers is the month.
pub(crate) fn iso(text: &str) -> Cow<'_, str> {
    let written = with_hyphens(text.trim()).filter(|date| date != text && error(date).is_none());
    written.map_or(Cow::Borrowed(text), Cow::Owned)
}

fn with_hyphens(text: &str) -> Option<String> {
    if text.len() == 8 && text.bytes().all(|byte| byte.is_ascii_digit()) {
        return Some([&text[..4], &text[4..6], &text[6..]].join("-"));
    }
    let (year, mut rest) = text.split_at_checked(DatePart::Year.length(text)?)?;
    let separator = rest.chars().next().filter(|c| SEPARATORS.contains(c))?;
    let mut date = year.to_owned();
    for part in [DatePart::Month, DatePart::Day] {
        if rest.is_empty() {
            break;
        }
        let text = rest.strip_prefix(separator)?;
        let (number, after) = text.split_at_checked(part.length(text)?)?;
        date = format!("{date}-{number:0>2}");
        rest = after;
    }
    let time = rest.strip_prefix(' ').filter(|_| is_time(rest));
    Some(time.map_or_else(|| format!("{date}{rest}"), |time| format!("{date}T{time}")))
}

/// Put another date in the place of what is [`shown`] of one. What was not shown stays, as far as the
/// new date does not have it. It returns why this is no date to enter as an error, as a sentence.
pub(crate) fn replace(date: &str, text: &str) -> Result<String, &'static str> {
    let text = &*iso(text.trim());
    if has_unknown(text) {
        return Err(tr!(
            "Enter a month or a day without its year in its own column."
        ));
    }
    let Some(old) = Parts::of(date).filter(|_| has_unknown(date)) else {
        return Ok(text.to_owned());
    };
    // A mistake would take the place of what is not shown as well, also once it is corrected.
    let new = Parts::of(text).filter(|_| error(text).is_none());
    let new = new.ok_or_else(|| tr!("Enter a date like 2004, 2004-06 or 2004-06-05."))?;
    if !new.rest.is_empty() {
        return Ok(text.to_owned());
    }
    let gap = old.written.iter().position(|part| part.starts_with('X'));
    let known = DatePart::ALL.map(|part| match new.known(part) {
        "" if gap.is_some_and(|gap| part as usize > gap) => old.known(part),
        text => text,
    });
    Ok(join(known) + old.rest)
}

/// Whether another date that a file has says more than the `known` one: it is the same with a month
/// or a day that the known one lacks, or it is a date and the known one is other text.
pub(super) fn says_more(known: &str, other: &str) -> bool {
    let Some(other) = Parts::of(other).filter(|_| error(other).is_none()) else {
        return false;
    };
    let Some(known) = Parts::of(known).filter(|_| error(known).is_none()) else {
        return !other.written.is_empty();
    };
    other.written.len() > known.written.len() && other.written.starts_with(&known.written)
}

/// Whether a date has a placeholder for a part that is not known.
pub(super) fn has_unknown(date: &str) -> bool {
    let parts = Parts::of(date).map(|parts| parts.written);
    parts.is_some_and(|parts| parts.iter().any(|part| part.starts_with('X')))
}

/// What a date becomes without the time zone, the seconds, the time, the day and the month, one after
/// the other.
pub(super) fn shorter(date: &str) -> impl Iterator<Item = &str> {
    let forms = [
        "YYYY-MM-DDThh:mm:ss",
        "YYYY-MM-DDThh:mm",
        "YYYY-MM-DD",
        "YYYY-MM",
        "YYYY",
    ];
    let lengths = forms.map(str::len).into_iter();
    let lengths = lengths.filter(|length| *length < date.len());
    let time = "YYYY-MM-DD".len();
    let zone = date.get(time..).and_then(|text| text.find(['Z', '+', '-']));
    let local = zone.map_or(date, |zone| &date[..time + zone]);
    lengths.filter_map(|length| local.get(..length))
}

/// Whether a text after a date is a time of day as in ISO 8601, with or without a time zone.
fn is_time(text: &str) -> bool {
    let digits = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    let Some(text) = text.strip_prefix(['T', ' ']) else {
        return false;
    };
    let (time, zone) = text.split_at(text.find(['Z', '+', '-']).unwrap_or(text.len()));
    let (time, fraction) = time.split_once('.').unwrap_or((time, "0"));
    let zone = match zone.strip_prefix(['+', '-']) {
        Some(offset) => matches!(offset.len(), 2 | 4 | 5) && digits(&offset.replacen(':', "", 1)),
        None => matches!(zone, "" | "Z"),
    };
    is_clock(time) && digits(fraction) && zone
}

/// Whether a text is an hour, perhaps with its minutes and seconds, each with two digits.
fn is_clock(text: &str) -> bool {
    let mut limits = [24, 60, 61].into_iter();
    text.split(':').all(|number| {
        let digits = number.len() == 2 && number.bytes().all(|byte| byte.is_ascii_digit());
        let value = number.parse().ok().filter(|_| digits);
        limits.next() > value && value.is_some()
    })
}

/// Why a text is not a date: a year, a year and month, or a whole date, perhaps with a time, that
/// a calendar has. Parts of it can be unknown.
pub(super) fn error(date: &str) -> Option<&'static str> {
    let written = |parts: &Parts<'_>| {
        let mut later = parts.written.iter().skip(1);
        later.all(|part| part.len() == 2)
            && (parts.rest.is_empty() || parts.written.len() == 3 && is_time(parts.rest))
    };
    let Some(parts) = Parts::of(date).filter(written) else {
        return Some(tr_mark!("Use YYYY, YYYY-MM or YYYY-MM-DD"));
    };
    let [year, month, day] = DatePart::ALL.map(|part| parts.known(part).parse::<u16>().ok());
    let days = match month {
        Some(4 | 6 | 9 | 11) => 30,
        Some(2) if year.is_none_or(leap) => 29,
        Some(2) => 28,
        None | Some(1..=12) => 31,
        Some(_) => return Some(tr_mark!("The month has to be from 01 to 12")),
    };
    let day = day?;
    (!(1..=days).contains(&day)).then_some(tr_mark!("The month does not have this day"))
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
            ("2004-6-5", Month, "7", "2004-07-05"),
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
    fn shows_and_replaces_what_is_known_from_the_year_on() {
        for (date, expected) in [
            ("", ""),
            ("2004-06-05T07:00", "2004-06-05T07:00"),
            ("2004-06 (reissue)", "2004-06 (reissue)"),
            ("May 2004", "May 2004"),
            ("XXXX-05", ""),
            ("XXXX-XX-17", ""),
            ("2004-XX-05T07:00", "2004"),
            ("2004-06-XX", "2004-06"),
        ] {
            assert_eq!(shown(date), expected, "{date}");
        }
        for (date, text, expected) in [
            ("", " 2004 ", "2004"),
            ("2004-06-05", "2005", "2005"),
            ("2004-06-05", "", ""),
            ("May 2004", "2004-05", "2004-05"),
            // What was not shown is still known.
            ("XXXX-05", "2004", "2004-05"),
            ("XXXX-05-17", "2004", "2004-05-17"),
            ("XXXX-05-17", "2004-06", "2004-06-17"),
            ("XXXX-05-17", "2004-06-01", "2004-06-01"),
            ("XXXX-05", "2004-06", "2004-06"),
            ("2004-XX-05", "2005", "2005-XX-05"),
            ("2004-XX-05T07:00", "2005-06", "2005-06-05T07:00"),
            ("2004-XX-05T07:00", "2005-06-01", "2005-06-01T07:00"),
            ("2004-XX-05T07:00", "2005-06-01T08:00", "2005-06-01T08:00"),
            ("2004-XX-05; 2005", "2004-06-05", "2004-06-05; 2005"),
            ("2004-XX-05", "", "XXXX-XX-05"),
            // Without anything that is not shown, a mistake can be seen and corrected.
            ("2004-05", "204", "204"),
            ("2004-05", "Spring 2004", "Spring 2004"),
        ] {
            let result = replace(date, text);
            assert_eq!(result.as_deref(), Ok(expected), "{date}: {text}");
        }
        for (date, text) in [
            ("2004", "XXXX-05"),
            ("XXXX-05", "204"),
            ("XXXX-05", "2004-13"),
            ("XXXX-05", "2004-06 (reissue)"),
        ] {
            assert!(replace(date, text).is_err(), "{date}: {text}");
        }
    }

    #[test]
    fn writes_other_separators_as_hyphens() {
        for (text, expected) in [
            ("2004/06/05", "2004-06-05"),
            ("2004.06.05", "2004-06-05"),
            ("2004:06:05 07:00:00", "2004-06-05T07:00:00"),
            ("2004-06-05 07:00", "2004-06-05T07:00"),
            ("2004_06", "2004-06"),
            ("2004 6 5", "2004-06-05"),
            ("2004-6-5", "2004-06-05"),
            (" 2004/6 ", "2004-06"),
            ("20040605", "2004-06-05"),
        ] {
            assert_eq!(iso(text), expected);
            assert_eq!(replace("1999", text).as_deref(), Ok(expected), "{text}");
        }
        for text in [
            "",
            "2004",
            "2004-06-05",
            // Either number can be the month.
            "05/06/2004",
            "2004/13/05",
            "2004/06-05",
            "2004/06/05 reissue",
            "2004/2005",
            "2004/06/051",
            "2004; 2005",
            "2004 songs",
            // No month and day, or more than that.
            "20041305",
            "20040631",
            "200406",
            "20040605070000",
        ] {
            assert_eq!(iso(text), text);
        }
    }

    #[test]
    fn shortens_dates() {
        let all = |date| shorter(date).collect::<Vec<_>>();
        let date = "2004-06-05T07:00-05:00";
        let time = "2004-06-05T07:00";
        assert_eq!(all(date), [time, "2004-06-05", "2004-06", "2004"]);
        assert_eq!(all(time), all(date)[1..]);
        let precise = "2004-06-05T07:00:30.5";
        assert_eq!(
            all(precise),
            [&["2004-06-05T07:00:30"], &all(date)[..]].concat()
        );
        assert_eq!(all("2004-06"), ["2004"]);
        assert_eq!(all("2004"), [""; 0]);
    }

    #[test]
    fn names_what_is_not_a_date() {
        for date in [
            "2004-02-29",
            "2000-02-29",
            "2004-12-31",
            "2004-06-05T07:00:00Z",
            "2004-06-05 07:00:00.5+01:00",
            "2004-06-05T23:59:60-0330",
            "2004-06-05T07",
            "2004",
            "2004-06",
            "XXXX-02-29",
            "2004-XX-31",
            "",
        ] {
            assert_eq!(error(date), None, "{date}");
        }
        for date in [
            "2004-4-30",
            "2004-06-xx",
            "1999-2001",
            "May 2004",
            "2004-06-051",
            "2004-06T07:00",
            "2004-06-05 reissue",
            "2004-06-05T",
            "2004-06-05T07:",
            "2004-06-05T7:00",
            "2004-06-05T25:00",
            "2004-06-05T07:60",
            "2004-06-05T07:00:00:00",
            "2004-06-05T07:00+1",
            "2004-06-05T07:00 GMT",
            "2004-06-05T+1:00",
            "20040605",
            "04",
        ] {
            assert_eq!(error(date), Some("Use YYYY, YYYY-MM or YYYY-MM-DD"));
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
