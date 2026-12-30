//! Carrying out a conversion, several files at once.
//!
//! Each new file is written under a name of its own, and only gets the real one once it is complete and
//! was checked. A file that fails leaves nothing behind, and the others go on.

use std::{
    fs::{self, File},
    io,
    num::NonZeroUsize,
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc,
    },
    thread,
};

use super::{
    Program, Recipe, Ripping, Settings, Sound,
    check::check,
    encode::encode,
    program::{Ended, Trouble},
};
use crate::{
    cd::{Outcome, Progress},
    issues::access_reason,
    library::{Entry, Renamed, RenamedFiles, Stamp},
    paths,
    pending::{self, Pending},
    player::Part,
    rename::is_there,
    subtracks::{self, Beside, Listed, NewSheet, SheetStamp, leave_out, name_file},
    tags::{self, Field, Kept, Metadata, Original, Parts, carry, save::place},
    tr,
};

/// How much of the time for a song of a disc it takes to read that, about.
const READING: f64 = 0.95;

/// A conversion that can be carried out.
#[derive(Debug)]
pub struct Work {
    pub(super) recipe: Recipe,
    pub(super) files: Vec<ToDo>,
    pub(super) settings: Settings,
    /// The folder around all new files, if one was chosen for them.
    pub(super) folder: Option<PathBuf>,
    /// Where the sound is, if the files only stand for songs of a disc.
    pub(super) ripping: Option<Ripping>,
}

/// A file to be converted.
#[derive(Debug)]
pub(super) struct ToDo {
    /// Its place in the plan.
    pub row: usize,
    pub from: PathBuf,
    pub to: PathBuf,
    pub sound: Sound,
    /// What only the library has for it.
    pub kept: Kept,
    /// Which of the songs within the file to take, if not all of it.
    pub song: Option<Chosen>,
    /// The number of the song on a disc for which the file stands.
    pub track: Option<u8>,
}

/// One of the songs within a file, as the app has read it.
#[derive(Debug)]
pub(super) struct Chosen {
    number: u32,
    part: Part,
    /// What the file was then, if that is known.
    stamp: Option<Stamp>,
    /// The same for the sheet beside it.
    sheet: Option<SheetStamp>,
}

impl Chosen {
    pub(super) fn of(entry: &Entry) -> Option<Self> {
        let (number, part) = entry.within.as_ref()?.position();
        let sheet = entry.content.info().and_then(|info| info.sheet.as_ref());
        Some(Self {
            number,
            part,
            stamp: entry.stamp,
            sheet: sheet.map(|sheet| sheet.stamp),
        })
    }

    /// Whether the file and the sheet still are what the app has read.
    fn is_current(&self, path: &Path) -> bool {
        let now = Stamp::of(path).ok();
        let is_same = self.stamp.is_none_or(|known| {
            let now = now.as_ref();
            now.is_some_and(|now| now.seems_unchanged(&known))
        });
        is_same && Beside::stamp(path) == self.sheet
    }
}

/// What happens to a file of the [`Plan`](super::Plan), given by its place in that.
#[derive(Debug)]
pub enum Event {
    /// It is so far.
    Progress(usize, Progress),
    /// It is finished, or failed for this reason, which ends a sentence.
    Done(usize, Result<Done, String>),
}

/// A new file.
#[derive(Clone, Debug)]
pub struct Done {
    /// The file that it was made from.
    pub from: PathBuf,
    /// Where it is.
    pub to: PathBuf,
    /// How many bytes it has.
    pub size: u64,
    /// What it does not have of the other one, as sentences.
    pub notes: Vec<String>,
    /// How it went to read it from a disc.
    pub reading: Option<Outcome>,
    /// What only the library can have for it.
    pub(super) kept: Kept,
}

impl Done {
    /// What the library has to know about new files, to find those that are in its folders.
    #[must_use]
    pub fn copies(done: &[Self]) -> RenamedFiles {
        let files = done.iter().map(|done| Renamed {
            from: done.from.clone(),
            to: done.to.clone(),
            kept: done.kept.clone(),
        });
        RenamedFiles {
            files: files.collect(),
            copies: true,
            ..RenamedFiles::default()
        }
    }
}

/// How many files are converted at once. One processor is left for everything else.
fn workers() -> usize {
    let processors = thread::available_parallelism().map_or(1, NonZeroUsize::get);
    processors.saturating_sub(1).max(1)
}

impl Work {
    /// Convert the files with `program` until all are done or `stop` is set. `tell` hears of each in
    /// the thread that called this. Returns once no program runs any more.
    pub fn run(&self, program: &Program, stop: &AtomicBool, mut tell: impl FnMut(Event)) {
        let next = AtomicUsize::new(0);
        let made = Made::default();
        thread::scope(|scope| {
            let (send, events) = mpsc::channel();
            // A drive only reads one song at a time, and takes much longer for that than all the rest.
            let workers = self.ripping.as_ref().map_or_else(workers, |_| 1);
            for _ in 0..workers.min(self.files.len()) {
                let send = send.clone();
                let (next, made) = (&next, &made);
                scope.spawn(move || {
                    while !stop.load(Ordering::Relaxed)
                        && let Some(file) = self.files.get(next.fetch_add(1, Ordering::Relaxed))
                    {
                        let progress = |part| {
                            let _ = send.send(Event::Progress(file.row, part));
                        };
                        let result = match self.convert(file, program, made, stop, progress) {
                            Ok(done) => Ok(done),
                            Err(Trouble::Failed(reason)) => Err(reason),
                            Err(Trouble::Stopped) => break,
                        };
                        let _ = send.send(Event::Done(file.row, result));
                    }
                });
            }
            drop(send);
            for event in events {
                tell(event);
            }
        });
        made.remove_empty();
    }

    fn convert(
        &self,
        file: &ToDo,
        program: &Program,
        made: &Made,
        stop: &AtomicBool,
        mut progress: impl FnMut(Progress) + Send,
    ) -> Result<Done, Trouble> {
        let ToDo {
            from,
            to,
            sound,
            kept,
            song,
            ..
        } = file;
        let failed = |error: tags::Error| Trouble::Failed(error.reason());
        // It would be made again on another drive if its own was unplugged after the plan.
        if let Some(folder) = &self.folder
            && !is_there(folder)
        {
            let reason = tr!(
                // Translators: In “{file}: {reason}.” {folder} is the destination.
                "the folder {folder} is not there",
                folder = folder.display()
            );
            return Err(Trouble::Failed(reason));
        }
        let ripping = self.ripping.as_ref().zip(file.track);
        if let Some((ripping, number)) = ripping {
            ripping.prepare(number).map_err(failed)?;
        }
        let data = tags::read(from, &self.settings.custom).map_err(failed)?;
        let song = song.as_ref().map(|song| song_in(from, &data, kept, song));
        let song = song.transpose()?;
        let (input, reading) = if let Some((ripping, number)) = ripping {
            let (input, reading) = ripping.read(number, stop, |one| {
                progress(Progress {
                    part: one.part * READING,
                    ..one
                });
            })?;
            (Some(input), Some(reading))
        } else {
            is_unchanged(from, sound)?;
            (None, None)
        };
        let before = if reading.is_some() { READING } else { 0.0 };
        let progress = |part: f64| progress((before + part * (1.0 - before)).into());
        let folder = to.parent().unwrap_or(to);
        made.create(folder).map_err(|error| at(&error))?;
        // A conversion or rip gets the normal access rights of a new file.
        let (_, pending) =
            pending::create(folder, |path| File::create_new(path)).map_err(|error| at(&error))?;
        let new = &*pending.path;
        let input = (sound, input.as_deref().unwrap_or(from));
        let ended: Ended = encode(program, input, (&self.recipe, new), stop, progress)?;
        let mut notes = Vec::new();
        notes.extend(check(program, sound, &ended, (&self.recipe, new), stop)?);

        let in_library = self
            .settings
            .libraries
            .iter()
            .any(|library| paths::within(to, library).is_some());
        let original = Original {
            path: from,
            data: &data,
            kept,
            song: song.as_ref(),
        };
        let name = to.file_name().unwrap_or_default();
        let parts = Parts {
            tags: self.recipe.tags,
            pictures: self.recipe.pictures,
        };
        let channels = sound.shape(self.recipe.encoding).channels;
        // Another mix has another loudness, and nothing is known about that after a filter.
        let is_other = channels != sound.channels || self.recipe.options.has_filter();
        let without = |field| is_about_file(field) || is_other && is_about_loudness(field);
        let carried = carry(original, (new, name), parts, without, in_library).map_err(failed)?;
        notes.extend(carried.notes);

        let size = finish(pending, to).map_err(|error| at(&error))?;
        if reading.is_none() && song.is_none() && (self.recipe.tags || shares_sheet(from, to)) {
            notes.extend(copy_sheet(from, to, is_other));
        }
        Ok(Done {
            from: from.clone(),
            to: to.clone(),
            size,
            notes,
            reading,
            kept: carried.kept,
        })
    }
}

/// Fail if a file does not have the sound any more that it had when the app read it. What the plan says
/// about the new file, and how it is made, is only right for that.
fn is_unchanged(path: &Path, sound: &Sound) -> Result<(), Trouble> {
    let now = Sound::read(path).map_err(Trouble::Failed)?;
    let now = match sound.part {
        Some(part) => now.within(part),
        None => now,
    };
    if now.is_still(sound) {
        return Ok(());
    }
    let reason = tr!(
        // Translators: In “{file}: {reason}.” “it” is the file to convert.
        "the file has changed since the app read it"
    );
    Err(Trouble::Failed(reason.to_owned()))
}

/// One of the songs that a file has now, and what only the library has for it.
fn song_in(
    path: &Path,
    data: &Metadata,
    kept: &Kept,
    chosen: &Chosen,
) -> Result<(Listed, Kept), Trouble> {
    let changed = || {
        let reason = tr!(
            // Translators: In “{file}: {reason}.” “its” refers to the file to convert.
            "the file or its CUE sheet has changed since the app read it"
        );
        Trouble::Failed(reason.to_owned())
    };
    if !chosen.is_current(path) {
        return Err(changed());
    }
    let beside = Beside::read(path).ok().flatten();
    let length = data.properties.duration();
    let songs = subtracks::list(&data.tags, beside.as_ref(), length);
    let (kept, _) = subtracks::of_songs(kept.songs(), &songs);
    let mut songs = songs.into_iter().zip(kept);
    let song = songs.find(|(song, _)| (song.number, song.part) == (chosen.number, chosen.part));
    song.ok_or_else(changed)
}

fn at(error: &io::Error) -> Trouble {
    Trouble::Failed(match error.kind() {
        io::ErrorKind::StorageFull => tr!(
            // Translators: In “{file}: {reason}.”
            "the drive is full"
        )
        .to_owned(),
        io::ErrorKind::AlreadyExists => tr!(
            // Translators: In “{file}: {reason}.” “its” refers to the file to convert.
            "there is a file with its new name by now"
        )
        .to_owned(),
        _ => access_reason(error),
    })
}

/// Give a file its name, unless something else has that, and return its size.
fn finish(mut new: Pending, to: &Path) -> io::Result<u64> {
    let file = File::options().write(true).open(&new.path)?;
    file.sync_all()?;
    let size = file.metadata()?.len();
    drop(file);
    place(&new.path, to)?;
    new.path.disable_cleanup(true);
    Ok(size)
}

/// Whether a tag says how the old file was made or how to play that, which is wrong for a new one.
fn is_about_file(field: Field) -> bool {
    use Field::{EncodedBy, Encoder, Gapless, Mp3GainAlbumMinMax, Mp3GainMinMax, Mp3GainUndo};
    matches!(
        field,
        Encoder | EncodedBy | Gapless | Mp3GainUndo | Mp3GainMinMax | Mp3GainAlbumMinMax
    )
}

/// Whether a tag is only right for the sound that it was measured with.
fn is_about_loudness(field: Field) -> bool {
    use Field::{
        RelativeVolume, ReplayGainAlbumGain, ReplayGainAlbumPeak, ReplayGainAlbumRange,
        ReplayGainTrackGain, ReplayGainTrackPeak, ReplayGainTrackRange, SoundCheck,
    };
    matches!(
        field,
        RelativeVolume
            | SoundCheck
            | ReplayGainTrackGain
            | ReplayGainTrackPeak
            | ReplayGainTrackRange
            | ReplayGainAlbumGain
            | ReplayGainAlbumPeak
            | ReplayGainAlbumRange
    )
}

/// Whether a CUE sheet beside one file is also beside the other, as that goes by the name.
fn shares_sheet(from: &Path, to: &Path) -> bool {
    Beside::place(from) == Beside::place(to)
}

/// Copy the CUE sheet beside a recording for a new one, unless both have the same. The copy says
/// nothing about the loudness if the new one `is_other` sound. Returns what went wrong, as a sentence.
fn copy_sheet(from: &Path, to: &Path, is_other: bool) -> Option<String> {
    if shares_sheet(from, to) {
        let sheet = Beside::read(from).ok()??.text?;
        let is_wrong = is_other && leave_out(&sheet, is_about_loudness) != *sheet;
        return is_wrong.then(|| {
            tr!(
                "Both files have the same CUE sheet, so its ReplayGain values also count for the \
                 new one, which sounds different."
            )
            .to_owned()
        });
    }
    let failed = |reason: String| {
        Some(tr!(
            // Translators: “Its” refers to the file being converted.
            "Its CUE sheet was not copied: {reason}.",
            reason
        ))
    };
    let sheet = match Beside::read(from) {
        Ok(sheet) => sheet?.text?,
        Err(error) => return failed(error.reason()),
    };
    let name = to.file_name()?.to_string_lossy();
    let mut sheet = name_file(&sheet, &name);
    if is_other {
        sheet = leave_out(&sheet, is_about_loudness);
    }
    if Beside::stamp(to).is_some() {
        // It can be from a copy in another format, which has the same name but for the ending.
        let known = Beside::read(to).ok().flatten().and_then(|known| known.text);
        if known.is_some_and(|known| name_file(&known, &name) == sheet) {
            return None;
        }
        return failed(
            tr!(
                // Translators: In “Its CUE sheet was not copied: {reason}.” “one” is a CUE sheet.
                "there is one with its new name already"
            )
            .to_owned(),
        );
    }
    let new = Beside::create(to, &sheet);
    match new.and_then(NewSheet::place) {
        Ok(()) => None,
        Err(error) => failed(access_reason(&error)),
    }
}

/// The folders that a conversion has made.
#[derive(Default)]
struct Made(Mutex<Vec<PathBuf>>);

impl Made {
    fn create(&self, folder: &Path) -> io::Result<()> {
        let mut made = self.0.lock().expect("no worker panics here");
        let new = folder.ancestors().take_while(|folder| !folder.exists());
        let new: Vec<_> = new.map(Path::to_owned).collect();
        fs::create_dir_all(folder)?;
        made.extend(new.into_iter().rev());
        Ok(())
    }

    /// Remove those that nothing has come to.
    fn remove_empty(self) {
        let made = self.0.into_inner().unwrap_or_default();
        for folder in made.iter().rev() {
            // This leaves folders with something in them.
            let _ = fs::remove_dir(folder);
        }
    }
}
