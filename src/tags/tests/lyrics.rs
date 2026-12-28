//! Lyrics are one text, even when timed, and can have several versions in the same file.

use super::{
    Result, change, contains, edit, fields::FORMATS, fixture, frame, items, read, seed_frames,
};
use crate::tags::{
    self, Custom,
    Field::{Lyrics, Title},
    Fields, Kept, Location, NativeKey, Preview, SaveChange, Use, plan,
};

#[test]
fn lyrics_round_trip_verbatim_in_every_format() -> Result<()> {
    let long = "[01:23.45]Line; with timing and Å文\n".repeat(2200);
    assert!(long.len() > 65_536);
    for ext in FORMATS.into_iter().chain(["mp2"]) {
        let (_dir, path) = fixture(ext)?;
        let mut data = read(&path)?;
        let (location, key) = match ext {
            "mp2" | "mp3" | "aac" | "tta" | "aiff" | "dsf" | "dff" | "wav" => {
                (Location::Id3, "USLT")
            }
            "wv" | "mpc" | "tak" => (Location::Ape, "Lyrics"),
            "m4a" => (Location::Mp4, "©lyr"),
            "mka" | "webm" => (Location::MatroskaAudio, "LYRICS"),
            "wma" => (Location::Asf, "WM/Lyrics"),
            _ => (Location::Vorbis, "LYRICS"),
        };
        for text in [
            "One; two\n\nThird line\n",
            "[00:01.00]Å\n[00:02.03]語",
            "A\r\nB\rC",
            &long,
        ] {
            let edits = edit(Lyrics, text);
            let planned = plan(&data, &edits, None)?;
            let info = Preview::new(&data, &edits, None, Some(&planned));
            assert!(
                info.other.iter().any(|entry| matches!(entry,
                    SaveChange::Field { key: name, after, .. } if name == key && after == &[text]
                )),
                "{ext} {key}"
            );
            data = tags::save::Change::new(&data, planned).save(&path)?;
            assert_eq!(items(&data, location).get(key), [text], "{ext}");
            assert_eq!(data.fields[&Lyrics], [text], "{ext}");
            assert!(!plan(&data, &Fields::new(), None)?.writes(), "{ext}");
        }
        let clear = Fields::from([(Lyrics, Vec::new())]);
        let cleared = change(&data, &clear)?.save(&path)?;
        assert!(!cleared.fields.contains_key(&Lyrics), "{ext}");
    }
    Ok(())
}

#[test]
fn lyrics_in_another_language_and_synchronized_frames_survive() -> Result<()> {
    for version in [3, 4] {
        let (_dir, path) = fixture("mp3")?;
        let first = frame(*b"USLT", 0, b"\0fra\0A\r\nB\rC");
        let later = [
            frame(*b"USLT", 0, b"\0deu\0Zwei"),
            frame(*b"USLT", 0, b"\0engUnsynchronized Lyrics\0Three"),
            frame(*b"SYLT", 0, b"\0eng\x02\x01\0Test\0\0\0\0\x01"),
            frame(*b"TXXX", 0, b"\0LYRICS\0Other"),
        ];
        seed_frames(&path, version, &[first.clone(), later.concat()])?;
        let custom = super::same_version();
        let data = tags::read(&path, &custom)?;
        assert_eq!(data.fields[&Lyrics], ["A\r\nB\rC"]);
        let next = change(&data, &edit(Title, "Test"))?.save(&path)?;
        assert!(contains(&std::fs::read(&path)?, &first));
        let next = change(&next, &edit(Lyrics, "One\nTwo"))?.save(&path)?;
        assert_eq!(next.fields[&Lyrics], ["One\nTwo"]);
        assert_eq!(
            items(&next, Location::Id3).get("USLT"),
            ["One\nTwo", "Zwei"]
        );
        let bytes = std::fs::read(&path)?;
        assert!(contains(&bytes, b"\0fra\0One\nTwo"));
        for other in later {
            assert!(contains(&bytes, &other));
        }
    }
    Ok(())
}

#[test]
fn only_an_edit_adds_the_main_lyrics_field_by_default() -> Result<()> {
    let (_dir, path) = fixture("flac")?;
    let old = "Old; text\r\nin two lines";
    super::fields::seed_comments(&path, &[("UNSYNCEDLYRICS", old)])?;
    let before = read(&path)?;
    assert_eq!(before.fields[&Lyrics], [old]);
    let other = change(&before, &edit(Title, "New title"))?.save(&path)?;
    assert!(!super::vorbis(&other).contains("LYRICS"));
    let data = change(&other, &edit(Lyrics, "Different"))?.save(&path)?;
    assert_eq!(super::vorbis(&data).get("UNSYNCEDLYRICS"), [old]);
    assert_eq!(data.fields[&Lyrics], ["Different"]);
    let mut custom = Custom::default();
    let main = NativeKey::new(Location::Vorbis, "LYRICS");
    let other = NativeKey::new(Location::Vorbis, "UNSYNCEDLYRICS");
    custom.choose(
        Lyrics,
        Some(vec![main.with(Use::Read), other.with(Use::Update)]),
    );
    let before = tags::read(&path, &custom)?;
    let data = change(&before, &edit(Lyrics, "Only the second"))?.save(&path)?;
    assert_eq!(super::vorbis(&data).get("LYRICS"), ["Different"]);
    assert_eq!(
        super::vorbis(&data).get("UNSYNCEDLYRICS"),
        ["Only the second"]
    );
    assert!(plan(&data, &Fields::new(), Some(&Kept::default()))?.is_empty());
    Ok(())
}

#[test]
fn info_names_both_lyrics_fields_unless_ape_is_read_only() -> Result<()> {
    let (_dir, path) = fixture("mp3")?;
    let ape = super::settings(|rules| {
        rules.choose(tags::Format::Mp3, Location::Ape, Use::Write);
        rules.choose(tags::Format::Mp3, Location::Id3, Use::Remove);
    });
    tags::write(&path, &edit(Lyrics, "Earlier"), &ape)?;
    let mut custom = Custom::default();
    for (both, text) in [(true, "For both"), (false, "ID3 alone")] {
        if !both {
            let id3 = NativeKey::new(Location::Id3, "USLT");
            let ape = NativeKey::new(Location::Ape, "Lyrics");
            custom.choose(Lyrics, Some(vec![id3, ape.with(Use::Read)]));
        }
        let data = tags::read(&path, &custom)?;
        let edits = edit(Lyrics, text);
        let planned = plan(&data, &edits, None)?;
        let info = Preview::new(&data, &edits, None, Some(&planned));
        let shown = |name| {
            info.other.iter().any(|entry| {
                matches!(entry,
                    SaveChange::Field { key, after, .. } if key == name && after == &[text]
                )
            })
        };
        assert!(shown("USLT"));
        assert_eq!(shown("Lyrics"), both);
        let after = tags::save::Change::new(&data, planned).save(&path)?;
        assert_eq!(items(&after, Location::Id3).get("USLT"), [text]);
        assert_eq!(items(&after, Location::Ape).get("Lyrics"), ["For both"]);
    }
    Ok(())
}

/// Clearing the displayed language cannot make a different one disappear on a later save.
#[test]
fn clearing_lyrics_and_removing_a_field_are_distinct() -> Result<()> {
    let (_dir, path) = fixture("mp3")?;
    let key = "USLT:verse";
    let frames = [
        frame(*b"USLT", 0, b"\0fraverse\0First"),
        frame(*b"USLT", 0, b"\0deuverse\0Second"),
    ];
    seed_frames(&path, 4, &frames)?;
    let mut custom = Custom::default();
    let own = NativeKey::new(Location::Id3, key);
    custom.choose(Lyrics, Some(vec![own.clone()]));
    let data = tags::read(&path, &custom)?;
    let data = change(&data, &edit(Lyrics, "Changed"))?.save(&path)?;
    assert!(contains(&std::fs::read(&path)?, b"\0fraverse\0Changed"));
    assert_eq!(items(&data, Location::Id3).get(key), ["Changed", "Second"]);
    let mut kept = Kept::default();
    let clear = Fields::from([(Lyrics, Vec::new())]);
    assert!(plan(&data, &clear, None).is_err());
    let planned = plan(&data, &clear, Some(&kept))?;
    kept.apply(planned.library.clone());
    let after = tags::save::Change::new(&data, planned).save(&path)?;
    assert_eq!(items(&after, Location::Id3).get(key), ["Second"]);
    assert!(!plan(&after, &Fields::new(), Some(&kept))?.writes());

    seed_frames(&path, 4, &frames)?;
    custom.choose(Lyrics, Some(vec![own.with(Use::Remove)]));
    let data = tags::read(&path, &custom)?;
    let after = change(&data, &Fields::new())?.save(&path)?;
    assert!(after.tags.get(Location::Id3).is_none());
    Ok(())
}

#[test]
fn matroska_lyrics_at_other_levels_and_in_other_languages_stay() -> Result<()> {
    let (_dir, path) = fixture("mka")?;
    let at = Location::MatroskaAudio;
    let levels = ["30:LYRICS", "50:LYRICS", "30:LYRICS@GER"];
    let mut custom = Custom::default();
    custom.choose(
        Lyrics,
        Some(levels.map(|key| NativeKey::new(at, key)).into()),
    );
    tags::write(&path, &edit(Lyrics, "Earlier"), &custom)?;
    let data = read(&path)?;
    assert_eq!(data.fields[&Lyrics], ["Earlier"]);
    let data = change(&data, &edit(Lyrics, "Changed"))?.save(&path)?;
    assert_eq!(items(&data, at).get("LYRICS"), ["Changed"]);
    for key in levels {
        assert_eq!(items(&data, at).get(key), ["Earlier"]);
    }
    Ok(())
}

#[test]
fn lyrics_in_successive_id3_tags_are_matched_by_language() -> Result<()> {
    let (_dir, path) = fixture("mp3")?;
    let first = super::tag(4, 0, &frame(*b"USLT", 0, b"\0eng\0First"));
    let later = [
        frame(*b"USLT", 0, b"\0eng\0Older"),
        frame(*b"USLT", 0, b"\0spa\0Another"),
    ];
    let second = super::tag(4, 0, &later.concat());
    super::seed_tag(&path, &[first, second].concat())?;
    let data = read(&path)?;
    assert_eq!(
        items(&data, Location::Id3).get("USLT"),
        ["First", "Another"]
    );
    let after = change(&data, &edit(Lyrics, "New"))?.save(&path)?;
    assert_eq!(items(&after, Location::Id3).get("USLT"), ["New", "Another"]);
    Ok(())
}

#[test]
fn lyrics_kept_in_the_library_can_go_into_a_newly_writable_field() -> Result<()> {
    let (_dir, path) = fixture("flac")?;
    let mut custom = Custom::default();
    let main = NativeKey::new(Location::Vorbis, "LYRICS");
    custom.choose(Lyrics, Some(vec![main.with(Use::Read)]));
    let before = tags::read(&path, &custom)?;
    let mut kept = Kept::default();
    let text = "Kept\nfor now";
    let planned = plan(&before, &edit(Lyrics, text), Some(&kept))?;
    assert!(!planned.writes());
    kept.apply(planned.library);
    let data = read(&path)?;
    let planned = plan(&data, &Fields::new(), Some(&kept))?;
    let after = tags::save::Change::new(&data, planned).save(&path)?;
    assert_eq!(after.fields[&Lyrics], [text]);
    Ok(())
}
