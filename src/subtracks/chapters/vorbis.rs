//! The `CHAPTERnnn` comments in Ogg and FLAC. The number ties the name to the time even
//! when the two comments are far apart or the numbers do not start at one.

use std::collections::BTreeMap;

use super::{Fields, Position, Songs, title, titled};

#[derive(Default)]
struct Chapter<'a> {
    start: Option<Position>,
    name: Option<&'a str>,
}

/// The part after the three digits may also be URL or a field that we do not know.
fn key(name: &str) -> Option<(u16, &str)> {
    let (prefix, rest) = name.split_at_checked(7)?;
    if !prefix.eq_ignore_ascii_case("CHAPTER") {
        return None;
    }
    let (digits, suffix) = rest.split_at_checked(3)?;
    if !digits.bytes().all(|b| b.is_ascii_digit())
        || suffix.starts_with(|c: char| c.is_ascii_digit())
    {
        return None;
    }
    Some((digits.parse().ok()?, suffix))
}

/// Hours, minutes and decimal seconds. Keep the precision of the comment.
fn position(time: &str) -> Option<Position> {
    let digits = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    let part = |s: &str| {
        if s.len() != 2 || !digits(s) {
            return None;
        }
        s.parse::<u64>().ok().filter(|&value| value < 60)
    };
    let (hours, rest) = time.trim().split_once(':')?;
    let (minutes, rest) = rest.split_once(':')?;
    let (seconds, fraction) = rest.split_once('.').unwrap_or((rest, "0"));
    if !digits(hours) || !digits(fraction) || fraction.len() > 9 {
        return None;
    }
    let seconds = hours
        .parse::<u64>()
        .ok()?
        .checked_mul(3600)?
        .checked_add(part(minutes)? * 60 + part(seconds)?)?;
    let per_second = 10_u32.pow(u32::try_from(fraction.len()).ok()?);
    let units = seconds
        .checked_mul(u64::from(per_second))?
        .checked_add(fraction.parse().ok()?)?;
    Some(Position { units, per_second })
}

fn chapters<'a>(
    comments: impl Iterator<Item = (&'a str, &'a str)>,
) -> Option<BTreeMap<u16, Chapter<'a>>> {
    let mut chapters = BTreeMap::<_, Chapter>::new();
    for (name, value) in comments {
        let Some((id, suffix)) = key(name) else {
            continue;
        };
        if suffix.is_empty() {
            if chapters
                .entry(id)
                .or_default()
                .start
                .replace(position(value)?)
                .is_some()
            {
                return None;
            }
        } else if suffix.eq_ignore_ascii_case("NAME")
            && chapters
                .entry(id)
                .or_default()
                .name
                .replace(value)
                .is_some()
        {
            return None;
        }
    }
    let mut previous = None;
    for chapter in chapters.values() {
        let start = chapter.start?;
        if previous.is_some_and(|earlier| earlier >= start) {
            return None;
        }
        previous = Some(start);
    }
    (chapters.len() >= 2).then_some(chapters)
}

/// Read the songs in chapter number order. Require a single start and at most one name per song.
pub fn read<'a>(comments: impl Iterator<Item = (&'a str, &'a str)>) -> Option<Songs> {
    let chapters = chapters(comments)?;
    let songs = chapters
        .into_values()
        .map(|chapter| Some(titled(chapter.start?, chapter.name.unwrap_or_default())))
        .collect::<Option<_>>()?;
    Some(Songs {
        shared: Fields::new(),
        songs,
    })
}

/// Return just the chapter comments in their original order. If they cannot be read, keep
/// them unchanged. Use [`try_edit`] to distinguish an unreadable list.
pub fn edit<'a>(
    comments: impl Iterator<Item = (&'a str, &'a str)>,
    edits: &BTreeMap<u32, Fields>,
) -> Vec<(String, String)> {
    let comments: Vec<_> = comments.collect();
    write(&comments, edits).unwrap_or_else(|| {
        comments
            .into_iter()
            .filter(|(name, _)| key(name).is_some())
            .map(|(name, value)| (name.to_owned(), value.to_owned()))
            .collect()
    })
}

/// Like [`edit`], returning `None` if the list cannot be read.
pub fn try_edit<'a>(
    comments: impl Iterator<Item = (&'a str, &'a str)>,
    edits: &BTreeMap<u32, Fields>,
) -> Option<Vec<(String, String)>> {
    write(&comments.collect::<Vec<_>>(), edits)
}

fn write(
    comments: &[(&str, &str)],
    edits: &BTreeMap<u32, Fields>,
) -> Option<Vec<(String, String)>> {
    let chapters = chapters(comments.iter().copied())?;
    let mut changes = BTreeMap::new();
    for (number, (id, chapter)) in (1..).zip(chapters) {
        if let Some(value) = title(edits, number) {
            changes.insert(id, (chapter.name.is_some(), value));
        }
    }
    let mut result = Vec::new();
    for &(name, value) in comments {
        let Some((id, suffix)) = key(name) else {
            continue;
        };
        if suffix.eq_ignore_ascii_case("NAME")
            && let Some((_, new)) = changes.get(&id)
        {
            if !new.is_empty() {
                result.push((name.to_owned(), new.clone()));
            }
            continue;
        }
        result.push((name.to_owned(), value.to_owned()));
        // Put a new name immediately after its time for readers that look only there.
        if suffix.is_empty()
            && let Some((false, new)) = changes.get(&id)
            && !new.is_empty()
        {
            result.push((format!("{name}NAME"), new.clone()));
        }
    }
    Some(result)
}

#[cfg(test)]
mod tests {
    use super::{super::edits, *};
    use crate::tags::Field;

    const COMMENTS: [(&str, &str); 7] = [
        ("TITLE", "Live"),
        ("chapter007name", "Ferry"),
        ("CHAPTER007URL", "link"),
        ("CHAPTER007", "02:03:04.000001"),
        ("Chapter000", "00:00:00.0"),
        ("CHAPTER000CUSTOM", "kept"),
        ("CHAPTERS", "2"),
    ];

    #[test]
    fn song_numbers_follow_times_by_chapter_number_and_keep_the_original_keys() {
        let songs = read(COMMENTS.into_iter()).unwrap().songs;
        assert_eq!(songs.len(), 2);
        assert!(songs[0].values.is_empty());
        assert_eq!(songs[1].values[&Field::Title], ["Ferry"]);
        assert_eq!(songs[1].start.time().as_micros(), 7_384_000_001);
        let mut changes = edits(1, Field::Title, "Début");
        changes.extend(edits(2, Field::Title, "Embarcadère"));
        changes.extend(edits(3, Field::Title, "Not there"));
        let got = edit(COMMENTS.into_iter(), &changes);
        let pairs = got.iter().map(|(k, v)| (k.as_str(), v.as_str()));
        assert_eq!(
            pairs.clone().collect::<Vec<_>>(),
            [
                ("chapter007name", "Embarcadère"),
                COMMENTS[2],
                COMMENTS[3],
                COMMENTS[4],
                ("Chapter000NAME", "Début"),
                COMMENTS[5],
            ]
        );
        assert_eq!(
            read(pairs).unwrap().songs[0].values[&Field::Title],
            ["Début"]
        );
    }

    #[test]
    fn clearing_and_unsupported_edits_leave_the_other_comments_alone() {
        let edit_with = |changes| {
            edit(COMMENTS.into_iter(), &changes)
                .into_iter()
                .map(|(key, value)| format!("{key}={value}"))
                .collect::<Vec<_>>()
        };
        let original = edit_with(BTreeMap::new());
        assert_eq!(edit_with(edits(2, Field::Artist, "Ada")), original);
        assert_eq!(edit_with(edits(0, Field::Title, "None")), original);
        assert_eq!(edit_with(edits(2, Field::Title, "")), &original[1..]);
    }

    #[test]
    fn a_single_chapter_or_an_ambiguous_list_is_not_a_recording_of_several_songs() {
        let first = ("CHAPTER001", "00:01:02");
        assert!(read([first].into_iter()).is_none());
        for other in [
            ("CHAPTER002", "00:01:02.000"),
            ("CHAPTER002", "00:01:01.999"),
            ("chapter001", "00:02:00"),
            ("CHAPTER002NAME", "No start"),
            ("CHAPTER002", "00:60:00"),
            ("CHAPTER002", "00:01:60"),
            ("CHAPTER002", "00:02:00."),
            ("CHAPTER002", "00:02:00.+1"),
            ("CHAPTER002", "18446744073709551615:00:00.1"),
            ("CHAPTER002", "00:02:00.0000000000"),
            ("CHAPTER00é", "00:02:00"),
        ] {
            let input = [first, other].into_iter();
            assert!(read(input.clone()).is_none(), "{other:?}");
            assert!(try_edit(input.clone(), &edits(1, Field::Title, "New")).is_none());
            assert_eq!(
                edit(input.clone(), &edits(1, Field::Title, "New")),
                edit(input, &BTreeMap::new())
            );
        }
    }
}
