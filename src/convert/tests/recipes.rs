//! Files made with other settings than the usual ones.

use super::*;

/// The same but for what this changes.
fn mp3(change: impl FnOnce(&mut Mp3)) -> Recipe {
    let mut recipe = Recipe::usual(Target::Mp3);
    let Encoding::Mp3(mp3) = &mut recipe.encoding else {
        unreachable!()
    };
    change(mp3);
    recipe
}

fn flac(change: impl FnOnce(&mut Flac)) -> Recipe {
    let mut recipe = Recipe::usual(Target::Flac);
    let Encoding::Flac(flac) = &mut recipe.encoding else {
        unreachable!()
    };
    change(flac);
    recipe
}

/// A song of three seconds with 24 bits and 96 kHz, and a sound that changes.
fn precise() -> Scene {
    let sound = "aevalsrc=0.4*sin(2000*(1+t)*t)|0.3*sin(3000*(1+t)*t):d=3:s=96000";
    let bits = ["-sample_fmt", "s32", "-bits_per_raw_sample", "24"];
    let source = ["-f", "lavfi", "-i", sound];
    Scene::new().made("Music/Song.flac", &[&source[..], &bits].concat())
}

/// Make a file from the only one of a scene, and read it.
fn make(scene: &Scene, recipe: &Recipe) -> (Done, tags::Metadata) {
    let mut done = scene.make(recipe.clone(), &Place::Converted);
    let done = done.remove(0).unwrap();
    let new = read(&done.to);
    fs::remove_file(&done.to).unwrap();
    (done, new)
}

#[test]
fn mp3_files_get_what_was_chosen() {
    if program().is_none() {
        return;
    }
    let scene = precise();
    let made = |recipe: &Recipe| {
        let (done, new) = make(&scene, recipe);
        assert_eq!(done.notes, [""; 0]);
        let properties = &new.properties;
        let rate = properties.sample_rate().unwrap();
        (rate, properties.channels().unwrap(), done.size)
    };
    let (rate, channels, usual) = made(&mp3(|_| {}));
    assert_eq!((rate, channels), (48_000, 2));
    // Three seconds, and a little that an encoder adds.
    let constant = made(&mp3(|mp3| mp3.bitrate = Bitrate::Constant(320)));
    assert!((120_000..125_000).contains(&constant.2), "{constant:?}");
    let constant = made(&mp3(|mp3| {
        mp3.bitrate = Bitrate::Constant(64);
        mp3.rate = Some(22_050);
        mp3.channels = Channels::Mono;
        mp3.effort = Some(0);
    }));
    assert_eq!((constant.0, constant.1), (22_050, 1));
    assert!((24_000..26_000).contains(&constant.2), "{constant:?}");
    let average = made(&mp3(|mp3| mp3.bitrate = Bitrate::Average(96)));
    assert!((30_000..42_000).contains(&average.2), "{average:?}");
    let small = made(&mp3(|mp3| mp3.bitrate = Bitrate::Variable(9)));
    assert!(small.2 < usual / 2, "{small:?} {usual}");
    let low = made(&mp3(|mp3| mp3.cutoff = Some(1000)));
    assert!(low.2 < usual, "{low:?} {usual}");
    let separate = made(&mp3(|mp3| {
        mp3.channels = Channels::Separate;
        mp3.bitrate = Bitrate::Constant(128);
    }));
    assert_eq!(separate.1, 2);

    // The table says about the same before.
    let estimated = |recipe: Recipe| scene.selection().plan(recipe, &Place::Converted).rows[0].size;
    for (rate, size) in [(320, 120_000), (128, 48_000)] {
        let recipe = mp3(|mp3| mp3.bitrate = Bitrate::Constant(rate));
        assert_eq!(estimated(recipe), size);
    }
    // MP3 has no more for such a sample rate.
    let recipe = mp3(|mp3| {
        mp3.bitrate = Bitrate::Constant(320);
        mp3.rate = Some(22_050);
    });
    assert_eq!(estimated(recipe), 60_000);
}

#[test]
fn a_limit_of_mp3_is_told() {
    let mut scene = Scene::new();
    for (name, rate) in [("Low", "22050"), ("Lower", "8000"), ("Usual", "44100")] {
        let sound = format!("sine=d=1:r={rate}");
        scene = scene.made(
            &format!("Music/{name}.flac"),
            &["-f", "lavfi", "-i", &sound],
        );
    }
    let warnings = |change: fn(&mut Mp3)| {
        let plan = scene.selection().plan(mp3(change), &Place::Beside);
        plan.warnings
    };
    let low = "1 file is at a sample rate for which MP3 has at most 160 kbit/s.";
    let lower = "1 file is at a sample rate for which MP3 has at most 64 kbit/s.";
    let constant = warnings(|mp3| mp3.bitrate = Bitrate::Constant(192));
    assert_eq!(constant, [low, lower]);
    let average = warnings(|mp3| mp3.bitrate = Bitrate::Average(160));
    assert_eq!(average, [lower]);
    let all = warnings(|mp3| {
        mp3.bitrate = Bitrate::Constant(320);
        mp3.rate = Some(24_000);
    });
    let all_of_them = "All 3 files are at a sample rate for which MP3 has at most 160 kbit/s.";
    assert_eq!(all, [all_of_them]);
    assert_eq!(warnings(|_| {}), [""; 0]);
}

#[test]
fn flac_files_get_what_was_chosen() {
    if program().is_none() {
        return;
    }
    let made = |scene: &Scene, recipe: &Recipe| {
        let plan = scene.selection().plan(recipe.clone(), &Place::Converted);
        let mut done = scene.make(recipe.clone(), &Place::Converted);
        let done = done.remove(0).unwrap();
        let bytes = fs::read(&done.to).unwrap();
        let new = read(&done.to);
        fs::remove_file(&done.to).unwrap();
        let shape = (new.properties.sample_rate(), new.properties.bit_depth());
        let sum = bytes[26..42].to_vec();
        ((shape.0.unwrap(), shape.1.unwrap()), sum, plan.warnings)
    };
    let scene = precise();
    let (shape, whole, warnings) = made(&scene, &flac(|flac| flac.level = 0));
    assert_eq!(shape, (96_000, 24));
    assert_eq!(warnings, [""; 0]);
    let (_, same, warnings) = made(&scene, &flac(|flac| flac.level = 12));
    assert_eq!(same, whole, "the level changes nothing about the sound");
    let what = "Not every player can play FLAC files of level 12.";
    assert_eq!(warnings, [what]);

    let lost = "The file is more precise than these settings, so a part of the sound gets lost.";
    let (shape, noisy, warnings) = made(&scene, &flac(|flac| flac.depth = Depth::Bits16));
    assert_eq!((shape, &*warnings), ((96_000, 16), &[lost.to_owned()][..]));
    let (shape, plain, _) = made(&scene, &flac(|flac| flac.depth = Depth::Bits16Plain));
    assert_eq!(shape, (96_000, 16));
    assert_ne!(noisy, plain);
    let (shape, _, warnings) = made(&scene, &flac(|flac| flac.rate = Some(44_100)));
    assert_eq!((shape, &*warnings), ((44_100, 24), &[lost.to_owned()][..]));

    // What fits already is not made worse.
    let scene = Scene::new().tone("Music/Song.wav", "wav");
    let (shape, whole, _) = made(&scene, &flac(|_| {}));
    assert_eq!(shape.1, 16);
    for depth in [Depth::Bits16, Depth::Bits16Plain] {
        let (_, same, warnings) = made(&scene, &flac(|flac| flac.depth = depth));
        assert_eq!(same, whole, "{depth:?}");
        assert_eq!(warnings, [""; 0]);
    }
    let (shape, _, warnings) = made(&scene, &flac(|flac| flac.depth = Depth::Bits24));
    assert_eq!((shape.1, &*warnings), (24, &[][..]));
}

#[test]
fn options_of_the_user_go_to_ffmpeg() {
    if program().is_none() {
        return;
    }
    let scene = precise();
    let with = |text: &str, target| Recipe {
        options: Options::read(text, target).unwrap(),
        ..Recipe::usual(target)
    };
    // All that the encoders have. The sound of a FLAC file is compared with what went in.
    for (target, all) in [
        (
            Target::Flac,
            &[
                "-frame_size 1024",
                "-lpc_type cholesky -lpc_passes 3 -lpc_coeff_precision 12",
                "-min_prediction_order 2 -max_prediction_order 6 -prediction_order_method search",
                "-min_partition_order 1 -max_partition_order 4",
                "-ch_mode mid_side -exact_rice_parameters 1",
                // This is very slow with a higher order.
                "-multi_dim_quant 1 -max_prediction_order 4",
            ][..],
        ),
        (
            Target::Mp3,
            &["-cutoff 17500 -reservoir 0 -copyright 1 -original 0"],
        ),
    ] {
        for options in all {
            let (done, _) = make(&scene, &with(options, target));
            assert_eq!(done.notes, [""; 0], "{options}");
        }
    }
    let failed = scene.make(with("-lpc_type wrong", Target::Flac), &Place::Converted);
    let reason = failed[0].as_ref().unwrap_err();
    assert!(reason.contains("wrong"), "{reason}");
    assert_eq!(scene.names("Music/converted"), [""; 0]);
}

#[test]
fn a_filter_can_do_anything_to_the_sound() {
    if program().is_none() {
        return;
    }
    let scene = precise();
    let song = scene.at("Music/Song.flac");
    let gain = (Field::ReplayGainTrackGain, &["-7.03 dB"][..]);
    tag(&song, &[(Field::Title, &["Harbor Lights"]), gain]);
    let with = |options: &str| Recipe {
        options: Options::read(options, Target::Flac).unwrap(),
        ..flac(|flac| flac.depth = Depth::Bits16)
    };
    let loudness = "The app does not know what the filter does to the sound.";
    let warnings = |recipe| scene.selection().plan(recipe, &Place::Converted).warnings;
    let is_told = |recipe| {
        warnings(recipe)
            .iter()
            .any(|text| text.starts_with(loudness))
    };
    assert!(is_told(with("-af volume=0.5")) && !is_told(with("-frame_size 1024")));

    let (done, new) = make(&scene, &with("-af \"atrim=end=1, volume=0\""));
    let shorter = "The new file is 2.0 seconds shorter than this one, maybe because of the filter.";
    assert_eq!(done.notes, [shorter]);
    assert!(new.fields.contains_key(&Field::Title));
    assert!(!new.fields.contains_key(&Field::ReplayGainTrackGain));
    // The dither still comes after it. Without that, silence takes almost no space.
    let (plain, _) = make(
        &scene,
        &Recipe {
            options: Options::read("-af \"atrim=end=1, volume=0\"", Target::Flac).unwrap(),
            ..flac(|flac| flac.depth = Depth::Bits16Plain)
        },
    );
    assert!(plain.size * 5 < done.size, "{plain:?} {done:?}");
    let (_, new) = make(&scene, &with("-frame_size 1024"));
    assert!(new.fields.contains_key(&Field::ReplayGainTrackGain));

    // Only a filter is a reason for less sound. This file is to have more than was written.
    let mut bytes = fs::read(&song).unwrap();
    bytes[24] += 0x80;
    fs::write(&song, bytes).unwrap();
    let made = |options| scene.make(with(options), &Place::Converted).remove(0);
    let failed = made("-frame_size 1024").unwrap_err();
    assert!(
        failed.starts_with("the file is damaged, and 0.3"),
        "{failed}"
    );
    let notes = made("-af volume=0.5").unwrap().notes;
    assert_eq!(notes, [shorter.replace("2.0", "0.3")]);
}

#[test]
fn tags_and_pictures_can_stay_behind() {
    if program().is_none() {
        return;
    }
    let mut scene = Scene::new().tone("Music/Song.flac", "flac");
    let path = scene.at("Music/Song.flac");
    tag(&path, &[(Field::Title, &["Harbor Lights"])]);
    add_pictures(&path);
    fs::write(scene.at("Music/Song.cue"), SHEET).unwrap();
    scene.songs[0].entry.kept = Kept::from_iter([(
        Field::Artist,
        KeptValue {
            values: vec!["Ada Fern".to_owned()],
            in_file: Vec::new(),
        },
    )]);
    for (tags, pictures) in [(true, false), (false, true), (false, false)] {
        let recipe = Recipe {
            tags,
            pictures,
            ..Recipe::usual(Target::Mp3)
        };
        let done = scene.make(recipe, &Place::Converted).remove(0).unwrap();
        assert_eq!(done.notes, [""; 0]);
        let fields = read(&done.to).fields;
        for field in [Field::Title, Field::Artist] {
            assert_eq!(fields.contains_key(&field), tags);
        }
        assert_eq!(
            super::pictures(&done.to).len(),
            if pictures { 2 } else { 0 }
        );
        assert_eq!(done.to.with_extension("cue").exists(), tags);
        fs::remove_dir_all(scene.at("Music/converted")).unwrap();
    }
}

#[test]
fn a_name_that_is_taken_gets_a_number() {
    let scene = Scene::new()
        .tone("Music/One.flac", "flac")
        .tone("Music/Two.wav", "wav")
        .tone("Music/Two.ogg", "ogg")
        .tone("Music/Three.mp3", "mp3");
    for name in ["ONE.mp3", "One (2).mp3"] {
        fs::write(scene.at("Music").join(name), "Another file").unwrap();
    }
    // The third number is that of another recording, which has a sheet.
    for name in ["One.cue", "one (3).cue"] {
        fs::write(scene.at("Music").join(name), SHEET).unwrap();
    }
    let recipe = Recipe {
        again: true,
        taken: Taken::Number,
        ..Recipe::usual(Target::Mp3)
    };
    let names = [
        "Music/One (4).mp3",
        "Music/Two.mp3",
        "Music/Two (2).mp3",
        "Music/Three (2).mp3",
    ];
    assert_eq!(scene.fates_with(recipe.clone(), &Place::Beside), names);
    if program().is_none() {
        return;
    }
    for done in scene.make(recipe, &Place::Beside) {
        assert_eq!(done.unwrap().notes, [""; 0]);
    }
    for name in names {
        assert!(scene.at(name).exists());
    }
    // The sheet goes by the name, so the new file needs one of its own.
    let sheet = Beside::read(&scene.at(names[0])).unwrap().unwrap();
    assert!(sheet.text.unwrap().contains("One (4).mp3"));
    assert_eq!(
        fs::read(scene.at("Music/ONE.mp3")).unwrap(),
        b"Another file"
    );
}
