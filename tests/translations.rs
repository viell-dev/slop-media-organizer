//! Run library checks with conspicuous translations in their own process. Other tests rely on
//! the original English messages.

use std::{
    fs, io,
    path::Path,
    sync::{Once, atomic::AtomicBool},
    time::Duration,
};

use media_organizer::{
    folder::{Column, Columns, Computed, ComputedId, Records, credits::Credits, names},
    grid::{CellId, Grid, RecordId},
    issues::Issue,
    library::{Content, Job, LibraryId, Presence, Refresh, Saver, Store, refresh},
    rename::{Found, Replacement, Replacements},
    subtracks::{self, Beside, Draft, Sheet},
    tags::{
        self, Container, Custom, CustomId, CustomTag, Error, Field, Fields, Format, Id3Version,
        Kept, Location, NativeKey, Part, TagKind, Use,
    },
    translation,
};

fn start() {
    static START: Once = Once::new();
    START.call_once(|| translation::start_test_language(include_str!("../po/media-organizer.pot")));
}

fn translated(text: &str) {
    assert!(text.starts_with('⟦') && text.ends_with('⟧'), "{text}");
}

#[test]
fn quotation_marks_are_those_of_the_language() {
    start();
    let quoted = media_organizer::translation::quoted("{x}");
    translated(&quoted);
    assert!(quoted.contains("“{x}”"), "{quoted}");
}

#[test]
fn the_first_library_has_its_name_in_the_language_until_it_gets_another() {
    start();
    let dir = tempfile::tempdir().unwrap();
    let mut store = Store::open(&dir.path().join("library.sqlite3")).unwrap();
    let first = store.libraries().unwrap().remove(0);
    translated(&first.name);
    assert!(first.name.contains("My Library"));
    let renamed = store.name_library(Some(first.id), "Music").unwrap();
    assert_eq!(renamed.name, "Music");
    assert_eq!(store.libraries().unwrap()[0], renamed);
    assert_eq!(store.name_library(Some(first.id), "").unwrap(), first);
    assert_eq!(store.libraries().unwrap()[0], first);
}

#[test]
fn the_labels_in_metadata_settings_leave_the_codes_and_file_names_alone() {
    start();
    for usage in Use::ALL {
        translated(usage.title());
        assert_eq!(Use::from_code(usage.code()), Some(usage));
    }
    assert_eq!(Use::Take.code(), "take");
    translated(Id3Version::Same.title());
    assert_eq!(Id3Version::Same.code(), "same");
    translated(Location::Vorbis.title());
    assert_eq!(Location::Vorbis.code(), "vorbis");
    translated(TagKind::VorbisLegacy.name());
    translated(TagKind::MatroskaAudio.name());
    assert_eq!(TagKind::MatroskaAudio.name(), Format::MatroskaAudio.title());
    assert_eq!(
        Error::NotRemoved(TagKind::VorbisLegacy, "reason").to_string(),
        "The Vorbis comment (not UTF-8) tag cannot be removed: reason"
    );
    assert_eq!(
        Error::ReadOnly(TagKind::MatroskaAudio).to_string(),
        "The Matroska audio tag marks something as read-only that this would change"
    );
    let formats = [
        (Format::Mp3, "MP3"),
        (Format::Video(Container::MpegTs), "TS"),
        (Format::Rf64, "RF64"),
        (Format::Bw64, "BW64"),
    ];
    for (format, label) in formats {
        translated(format.title());
        assert_eq!(format.label(), label);
    }
    for (format, label) in [
        (Format::OggFlac, "Ogg FLAC"),
        (Format::Cd, "CD"),
        (Format::Video(Container::Dvd), "DVD"),
        (Format::Video(Container::BluRay), "Blu-ray"),
    ] {
        assert_eq!(format.title(), label);
        assert_eq!(format.label(), label);
    }
}

#[test]
fn tag_mapping_explains_the_problem_without_changing_the_field() {
    start();
    let before = Custom::default();
    let mut custom = before.clone();
    let id = CustomId(1);
    let tag = Field::Custom(id);
    custom.insert(CustomTag::named(id, "Shelf {tag}"));
    let reason = custom.check_defaults(&[tag]).unwrap_err();
    translated(&reason);
    assert!(reason.contains("Shelf {tag}"));
    let mut key = NativeKey::new(Location::Vorbis, "artist");
    custom.choose(tag, Some(vec![key.clone()]));
    let error = custom.checked(&before).unwrap_err();
    assert_eq!((error.field, error.part), (tag, Part::Key(0)));
    translated(&error.to_string());
    translated(&error.reason);
    assert!(error.reason.contains("ARTIST"));
    assert!(error.reason.contains(Field::Artist.display_name()));
    key.name = "shelf".into();
    custom.choose(tag, Some(vec![key]));
    let checked = custom.checked(&before).unwrap();
    assert_eq!(checked.keys(tag).next().unwrap().name, "SHELF");
    assert_eq!(checked.display_name(tag), "Shelf {tag}");
}

#[test]
fn a_new_name_cannot_be_a_tag_in_either_language() {
    start();
    let id = CustomId(1);
    let original = Custom::from_iter([CustomTag::named(id, "Shelf")]);
    for name in [Field::Title.english_name(), Field::Title.display_name()] {
        let name = format!("  {}  ", name.to_uppercase());
        for before in [Custom::default(), original.clone()] {
            let mut custom = before.clone();
            let mut tag = original.get(id).unwrap().clone();
            tag.name.clone_from(&name);
            custom.insert(tag);
            let error = custom.checked(&before).unwrap_err();
            assert_eq!(error.part, Part::Name);
            translated(&error.reason);
            assert!(error.reason.contains(name.trim()));
        }
    }
}

#[test]
fn an_older_custom_tag_keeps_its_name_when_the_language_changes() {
    start();
    let id = CustomId(1);
    let field = Field::Custom(id);
    let name = Field::Title.display_name();
    let mut tag = CustomTag::named(id, "Shelf");
    name.clone_into(&mut tag.name);
    let before = Custom::from_iter([tag]);
    let mut draft = before.clone();
    draft.choose(field, Some(vec![NativeKey::new(Location::Vorbis, "OTHER")]));
    let mut custom = draft.checked_together(&before).unwrap();
    let label = custom.display_name(field);
    assert_ne!(label, name);
    assert!(label.contains(name));
    assert_eq!(custom.english_name(field), name);
    assert_eq!(custom.get(id).unwrap().name, name);
    assert_eq!(custom.keys(field).next().unwrap().name, "OTHER");
    let columns = Columns::new(custom.clone());
    let title = |tag| columns.title(columns.field(Column::Tag(tag)).unwrap());
    assert_eq!(title(Field::Title), name);
    assert_eq!(title(field), label);
    let (_, key) = names::placeholders(&custom)
        .find(|(f, _)| *f == field)
        .unwrap();
    assert_eq!(key, format!("%{}%", name.to_lowercase().replace(' ', "")));

    let mut renamed = custom.clone();
    renamed.insert(CustomTag::named(id, "Shelf"));
    assert_eq!(
        renamed.checked(&custom).unwrap().display_name(field),
        "Shelf"
    );
    custom.remove(id);
    assert_eq!(custom.display_name(field), "");
}

#[test]
fn unavailable_bulk_choices_name_the_field_and_its_allowed_uses() {
    start();
    let mut custom = Custom::default();
    for (field, location, name) in [
        (Field::Pictures, Location::Id3, "APIC"),
        (Field::PrivateFrames, Location::Id3, "PRIV:PeakValue"),
    ] {
        let key = NativeKey::new(location, name);
        custom.choose(field, Some(vec![key.clone()]));
        let reason = custom.check_bulk_use(&[field], Use::Read).unwrap_err();
        translated(&reason);
        assert!(
            reason.contains(field.display_name()) && reason.contains(name),
            "{reason}"
        );
        for usage in key.uses(field) {
            assert!(reason.contains(usage.title()), "{reason}");
        }
    }
}

#[test]
fn the_save_warning_keeps_the_file_name_and_the_values_that_would_be_lost() {
    start();
    let dir = tempfile::tempdir().unwrap();
    let name = Path::new("Track {heading}.mp3");
    let path = dir.path().join(name);
    let mut bytes = include_bytes!("fixtures/tone.mp3").to_vec();
    let mut legacy = [0; 128];
    legacy[..3].copy_from_slice(b"TAG");
    let title = "Song {tag}";
    legacy[3..][..title.len()].copy_from_slice(title.as_bytes());
    legacy[127] = 255; // No genre, so only the title is lost.
    bytes.extend(legacy);
    fs::write(&path, &bytes).unwrap();

    let mut custom = Custom::default();
    let mut rules = custom.rules().clone();
    rules.choose(Format::Mp3, Location::Id3v1, Use::Remove);
    custom.set_rules(rules);
    let mut records = Records::new(dir.path().into(), vec![name.into()], custom.clone());
    records.set(RecordId(0), Ok(tags::read(&path, &custom).unwrap()));
    records.review(std::iter::empty());
    let issues = records.issues();
    let [(warning, RecordId(0))] = &issues[..] else {
        panic!("{issues:?}");
    };
    let heading = translation::find("Save removes values");
    translated(heading);
    let shown = warning.title();
    translated(&shown);
    assert!(
        shown.contains(heading) && shown.contains("Track {heading}.mp3"),
        "{shown}"
    );
    translated(&warning.reason());
    assert!(warning.reason().contains("ID3v1"));
    let detail = warning.detail().unwrap();
    translated(&detail);
    assert!(
        detail.contains(title) && detail.contains(Field::Title.display_name()),
        "{detail}"
    );
    assert_eq!(fs::read(path).unwrap(), bytes);
}

#[test]
fn issue_headings_keep_the_subtrack_number_and_technical_details() {
    start();
    let issue = Issue::new("Failed", "Album {song}.flac", "Reason", "Details").of_song(Some(17));
    let title = issue.title();
    translated(&title);
    assert!(title.contains("17") && title.contains("Album {song}.flac"));
    assert_eq!(issue.detail().as_deref(), Some("Details"));
}

#[test]
fn the_same_edit_has_a_translated_refusal_or_a_library_note_and_an_english_diagnostic() {
    start();
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let file = "tone.m4a";
    let custom = Custom::default();
    let data = tags::read(&dir.join(file), &custom).unwrap();
    let field = Field::TrackNumber;
    let edits = Fields::from([(field, vec!["A1".to_owned()])]);
    let reason = "M4A stores numbers from 1 to 65535 without leading zeros";
    let shown = translation::find(reason);
    translated(shown);

    let error = tags::plan(&data, &edits, None).unwrap_err();
    assert_eq!(error.to_string(), format!("Track: {reason}"));
    let message = error.describe(&custom);
    translated(&message);
    assert!(message.contains(field.display_name()) && message.contains(shown));
    let plan = tags::plan(&data, &edits, Some(&Kept::default())).unwrap();
    let saved = plan.library[&field].as_ref().unwrap();
    assert_eq!(saved.values, ["A1"]);
    assert_eq!(saved.in_file, [""; 0]);

    for in_library in [false, true] {
        let mut records = Records::new(dir.clone(), vec![file.into()], custom.clone());
        if in_library {
            records = records.with_library(vec![Some(Kept::default())]);
        }
        let cell = CellId {
            record: RecordId(0),
            field: records.columns().field(Column::Tag(field)).unwrap(),
        };
        records.set(
            cell.record,
            Ok(tags::read(&dir.join(file), &custom).unwrap()),
        );
        let mut grid = Grid::new(Box::new(records));
        assert!(grid.edit(cell, "A1"));
        if in_library {
            assert_eq!(grid.invalid_reason(cell), None);
            let note = grid.remark(cell).unwrap();
            translated(&note);
            assert!(note.contains(shown));
            let records = grid.source::<Records>().unwrap();
            records.review(grid.changes());
            let previews = records.previews(std::iter::empty());
            let entry = &previews[0].preview.library[0];
            assert_eq!(entry.field, field);
            assert_eq!(entry.reason, shown);
            assert_eq!(entry.values, saved.values);
            assert_eq!(entry.in_file, saved.in_file);
        } else {
            assert_eq!(grid.invalid_reason(cell), Some(shown));
            assert!(grid.remark(cell).is_none());
        }
    }
}

#[test]
fn an_invalid_custom_value_names_the_users_tag_only_in_the_editor() {
    start();
    let mut custom = Custom::default();
    let id = CustomId(72);
    let name = "Shelf {reason}";
    custom.insert(CustomTag::named(id, name));
    let reason = "Text contains an empty value";
    let error = Error::InvalidValue {
        field: Field::Custom(id),
        reason,
    };
    let message = error.describe(&custom);
    translated(&message);
    let shown = translation::find(reason);
    translated(shown);
    assert!(message.contains(name) && message.contains(shown));
    let removed = error.describe(&Custom::default());
    assert!(removed.contains(Field::Custom(id).display_name()));
    assert_eq!(error.to_string(), format!("Custom tag: {reason}"));
}

#[test]
fn a_save_failure_translates_the_explanation_but_keeps_the_cause_and_diagnostic() {
    start();
    let custom = Custom::default();
    let cause = "encoder {message} failed";
    let error = Error::Write(io::Error::other(cause).into());
    let shown = error.describe(&custom);
    translated(&shown);
    assert!(shown.contains(translation::find("Cannot save audio metadata")));
    assert!(shown.contains(cause));
    assert_eq!(
        error.to_string(),
        format!("Cannot save audio metadata: {cause}")
    );

    let tag = TagKind::VorbisLegacy;
    let error = Error::ReadOnly(tag);
    let shown = error.describe(&custom);
    translated(&shown);
    assert!(shown.contains(tag.name()));
    assert!(!error.to_string().contains('⟦'));

    let reason = "it has tags of several songs";
    let error = Error::DsdLayout(reason);
    let shown = error.describe(&custom);
    translated(&shown);
    translated(translation::find(reason));
    assert!(shown.contains(translation::find(reason)));
    assert_eq!(
        error.to_string(),
        format!("The DSD file cannot take the tags: {reason}")
    );
}

#[test]
fn the_save_of_an_old_edit_reports_the_conflict_in_the_chosen_language() {
    start();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("song.wav");
    fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tone.wav"),
        &path,
    )
    .unwrap();
    let custom = Custom::default();
    let mut records = Records::new(
        dir.path().to_owned(),
        vec!["song.wav".into()],
        custom.clone(),
    );
    let record = RecordId(0);
    records.set(record, tags::read(&path, &custom));
    let edits = |value: &str| Fields::from([(Field::Title, vec![value.to_owned()])]);
    let job = Job::new(&records, record, &edits("Mine"), None);
    tags::write(&path, &edits("Newer"), &custom).unwrap();
    let saver = Saver::new(dir.path().join("library.db"));
    let mut outcomes = Vec::new();
    saver.write(&[job], &custom, &AtomicBool::new(false), |outcome| {
        outcomes.push(outcome);
        true
    });
    let outcome = outcomes.pop().unwrap();
    let reason = outcome.result.unwrap_err();
    translated(&reason);
    assert!(reason.contains("Another program has changed this file"));
    assert_eq!(outcome.tags.unwrap().fields[&Field::Title], ["Newer"]);
    assert_eq!(
        tags::read(&path, &custom).unwrap().fields[&Field::Title],
        ["Newer"]
    );
}

#[test]
fn the_index_keeps_english_and_translates_a_problem_after_reopening() {
    start();
    let dir = tempfile::tempdir().unwrap();
    let database = dir.path().join("library.db");
    let music = dir.path().join("Music");
    fs::create_dir(&music).unwrap();
    fs::write(music.join("unknown.mp3"), b"not audio").unwrap();
    let mut store = Store::open(&database).unwrap();
    store.add_root(LibraryId(1), &music).unwrap();
    refresh(
        &mut store,
        &Refresh::default(),
        1.try_into().unwrap(),
        &AtomicBool::new(false),
        |_| true,
    )
    .unwrap();
    drop(store);

    let store = Store::open(&database).unwrap();
    let mut entry = store.entries().unwrap().pop().unwrap();
    let Content::Unreadable { reason, error } = &entry.content else {
        panic!("the file has no audio");
    };
    assert_eq!(&**reason, "Not a recognized audio file");
    assert!(error.starts_with("Cannot read audio metadata: "));
    let (shown, detail) = entry.problem().unwrap();
    translated(&shown);
    assert_eq!(detail, &**error);
    assert_eq!(entry.note().unwrap(), shown);

    for presence in [Presence::Missing, Presence::Unreachable] {
        entry.presence = presence;
        assert!(entry.problem().is_none());
        translated(&entry.note().unwrap());
    }
}

#[test]
fn windows_filename_problems_stay_in_english_in_the_index() {
    use media_organizer::issues::access_reason;

    start();
    for key in [
        "its name is not valid Unicode",
        "Windows takes its name for another one",
    ] {
        let error = io::Error::new(io::ErrorKind::InvalidFilename, key);
        let shown = access_reason(&error);
        translated(&shown);
        assert_eq!(shown, translation::find(key));
        let error = Error::from(error);
        let Content::Unreadable { reason, .. } = Content::from(&error) else {
            unreachable!();
        };
        assert_eq!(&*reason, format!("Cannot access the file: {key}"));
        assert!(error.reason().contains(&shown));
    }
    let raw = "BPM is read-only";
    translated(translation::find(raw));
    assert_eq!(
        access_reason(&io::Error::new(io::ErrorKind::InvalidFilename, raw)),
        raw
    );
}

#[test]
fn file_problems_translate_known_reasons_and_preserve_arbitrary_details() {
    start();
    let error = Error::Sheet(io::ErrorKind::PermissionDenied.into());
    let shown = error.reason();
    translated(&shown);
    let denied = translation::find("permission denied");
    translated(denied);
    assert!(shown.contains(denied));
    let Content::Unreadable { reason, .. } = Content::from(&error) else {
        unreachable!();
    };
    assert_eq!(
        &*reason,
        "The CUE sheet beside it could not be read: permission denied"
    );

    let cause = "raw: {reason} (123)";
    let error = Error::from(io::Error::other(cause));
    translated(&error.reason());
    assert!(error.reason().contains(cause));
    let error = Error::NotPlayable(format!("the player reported an error ({cause})"));
    let shown = error.reason();
    translated(&shown);
    assert!(shown.contains(cause));
    assert_eq!(shown, error.describe(&Custom::default()));
    assert_eq!(
        error.to_string(),
        format!("The file cannot be played: the player reported an error ({cause})")
    );

    let mut records = Records::new(
        Path::new("Music").to_owned(),
        vec!["a.ogg".into()],
        Custom::default(),
    );
    let key = "This kind of Ogg file is not supported";
    records.set(RecordId(0), Err(Error::UnsupportedFormat(key)));
    let (issue, _) = records.issues().pop().unwrap();
    translated(&issue.reason());
    assert_eq!(issue.detail(), None);
}

#[test]
fn subtrack_problems_name_the_lists_and_keep_the_song_titles() {
    use media_organizer::tags::{InFile, Items, Tags};
    start();
    let sheet = "FILE \"a.wav\" WAVE\n\
                 TRACK 01 AUDIO\nTITLE \"One\"\nINDEX 01 00:00:00\n\
                 TRACK 02 AUDIO\nTITLE \"Song {source}\"\nINDEX 01 01:00:00\n\
                 TRACK 03 AUDIO\nTITLE \"Three\"\nINDEX 01 02:00:00\n";
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("a.cue"), sheet).unwrap();
    let beside = Beside::read(&dir.path().join("a.wav")).unwrap().unwrap();
    let other = sheet
        .replace("Song {source}", "Other {song}")
        .replace("Three", "Third");
    let items = Items::from_iter([("CUESHEET", other.as_str())]);
    let tags = Tags::from_iter([(TagKind::Vorbis, items)]);
    let file = InFile {
        format: Format::Flac,
        tags: &tags,
        custom: &Custom::default(),
    };
    let check =
        |seconds| subtracks::check(file, Some(&beside), Duration::from_secs(seconds)).unwrap();
    let mismatch = check(180);
    translated(&mismatch.reason);
    assert!(
        mismatch
            .reason
            .contains(translation::find("CUE sheet beside it"))
    );
    let list = translation::find("list in {field}").replace("{field}", "CUESHEET");
    translated(&list);
    assert!(mismatch.reason.contains(&list));
    let detail = mismatch.detail.unwrap();
    assert!(detail.contains("CUESHEET"));
    assert!(detail.contains("Song {source}") && detail.contains("Other {song}"));
    assert_eq!(detail.lines().count(), 4);
    for line in detail.lines() {
        translated(line);
    }
    for (seconds, count) in [(90, "1 subtrack"), (30, "2 subtracks")] {
        let late = check(seconds);
        translated(&late.reason);
        assert!(late.reason.contains(count));
        assert_eq!(late.detail, None);
    }
}

#[test]
fn the_subtrack_editor_explains_why_it_cannot_use_an_edit_or_a_sheet() {
    start();
    let mut draft = Draft::new(Vec::new(), &[], Duration::from_secs(10), &[]);
    translated(draft.join(0).unwrap_err());
    translated(draft.divide(100).unwrap_err());
    assert_eq!(draft.count(), 1);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("empty.cue");
    fs::write(&path, "").unwrap();
    translated(&Sheet::read(&path).unwrap_err().to_string());
    assert_eq!(
        Sheet::new("").unwrap_err().to_string(),
        "It has fewer than two songs."
    );
}

#[test]
fn the_headings_of_file_columns_leave_the_column_keys_english() {
    start();
    let columns = Columns::new(Custom::default());
    for (column, key) in [
        (Column::FileName, "file-name"),
        (Column::Format, "format"),
        (Column::Duration, "duration"),
        (Column::Bitrate, "bitrate"),
        (Column::SampleRate, "sample-rate"),
        (Column::Channels, "channels"),
        (Column::Resolution, "resolution"),
        (Column::Size, "size"),
        (Column::Folder, "folder"),
        (Column::Kept, "only-in-library"),
    ] {
        let field = columns.field(column).unwrap();
        translated(&columns.title(field));
        assert_eq!(column.key(), key);
    }
}

#[test]
fn a_file_name_rule_has_a_translated_description_and_still_works_literally() {
    start();
    let rule = names::Rule {
        enabled: true,
        action: names::Action::Replace,
        text: "_{replacement}_".to_owned(),
        replacement: "  ".to_owned(),
    };
    let shown = rule.to_string();
    translated(&shown);
    assert!(shown.contains(&names::visible(&rule.text)));
    assert!(shown.contains(&names::visible("  ")));
    assert_eq!(rule.apply("Song_{replacement}_1".to_owned()), "Song  1");
    for text in ["", " ", "  ", "{text}"] {
        translated(&names::visible(text));
    }
    let unknown = names::PatternError::Unknown("a{placeholder}".to_owned()).to_string();
    translated(&unknown);
    assert!(unknown.contains("%a{placeholder}%"));
    translated(names::Skip::NoMatch.reason());
}

#[test]
fn only_the_builtin_column_with_its_original_name_has_a_translated_title() {
    start();
    let mut builtin = Computed::built_in().pop().unwrap();
    let mut own = builtin.clone();
    own.id = ComputedId(2);
    let columns = Columns::new(Custom::default()).with_computed(vec![builtin.clone(), own].into());
    let title = |id| columns.title(columns.field(Column::Computed(id)).unwrap());
    translated(&title(builtin.id));
    assert_eq!(builtin.name, "Full title");
    assert_eq!(title(ComputedId(2)), "Full title");
    builtin.name = "My {title}".into();
    assert_eq!(builtin.display_name(), "My {title}");
}

#[test]
fn the_label_of_a_file_name_replacement_does_not_decide_when_to_use_it() {
    start();
    let rules = Replacements::default();
    for rule in &rules.0 {
        assert!(!rule.is_own());
        translated(rule.systems());
    }
    assert_eq!(rules.clean("a/b:c", false), "a_b_c");
    let own = Replacement {
        on: true,
        found: Found::Text("Windows".to_owned()),
        with: "x".to_owned(),
    };
    assert!(own.is_own());
    assert_eq!(own.systems(), "");
}

#[test]
fn credits_explain_when_the_file_has_not_been_read() {
    start();
    let records = Records::new("Music".into(), vec!["song.wav".into()], Custom::default());
    let grid = Grid::new(Box::new(records));
    let Err(reason) = Credits::new(&grid, &[RecordId(0)]) else {
        panic!("no tags have been read");
    };
    translated(reason);
}

#[test]
fn picture_types_are_translated_only_for_display() {
    use media_organizer::tags::pictures::{Encoding, Kind, Picture, fit};

    start();
    for kind in Kind::all() {
        translated(&kind.title());
        assert!(kind.file_name().is_ascii());
    }
    assert_eq!(Kind::FRONT.file_name(), "cover");
    assert_eq!(Kind::all().nth(1).unwrap().file_name(), "back");
    assert_eq!(Kind::all().nth(4).unwrap().file_name(), "lead-artist");
    assert_eq!(Kind::OTHER.file_name(), "other");
    assert_eq!(Encoding::Jpeg.title(), "JPEG");
    translated(Encoding::Unknown.title());
    translated(&Picture::with(b"not an image").unwrap_err());

    let picture = Picture::with(b"\xff\xd8\xff\xe0picture").unwrap();
    translated(&picture.name());
    translated(&picture.about());
    translated(&picture.facts(None)[1]);
    let stored = fit(Format::Mp3, Location::Id3, &[], vec![picture.clone(); 3]).unwrap();
    assert_eq!(stored[1].description, "Cover (front)");
    assert_eq!(stored[2].description, "Cover (front) (2)");
    for generated in stored {
        assert_eq!(generated.own_description(), "");
        assert_eq!(generated.name(), Kind::FRONT.title());
    }
    let own = picture.described(Kind::OTHER, "My {description}");
    assert_eq!(own.own_description(), "My {description}");
    translated(&own.name());
    assert!(own.name().contains("My {description}"));
    assert!(format!("{own:?}").starts_with("Other “My {description}”, JPEG, 11 bytes "));
}

#[test]
fn picture_notes_count_files_before_translating_the_reasons() {
    use media_organizer::{
        folder::pictures::{Chosen, Pictures, UNREADABLE},
        tags::pictures::{Kind, Picture},
    };

    start();
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let custom = Custom::default();
    let names = [
        "tone.webm",
        "tone.wv",
        "tone.wv",
        "tone.m4a",
        "tone.mp3",
        "tone.flac",
    ];
    let mut records = Records::new(
        dir.clone(),
        names.iter().map(Into::into).collect(),
        custom.clone(),
    );
    let all = [0, 1, 2, 3, 4, 5].map(RecordId);
    for (record, name) in all.into_iter().zip(names) {
        records.set(record, tags::read(&dir.join(name), &custom));
    }
    let grid = Grid::new(Box::new(records));
    translated(&Chosen::new(&grid, &[RecordId(0)]).unwrap_err());
    let chosen = Chosen::new(&grid, &all).unwrap();
    assert_eq!(chosen.files, all[1..]);
    let found = vec![
        Ok(vec![]),
        Ok(vec![]),
        Ok(vec![]),
        Err(UNREADABLE),
        Err(UNREADABLE),
    ];
    let mut pictures = Pictures::new(&grid, chosen, found);
    let picture = Picture::with(b"\xff\xd8first").unwrap();
    let row = pictures.add(&picture);
    pictures.describe(row, Kind::FRONT, "Cover");
    let notes = pictures.notes(&pictures.outcome(&grid));
    assert_eq!(notes.len(), 3, "{notes:?}");
    for note in &notes {
        translated(note);
    }
    let unreadable = translation::find(UNREADABLE);
    translated(unreadable);
    assert!(
        notes
            .iter()
            .any(|note| note.contains(unreadable) && note.contains('2'))
    );
    let row = pictures.add(&Picture::with(b"\xff\xd8second").unwrap());
    pictures.describe(row, Kind::FRONT, "Second");
    let refusal = pictures.outcome(&grid).refusal().unwrap();
    translated(&refusal);
    assert!(refusal.contains('2'));
    assert!(refusal.contains(translation::find(
        "An APE tag can only have one picture of each type"
    )));
}

fn song(folder: &Path, id: i64, name: &str) -> media_organizer::rename::Song {
    use media_organizer::{
        library::{Entry, FileId, RootId},
        rename::Song,
    };

    let path = folder.join(name);
    let source = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/tone")
        .with_extension(path.extension().unwrap());
    fs::copy(source, &path).unwrap();
    let entry = Entry {
        id: FileId(id),
        root: RootId(1),
        path: path.clone(),
        stamp: None,
        content: Content::Unread,
        kept: Kept::default(),
        presence: Presence::Found,
        within: None,
    };
    Song {
        path,
        base: folder.to_owned(),
        in_library: true,
        entry,
    }
}

#[test]
fn the_rename_preview_translates_labels_and_conflicts_but_keeps_the_file_names() {
    use media_organizer::rename::{Part, Selection, Template, Value, outline};

    start();
    let custom = Custom::default();
    for &value in Value::about_the_file() {
        translated(&value.title(&custom));
        assert_eq!(Value::from_key(&value.key()), Some(value));
    }
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path();
    let song = song(folder, 1, "My {file}.flac");
    let mut selection = Selection::new(
        vec![song],
        custom.clone(),
        std::collections::HashSet::new(),
        vec![folder.to_owned()],
    );
    let [mut template, _] = Template::built_in();
    template.file = vec![
        Part::value(Value::FileName),
        Part::text(" - "),
        Part::value(Value::Quality),
    ];
    let preview = outline(&template.file, &custom);
    assert!(preview.contains(&*Value::Quality.title(&custom)));
    let replacements = Replacements::default();
    let plan = selection.plan(&template, &replacements);
    let to = folder.join("My {file} - Lossless.flac");
    assert_eq!(plan.songs[0].to.as_ref(), Some(&to));
    assert_eq!(plan.songs[0].errors, [""; 0]);
    fs::write(&to, b"already there").unwrap();
    selection.refresh();
    let plan = selection.plan(&template, &replacements);
    translated(&plan.songs[0].errors[0]);
    assert_eq!(fs::read(&to).unwrap(), b"already there");

    template.file.clear();
    let plan = selection.plan(&template, &replacements);
    assert!(plan.songs[0].to.is_none());
    let instead = &plan.songs[0].name;
    translated(instead);
    assert!(instead.contains("My {file}.flac"), "{instead}");
    translated(&plan.songs[0].errors[0]);
}

#[test]
fn deletion_explains_which_folder_it_protects_and_where_it_is() {
    use media_organizer::delete::{Deletion, Guard, Refusal, Vital, What};

    start();
    let dir = tempfile::tempdir().unwrap();
    let protected = dir.path().join("Protected");
    fs::create_dir(&protected).unwrap();
    let stop = AtomicBool::new(false);
    let refused = |folder: &Path, guard: &Guard| {
        let Err(Refusal::Because(reason)) =
            Deletion::find(What::Folder(folder.to_owned()), guard, &stop)
        else {
            panic!("expected a refusal for {folder:?}");
        };
        translated(&reason);
        reason
    };
    for (what, itself, within) in [
        (
            Vital::Home,
            "This is your home folder.",
            "This folder has your home folder in it.",
        ),
        (
            Vital::Index,
            "The app keeps its library index in this folder.",
            "The app keeps its library index in a folder inside this one.",
        ),
        (
            Vital::Settings,
            "The app keeps its settings in this folder.",
            "The app keeps its settings in a folder inside this one.",
        ),
    ] {
        let guard = Guard {
            vital: vec![(protected.clone(), what)],
            ..Guard::default()
        };
        assert_eq!(refused(&protected, &guard), translation::find(itself));
        assert_eq!(refused(dir.path(), &guard), translation::find(within));
    }
    let missing = refused(&dir.path().join("Missing"), &Guard::default());
    assert!(missing.contains(translation::find("not found")));
}

#[test]
fn an_unfinished_rename_explains_why_it_stops_without_changing_the_journal() {
    use media_organizer::rename::{Control, Failure, Renames, Work};

    start();
    let dir = tempfile::tempdir().unwrap();
    let renames = Renames::new(dir.path());
    let pending = dir.path().join("rename-pending.txt");
    let newer = b"renames\t100\n";
    fs::write(&pending, newer).unwrap();
    let control = Control {
        stop: &AtomicBool::new(false),
        progress: &|_| {},
    };
    let Err(Failure::Stuck(reason)) = renames.run(&Work::default(), &control) else {
        panic!("a new rename must wait for the earlier one");
    };
    translated(&reason);
    let Err(Failure::Stuck(reason)) = renames.recover() else {
        panic!("this version cannot read the notes");
    };
    translated(&reason);
    assert_eq!(fs::read(pending).unwrap(), newer);
}

#[test]
fn look_up_tags_translates_local_errors_and_keeps_release_ids() {
    use media_organizer::musicbrainz::{Client, Edition, Request};

    start();
    let client = Client::loopback(0);
    translated(&Request::search("", "", "").unwrap_err());
    translated(&Request::release("missing").unwrap_err());
    translated(&client.front("").unwrap_err());
    let id = "21a56359-3589-4c63-875b-31230ab311b6";
    let edition = Edition {
        id: id.into(),
        ..Edition::default()
    };
    let url = edition.website();
    assert_eq!(url, format!("https://musicbrainz.org/release/{id}"));
    let request = Request::search("", "", &url).unwrap();
    assert_eq!(request, Request::release(id).unwrap());
    let stopped = AtomicBool::new(true);
    translated(
        &client
            .get(&request, &stopped, || unreachable!())
            .unwrap_err(),
    );
}

#[test]
fn conversion_settings_translate_explanations_and_keep_the_ffmpeg_options() {
    use media_organizer::convert::{Options, Recipe, Sound, Target};

    start();
    for target in Target::ALL {
        translated(target.about());
        let error = Options::read("-{options} 10", target).unwrap_err();
        translated(&error);
        assert!(error.contains("-{options}") && error.contains("-af"));
        translated(&Options::read("-af", target).unwrap_err());
        translated(&Options::read("-af 'volume=0.5", target).unwrap_err());
        assert!(
            Options::read("-af 'volume=0.5'", target)
                .unwrap()
                .has_filter()
        );
    }
    assert_eq!(Target::Flac.title(), "FLAC");
    assert_eq!(Target::Mp3.title(), "MP3");
    let sound = Sound {
        format: Format::Flac,
        is_lossless: true,
        bits: Some(24),
        rate: Some(44_100),
        channels: Some(6),
        length: Duration::from_secs(30),
        size: 2_000_000,
        part: None,
    };
    let about = sound.about();
    assert!(about.starts_with("FLAC, ") && about.contains("44.1 kHz"));
    for fact in about.split(", ").skip(1) {
        translated(fact);
    }
    let changes = sound.becomes(Recipe::usual(Target::Mp3).encoding).unwrap();
    translated(&changes);
    assert!(changes.contains('2'));
}

#[test]
fn the_conversion_preview_translates_the_warning_and_its_subject_but_keeps_the_path() {
    use media_organizer::convert::{Place, Recipe, Selection, Settings, Target, Things};

    start();
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path();
    let first = song(folder, 1, "One {file}.mp3");
    let second = song(folder, 2, "Two.mp3");
    let third = song(folder, 3, "Three.mp3");
    let fourth = song(folder, 4, "Four.wav");
    let to = folder.join("One {file}.flac");
    for (songs, subject) in [
        (vec![first.clone()], "The file"),
        (vec![first.clone(), second.clone()], "Both files"),
        (vec![first.clone(), second.clone(), third], "All 3 files"),
        (vec![first, second, fourth], "2 files"),
    ] {
        let selection =
            Selection::new(songs, Settings::default(), &AtomicBool::new(false)).unwrap();
        let recipe = Recipe::usual(Target::Flac);
        let plan = selection.plan(recipe.clone(), &Place::Beside);
        assert_eq!(Things::of(&plan.rows), Things::Files);
        assert_eq!(plan.rows[0].to(), Some(to.as_path()));
        translated(&plan.warnings[0]);
        assert!(
            plan.warnings[0].starts_with(&format!("⟦⟦{subject}")),
            "{:?}",
            plan.warnings
        );
        let preview = selection.plan(recipe, &Place::Folder(std::path::PathBuf::new()));
        translated(preview.trouble.as_deref().unwrap());
    }
}

fn convert(
    plan: &media_organizer::convert::Plan,
    program: &media_organizer::convert::Program,
) -> Result<media_organizer::convert::Done, String> {
    use media_organizer::convert::Event;

    let mut result = None;
    plan.work().run(program, &AtomicBool::new(false), |event| {
        if let Event::Done(0, done) = event {
            result = Some(done);
        }
    });
    result.unwrap()
}

#[test]
fn the_conversion_explains_a_missing_destination_and_keeps_its_name() {
    use media_organizer::convert::{Origin, Place, Program, Recipe, Selection, Settings, Target};

    start();
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path();
    let to = folder.join("New {folder}");
    fs::create_dir(&to).unwrap();
    let file = song(folder, 1, "One.mp3");
    let stop = AtomicBool::new(false);
    let selection = Selection::new(vec![file], Settings::default(), &stop).unwrap();
    let plan = selection.plan(Recipe::usual(Target::Flac), &Place::Folder(to.clone()));
    assert!(plan.is_ready());
    fs::remove_dir(&to).unwrap();

    // It must stop before starting FFmpeg, even if the app can create folders here.
    let program = Program {
        path: folder.join("absent"),
        origin: Origin::Chosen,
        version: String::new(),
        targets: vec![Target::Flac],
    };
    let reason = convert(&plan, &program).unwrap_err();
    translated(&reason);
    assert!(reason.contains("New {folder}"));
    assert!(!to.exists());
}

#[test]
fn a_converted_file_reports_the_tag_it_could_not_keep() {
    use media_organizer::convert::{Place, Recipe, Search, Selection, Settings, Target};

    start();
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path();
    let Some(program) = Search::new(None, folder)
        .program
        .filter(|program| program.targets.contains(&Target::Mp3))
    else {
        return;
    };
    let file = song(folder, 1, "One {tag}.flac");
    let mut settings = Settings::default();
    let id = CustomId(72);
    let mut tag = CustomTag::named(id, "Shelf {reason}");
    tag.keys = vec![NativeKey::new(Location::Vorbis, "SHELF")];
    settings.custom.insert(tag);
    let value = Fields::from([(Field::Custom(id), vec!["Blue".to_owned()])]);
    tags::write(&file.path, &value, &settings.custom).unwrap();
    let stop = AtomicBool::new(false);
    let selection = Selection::new(vec![file], settings, &stop).unwrap();
    let plan = selection.plan(Recipe::usual(Target::Mp3), &Place::Beside);
    let done = convert(&plan, &program).unwrap();
    assert_eq!(done.to, folder.join("One {tag}.mp3"));
    let note = done
        .notes
        .iter()
        .find(|note| note.contains("Shelf {reason}"))
        .unwrap();
    translated(note);
    assert_eq!(note.matches('⟦').count(), 2, "{note}");
}

#[test]
fn the_playlist_explains_its_marks_and_keeps_the_players_reason() {
    use media_organizer::{
        grid::{FieldId, MarkKind, Source as _},
        library::{Playing, Playlist, Song},
    };

    start();
    let dir = tempfile::tempdir().unwrap();
    let file = song(dir.path(), 1, "One {reason}.flac");
    let playing = Playing {
        path: file.path,
        number: None,
        listed: true,
    };
    let mut list = Playlist::new(Custom::default());
    list.add([Song {
        folder: dir.path().into(),
        entry: file.entry.into(),
    }]);
    let row = RecordId(0);
    list.start(row);
    let current = list.mark(row).unwrap();
    assert_eq!(current.kind, MarkKind::Current);
    translated(current.meaning);
    assert_eq!(current.meaning, playing.mark().meaning);
    list.fail("Error {reason}".to_owned());
    let failed = list.mark(row).unwrap();
    assert_eq!(failed.kind, MarkKind::Failed);
    translated(failed.meaning);
    let detail = list.detail(row, FieldId(0)).unwrap();
    translated(&detail);
    assert!(detail.contains("Error {reason}"));
}

fn editor() -> Grid {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let custom = Custom::default();
    let mut records = Records::new(dir.clone(), vec!["tone.flac".into()], custom.clone());
    records.set(
        RecordId(0),
        Ok(tags::read(&dir.join("tone.flac"), &custom).unwrap()),
    );
    Grid::new(Box::new(records))
}

#[test]
fn the_editor_explains_why_bpm_or_replaygain_was_skipped() {
    use media_organizer::folder::{Calculation, Measured, bpm::Tempos};

    start();
    let mut grid = editor();
    let record = RecordId(0);
    let note = |grid: &Grid| {
        let records = grid.source::<Records>().unwrap();
        let issues = records.issues();
        assert_eq!(issues.len(), 1);
        let reason = issues[0].0.reason();
        translated(&reason);
        reason.into_owned()
    };
    let mut tempos = Tempos::new(&grid, &[record], true);
    tempos.add(record, Ok(None));
    assert_eq!(tempos.apply(&mut grid), (0, 0, 1));
    note(&grid);
    for calculation in [Calculation::Tracks, Calculation::OneAlbum] {
        let mut measured = Measured::new(calculation, &grid, &[record]);
        measured.add(record, Err("Error {reason}".to_owned()));
        measured.apply(&mut grid);
        assert!(note(&grid).contains("Error {reason}"));
    }
    assert_eq!(grid.pending_edits(), 0);
}

#[test]
fn the_updater_explains_a_missing_download_without_changing_the_installed_version() {
    use media_organizer::update::{App, Control, Failure, Update};

    start();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("App {why}");
    #[cfg(windows)]
    fs::create_dir(&path).unwrap();
    #[cfg(not(windows))]
    fs::write(&path, b"old version").unwrap();
    let app = App::new(path.clone(), "1.0.0", "unused").unwrap();
    let update = Update {
        version: "2.0.0".parse().unwrap(),
        notes: Vec::new(),
        download: None,
    };
    let control = Control {
        stop: &AtomicBool::new(false),
        progress: &|_| unreachable!(),
    };
    let Failure::Failed(message) = app.install(&update, &control).unwrap_err() else {
        panic!("no stop was requested");
    };
    translated(&message);
    assert_eq!(app.version().to_string(), "1.0.0");
    app.check().unwrap();
    #[cfg(not(windows))]
    {
        assert_eq!(fs::read(&path).unwrap(), b"old version");
        fs::remove_file(path).unwrap();
        let Failure::Failed(message) = app.check().unwrap_err() else {
            panic!("the file was removed");
        };
        translated(&message);
        assert!(message.contains("App {why}"));
    }
}

#[test]
fn the_editor_explains_a_refused_date_or_split_without_changing_the_value() {
    use media_organizer::tags::DatePart;

    start();
    for part in DatePart::ALL {
        let write = part.write();
        translated(write("2004-06-05", "abc").unwrap_err());
        translated(write("not a date", "1").unwrap_err());
    }
    assert_eq!(
        DatePart::Month.write()("2004-06-05", "7").unwrap(),
        "2004-07-05"
    );
    let mut grid = editor();
    let records = grid.source::<Records>().unwrap();
    let cell = CellId {
        record: RecordId(0),
        field: records.columns().field(Column::Tag(Field::Artist)).unwrap(),
    };
    let split = "␟Ada␟ & ␟Tom␟";
    assert!(grid.edit(cell, split));
    let (accepted, note) = grid.refusals(|grid| grid.edit(cell, "Other"));
    assert!(!accepted);
    translated(&note.unwrap());
    assert_eq!(grid.carried(cell), split);
}

#[test]
fn the_lyrics_editor_translates_the_error_and_keeps_the_text() {
    use media_organizer::lyrics;

    start();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Words.lrc");
    let words = "[00:02.03]Text {time}";
    fs::write(&path, words).unwrap();
    assert_eq!(lyrics::read(&path).unwrap(), words);
    fs::write(&path, b"text\0with\0zeros").unwrap();
    translated(&lyrics::read(&path).unwrap_err().to_string());
}

#[test]
fn the_library_explains_a_conflict_and_keeps_the_path() {
    use media_organizer::library::{Error as Problem, Initial};

    start();
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("Music {folder}");
    fs::create_dir(&folder).unwrap();
    let mut store = Store::open(&dir.path().join("index")).unwrap();
    let library = LibraryId(1);
    store.add_root(library, &folder).unwrap();
    let problem = store.add_root(library, &folder.join("Songs")).unwrap_err();
    assert!(matches!(problem, Problem::OverlappingRoot(_)));
    let reason = problem.to_string();
    translated(&reason);
    assert!(reason.contains("Music {folder}"));

    for problem in [
        Problem::NewerSchema(9876),
        Problem::MusicCd,
        Problem::UnknownLibrary,
        Problem::InvalidName,
        Problem::FirstLibrary,
        Problem::FoldersChanged,
        Problem::TagsChanged,
        Problem::UnknownFile,
    ] {
        translated(&problem.to_string());
    }
    translated(&Initial::Other.to_string());
    assert_eq!(Initial::Letter('A').to_string(), "A");
}

#[test]
fn the_application_menu_explains_a_refused_path_without_writing_an_entry() {
    use media_organizer::menu_entry::{MenuEntry, Opens};

    start();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("100% {path}.AppImage");
    let entry = MenuEntry::new(path.clone(), false, dir.path());
    let reason = entry.set_with(true, || unreachable!()).unwrap_err();
    translated(&reason);
    assert!(reason.contains("100% {path}.AppImage"));
    assert_eq!(entry.app(), path);
    assert_eq!(entry.opens(), Opens::Nothing);
}

#[test]
fn a_sample_counts_other_fields_without_changing_their_values() {
    use media_organizer::tags::{InFile, Items, Tags};

    start();
    let custom = Custom::default();
    let keys = [("PRIV:One", "1 other"), ("PRIV:Two", "2 others")];
    for (last, (_, expected)) in keys.iter().enumerate() {
        let fields = &keys[..=last];
        let items = Items::from_iter(fields.iter().copied());
        let tags = Tags::from_iter([(TagKind::Id3v24, items)]);
        let sample = InFile {
            format: Format::Mp3,
            tags: &tags,
            custom: &custom,
        };
        let stored = sample.by_key(Field::PrivateFrames);
        let other = stored.iter().find(|field| field.key.catch_all()).unwrap();
        let [shown] = other.values.as_slice() else {
            panic!("{other:?}")
        };
        translated(shown);
        assert!(shown.starts_with(&format!("⟦{expected}·")), "{shown}");
        for (key, value) in fields {
            assert_eq!(tags.get(Location::Id3).unwrap().1.get(key), [*value]);
        }
    }
}

#[test]
fn a_refusal_to_move_mp4_chapters_keeps_its_diagnostic() {
    start();
    translated(&Error::Mp4Layout.describe(&Custom::default()));
    assert_eq!(
        Error::Mp4Layout.to_string(),
        "Cannot save audio metadata: The app cannot safely move the chapters in this MP4 file"
    );
}
