//! Songs within files that become files of their own.

use std::{collections::BTreeSet, fs::File, io::Write as _, ops::Range, time::Duration};

use super::*;
use crate::player::Part;

/// Three songs whose times are no whole numbers of anything.
const SHEET: &str = "PERFORMER \"The Quiet Hours\"\nTITLE \"Live at Home\"\nREM DATE 2019\n\
                     FILE \"Set.wav\" WAVE\n  TRACK 01 AUDIO\n    TITLE \"Harbor Lights\"\n    \
                     INDEX 01 00:00:00\n  TRACK 02 AUDIO\n    TITLE \"Low Tide\"\n    PERFORMER \
                     \"Ada Fern\"\n    INDEX 01 00:01:11\n  TRACK 03 AUDIO\n    INDEX 01 00:02:52\n";

/// A sound that never repeats, so that each part of it is a different one.
const SWEEP: &str = "aevalsrc=0.4*sin(2000*(1+t)*t)|0.3*sin(3000*(1+t)*t):d=4:s=44100";

/// The songs within files, as the library lists them.
fn divided(files: &[Song]) -> Vec<Song> {
    let songs = files.iter().flat_map(|file| {
        let mut entry = file.entry.clone();
        let Content::Readable(info) = &mut entry.content else {
            panic!("{} cannot be read", file.path.display())
        };
        let info = Arc::make_mut(info);
        info.sheet = Beside::read(&file.path).unwrap().map(Box::new);
        let songs = entry.songs(&Custom::default()).into_iter();
        let songs = songs.map(|entry| Song {
            entry,
            ..file.clone()
        });
        songs.collect::<Vec<_>>()
    });
    songs.collect()
}

impl Scene {
    /// Select all songs within the files instead of these, with what the library has for them.
    fn divide(mut self) -> Self {
        self.songs = divided(&self.songs);
        self
    }

    /// A recording with a sheet beside it.
    fn recording(path: &str, arguments: &[&str], sheet: &str) -> Self {
        let scene = Self::new().made(path, arguments);
        fs::write(scene.at(path).with_extension("cue"), sheet).unwrap();
        scene
    }

    /// Put zeros in place of a part of a file, from one thousandth of it to another, and select its
    /// songs as they are then.
    fn damage(&mut self, path: &str, part: Range<usize>) {
        let file = self.at(path);
        let mut bytes = fs::read(&file).unwrap();
        let all = bytes.len();
        bytes[part.start * all / 1000..part.end * all / 1000].fill(0);
        fs::write(&file, bytes).unwrap();
        self.songs.clear();
        self.select(path);
        self.songs = divided(&self.songs);
        // What was made before would keep its names.
        let _ = fs::remove_dir_all(self.at("Music/incoming"));
    }
}

/// Noise, which takes as many bytes in each moment.
const NOISE: &str = "anoisesrc=duration=4:amplitude=0.3:seed=5";

/// All samples of a file with 24 bits.
fn samples(path: &Path) -> Vec<u8> {
    let mut command = Command::new("ffmpeg");
    command.args(["-v", "error", "-nostdin", "-i"]).arg(path);
    let made = command.args(["-f", "s24le", "-"]).output().unwrap();
    assert!(made.status.success());
    made.stdout
}

#[test]
fn together_they_are_the_whole_recording() {
    if program().is_none() {
        return;
    }
    let sweep = |rate: &str| SWEEP.replace("44100", rate);
    let precise = ["-sample_fmt", "s32", "-bits_per_raw_sample", "24"];
    for (name, rate, more) in [
        ("Set.wav", "44100", &[][..]),
        ("Set.flac", "192000", &precise),
        ("Set.wv", "48000", &[]),
        ("Set.m4a", "44100", &["-c:a", "alac"]),
    ] {
        let source = sweep(rate);
        let arguments = [&["-f", "lavfi", "-i", &source][..], more].concat();
        let scene = Scene::recording(&format!("Music/{name}"), &arguments, SHEET).divide();
        let whole = samples(&scene.at(&format!("Music/{name}")));
        assert!(scene.selection().suits(Target::Flac), "{name}");
        let done = scene.convert(Target::Flac, &Place::Incoming);
        let done: Vec<_> = done.into_iter().map(Result::unwrap).collect();
        assert_eq!(done.len(), 3);
        let parts: Vec<_> = done.iter().map(|done| samples(&done.to)).collect();
        // Six bytes for each moment, of which a sheet has 75 in a second.
        let rate: usize = rate.parse().unwrap();
        for (part, frames) in parts.iter().zip([75 + 11, 75 + 41]) {
            assert_eq!(part.len(), frames * rate / 75 * 6, "{name}");
        }
        assert!(parts.concat() == whole, "{name}");
        for done in &done {
            assert_eq!(done.notes, [""; 0], "{name}");
        }
    }
}

#[test]
fn a_song_of_a_lossy_file_has_its_length() {
    if program().is_none() {
        return;
    }
    let arguments = ["-f", "lavfi", "-i", SWEEP, "-b:a", "128k"];
    let scene = Scene::recording("Music/Set.mp3", &arguments, SHEET).divide();
    let done = scene.convert(Target::Mp3, &Place::Incoming);
    assert_eq!(done.len(), 3);
    for (done, millis) in done.iter().zip([1146, 1546, 1306]) {
        let done = done.as_ref().unwrap();
        assert_eq!(done.notes, [""; 0]);
        let length = read(&done.to).properties.duration().as_millis();
        assert!(length.abs_diff(millis) < 60, "{length} instead of {millis}");
    }
    // Together they are what the whole recording becomes, sample by sample.
    let precise = recipes::flac(|flac| flac.depth = Depth::Bits24);
    let parts = scene.make(precise.clone(), &Place::Incoming);
    let parts = parts.into_iter().map(|done| samples(&done.unwrap().to));
    let parts: Vec<_> = parts.collect();
    let mut scene = scene;
    scene.songs.clear();
    scene.select("Music/Set.mp3");
    let whole = scene.make(precise, &Place::Incoming).remove(0).unwrap();
    assert!(parts.concat() == samples(&whole.to));
}

#[test]
fn a_song_has_its_own_tags_and_those_of_its_recording() {
    if program().is_none() {
        return;
    }
    let sheet = SHEET.replace("Set.wav", "Set.flac");
    let mut scene = Scene::new().made("Music/Set.flac", &["-f", "lavfi", "-i", SWEEP]);
    let old = scene.at("Music/Set.flac");
    tag(
        &old,
        &[
            (Field::Title, &["The whole evening"]),
            (Field::Genre, &["Folk", "Live"]),
            (Field::TrackNumber, &["9"]),
            (Field::AlbumArtist, &["Various Artists"]),
        ],
    );
    add_pictures(&old);
    put(
        &old,
        NativeKey::new(Location::Vorbis, "CUESHEET"),
        &[&sheet],
    );
    put(&old, NativeKey::new(Location::Vorbis, "SHELF"), &["B 3"]);
    let extra = NativeKey::new(Location::Vorbis, "MY_CUE");
    put(&old, extra.clone(), &[&sheet]);
    scene.custom.add_key(Field::Subtracks, &extra).unwrap();
    // Some values are only in the library.
    let one = |field, value: &str| {
        let value = KeptValue {
            values: vec![value.to_owned()],
            in_file: Vec::new(),
        };
        Kept::from_iter([(field, value)])
    };
    scene.songs.clear();
    scene.select("Music/Set.flac");
    let kept = &mut scene.songs[0].entry.kept;
    *kept = one(Field::Comment, "Recorded from the balcony");
    let start = Beside::read(&old).unwrap();
    assert!(start.is_none(), "the list is in the tags");
    let data = read(&old);
    let songs = subtracks::list(data.in_file(), None, data.properties.duration());
    kept.set_songs(vec![KeptSong {
        part: songs[2].part,
        title: String::new(),
        kept: one(Field::Title, "Slow Ferry"),
    }]);
    let scene = scene.divide();
    let done = scene.convert(Target::Mp3, &Place::Beside);
    let done: Vec<_> = done.into_iter().map(Result::unwrap).collect();
    let expected = [
        ("01 Harbor Lights.mp3", "Harbor Lights", "The Quiet Hours"),
        ("02 Low Tide.mp3", "Low Tide", "Ada Fern"),
        ("03 Slow Ferry.mp3", "Slow Ferry", "The Quiet Hours"),
    ];
    for (index, (done, (name, title, artist))) in done.iter().zip(expected).enumerate() {
        assert_eq!(done.to.file_name().unwrap(), name);
        assert_eq!(done.notes, [""; 0]);
        assert!(done.kept.is_empty() && done.kept.songs().is_empty());
        let new = read(&done.to);
        let value = |field| {
            new.fields
                .get(&field)
                .map_or(String::new(), |all| all.join("+"))
        };
        assert_eq!(value(Field::Title), title);
        assert_eq!(value(Field::Artist), artist);
        assert_eq!(value(Field::TrackNumber), (index + 1).to_string());
        assert_eq!(value(Field::Album), "Live at Home");
        assert_eq!(value(Field::AlbumArtist), "Various Artists");
        assert_eq!(value(Field::Genre), "Folk+Live");
        assert_eq!(value(Field::Comment), "Recorded from the balcony");
        assert_eq!(pictures(&done.to).len(), 2);
        // A list of subtracks belongs to the recording only.
        let length = new.properties.duration();
        assert_eq!(subtracks::list(new.in_file(), None, length).len(), 0);
        let texts = new.tags.iter().flat_map(|(_, texts)| texts.keys());
        let texts: BTreeSet<_> = texts.filter(|key| key.starts_with("TXXX:")).collect();
        assert!(texts.contains("TXXX:SHELF"), "{texts:?}");
        assert!(!texts.contains("TXXX:CUESHEET"), "{texts:?}");
        assert!(!texts.contains("TXXX:MY_CUE"), "{texts:?}");
    }
    assert!(!old.with_extension("cue").exists());
}

#[test]
fn damage_can_move_all_songs_after_it() {
    if program().is_none() {
        return;
    }
    let arguments = ["-f", "lavfi", "-i", NOISE];
    let mut scene = Scene::recording("Music/Set.flac", &arguments, SHEET).divide();
    let whole = samples(&scene.at("Music/Set.flac"));
    let damaged = |done: &[Result<Done, String>]| {
        let (last, others) = done.split_last().unwrap();
        for done in others {
            let reason = done.as_ref().unwrap_err();
            let start = "the file is damaged in this subtrack, before it or shortly after it: ";
            assert!(reason.starts_with(start), "{reason}");
        }
        // This one goes up to the end, so it is known whether all of it is there.
        match last {
            Ok(done) => assert!(whole.ends_with(&samples(&done.to))),
            Err(reason) => assert!(reason.ends_with(" of it cannot be read"), "{reason}"),
        }
    };
    // In the second song. The first one is as it was, unless FFmpeg has read on after it until the
    // damage, which depends on how fast everything else is.
    scene.damage("Music/Set.flac", 500..501);
    let done = scene.convert(Target::Flac, &Place::Incoming);
    match &done[0] {
        Ok(done) => assert!(whole.starts_with(&samples(&done.to))),
        Err(reason) => assert!(reason.contains("shortly after it"), "{reason}"),
    }
    damaged(&done[1..]);
    // In the first one, where FFmpeg loses several blocks and has as much sound for the second.
    scene.damage("Music/Set.flac", 100..200);
    let done = scene.convert(Target::Flac, &Place::Incoming);
    damaged(&done);

    // Other files are damaged more often, and may still be all that there is.
    let arguments = [&arguments[..], &["-b:a", "128k"]].concat();
    let mut scene = Scene::recording("Music/Set.mp3", &arguments, SHEET).divide();
    scene.damage("Music/Set.mp3", 400..450);
    let done = scene.convert(Target::Flac, &Place::Incoming);
    let notes = done.iter().map(|done| &done.as_ref().unwrap().notes[..]);
    let notes: Vec<_> = notes.collect();
    let [note] = notes[1] else {
        panic!("{notes:?}")
    };
    assert!(note.starts_with("The file seems to be damaged ("), "{note}");
    assert!(note.ends_with("may start and end in the wrong places."));
}

#[test]
fn a_tag_that_ffmpeg_cannot_read_is_no_damage() {
    if program().is_none() {
        return;
    }
    let mut scene = Scene::recording("Music/Set.wv", &["-f", "lavfi", "-i", SWEEP], SHEET);
    let path = scene.at("Music/Set.wv");
    let whole = samples(&path);
    // FFmpeg takes an ID3v1 tag after the sound of a WavPack file for a broken part of that.
    let mut file = File::options().append(true).open(&path).unwrap();
    file.write_all(b"TAGSet").unwrap();
    file.write_all(&[0; 122]).unwrap();
    drop(file);
    scene.songs.clear();
    scene.select("Music/Set.wv");
    let scene = scene.divide();
    let last = scene.convert(Target::Flac, &Place::Incoming).pop();
    let last = last.unwrap().unwrap();
    assert_eq!(last.notes, [""; 0]);
    assert!(whole.ends_with(&samples(&last.to)));
}

#[test]
fn a_recording_that_was_changed_is_left_alone() {
    if program().is_none() {
        return;
    }
    let sound = ["-f", "lavfi", "-i", SWEEP];
    let changed = "the file or its CUE sheet has changed since the app read it";
    let reasons = |scene: &Scene, target| {
        let done = scene.convert(target, &Place::Beside).into_iter();
        done.map(Result::unwrap_err).collect::<Vec<_>>()
    };
    // The titles are in the names of the new files.
    let scene = Scene::recording("Music/Set.wav", &sound, SHEET).divide();
    let sheet = scene.at("Music/Set.cue");
    fs::write(sheet, SHEET.replace("Low Tide", "High Tide")).unwrap();
    assert_eq!(reasons(&scene, Target::Flac), [changed; 3]);
    // Another recording can have the same songs.
    let scene = Scene::recording("Music/Set.wav", &sound, SHEET).divide();
    let precise = [&sound[..], &["-ar", "96000", "-c:a", "pcm_s24le"]].concat();
    let other = Scene::new().made("Music/Set.wav", &precise);
    fs::copy(other.at("Music/Set.wav"), scene.at("Music/Set.wav")).unwrap();
    assert_eq!(reasons(&scene, Target::Flac), [changed; 3]);
    assert_eq!(scene.names("Music"), ["Set.cue", "Set.wav"]);
}

#[test]
fn a_song_gets_no_sheet_of_another_recording() {
    let scene = Scene::new().tone("Music/Set.wav", "wav");
    let sheet = "FILE \"Set.wav\" WAVE\n  TRACK 01 AUDIO\n    TITLE \"Low Tide\"\n    INDEX 01 \
                 00:00:00\n  TRACK 02 AUDIO\n    TITLE \"End\"\n    INDEX 01 00:00:05\n";
    fs::write(scene.at("Music/Set.cue"), sheet).unwrap();
    fs::write(scene.at("Music/02 end.CUE"), SHEET).unwrap();
    let scene = scene.divide();
    assert_eq!(
        scene.fates(Target::Flac, &Place::Beside),
        [
            "Music/01 Low Tide.flac",
            "(The CUE sheet “02 End.cue” would count for it)"
        ]
    );
    let numbered = Recipe {
        taken: Taken::Number,
        ..Recipe::usual(Target::Flac)
    };
    let fates = scene.fates_with(numbered, &Place::Beside);
    assert_eq!(fates[1], "Music/02 End (2).flac");
}

#[test]
fn they_are_called_after_their_number_and_title() {
    let sheet = |songs: &[(u32, &str)]| {
        let songs = songs.iter().enumerate().map(|(index, (number, title))| {
            let title = match *title {
                "" => String::new(),
                title => format!("    TITLE \"{title}\"\n"),
            };
            format!("  TRACK {number:02} AUDIO\n{title}    INDEX 01 00:00:{index:02}\n")
        });
        "FILE \"Set.wav\" WAVE\n".to_owned() + &songs.collect::<String>()
    };
    let tone = Path::new("tests/fixtures/tone.wav");
    let long = "a".repeat(300);
    let songs = [(1, "Rain/Slate: One?"), (2, ""), (3, &*long), (12, "Last")];
    let mut scene = Scene::new();
    for name in ["One", "Two"] {
        scene.copy(&format!("Music/{name}.wav"), tone);
        let path = scene.at(&format!("Music/{name}.cue"));
        fs::write(path, sheet(&songs)).unwrap();
        scene.select(&format!("Music/{name}.wav"));
    }
    let scene = scene.divide();
    let plan = scene
        .selection()
        .plan(Recipe::usual(Target::Mp3), &Place::Beside);
    let shown: Vec<_> = plan.rows[..2].iter().map(|row| &*row.name).collect();
    assert_eq!(
        shown,
        ["1. Rain/Slate: One? (One.wav)", "Subtrack 2 (One.wav)"]
    );
    assert_eq!(Things::of(&plan.rows), Things::Subtracks);
    let same = "(“12. Last (One.wav)” gets the same name)";
    let fates = scene.fates(Target::Mp3, &Place::Beside);
    assert_eq!(fates[0], "Music/01 Rain_Slate_ One_.mp3");
    assert_eq!(fates[1], "Music/One 02.mp3");
    assert_eq!(fates[2], format!("Music/03 {}.mp3", "a".repeat(248)));
    assert_eq!(fates[3], "Music/12 Last.mp3");
    assert_eq!(fates[5], "Music/Two 02.mp3");
    assert_eq!(fates[7], same);
    let numbered = Recipe {
        taken: Taken::Number,
        ..Recipe::usual(Target::Mp3)
    };
    let fates = scene.fates_with(numbered, &Place::Beside);
    assert_eq!(fates[7], "Music/12 Last (2).mp3");
    // There is room for the number in a long name.
    assert_eq!(fates[6], format!("Music/03 {} (2).mp3", "a".repeat(244)));

    // Those without a title keep what tells them apart.
    let long = format!("Music/{}.wav", "b".repeat(250));
    let mut scene = Scene::new();
    scene.copy(&long, tone);
    let path = scene.at(&long).with_extension("cue");
    fs::write(path, sheet(&[(1, ""), (2, "")])).unwrap();
    scene.select(&long);
    let fates = scene.divide().fates(Target::Mp3, &Place::Beside);
    let expected = ["01", "02"].map(|number| format!("Music/{} {number}.mp3", "b".repeat(248)));
    assert_eq!(fates, expected);
}

/// What a song is made of does not depend on where it is.
#[test]
fn a_part_has_a_part_of_the_size() {
    let sound = Sound {
        length: Duration::from_mins(4),
        ..Sound::read(Path::new("tests/fixtures/tone.wav")).unwrap()
    };
    let part = Part {
        start: sound.length / 4,
        end: Some(sound.length / 2),
    };
    let song = sound.clone().within(part);
    assert_eq!(song.length, sound.length / 4);
    assert!(song.size.abs_diff(sound.size / 4) < 10, "{song:?}");
    let rest = sound.clone().within(Part { end: None, ..part });
    assert_eq!(rest.length + part.start, sound.length);
}
