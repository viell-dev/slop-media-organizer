//! Making files from the songs of a music CD.
//!
//! A CD has no files. So a small one stands for each song: a FLAC file that says how long the song is,
//! and has no sound. It can have tags and pictures like any other, and the new file gets them from it as
//! in any conversion.

use std::{
    collections::BTreeMap,
    fmt::{self, Debug, Formatter},
    fs, io,
    path::{Path, PathBuf},
    sync::{Arc, atomic::AtomicBool},
};

use tempfile::{Builder, TempDir, TempPath};

use super::{
    Bitrate, Encoding, Mp3, Recipe, Selection, Settings, Sound,
    plan::{Heard, Name},
    program::Trouble,
};
use crate::{
    cd::{Contents, Drive, FRAMES, Outcome, Progress, Reading, Source, Track},
    incoming,
    issues::access_reason,
    library::{Content, Entry, FileId, Info, Presence, RootId},
    rename::{Song, Template, existing, longest_name, names_for},
    tags::{
        self, Custom, Field, Fields, Format, Kept, KeptValue, Others, SEPARATOR, pictures,
        plan_with, save::Change,
    },
    tr,
};

/// What every music CD has.
const RATE: u32 = 44_100;
const BITS: u8 = 16;
const CHANNELS: u8 = 2;

/// Opens the drive. It is only open while a song is read, as its button does nothing meanwhile.
type Open = Box<dyn Fn() -> io::Result<Box<dyn Source>> + Send + Sync>;

/// A music CD in a drive.
pub struct Disc {
    drive: Open,
    contents: Contents,
    /// What the CD says about its songs, by their numbers.
    texts: BTreeMap<u8, Fields>,
    /// Has the files that stand for its songs, and the sound of those that are being converted.
    folder: TempDir,
}

/// How to get the songs from the disc.
#[derive(Clone, Debug)]
pub struct Ripping {
    /// Where they are.
    pub disc: Arc<Disc>,
    /// Whether to read each until two readings agree.
    pub again: bool,
    /// Whether to leave the treble of songs with [pre-emphasis](Track::emphasis) as it is on the disc.
    pub raw: bool,
    /// The pictures for them, by their numbers.
    pub pictures: BTreeMap<u8, Arc<pictures::Edit>>,
}

/// What the files of songs are called, and where they go.
#[derive(Clone, Copy, Debug)]
pub struct Naming<'a> {
    /// A template of **Rename Files**. Its place does not count, nor whether it moves files or copies
    /// them.
    pub template: &'a Template,
    /// How the files are made. What that comes to can be in their names.
    pub recipe: &'a Recipe,
    /// The folder around those of the template.
    pub folder: &'a Path,
    /// Whether they are in the folder for [new files](incoming) of that one, which is a library
    /// folder.
    pub incoming: bool,
}

impl Debug for Disc {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        self.contents.fmt(formatter)
    }
}

impl Disc {
    /// Look at the disc in a drive, given the folder that [stands for it](tags::is_cd).
    ///
    /// # Errors
    /// Returns why that is not possible, without a full stop.
    pub fn open(folder: &Path) -> Result<Self, String> {
        let place = folder.to_owned();
        let drive = move || Drive::open(&place).map(|drive| Box::new(drive) as Box<dyn Source>);
        Self::new(drive, folder)
    }

    /// Look at the disc in something that is used like a drive. Its texts are those of the songs in
    /// `folder`.
    ///
    /// # Errors
    /// Returns why that is not possible, without a full stop.
    pub fn new(
        drive: impl Fn() -> io::Result<Box<dyn Source>> + Send + Sync + 'static,
        folder: &Path,
    ) -> Result<Self, String> {
        let disc = || -> io::Result<Self> {
            let disc = Self {
                contents: drive()?.contents()?,
                drive: Box::new(drive),
                texts: texts(folder),
                folder: Builder::new().prefix("media-organizer-").tempdir()?,
            };
            for song in disc.songs() {
                fs::write(disc.stand_in(song.number), silent(song.length * FRAMES))?;
            }
            Ok(disc)
        };
        disc().map_err(|error| access_reason(&error))
    }

    /// What the CD says about a song. Most say nothing, but the number is always there.
    #[must_use]
    pub fn texts(&self, number: u8) -> Fields {
        let mut texts = self.texts.get(&number).cloned().unwrap_or_default();
        texts.insert(Field::TrackNumber, vec![number.to_string()]);
        texts
    }

    /// The songs on it.
    pub fn songs(&self) -> impl Iterator<Item = &Track> {
        self.contents.tracks.iter().filter(|track| !track.data)
    }

    /// The folder with the files that stand for the songs.
    #[must_use]
    pub fn folder(&self) -> &Path {
        self.folder.path()
    }

    /// The file that stands for a song. Its name is all that the user sees of it.
    #[must_use]
    pub fn stand_in(&self, number: u8) -> PathBuf {
        self.folder.path().join(format!("Track {number}"))
    }

    /// A song with these tags, as it is going to be in a file that is made like this.
    fn entry(&self, song: &Track, kept: &Kept, recipe: &Recipe) -> Entry {
        let shape = sound(song).shape(recipe.encoding);
        // The others are only known afterwards.
        let bitrate = match recipe.encoding {
            Encoding::Mp3(Mp3 {
                bitrate: Bitrate::Constant(rate),
                ..
            }) => Some(rate.into()),
            _ => None,
        };
        Entry {
            id: FileId(-1),
            root: RootId(-1),
            path: self.stand_in(song.number),
            stamp: None,
            content: Content::Readable(Arc::new(Info {
                format: recipe.target().format(),
                duration_ms: u64::try_from(song.duration().as_millis()).unwrap_or(u64::MAX),
                bitrate_kbps: bitrate,
                sample_rate: shape.rate,
                channels: shape.channels,
                resolution: None,
                size: 0,
                tags: tags::Tags::default(),
                sheet: None,
            })),
            kept: kept.clone(),
            presence: Presence::Found,
            within: None,
        }
    }
}

/// What a CD says about its songs, given the folder that stands for it.
fn texts(folder: &Path) -> BTreeMap<u8, Fields> {
    let mut songs = tags::unlisted_on_cd(folder);
    // What is in the folder of a CD with unlisted songs can be other files.
    if songs.is_empty() {
        let listed = fs::read_dir(folder).into_iter().flatten().flatten();
        songs.extend(listed.map(|song| song.file_name().into()));
    }
    let texts = songs.iter().filter_map(|song| {
        let number = tags::number_on_cd(song)?;
        let data = tags::read(&folder.join(song), &Custom::default()).ok()?;
        Some((number, data.fields))
    });
    texts.collect()
}

/// A FLAC file with so many samples of a CD that has none of them.
fn silent(samples: u32) -> Vec<u8> {
    const BLOCK: u16 = 4096;
    let mut file = b"fLaC".to_vec();
    // The last block, which is of the first kind and has 34 bytes.
    file.extend([0x80, 0, 0, 34]);
    file.extend([BLOCK.to_be_bytes(); 2].as_flattened());
    // How large the smallest and the largest frame is, which is not known.
    file.extend([0; 6]);
    let numbers = u64::from(RATE) << 44
        | u64::from(CHANNELS - 1) << 41
        | u64::from(BITS - 1) << 36
        | u64::from(samples);
    file.extend(numbers.to_be_bytes());
    // The checksum of the sound, which is not known either.
    file.extend([0; 16]);
    file
}

impl Ripping {
    /// Give the file that stands for a song its pictures. It takes them in any case, as the settings are
    /// about other files.
    pub(super) fn prepare(&self, number: u8) -> Result<(), tags::Error> {
        let Some(pictures) = self.pictures.get(&number) else {
            return Ok(());
        };
        let file = self.disc.stand_in(number);
        let data = tags::read(&file, &Custom::default())?;
        let others = Others {
            pictures: Some(pictures),
            ..Others::default()
        };
        let plan = plan_with(&data, &Fields::new(), None, &others)?;
        if plan.writes() {
            Change::new(&data, plan).fill(&file)?;
        }
        Ok(())
    }

    /// Read a song from the disc into a WAV file, which is only there as long as what is returned.
    pub(super) fn read(
        &self,
        number: u8,
        stop: &AtomicBool,
        tell: impl FnMut(Progress),
    ) -> Result<(TempPath, Outcome), Trouble> {
        let to = self.disc.folder.path().join(format!("Track {number}.wav"));
        let reading = Reading {
            contents: &self.disc.contents,
            number,
            to: &to,
            again: self.again,
            raw: self.raw,
        };
        let drive = (self.disc.drive)();
        let drive = drive.map_err(|error| {
            Trouble::Failed(match error.kind() {
                // It was there when the window opened.
                io::ErrorKind::NotFound => tr!(
                    // Translators: In “{file}: {reason}.” The drive is the CD drive.
                    "the drive is no longer connected"
                )
                .to_owned(),
                _ => access_reason(&error),
            })
        })?;
        let outcome = reading.run(&*drive, stop, tell);
        let outcome = outcome.map_err(Trouble::Failed)?;
        let to = TempPath::try_from_path(to).map_err(|error| Trouble::Failed(error.to_string()))?;
        outcome.map(|outcome| (to, outcome)).ok_or(Trouble::Stopped)
    }
}

impl Selection {
    /// Songs of a disc that become files, each with its number and its tags.
    #[must_use]
    pub fn of_disc(
        disc: &Disc,
        songs: &[(u8, Kept)],
        naming: Naming<'_>,
        settings: Settings,
    ) -> Self {
        let limit = longest_name(existing(naming.folder));
        let incoming = naming.incoming.then(|| {
            let [_, albums] = Template::built_in();
            (incoming::name_in(naming.folder), albums)
        });
        let files = songs.iter().filter_map(|(number, kept)| {
            let track = disc.songs().find(|song| song.number == *number)?;
            let entry = disc.entry(track, kept, naming.recipe);
            let title = entry.values(Field::Title, &settings.custom);
            // Most discs say nothing about their songs.
            let untitled = format!("Track {number:02}");
            let (shown, named) = if title.is_empty() {
                let mut named = kept.clone();
                let title = KeptValue {
                    values: vec![untitled.clone()],
                    in_file: Vec::new(),
                };
                named.apply([(Field::Title, Some(title))].into());
                let named = disc.entry(track, &named, naming.recipe);
                (tr!("Track {number}", number), Some(named))
            } else {
                (
                    tr!("{number}. {title}", number, title = title.join(SEPARATOR)),
                    None,
                )
            };
            let tools = (&settings.replacements, &settings.custom);
            let named = named.as_ref().unwrap_or(&entry);
            let (mut folder, new) = names_for(named, naming.template, tools, limit);
            if let Some((incoming, albums)) = &incoming {
                // Without folders, the songs of all new albums would be together.
                if folder.as_os_str().is_empty() {
                    (folder, _) = names_for(named, albums, tools, limit);
                }
                folder = Path::new(incoming).join(folder);
            }
            let new = if new.is_empty() { untitled } else { new };
            Some(Heard {
                song: Song {
                    path: entry.path.clone(),
                    base: disc.folder().to_owned(),
                    in_library: false,
                    entry,
                },
                name: Name {
                    shown,
                    folder,
                    new: new.into(),
                    end: String::new(),
                },
                sound: Ok(sound(track)),
                track: Some(*number),
            })
        });
        let files = files.collect();
        Self { files, settings }
    }
}

/// What a song of a disc sounds like.
fn sound(song: &Track) -> Sound {
    let bytes = song.length * FRAMES * u32::from(BITS / 8) * u32::from(CHANNELS);
    Sound {
        format: Format::Cd,
        is_lossless: true,
        bits: Some(BITS),
        rate: Some(RATE),
        channels: Some(CHANNELS),
        length: song.duration(),
        size: bytes.into(),
        part: None,
    }
}
