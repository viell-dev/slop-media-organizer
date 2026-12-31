//! What the items of each kind of metadata hold, and how much of a value fits into them.

use std::{borrow::Cow, collections::BTreeSet};

use lofty::tag::items::Timestamp;

use super::{
    FAVORITE, Field, InFile, Items, Location, SEPARATOR, TagKind,
    custom::{Form, Slot},
    date, genre, id3, id3v1,
    keys::{own_key, same_key},
    matroska, musicians,
    rating::{self, Scale},
    split::Split,
};
use crate::tr_mark;

/// The field of a Vorbis comment with a picture. A FLAC file has its pictures elsewhere, which are
/// read as if they were in this field.
pub(super) const PICTURE: &str = "METADATA_BLOCK_PICTURE";

/// What the key of an ID3 credit begins with. The role follows, such as `producer`.
pub(super) const CREDIT: &str = "TIPL:";

/// The roles that a standard field has. Some programs write them in another case.
const ROLES: [&str; 5] = ["arranger", "producer", "engineer", "mix", "DJ-mix"];

/// The text of a field that has Latin-1 by its standard, although some programs write UTF-8.
pub(super) fn utf8_or_latin1(bytes: &[u8]) -> String {
    let text = str::from_utf8(bytes).map(str::to_owned);
    text.unwrap_or_else(|_| bytes.iter().map(|&byte| char::from(byte)).collect())
}

/// The bytes for such a field. Most programs that read it take it for Latin-1, which does not have
/// all characters.
pub(super) fn latin1_or_utf8(text: &str) -> Vec<u8> {
    let latin1: Option<Vec<u8>> = text.chars().map(|c| u8::try_from(c).ok()).collect();
    let latin1 = latin1.filter(|bytes| utf8_or_latin1(bytes) == text);
    latin1.unwrap_or_else(|| text.as_bytes().to_vec())
}

/// The chunks with text of an AIFF file.
pub(super) const AIFF: [&str; 5] = ["NAME", "AUTH", "(c) ", ANNOTATION, "COMT"];
/// The chunk of which a file can have several.
pub(super) const ANNOTATION: &str = "ANNO";

/// The fields of a Lyrics3 tag: title, artist, album, the author of the lyrics, information, the
/// lyrics, and links to images.
pub(super) const LYRICS3: [&str; 7] = ["ETT", "EAR", "EAL", "AUT", "INF", "LYR", "IMG"];

/// The fields of an `ID3v1` tag.
pub(super) const ID3V1: [&str; 7] = [
    id3v1::TITLE,
    id3v1::ARTIST,
    id3v1::ALBUM,
    id3v1::YEAR,
    id3v1::COMMENT,
    id3v1::NUMBER,
    id3v1::GENRE,
];

/// The ID3 frame of the genre, which can name one by its `ID3v1` number.
const GENRE: &str = "TCON";

/// The MP4 atom that marks the tracks of a compilation, which holds a flag.
pub(super) const FLAG: &str = "cpil";

/// The MP4 atoms of a number with its total.
pub(super) const MP4_PAIRS: [&str; 2] = ["trkn", "disk"];

/// Whether an MP4 atom holds a whole number: the tempo, or the number or total of movements.
pub(super) fn mp4_integer(key: &str) -> bool {
    ["tmpo", "©mvi", "©mvc"].contains(&key)
}

/// The four bytes of an MP4 atom that has no name. Those above ASCII are Latin-1, so that `0xA9`
/// is `©`.
pub(super) fn mp4_bytes(key: &str) -> Option<[u8; 4]> {
    let bytes = key.chars().map(|c| u8::try_from(u32::from(c)).ok());
    let bytes: Option<Vec<_>> = bytes.collect();
    bytes?.try_into().ok()
}

/// Whether an ID3 frame holds a web address, which has neither an encoding nor a description.
pub(super) fn id3_link(key: &str) -> bool {
    key.len() == 4 && key.starts_with('W')
}

/// Each distinct commercial or artist page gets its own frame in either version.
pub(super) fn repeated_link(key: &str) -> bool {
    matches!(key, "WCOM" | "WOAR")
}

/// A comment or lyric can have translations. The playback and disc data that some programs
/// store as comments have just one value.
pub(super) fn translated(key: &str) -> bool {
    match key {
        "COMM:iTunNORM"
        | "COMM:iTunSMPB"
        | "COMM:iTunPGAP"
        | "COMM:CDDB Disc ID"
        | "COMM:iTunes_CDDB_IDs"
        | "COMM:iTunes_CDDB_1" => false,
        _ => key.starts_with("COMM") || key.starts_with("USLT"),
    }
}

/// Whether an ID3 frame holds a timestamp.
pub(super) fn id3_timestamp(key: &str) -> bool {
    matches!(key, "TDRC" | "TDOR" | "TDRL")
}

const DATE_FRAMES: [(&str, &str); 2] = [("TDRC", "TYER"), ("TDOR", "TORY")];

/// The ID3v2.3 year frame for an ID3v2.4 date. Some ID3v2.4 tags still have it.
pub(super) fn year_frame(key: &str) -> Option<&'static str> {
    DATE_FRAMES
        .into_iter()
        .find_map(|(date, year)| (date == key).then_some(year))
}

/// The date frame that replaces an older year frame.
pub(super) fn date_frame(key: &str) -> Option<&'static str> {
    DATE_FRAMES
        .into_iter()
        .find_map(|(date, year)| (year == key).then_some(date))
}

/// The usual spelling of the role in an ID3 credit.
pub(super) fn role(text: &str) -> &str {
    let mut known = ROLES.into_iter();
    known
        .find(|role| role.eq_ignore_ascii_case(text))
        .unwrap_or(text)
}

/// Whether an `ID3v2.3` frame has the day and the month, or the time, for the year in `TYER`. An
/// `ID3v2.4` tag has all of that in `TDRC`, but some programs have left these frames beside it.
pub(super) fn part_of_date(key: &str) -> bool {
    matches!(key, "TDAT" | "TIME")
}

/// Whether a `date` has what such a frame says, which is `DDMM` or `HHMM`.
pub(super) fn has_part(date: &str, key: &str, part: &str) -> bool {
    part.split_at_checked(2).is_some_and(|(first, second)| {
        date.contains(&match key {
            "TDAT" => format!("-{second}-{first}"),
            _ => format!("T{first}:{second}"),
        })
    })
}

/// Whether an item with the key `stored` is the one that `key` names.
pub(super) fn names(location: Location, key: &str, stored: &str) -> bool {
    let parts_of_date = || key == "TDRC" && part_of_date(stored);
    same_key(location, key, stored)
        || location == Location::Id3 && (year_frame(key) == Some(stored) || parts_of_date())
}

/// What the item with a key holds as it is stored.
pub(super) fn texts<'a>(kind: TagKind, items: &'a Items, key: &str) -> Vec<&'a str> {
    match kind.location() {
        // Other programs also write RIFF INFO IDs in lower case.
        Location::Asf | Location::Ape | Location::Riff => items
            .entries()
            .filter_map(|(stored, text, content)| {
                (content == super::ItemContent::Value && stored.eq_ignore_ascii_case(key))
                    .then_some(text)
            })
            .collect(),
        Location::Id3 => {
            let texts = items.values(key);
            let year = year_frame(key).filter(|_| texts.iter().all(|text| text.is_empty()));
            year.map_or(texts, |year| items.values(year))
        }
        _ => items.values(key),
    }
}

/// A field can depend on the value of another tag. Read that tag only when needed, from
/// the same state of the file (as read, or after the planned edits).
pub(super) fn decode<'a>(
    kind: TagKind,
    slot: &Slot,
    texts: &[&'a str],
    values: impl FnOnce(Field) -> Vec<Cow<'a, str>>,
) -> Vec<Cow<'a, str>> {
    if slot.form == Form::Bars && !texts.is_empty() {
        let artist = values(Field::Artist);
        let [text] = artist.as_slice() else {
            return Vec::new();
        };
        let split = texts
            .iter()
            .find_map(|bars| super::split::barred(text, bars));
        return split.map(Cow::Owned).into_iter().collect();
    }
    read(kind, slot, texts)
}

/// The values of a field in the `texts` of an item, without the empty ones that some taggers write
/// for a blank field.
pub(super) fn read<'a>(kind: TagKind, slot: &Slot, texts: &[&'a str]) -> Vec<Cow<'a, str>> {
    let mut values = texts.to_vec();
    if kind.location() == Location::Id3 && slot.key.name == GENRE {
        values = genre::names(&values);
    }
    match kind {
        // A list can have several items with the same ID, also in another case.
        TagKind::Riff => {
            let mut found = BTreeSet::new();
            values.retain(|text| found.insert(*text));
        }
        // Some programs write several values to such a tag, which has no way to tell them apart.
        TagKind::Id3v23 if multiple(TagKind::Id3v24, slot) => {}
        _ if multiple(kind, slot) => {}
        // Further comments or lyrics with the same description are in other languages.
        _ => values.truncate(1),
    }
    values
        .into_iter()
        .filter_map(|text| {
            let value = match slot.form {
                Form::Text | Form::Bars => text,
                Form::Number if slot.key.is(Location::Asf, "WM/Track") => {
                    let track = text.parse::<u32>().ok()?.checked_add(1)?;
                    return Some(Cow::Owned(track.to_string()));
                }
                Form::Number => text.split_once('/').map_or(text, |(number, _)| number),
                Form::Total => text.split_once('/')?.1,
                Form::Release(field) => release(text).filter(|(tag, _)| *tag == field)?.1,
                Form::R128 => return r128_gain(text).map(Cow::Owned),
                Form::Rating(scale) => return scale.read(text).map(Cow::Owned),
                Form::Musicians => {
                    let value = musicians::text(text);
                    return (!value.is_empty()).then_some(value);
                }
                Form::Date => return (!text.is_empty()).then(|| date::iso(text)),
            };
            (!value.is_empty()).then_some(Cow::Borrowed(value))
        })
        .collect()
}

/// Whether a field has a value that [`Use::Update`](super::Use::Update) replaces. Songs with a rating of 0
/// are not rated, but it would still be there beside the new one.
pub(super) fn has_value(kind: TagKind, slot: &Slot, texts: &[&str]) -> bool {
    !read(kind, slot, texts).is_empty()
        || matches!(slot.form, Form::Rating(_)) && texts.iter().any(|text| rating::is_zero(text))
}

/// Positions in Helium Music Manager's list of release types. Files confirmed 1, 2, 3, 6, 7,
/// 8, 13 and 14. The other numbers follow the order of the list.
pub(super) fn release(text: &str) -> Option<(Field, &str)> {
    use Field::{Medium, ReleaseStatus, ReleaseType};
    let number = text.trim();
    let digits = number.strip_prefix(['+', '-']).unwrap_or(number);
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return Some((ReleaseType, text));
    }
    Some(match number.parse::<u8>().ok()? {
        1 => (ReleaseType, "single"),
        2 => (ReleaseType, "album"),
        3 | 5 | 8 => (ReleaseType, "compilation"),
        4 => (ReleaseStatus, "bootleg"),
        6 => (ReleaseType, "soundtrack"),
        7 => (ReleaseType, "live"),
        9 => (ReleaseType, "audiobook"),
        10 => (ReleaseType, "sound effects"),
        11 => (ReleaseType, "video"),
        12 => (Medium, "DVD"),
        13 => (Medium, "Digital Media"),
        14 => (ReleaseType, "ep"),
        _ => return None,
    })
}

/// `ReplayGain` uses a reference level 5 dB above that of R128.
pub(crate) fn r128_gain(text: &str) -> Option<String> {
    let number = text.trim().parse::<i16>().ok()?;
    Some(decibels(f64::from(number) / 256.0 + 5.0))
}

pub(crate) fn decibels(db: f64) -> String {
    let db = if db.abs() < 0.005 { 0.0 } else { db };
    format!("{db:.2} dB")
}

fn r128_number(value: &str) -> Option<String> {
    let value = value.trim();
    let db = value
        .strip_suffix("dB")
        .unwrap_or(value)
        .trim()
        .parse::<f64>()
        .ok()?;
    let number = ((db - 5.0) * 256.0).round();
    let range = f64::from(i16::MIN)..=f64::from(i16::MAX);
    if !range.contains(&number) {
        return None;
    }
    #[expect(clippy::cast_possible_truncation, reason = "rounded and checked above")]
    let number = number as i16;
    Some(number.to_string())
}

/// Whether a save leaves the texts of an item that has the wanted values already. It writes a date
/// with other separators anew.
pub(super) fn as_written(slot: &Slot, texts: &[&str]) -> bool {
    let mut texts = texts.iter();
    slot.form != Form::Date || texts.all(|text| *date::iso(text) == **text)
}

/// Whether an item can have several values.
pub(super) fn multiple(kind: TagKind, slot: &Slot) -> bool {
    let key = &*slot.key.name;
    if matches!(slot.form, Form::R128 | Form::Rating(_))
        || slot.key.is(Location::Id3, super::binary::MUSICBRAINZ)
    {
        return false;
    }
    if matches!(slot.form, Form::Number | Form::Total) {
        return kind.location() == Location::Vorbis;
    }
    match kind {
        TagKind::Id3v23 | TagKind::Id3v24 | TagKind::Id3v22 if repeated_link(key) => true,
        TagKind::Id3v23 => key.starts_with(CREDIT),
        TagKind::Id3v22 | TagKind::Id3v24 => {
            let one = ["COMM", "USLT", "WXXX"];
            !one.iter().any(|frame| key.starts_with(frame)) && !id3_timestamp(key) && !id3_link(key)
        }
        TagKind::Mp4 | TagKind::Mp4Gnre => key != FLAG && !mp4_integer(key),
        TagKind::VorbisLegacy | TagKind::Vorbis | TagKind::Asf | TagKind::Ape | TagKind::ApeV1 => {
            true
        }
        TagKind::MatroskaAudio | TagKind::MatroskaVideo => key != matroska::TITLE,
        TagKind::Aiff => key == ANNOTATION,
        TagKind::Riff | TagKind::Dsdiff | TagKind::Lyrics3 | TagKind::Id3v1 => false,
    }
}

/// Why a value is a mistake in any file, if it is one.
pub(super) fn mistake(file: InFile<'_>, field: Field, value: &str) -> Option<&'static str> {
    if value.is_empty() {
        return Some(tr_mark!("Text contains an empty value"));
    }
    if value.contains('\0') {
        return Some(tr_mark!("Text contains a NUL character"));
    }
    let mut slots = file.custom.slots(field).iter();
    let genre = slots.any(|slot| {
        let key = &slot.key;
        key.is(Location::Id3, GENRE)
            && file.format.writes(Location::Id3)
            && file.usage(key).writes()
    });
    if genre && genre::names(&[value]) != [value] {
        return Some(tr_mark!("ID3 reads this as a genre number. Enter the name"));
    }
    if field.is_date() {
        return date::error(value);
    }
    if field.is_split() && Split::new(value).is_none() {
        return Some(tr_mark!(
            // Translators: A split records where to divide the text into separate tag values.
            "This is not a split of a text"
        ));
    }
    if field == Field::Rating {
        return rating::error(value);
    }
    if field == Field::Favorite && value != FAVORITE {
        return Some(tr_mark!("Enter 1 for a favorite, or nothing"));
    }
    if field == Field::Compilation && !["0", "1"].contains(&value) {
        return Some(tr_mark!("Enter 1 for a compilation, or 0"));
    }
    if super::keys::pair(field).is_some() && value.contains('/') {
        return Some(tr_mark!(
            "Enter the number and the total without a slash, each in its own column"
        ));
    }
    None
}

/// What an item can hold of the values of a field.
#[derive(Debug, Default, Eq, PartialEq)]
pub(super) struct Fit {
    pub(super) values: Vec<String>,
    /// Why that is not all of them.
    pub(super) reason: Option<&'static str>,
}

/// What an item can hold of a single value, and why that is not all of it.
type One<'a> = (Option<Cow<'a, str>>, Option<&'static str>);

/// Fit the values of a field into an item. `track` is whether an `ID3v1` tag has a track number,
/// which takes the end of a comment.
pub(super) fn fit(kind: TagKind, field: Field, slot: &Slot, values: &[String], track: bool) -> Fit {
    let key = &*slot.key.name;
    if kind == TagKind::Id3v1 {
        return id3v1::fit(key, values, track);
    }
    if slot.form == Form::Musicians && kind != TagKind::Id3v24 {
        return Fit {
            values: Vec::new(),
            reason: (!values.is_empty()).then_some(musicians::NO_LIST),
        };
    }
    let mut fit = Fit::default();
    for value in values {
        if kind.location() == Location::Id3 && repeated_link(key) && fit.values.contains(value) {
            fit.reason = Some(tr_mark!("ID3 stores each address only once"));
            continue;
        }
        let (fitting, reason) = fit_one(kind, field, slot, value);
        fit.values.extend(fitting.map(Cow::into_owned));
        fit.reason = fit.reason.or(reason);
    }
    if fit.values.len() < 2 || multiple(kind, slot) {
        return fit;
    }
    if field.companion_of().is_some() {
        // Other programs would take several names for one.
        fit.values.clear();
        fit.reason = Some(tr_mark!("This field holds one name"));
    } else if field.is_date()
        || slot.form != Form::Text
        || id3_link(key)
        || id3_timestamp(key)
        || key == FLAG
    {
        fit.values.truncate(1);
        fit.reason = Some(tr_mark!("This field holds one value"));
    } else {
        fit.values = vec![fit.values.join(SEPARATOR)];
    }
    fit
}

fn fit_one<'a>(kind: TagKind, field: Field, slot: &Slot, value: &'a str) -> One<'a> {
    let key = &*slot.key.name;
    if field.is_date() || kind.location() == Location::Id3 && id3_timestamp(key) {
        return fit_date(kind, key, value);
    }
    if slot.form == Form::R128 {
        let Some(number) = r128_number(value) else {
            return (
                None,
                Some(tr_mark!(
                    "R128 needs a gain of at least -123 dB and less than 133 dB"
                )),
            );
        };
        let reason = (r128_gain(&number).as_deref() != Some(value)).then_some(tr_mark!(
            "R128 stores gain in steps of 1/256 dB and shows two decimals"
        ));
        return (Some(number.into()), reason);
    }
    let checked = match kind {
        TagKind::Id3v22 | TagKind::Id3v23 | TagKind::Id3v24
            if (id3_link(key) || key.starts_with("WXXX")) && !value.is_ascii() =>
        {
            Err(tr_mark!(
                "ID3 stores a web address only in ASCII characters"
            ))
        }
        TagKind::Mp4 if MP4_PAIRS.contains(&key) => mp4_number::<u16>(
            value,
            tr_mark!("M4A stores numbers from 1 to 65535 without leading zeros"),
        ),
        TagKind::Mp4 if mp4_integer(key) => mp4_number::<i16>(
            value,
            tr_mark!("M4A stores this as a whole number from 1 to 32767"),
        ),
        TagKind::Mp4 if key == FLAG && !["0", "1"].contains(&value) => {
            Err(tr_mark!("M4A stores this only as 0 or 1"))
        }
        _ => Ok(value.into()),
    };
    match checked {
        Ok(text) if *text == *value => (Some(text), None),
        Ok(text) => (Some(text), Some(number_reason(key))),
        Err(reason) => (None, Some(reason)),
    }
}

/// Why an MP4 atom has another number than the tag.
fn number_reason(key: &str) -> &'static str {
    if MP4_PAIRS.contains(&key) {
        tr_mark!("M4A stores numbers without leading zeros")
    } else {
        tr_mark!("M4A stores this only as a whole number")
    }
}

/// A number from 1 on as MP4 stores it: without leading zeros and, for a tempo, rounded.
fn mp4_number<'a, T: TryFrom<u64>>(
    value: &'a str,
    reason: &'static str,
) -> Result<Cow<'a, str>, &'static str> {
    let whole = value.split_once('.').map_or(Some(value), |(whole, part)| {
        let digits = part.bytes().all(|byte| byte.is_ascii_digit());
        digits.then_some(whole)
    });
    let number = whole.and_then(|whole| whole.parse::<u64>().ok());
    // The first digit after the point says which way to round.
    let up = value
        .split_once('.')
        .is_some_and(|(_, part)| part.starts_with(['5', '6', '7', '8', '9']));
    let number = number
        .and_then(|n| n.checked_add(u64::from(up)))
        .ok_or(reason)?;
    if number == 0 || T::try_from(number).is_err() {
        return Err(reason);
    }
    Ok(number.to_string().into())
}

/// A date as an item can hold it, or as much of it as there is room for.
fn fit_date<'a>(kind: TagKind, key: &str, value: &'a str) -> One<'a> {
    let holds = |date: &str| {
        if date::has_unknown(date) {
            // Other programs would take the placeholder for the year.
            return Err(tr_mark!(
                "No file can store a date without its year or month"
            ));
        }
        if kind.location() == Location::Id3 {
            return id3_date(key, date, kind == TagKind::Id3v23);
        }
        if only_year(kind, key) && date.len() > 4 {
            return Err(tr_mark!("This field is for the year"));
        }
        Ok(())
    };
    let Err(reason) = holds(value) else {
        return (Some(value.into()), None);
    };
    let shorter = date::shorter(value).find(|date| holds(date).is_ok());
    (shorter.map(Cow::from), Some(reason))
}

/// Whether a field of another program is only for the year of a date, as its name says. The plain
/// date of an APE tag has that name too, but holds a whole one.
fn only_year(kind: TagKind, key: &str) -> bool {
    let plain = own_key(Field::ReleaseDate, kind.location());
    let start = key.len().checked_sub("year".len());
    let year = start.and_then(|start| key.get(start..));
    year.is_some_and(|year| year.eq_ignore_ascii_case("year"))
        && !plain.is_some_and(|plain| plain.eq_ignore_ascii_case(key))
}

/// Check whether an ID3 frame can hold a date.
fn id3_date(key: &str, value: &str, v3: bool) -> Result<(), &'static str> {
    if !id3_timestamp(key) {
        return Ok(());
    }
    // A time can follow a whole date, which ID3v2.3 has without the seconds. That has no release
    // date, so the frame keeps its ID3v2.4 form there.
    let (lengths, reason): (&[usize], _) = match (v3, key) {
        (true, "TDOR") => (
            &[4],
            tr_mark!("ID3v2.3 stores only the year of the original date"),
        ),
        (true, "TDRC") => (
            &[4, 10, 16],
            tr_mark!("ID3v2.3 stores a date as YYYY or YYYY-MM-DD"),
        ),
        _ => (
            &[4, 7, 10, 13, 16, 19],
            tr_mark!("ID3 stores a date as YYYY, YYYY-MM or YYYY-MM-DD"),
        ),
    };
    let timestamp = value.parse::<Timestamp>().ok();
    let same = timestamp.is_some_and(|timestamp| timestamp.to_string() == value);
    if same && lengths.contains(&value.len()) {
        Ok(())
    } else {
        Err(reason)
    }
}

/// Combine fitted values with any other part of the same item, such as a total.
pub(super) fn encode(kind: TagKind, slot: &Slot, texts: &[&str], mut fit: Fit) -> Fit {
    match slot.form {
        Form::Number if slot.key.is(Location::Asf, "WM/Track") => {
            let number = fit.values.first().and_then(|v| v.parse::<u32>().ok());
            let index = number.and_then(|number| number.checked_sub(1));
            if index.is_none() && !fit.values.is_empty() {
                fit.reason = Some(tr_mark!(
                    "The old Windows Media track index needs a track number from 1 on"
                ));
            }
            fit.values = index.map(|i| i.to_string()).into_iter().collect();
        }
        Form::Number | Form::Total => fit.values = combine(kind, slot, texts, fit.values),
        Form::Rating(scale) => return encode_rating(scale, texts, fit),
        Form::Musicians => {
            fit.values = musicians::replace(texts, &fit.values);
            return fit;
        }
        _ => {}
    }
    // Outside MP4 a total cannot stand alone. Clearing the number also clears its total.
    if kind != TagKind::Mp4 && slot.form != Form::Text {
        let count = fit.values.len();
        fit.values.retain(|value| !value.starts_with('/'));
        if slot.form == Form::Total && fit.values.len() < count {
            fit.reason.get_or_insert(tr_mark!(
                "The file can only have a total together with its number"
            ));
        }
    }
    fit
}

fn encode_rating(scale: Scale, texts: &[&str], fit: Fit) -> Fit {
    let stored = texts.first().copied();
    let stars = fit.values.into_iter().next();
    let text = stars.as_ref().and_then(|stars| scale.write(stars, stored));
    let same = text.as_ref().and_then(|text| scale.read(text)) == stars;
    let reason = if scale == Scale::Windows {
        tr_mark!("Windows has one to five whole stars")
    } else {
        tr_mark!("This field has ratings in steps of 1%")
    };
    Fit {
        values: text.into_iter().collect(),
        reason: fit.reason.or((!same).then_some(reason)),
    }
}

fn combine(kind: TagKind, slot: &Slot, texts: &[&str], values: Vec<String>) -> Vec<String> {
    let atom = kind == TagKind::Mp4;
    if atom && !MP4_PAIRS.contains(&slot.key.name.as_str()) {
        return values;
    }
    let count = if multiple(kind, slot) {
        texts.len()
    } else {
        texts.len().min(1)
    };
    let texts = &texts[..count];
    let mut whole = Vec::new();
    for index in 0..count.max(values.len()) {
        let (number, total) = texts
            .get(index)
            .map_or(("", ""), |text| text.split_once('/').unwrap_or((text, "")));
        let value = values.get(index).map_or("", String::as_str);
        let (number, total) = match slot.form {
            Form::Total => (number, value),
            _ => (value, total),
        };
        whole.push(match (number, total) {
            ("", "") => continue,
            // Only an atom has a place for each.
            (number, "") if !atom => number.to_owned(),
            (number, total) => format!("{number}/{total}"),
        });
    }
    whole
}

/// The key that an item of a kind of metadata has once it is of another kind, such as an `ID3v2`
/// tag of another version.
pub(super) fn converted_key(key: &str, from: TagKind) -> Cow<'_, str> {
    let id3 = from.location() == Location::Id3;
    // Only ID3v2.2 has IDs of three characters. A second tag can be of that version too.
    let upgraded = id3.then(|| id3::upgraded_id(key)).flatten();
    upgraded.map_or(key.into(), Cow::Owned)
}

/// The text items of an `ID3v2` tag as another version of it holds them. The list of musicians stays,
/// as it only goes into the credits once the save has changed it.
pub(super) fn converted(items: &Items, from: TagKind, to: TagKind) -> Cow<'_, Items> {
    if from.location() != Location::Id3 {
        return Cow::Borrowed(items);
    }
    if from == to
        && !items
            .entries()
            .any(|(key, _, _)| id3::upgraded_id(key).is_some())
    {
        return Cow::Borrowed(items);
    }
    let v3 = to == TagKind::Id3v23;
    let has_date = items.contains("TDRC") || items.contains("TYER");
    let mut converted = Vec::new();
    for name in items.keys() {
        let mut values = items.values(name);
        if values.is_empty() {
            continue;
        }
        let mut key = converted_key(name, from);
        if from == to || key != name || key == musicians::LIST || repeated_link(&key) {
            converted.extend(values.into_iter().map(|value| (key.clone(), value.into())));
            continue;
        }
        // They would change the date by then.
        if v3 && has_date && part_of_date(&key) {
            continue;
        }
        if *key == *GENRE {
            if v3 {
                converted.push((key, genre::joined(values).into()));
                continue;
            }
            values = genre::separate(values);
        } else if v3 && year_frame(&key).is_some() {
            let date = date::iso(values[0]);
            let held = [&*date].into_iter().chain(date::shorter(&date));
            let held = held
                .into_iter()
                .find(|date| id3_date(&key, date, true).is_ok());
            // A text without a year stays as it is.
            let text = held.map_or_else(|| values.join(SEPARATOR), str::to_owned);
            converted.push((key, text.into()));
            continue;
        } else if v3 && let Some(date) = date_frame(&key) {
            if items.contains(date) {
                continue;
            }
            key = date.into();
        } else if v3
            && !key.starts_with(CREDIT)
            && !key.starts_with("COMM")
            && !key.starts_with("USLT")
        {
            converted.push((key, values.join(SEPARATOR).into()));
            continue;
        }
        converted.extend(values.into_iter().map(|value| (key.clone(), value.into())));
    }
    let converted: Vec<(Cow<'_, str>, Cow<'_, str>)> = converted;
    let values = converted
        .into_iter()
        .map(|(k, v)| (k, v, super::ItemContent::Value));
    let descriptions = items
        .entries()
        .filter(|(_, _, kind)| *kind == super::ItemContent::Description)
        .filter_map(|(k, v, kind)| {
            let key = converted_key(k, from);
            (key == k || !items.contains(&key)).then_some((key, Cow::Borrowed(v), kind))
        });
    Cow::Owned(values.chain(descriptions).collect())
}
