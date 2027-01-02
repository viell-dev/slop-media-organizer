//! Tries files that are damaged at random. The app has to read or refuse each one without a crash, and
//! a save must change nothing but what it says. `docs/building.md` has how to use this.

use std::{
    collections::HashMap,
    env,
    error::Error,
    fs, io,
    num::NonZero,
    path::Path,
    process::{Command, ExitCode, Stdio},
    sync::{
        atomic::{AtomicU64, Ordering::Relaxed},
        mpsc::{self, RecvTimeoutError},
    },
    thread,
    time::{Duration, Instant},
};

use fastrand::Rng;
use media_organizer::{
    VERSION,
    tags::{self, Custom, Field, Fields, NativeKey, save::Change},
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

/// How long the app can take for one file. Most take some milliseconds.
const LONGEST: Duration = Duration::from_secs(20);

/// How many bytes of memory one process can take. FFmpeg alone takes 440 MB for some files.
#[cfg(unix)]
const MEMORY: u64 = 1 << 30;

/// How many files one process tries before the next one goes on. A crash skips the rest of them.
const ROW: u64 = 200;

/// Stop after this many processes that did not get to their end.
const ENOUGH: u64 = 10;

/// The folders of the repository with files to start from.
const FOLDERS: [&str; 4] = [
    "tests/fixtures",
    "tests/videos",
    "tests/windows-media",
    "src/tags/tests",
];

/// Tags and chapters in the form that FFmpeg reads.
const ABOUT: &str = ";FFMETADATA1\ntitle=Old\nartist=Nora Vale\nMOOD=Calm\n\
    [CHAPTER]\nTIMEBASE=1/1000\nSTART=0\nEND=40\ntitle=One\n\
    [CHAPTER]\nTIMEBASE=1/1000\nSTART=40\nEND=70\ntitle=Two\n";

/// What the app writes into a file to start from.
const VALUES: [(Field, &str); 6] = [
    (Field::Artist, "Nora Vale"),
    (Field::Comment, "Two\nlines"),
    (Field::Genre, "Folk"),
    (Field::Lyrics, "[00:01.00]One\n[00:02.00]Two"),
    (Field::ReleaseDate, "2019-03-04"),
    (Field::TrackNumber, "3"),
];

fn main() -> Result<ExitCode> {
    let args: Vec<_> = env::args().skip(1).collect();
    let args: Vec<_> = args.iter().map(String::as_str).collect();
    let is_fine = match args[..] {
        [minutes] => run(minutes.parse()?, VERSION)?,
        [minutes, seed] => run(minutes.parse()?, seed)?,
        [folder, seed, first, count] => row(folder.as_ref(), seed, first.parse()?, count.parse()?)?,
        _ => return Err("Usage: MINUTES [SEED], or FOLDER SEED NUMBER COUNT".into()),
    };
    Ok(ExitCode::from(u8::from(!is_fine)))
}

/// Try files for so many minutes, in several processes at a time.
fn run(minutes: f64, seed: &str) -> Result<bool> {
    let folder = tempfile::Builder::new()
        .prefix("damaged-files-")
        .tempdir()?;
    prepare(folder.path())?;
    let end = Instant::now() + Duration::from_secs_f64(minutes * 60.0);
    let program = env::current_exe()?;
    let (next, saved, failed) = (AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0));
    let work = || -> io::Result<()> {
        while Instant::now() < end && failed.load(Relaxed) < ENOUGH {
            let first = next.fetch_add(ROW, Relaxed);
            let mut row = Command::new(&program);
            row.arg(folder.path())
                .args([seed, &first.to_string(), &ROW.to_string()]);
            let row = row.stderr(Stdio::inherit()).output()?;
            let number = String::from_utf8_lossy(&row.stdout).trim().parse();
            saved.fetch_add(number.unwrap_or_default(), Relaxed);
            if !row.status.success() {
                eprintln!("That was one of the files from {first} on: {}", row.status);
                failed.fetch_add(1, Relaxed);
            }
        }
        Ok(())
    };
    let processes = thread::available_parallelism().map_or(1, NonZero::get);
    thread::scope(|scope| {
        let all: Vec<_> = (0..processes.min(4)).map(|_| scope.spawn(work)).collect();
        all.into_iter().try_for_each(|one| one.join().unwrap())
    })?;
    let [next, saved, failed] = [next, saved, failed].map(AtomicU64::into_inner);
    println!("Tried {next} files with the seed {seed}, and saved {saved} of them.");
    // A file that was fine is deleted, and so is everything that the app made beside it.
    let left = fs::read_dir(folder.path())?.count() - 1;
    if failed + left as u64 > 0 {
        let folder = folder.keep();
        let folder = folder.display();
        println!("Something is wrong with those that are left in {folder}. To try one again:");
        println!("cargo run --release --example damaged_files -- {folder} {seed} NUMBER 1");
    }
    Ok(failed + left as u64 == 0)
}

/// Make the files to start from: those of the repository, with what FFmpeg writes about a song or with
/// a picture, and all of them with values from the app.
fn prepare(folder: &Path) -> Result<()> {
    let start = folder.join("start");
    fs::create_dir(&start)?;
    fs::write(folder.join("about"), ABOUT)?;
    let chapters = "-i about -map 0 -map_metadata 1 -map_chapters 1 -c copy";
    let picture = "-f lavfi -i color=s=16x16 -map 0:a -map 1 -frames:v 1 -c:a copy -c:v png \
        -disposition:v attached_pic";
    for place in FOLDERS {
        for file in fs::read_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join(place))? {
            let file = file?;
            let (path, name) = (file.path(), file.file_name());
            if tags::read(&path, &Custom::default()).is_err() {
                continue;
            }
            let name = name.display();
            fs::copy(&path, start.join(name.to_string()))?;
            for (kind, args) in [("chapters", chapters), ("picture", picture)] {
                let new = start.join(format!("{kind}-{name}"));
                let mut ffmpeg = Command::new("ffmpeg");
                ffmpeg.current_dir(folder).args(["-v", "quiet", "-nostdin"]);
                ffmpeg
                    .arg("-i")
                    .arg(&path)
                    .args(args.split(' '))
                    .args(["-fflags", "+bitexact"]);
                // Not every format can have that.
                if !ffmpeg.arg(&new).status()?.success() && new.exists() {
                    fs::remove_file(new)?;
                }
            }
        }
    }
    fs::remove_file(folder.join("about"))?;
    for file in fs::read_dir(&start)?.collect::<io::Result<Vec<_>>>()? {
        let new = start.join(format!("app-{}", file.file_name().display()));
        fs::copy(file.path(), &new)?;
        for (field, value) in VALUES {
            let value = Fields::from([(field, vec![value.to_owned()])]);
            let _ = tags::write(&new, &value, &Custom::default());
        }
        assert_eq!(sound(&new), sound(&file.path()), "{}", new.display());
    }
    Ok(())
}

/// Try the files with these numbers in this process, which stops at the first one with a mistake.
fn row(folder: &Path, seed: &str, first: u64, count: u64) -> Result<bool> {
    #[cfg(unix)]
    limit_memory()?;
    let start = fs::read_dir(folder.join("start"))?.map(|file| Ok(file?.path()));
    let mut start = start.collect::<io::Result<Vec<_>>>()?;
    start.sort_unstable();
    let (folder, seed) = (folder.to_owned(), seed.to_owned());
    let (done, next) = mpsc::channel();
    // The app reads files in threads too. The stack of one is smaller than that of a process.
    let files = thread::spawn(move || {
        let mut sounds = HashMap::new();
        for number in first..first + count {
            let mut rng = rng(&seed, number);
            let [from, other] = [(); 2].map(|()| &start[rng.usize(..start.len())]);
            let mut bytes = fs::read(from).unwrap();
            damage(&mut rng, &mut bytes, &fs::read(other).unwrap());
            // What follows the tags moves with their size.
            let long = "Long ".repeat(4000);
            let title = ["S", "Another title", &long][rng.usize(..3)];
            let name = from.file_name().unwrap().display();
            let file = folder.join(format!("{number}-{name}"));
            let copy = folder.join(format!("{number}-saved-{name}"));
            fs::write(&file, &bytes).unwrap();
            fs::write(&copy, &bytes).unwrap();
            let is_saved = save(&copy, &bytes, title);
            if is_saved {
                let whole = sounds.entry(from).or_insert_with(|| sound(from));
                let before = sound(&file);
                // The pages of Ogg say where the sound is. Elsewhere, FFmpeg takes other bytes for sound
                // once a size is wrong, such as those of tags.
                let is_ogg = from
                    .extension()
                    .is_some_and(|end| end == "ogg" || end == "oga" || end == "opus");
                if before.is_some() && (is_ogg || before == *whole) {
                    let after = sound(&copy);
                    // The pages with the tags are new. FFmpeg can have missed sound after a damaged one.
                    let is_same = after == before || after == *whole;
                    assert!(is_same, "the sound has changed");
                }
            }
            fs::remove_file(file).unwrap();
            fs::remove_file(copy).unwrap();
            done.send(is_saved).unwrap();
        }
    });
    let mut saved = 0;
    loop {
        match next.recv_timeout(LONGEST) {
            Ok(is_saved) => saved += u64::from(is_saved),
            Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => {
                eprintln!("This took longer than {LONGEST:?}.");
                return Ok(false);
            }
        }
    }
    println!("{saved}");
    Ok(files.join().is_ok())
}

/// Have a file that takes too much end this process, and not slow down the computer.
#[cfg(unix)]
fn limit_memory() -> io::Result<()> {
    use rustix::process::{Resource, Rlimit, setrlimit};
    for (what, most) in [(Resource::Data, MEMORY), (Resource::Core, 0)] {
        let most = Some(most);
        setrlimit(
            what,
            Rlimit {
                current: most,
                maximum: most,
            },
        )?;
    }
    Ok(())
}

/// The same seed and number always lead to the same file.
fn rng(seed: &str, number: u64) -> Rng {
    // This hash is FNV-1a.
    let text = format!("{seed} {number}");
    Rng::with_seed(text.bytes().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    }))
}

/// Change a few places of a file, as a program with a mistake or a bad drive would. `other` is a file
/// to take a part from.
fn damage(rng: &mut Rng, bytes: &mut Vec<u8>, other: &[u8]) {
    // Most bytes are sound. The size of a part is near its name, such as `TIT2` or `moov`.
    let is_name = |four: &[u8]| {
        let mut all = four.iter();
        all.all(|byte| byte.is_ascii_alphanumeric() || b" \xa9".contains(byte))
    };
    let names = bytes.windows(4).enumerate();
    let names = names.filter_map(|(at, four)| is_name(four).then_some(at));
    let names: Vec<_> = names.collect();
    // Some files stay as they are.
    for _ in 0..rng.usize(..5) {
        let length = bytes.len();
        if length == 0 {
            return;
        }
        let at = match rng.choice(&names) {
            Some(name) if rng.bool() => (name + 4 * rng.usize(..5)).saturating_sub(4),
            _ if rng.bool() => rng.usize(..length),
            _ if rng.bool() => rng.usize(..256),
            _ => length.saturating_sub(rng.usize(1..256)),
        };
        let at = at.min(length - 1);
        let end = (at + rng.usize(1..200)).min(length);
        match rng.u8(..10) {
            0 => bytes[at] = rng.u8(..),
            1 => bytes[at] ^= 1 << rng.u8(..8),
            2..=5 => {
                let end = (at + (1 << rng.u8(..4))).min(length);
                let part = &mut bytes[at..end];
                let is_little = rng.bool();
                if is_little {
                    part.reverse();
                }
                let size = part
                    .iter()
                    .fold(0, |size, byte| size << 8 | u64::from(*byte));
                let near = [size.wrapping_sub(1), size.wrapping_add(1)];
                let far = [0, length as u64, 0x7fff_ffff, u64::MAX];
                let sizes = if rng.bool() { &near[..] } else { &far };
                let size = sizes[rng.usize(..sizes.len())].to_be_bytes();
                part.copy_from_slice(&size[8 - part.len()..]);
                if is_little {
                    part.reverse();
                }
            }
            6 => drop(bytes.drain(at..end)),
            7 => drop(bytes.splice(at..at, bytes[at..end].to_vec())),
            8 => {
                let from = rng.usize(..other.len());
                let part = other[from..].iter().take(end - at).copied();
                bytes.splice(at..at, part);
            }
            _ => bytes.truncate(at),
        }
    }
}

/// Read a file with these bytes and save this title in it. Returns whether the app took it, and
/// panics if it did something wrong.
fn save(path: &Path, bytes: &[u8], title: &str) -> bool {
    let _ = tags::picture(path);
    let Ok(before) = tags::read(path, &Custom::default()) else {
        return false;
    };
    let title = Fields::from([(Field::Title, vec![title.to_owned()])]);
    let Ok(plan) = tags::plan(&before, &title, None) else {
        return false;
    };
    let told: Vec<_> = plan
        .lost
        .iter()
        .flat_map(|lost| lost.values.clone())
        .collect();
    let expected = plan.tags().unwrap_or(&before.tags).clone();
    if Change::new(&before, plan).save(path).is_err() {
        let same = fs::read(path).unwrap() == bytes;
        assert!(same, "a save that failed has changed the file");
        return false;
    }
    let after = tags::read(path, &Custom::default()).expect("the app can read what it saved");
    assert!(after.tags.same(&expected), "the tags differ from the plan");
    assert_eq!(after.fields.get(&Field::Title), title.get(&Field::Title));
    // **Info** shows what the plan does with the fields of the app's own tags. It has to leave those of
    // other programs alone, or say that they go.
    let custom = &before.custom;
    let own: Vec<_> = custom
        .fields()
        .flat_map(|field| custom.keys(field))
        .collect();
    for (kind, items) in before.tags.iter() {
        let location = kind.location();
        let now = after.tags.get(location);
        for (key, mut values) in items.iter() {
            let native = NativeKey::new(location, key);
            if !own.iter().any(|own| own.same(&native)) {
                let now = now.map_or_else(Vec::new, |(_, items)| items.get(key));
                values
                    .retain(|value| !now.contains(value) && told.iter().all(|told| told != value));
                assert!(values.is_empty(), "{key} lost {values:?} without a word");
            }
        }
    }
    true
}

/// Checksums of the sound as it is stored, and as it is played, by FFmpeg. The first one says nothing
/// about the start of an Ogg file, without which nothing plays. A TAK file only has the second one: if
/// it is wrong about the size of its last frame, FFmpeg takes the tags after that for a part of it.
fn sound(path: &Path) -> Option<Vec<u8>> {
    let mut ffmpeg = Command::new("ffmpeg");
    // Damaged sound is no reason to fail.
    ffmpeg.args(["-v", "quiet", "-nostdin", "-max_error_rate", "1", "-i"]);
    ffmpeg.arg(path);
    if path.extension().is_none_or(|end| end != "tak") {
        ffmpeg.args(["-map", "0:a:0", "-c", "copy", "-f", "md5", "-"]);
    }
    ffmpeg.args(["-map", "0:a:0", "-f", "md5", "-"]);
    let output = ffmpeg.output().unwrap();
    output.status.success().then_some(output.stdout)
}
