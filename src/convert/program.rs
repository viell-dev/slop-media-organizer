//! FFmpeg as a program: where it is, what it can make, and how it runs.

#[cfg_attr(windows, path = "program/windows.rs")]
#[cfg_attr(not(windows), path = "program/unix.rs")]
mod system;

use std::{
    env,
    ffi::OsStr,
    fs,
    io::{self, BufRead as _, BufReader, Read},
    path::{Path, PathBuf},
    process::{Child, Command, ExitStatus, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};

use super::Target;
use crate::{issues::access_reason, tr};

const NAME: &str = if cfg!(windows) {
    "ffmpeg.exe"
} else {
    "ffmpeg"
};

/// How long a program can take to say what it is. A virus scanner can look at it first.
const PATIENCE: Duration = Duration::from_secs(20);

/// How often a running program is looked at.
const INTERVAL: Duration = Duration::from_millis(10);

/// How much of its errors is kept.
const ERRORS: usize = 1 << 13;

/// How it marks what it says about pictures. It also looks at those in a song, whatever it is told to
/// take, and a broken one says nothing about the sound.
const PICTURES: [&str; 6] = [
    "[bmp @", "[gif @", "[mjpeg @", "[png @", "[tiff @", "[webp @",
];

/// Where a program was found.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Origin {
    /// The user has chosen this file in the settings.
    Chosen,
    /// It is in the folder for programs.
    Folder,
    /// It came with the app.
    App,
    /// The system has it.
    System,
}

/// A copy of FFmpeg that works.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Program {
    /// The file.
    pub path: PathBuf,
    /// Where that was found.
    pub origin: Origin,
    /// What it says about its version, such as `7.1.1`.
    pub version: String,
    /// The formats that it can make.
    pub targets: Vec<Target>,
}

/// A file with the name of a program that does not work.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Broken {
    /// The file.
    pub path: PathBuf,
    /// Why, to end a sentence with.
    pub reason: String,
}

/// What came of looking for a program.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Search {
    /// The first one that works.
    pub program: Option<Program>,
    /// Those before it that do not.
    pub broken: Vec<Broken>,
}

impl Search {
    /// Look for FFmpeg: first the file that the user has `chosen`, then in the `folder` for programs,
    /// beside the app, and where the system has its programs. This starts them, so it takes a moment.
    #[must_use]
    pub fn new(chosen: Option<&Path>, folder: &Path) -> Self {
        let own = env::current_exe().ok();
        let own = own.as_deref().and_then(Path::parent);
        let system = env::var_os("PATH").unwrap_or_default();
        Self::among(candidates(chosen, folder, own, &system))
    }

    fn among(candidates: Vec<(Origin, PathBuf)>) -> Self {
        let mut search = Self::default();
        for (origin, path) in candidates {
            match Program::at(&path, origin) {
                Ok(program) => {
                    search.program = Some(program);
                    break;
                }
                Err(reason) => search.broken.push(Broken { path, reason }),
            }
        }
        search
    }
}

/// The files to try, in this order. The chosen one is among them even if it is not there.
fn candidates(
    chosen: Option<&Path>,
    folder: &Path,
    own: Option<&Path>,
    system: &OsStr,
) -> Vec<(Origin, PathBuf)> {
    let system: Vec<_> = env::split_paths(system)
        .filter(|folder| folder.is_absolute())
        .collect();
    let mut found = Vec::new();
    // Archives with FFmpeg have it in a folder, often in one called `bin` in there.
    let within = fs::read_dir(folder).into_iter().flatten();
    let mut within: Vec<_> = within.filter_map(|item| Some(item.ok()?.path())).collect();
    within.sort();
    let within = within
        .into_iter()
        .flat_map(|folder| [folder.join(NAME), folder.join("bin").join(NAME)]);
    found.extend([folder.join(NAME)].into_iter().chain(within));
    let mut found: Vec<_> = found
        .into_iter()
        .map(|path| (Origin::Folder, path))
        .collect();
    // A package of the system can have the app where all programs are.
    let own = own.filter(|own| !system.iter().any(|folder| folder == own));
    found.extend(own.map(|folder| (Origin::App, folder.join(NAME))));
    let system = system.into_iter().map(|folder| folder.join(NAME));
    found.extend(system.map(|path| (Origin::System, path)));
    found.retain(|(_, path)| path.is_file());
    let chosen = chosen.map(|path| (Origin::Chosen, path.to_owned()));
    chosen.into_iter().chain(found).collect()
}

impl Program {
    /// Ask a program what it is and what it can make, or say why it cannot be used.
    fn at(path: &Path, origin: Origin) -> Result<Self, String> {
        let says = |argument| {
            let mut command = crate::translation::command(path);
            command.args(["-hide_banner", argument]);
            let mut lines = Vec::new();
            let never = AtomicBool::new(false);
            let ended = run(command, &never, Some(PATIENCE), |line| {
                lines.push(line.to_owned());
            });
            match ended {
                Ok(ended) if ended.success => Ok(lines),
                Ok(ended) => Err(ended.reason()),
                Err(Trouble::Failed(reason)) => Err(reason),
                Err(Trouble::Stopped) => Err(tr!(
                    // Translators: In “{path}: {reason}.” “it” is the program chosen for conversion.
                    "it does not answer"
                )
                .to_owned()),
            }
        };
        let version = says("-version")?;
        let version = version.first().and_then(|line| version_in(line));
        let version = version
            .ok_or_else(|| {
                tr!(
                    // Translators: In “{path}: {reason}.” “it” is the program chosen for conversion.
                    "it is not FFmpeg"
                )
            })?
            .to_owned();
        let encoders = says("-encoders")?;
        let encoders: Vec<_> = encoders
            .iter()
            .filter_map(|line| encoder_in(line))
            .collect();
        let targets = Target::ALL.into_iter();
        let targets: Vec<_> = targets
            .filter(|target| encoders.contains(&target.encoder()))
            .collect();
        if targets.is_empty() {
            return Err(tr!(
                // Translators: In “{path}: {reason}.” The path is to a build of FFmpeg.
                "this build cannot make FLAC or MP3 files"
            )
            .to_owned());
        }
        Ok(Self {
            path: path.to_owned(),
            origin,
            version,
            targets,
        })
    }

    /// The program with what it always gets.
    pub(super) fn command(&self) -> Command {
        let mut command = crate::translation::command(&self.path);
        command.args(["-hide_banner", "-nostdin", "-v", "error"]);
        command
    }
}

/// The version in the first line that FFmpeg prints about itself.
fn version_in(line: &str) -> Option<&str> {
    let rest = line.strip_prefix("ffmpeg version ")?;
    rest.split_whitespace().next()
}

/// The name in a line about an encoder for sound, such as ` A....D flac  FLAC (Free Lossless…)`.
fn encoder_in(line: &str) -> Option<&str> {
    let mut words = line.split_whitespace();
    let kind = words.next()?;
    (kind.len() == 6 && kind.starts_with('A')).then_some(())?;
    words.next().filter(|name| *name != "=")
}

/// Why a program has no result.
#[derive(Debug, Eq, PartialEq)]
pub(super) enum Trouble {
    /// The user has stopped it, or it took too long.
    Stopped,
    /// It could not be started, for this reason.
    Failed(String),
}

/// How a program has ended by itself.
#[derive(Debug)]
pub(super) struct Ended {
    pub success: bool,
    /// The first things that it has printed about errors.
    pub errors: String,
}

impl Ended {
    /// What went wrong, in a line. The first one says that, and others only what came of it.
    pub(super) fn reason(&self) -> String {
        let mut lines = self.errors.lines().map(str::trim);
        let Some(mut text) = lines.find(|line| !line.is_empty()) else {
            return tr!(
                // Translators: In “{path}: {reason}.” “it” means FFmpeg.
                "it ended without a reason"
            )
            .to_owned();
        };
        // The part of the program that found it is in brackets, with a number that says nothing.
        while let Some((_, rest)) = text
            .strip_prefix('[')
            .and_then(|rest| rest.split_once("] "))
        {
            text = rest;
        }
        text.trim_end_matches('.').to_owned()
    }
}

/// Run a program until it ends, `stop` is set or the time is over. `line` gets each line that it
/// prints, other than errors.
///
/// Without a limit, it leaves the processor to others that need it, such as the player. With one, it
/// goes before others where the system allows that, as it has to answer in time on a busy computer.
pub(super) fn run(
    mut command: Command,
    stop: &AtomicBool,
    limit: Option<Duration>,
    mut line: impl FnMut(&str) + Send,
) -> Result<Ended, Trouble> {
    let has_limit = limit.is_some();
    system::prepare(&mut command, has_limit);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command
        .spawn()
        .map_err(|error| Trouble::Failed(access_reason(&error)))?;
    system::started(&child, has_limit);
    let output = child.stdout.take().expect("it has a pipe");
    let errors = child.stderr.take().expect("it has a pipe");
    let (ended, errors) = thread::scope(|scope| {
        scope.spawn(move || {
            let lines = BufReader::new(output).split(b'\n');
            for text in lines.map_while(Result::ok) {
                line(String::from_utf8_lossy(&text).trim_end());
            }
        });
        let errors = scope.spawn(move || start_of(errors));
        let ended = wait(&mut child, stop, limit);
        (ended, errors.join().unwrap_or_default())
    });
    match ended {
        Ok(Some(status)) => Ok(Ended {
            success: status.success(),
            errors,
        }),
        Ok(None) => Err(Trouble::Stopped),
        Err(error) => Err(Trouble::Failed(access_reason(&error))),
    }
}

/// Wait until a program has ended. If it is to stop, end it and return nothing.
fn wait(
    child: &mut Child,
    stop: &AtomicBool,
    limit: Option<Duration>,
) -> io::Result<Option<ExitStatus>> {
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(Some(status));
        }
        if stop.load(Ordering::Relaxed) || limit.is_some_and(|limit| start.elapsed() > limit) {
            // It can have ended just now.
            let _ = child.kill();
            child.wait()?;
            return Ok(None);
        }
        thread::sleep(INTERVAL);
    }
}

/// The start of what a program prints about the sound, all of which has to be read so that it can go
/// on.
fn start_of(mut errors: impl Read) -> String {
    let mut start = Vec::new();
    let _ = (&mut errors).take(ERRORS as u64).read_to_end(&mut start);
    let _ = io::copy(&mut errors, &mut io::sink());
    let start = String::from_utf8_lossy(&start);
    let mut is_of_picture = false;
    let lines = start.split_inclusive('\n').filter(|line| {
        // Instead of the same line once more, there is one that says so.
        if !line.trim_start().starts_with("Last message repeated ") {
            is_of_picture = PICTURES.iter().any(|mark| line.contains(mark));
        }
        !is_of_picture
    });
    lines.collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn programs_are_looked_for_in_order() {
        let dir = tempfile::tempdir().unwrap();
        let [folder, own, system, empty] =
            ["programs", "app", "system", "empty"].map(|name| dir.path().join(name));
        for place in [
            folder.clone(),
            folder.join("ffmpeg-7.1/bin"),
            own.clone(),
            system.clone(),
            empty.clone(),
        ] {
            fs::create_dir_all(&place).unwrap();
            if place != empty {
                fs::write(place.join(NAME), "").unwrap();
            }
        }
        let path = env::join_paths([Path::new("bin"), &empty, &system]).unwrap();
        let chosen = dir.path().join("gone");
        let all = |own: &Path| {
            let found = candidates(Some(&chosen), &folder, Some(own), &path).into_iter();
            let found = found.map(|(origin, path)| {
                let place = path.strip_prefix(dir.path()).unwrap();
                (origin, crate::testing::slashes(place))
            });
            found.collect::<Vec<_>>()
        };
        let place = |folder: &str| format!("{folder}/{NAME}");
        assert_eq!(
            all(&own),
            [
                (Origin::Chosen, "gone".to_owned()),
                (Origin::Folder, place("programs")),
                (Origin::Folder, place("programs/ffmpeg-7.1/bin")),
                (Origin::App, place("app")),
                (Origin::System, place("system")),
            ]
        );
        // A system can have the app beside all its other programs.
        assert_eq!(all(&system).len(), 4);

        // An empty file is no program, and one that is not there is told as well.
        let search = Search::among(candidates(Some(&chosen), &folder, None, OsStr::new("")));
        assert_eq!(search.program, None);
        let broken: Vec<_> = search.broken.iter().map(|broken| &broken.path).collect();
        assert_eq!(broken[0], &chosen);
        assert_eq!(broken.len(), 3);
        assert_eq!(search.broken[0].reason, "not found");
    }

    #[test]
    fn a_program_with_a_limit_goes_first() {
        let command = || {
            let (program, option, script) = if cfg!(windows) {
                let script = "(Get-Process -Id $PID).PriorityClass";
                ("powershell", "-Command", script)
            } else {
                // Its priority is set once it runs, which can take a moment on a busy computer.
                ("sh", "-c", "sleep 1; nice")
            };
            let mut command = Command::new(program);
            command.args([option, script]);
            command
        };
        let priority = |limit| {
            let mut lines = Vec::new();
            let never = AtomicBool::new(false);
            let ended = run(command(), &never, limit, |line| lines.push(line.to_owned()));
            assert!(ended.unwrap().success);
            lines.concat()
        };
        let usual = String::from_utf8(command().output().unwrap().stdout).unwrap();
        let (high, low) = if cfg!(windows) {
            ("AboveNormal", "BelowNormal")
        } else {
            (usual.trim(), "10")
        };
        assert_eq!(priority(Some(Duration::from_mins(1))), high);
        assert_eq!(priority(None), low);
    }

    #[test]
    fn a_program_says_what_it_is() {
        let version = "ffmpeg version n9.1-2-g1 Copyright (c) 2000-2026 the FFmpeg developers";
        assert_eq!(version_in(version), Some("n9.1-2-g1"));
        assert_eq!(version_in("ffprobe version 7.1"), None);
        let encoders = [
            " A..... = Audio",
            " V....D png                  PNG (Portable Network Graphics) image",
            " A....D flac                 FLAC (Free Lossless Audio Codec)",
            " A....D libmp3lame           libmp3lame MP3 (codec mp3)",
            " ------",
        ];
        let names: Vec<_> = encoders.into_iter().filter_map(encoder_in).collect();
        assert_eq!(names, ["flac", "libmp3lame"]);
    }

    #[test]
    fn what_ffmpeg_says_about_pictures_does_not_matter() {
        let errors = "[png @ 0x55] chunk too big\n    Last message repeated 2 times\n\
                      [flac @ 0x56] invalid sync code\n    Last message repeated 1 times\n\
                      [mjpeg @ 0x57] No JPEG data found in image\nThe rest";
        let start = "[flac @ 0x56] invalid sync code\n    Last message repeated 1 times\nThe rest";
        assert_eq!(start_of(errors.as_bytes()), start);
    }

    #[test]
    fn the_reason_of_an_error_has_no_technical_names() {
        let errors =
            "\n[in#0 @ 0x1] [dec:flac @ 0x2] It is cut off.\n[mp3 @ 0x55] Nothing was written\n";
        let ended = Ended {
            success: false,
            errors: errors.to_owned(),
        };
        assert_eq!(ended.reason(), "It is cut off");
        let silent = Ended {
            success: false,
            errors: String::new(),
        };
        assert_eq!(silent.reason(), "it ended without a reason");
    }
}
