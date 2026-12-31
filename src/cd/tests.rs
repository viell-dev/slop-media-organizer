use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, VecDeque},
    env,
    io::{Read, Seek, SeekFrom},
    path::PathBuf,
    time::Instant,
};

use fastrand::Rng;

use super::*;

/// A made-up drive with a made-up disc.
struct Fake {
    contents: Contents,
    sound: Vec<Frame>,
    /// How far beside its place it starts at most after it has moved.
    jitter: i64,
    /// Where it starts the next times instead.
    starts: RefCell<VecDeque<i64>>,
    /// How often a sector is wrong before it is right, each time in another way.
    wrong: RefCell<HashMap<u32, usize>>,
    /// The sectors of which it cannot correct a few frames each time, and makes them up. It always makes
    /// up the same for a frame.
    scratched: Range<u32>,
    /// A sector of which it can never correct the first frame.
    hole: Option<u32>,
    /// Whether it marks what it could not correct.
    marks: bool,
    /// The sectors that it cannot read, and how often it has tried.
    broken: Range<u32>,
    tries: Cell<usize>,
    /// How many of the sectors that it has read last it keeps.
    keeps: usize,
    kept: RefCell<VecDeque<(u32, Sector)>>,
    /// After so many sectors, it has another disc, or none.
    changes: Option<(usize, Option<Contents>)>,
    /// After so many sectors, it loses its place by so many frames.
    slips: Option<(usize, i64)>,
    read: Cell<usize>,
    next: Cell<u32>,
    shift: Cell<i64>,
    random: RefCell<Rng>,
}

/// The sound of a sector, and which of its frames are marked.
type Sector = (Vec<Frame>, Vec<bool>);

fn songs(seconds: &[u32]) -> Contents {
    let mut start = 0;
    let tracks = seconds.iter().zip(1..).map(|(seconds, number)| {
        let length = seconds * SECTORS_IN_A_SECOND;
        let track = Track {
            number,
            start,
            length,
            data: false,
            emphasis: false,
        };
        start += length;
        track
    });
    Contents {
        tracks: tracks.collect(),
    }
}

impl Fake {
    /// A disc whose songs are so many seconds long, and start with silence.
    fn new(seconds: &[u32]) -> Self {
        let contents = songs(seconds);
        let mut random = Rng::with_seed(7);
        let mut sound = Vec::new();
        for track in &contents.tracks {
            let quiet = track.length / 10 * FRAMES;
            sound.extend((0..quiet).map(|_| Frame::default()));
            sound.extend((quiet..track.length * FRAMES).map(|_| random.u32(..).to_le_bytes()));
        }
        Self {
            contents,
            sound,
            jitter: 0,
            starts: RefCell::default(),
            wrong: RefCell::default(),
            scratched: 0..0,
            hole: None,
            marks: false,
            broken: 0..0,
            tries: Cell::default(),
            keeps: 0,
            kept: RefCell::default(),
            changes: None,
            slips: None,
            read: Cell::default(),
            next: Cell::new(u32::MAX),
            shift: Cell::default(),
            random: RefCell::new(random),
        }
    }

    /// The sound on the disc from a sector on, or a few frames beside it. There is silence around it.
    fn at(&self, sector: u32, shift: i64, frames: usize) -> Vec<Frame> {
        let start = i64::from(sector * FRAMES) + shift;
        let frames = (start..).take(frames);
        let frame = |frame| self.sound.get(usize::try_from(frame).ok()?).copied();
        frames
            .map(|place| frame(place).unwrap_or_default())
            .collect()
    }

    /// Read a sector off the disc, and not what the drive has kept.
    fn turn(&self, sector: u32) -> io::Result<Sector> {
        if self.next.replace(sector + 1) != sector && self.jitter > 0 {
            let random = || self.random.borrow_mut().i64(-self.jitter..=self.jitter);
            let next = self.starts.borrow_mut().pop_front();
            self.shift.set(next.unwrap_or_else(random));
        }
        self.read.set(self.read.get() + 1);
        if let Some((after, by)) = self.slips
            && self.read.get() == after
        {
            self.shift.set(self.shift.get() + by);
        }
        if self.broken.contains(&sector) {
            self.tries.set(self.tries.get() + 1);
            return Err(io::Error::other("a scratch"));
        }
        let mut sound = self.at(sector, self.shift.get(), FRAMES as usize);
        if let Some(left) = self.wrong.borrow_mut().get_mut(&sector)
            && *left > 0
        {
            *left -= 1;
            let mut random = self.random.borrow_mut();
            sound[random.usize(..FRAMES as usize)] = random.u32(..).to_le_bytes();
        }
        let is_scratched = self.scratched.contains(&sector);
        let is_made_up = |frame| {
            is_scratched && self.random.borrow_mut().u8(..20) == 0
                || frame == 0 && self.hole == Some(sector)
        };
        let mut marks: Vec<_> = (0..sound.len()).map(is_made_up).collect();
        for (frame, is_made_up) in sound.iter_mut().zip(&marks) {
            if *is_made_up {
                *frame = frame.map(|byte| !byte);
            }
        }
        if !self.marks {
            marks.fill(false);
        }
        Ok((sound, marks))
    }

    /// Read a song and return how that went, with the WAV file.
    fn song(&self, number: u8, again: bool) -> Result<(Outcome, Vec<u8>), End> {
        self.song_or_raw(number, again, false)
    }

    fn song_or_raw(&self, number: u8, again: bool, raw: bool) -> Result<(Outcome, Vec<u8>), End> {
        let reading = Reading {
            contents: &self.contents,
            number,
            to: Path::new(""),
            again,
            raw,
        };
        let mut file = Vec::new();
        let mut told = vec![0.0];
        let mut again_told = None;
        let tell = |progress: Progress| {
            told.push(progress.part);
            again_told = again_told.max(progress.again);
        };
        let outcome = reading.read(self, &mut file, &AtomicBool::new(false), tell)?;
        assert!(told.is_sorted());
        assert_eq!(told.last(), Some(&1.0));
        let is_more = outcome.readings > if again { 2 } else { 1 };
        assert_eq!(again_told, is_more.then_some(outcome.readings));
        Ok((outcome, file))
    }

    /// Read a song, and return by how many frames all of it is shifted.
    #[track_caller]
    fn shifted(&self, number: u8, again: bool) -> (Outcome, i64) {
        let (outcome, file) = self.song(number, again).unwrap();
        let song = self.contents.tracks[usize::from(number) - 1];
        let (sound, rest) = file[44..].as_chunks::<4>();
        assert_eq!(sound.len(), (song.length * FRAMES) as usize);
        assert_eq!(rest, b"");
        let most = self.jitter.max(self.slips.map_or(0, |(_, by)| by.abs()));
        let start = i64::from(song.start * FRAMES);
        // Bytes are much faster to compare in a build for tests.
        let around = vec![Frame::default(); usize::try_from(most).unwrap()];
        let disc = [&around, &self.sound[..], &around].concat();
        let is_at = |shift: &i64| {
            let start = usize::try_from(start + most + shift).unwrap();
            disc[start..][..sound.len()].as_flattened() == sound.as_flattened()
        };
        let shift = (-most..=most).find(is_at);
        (outcome, shift.expect("the song has other sound"))
    }
}

impl Source for Fake {
    fn contents(&self) -> io::Result<Contents> {
        match &self.changes {
            Some((after, contents)) if self.read.get() >= *after => {
                contents.clone().ok_or(io::ErrorKind::NotFound.into())
            }
            _ => Ok(self.contents.clone()),
        }
    }

    fn read(&self, start: u32, sound: &mut [Frame]) -> io::Result<()> {
        self.read_marked(start, sound, &mut vec![false; sound.len()])
    }

    fn read_marked(&self, start: u32, sound: &mut [Frame], marks: &mut [bool]) -> io::Result<()> {
        if self.contents().is_err() {
            return Err(io::ErrorKind::NotFound.into());
        }
        let into = sound.chunks_mut(FRAMES as usize);
        let into = into.zip(marks.chunks_mut(FRAMES as usize));
        for (sector, (sound, marks)) in (start..).zip(into) {
            let mut kept = self.kept.borrow_mut();
            let known = kept.iter().find(|(known, _)| *known == sector);
            let found = known.map_or_else(|| self.turn(sector), |(_, found)| Ok(found.clone()))?;
            sound.copy_from_slice(&found.0);
            marks.copy_from_slice(&found.1);
            if known.is_none() {
                kept.push_back((sector, found));
                if kept.len() > self.keeps {
                    kept.pop_front();
                }
            }
        }
        Ok(())
    }
}

/// How it goes without any trouble.
fn fine(readings: usize) -> Outcome {
    Outcome {
        readings,
        again: readings > 1,
        ..Outcome::default()
    }
}

#[test]
fn a_song_becomes_a_wav_file() {
    let drive = Fake::new(&[2, 3, 1]);
    for (again, readings) in [(false, 1), (true, 2)] {
        assert_eq!(drive.shifted(2, again), (fine(readings), 0));
    }
    let file = tempfile::Builder::new().suffix(".wav").tempfile().unwrap();
    fs::write(file.path(), drive.song(2, false).unwrap().1).unwrap();
    let data = crate::tags::read(file.path(), &crate::tags::Custom::default()).unwrap();
    let sound = &data.properties;
    assert_eq!(sound.duration(), Duration::from_secs(3));
    assert_eq!(sound.sample_rate(), Some(44_100));
    assert_eq!((sound.channels(), sound.bit_depth()), (Some(2), Some(16)));
    assert_eq!(drive.contents.tracks[1].duration(), Duration::from_secs(3));
    let reason = "the disc has no such song";
    assert_eq!(drive.song(4, true), Err(End::from(reason)));
}

/// A long song is read in parts, which have to fit together as well.
#[test]
fn a_drive_can_start_beside_the_place_each_time() {
    for again in [false, true] {
        let mut drive = Fake::new(&[2, 185, 2]);
        drive.jitter = 1000;
        let (outcome, _) = drive.shifted(2, again);
        assert_eq!(outcome, fine(if again { 2 } else { 1 }));
        // There is nothing before the first song and after the last one but silence.
        assert_eq!(drive.shifted(1, again).0.doubtful, []);
        assert_eq!(drive.shifted(3, again).0.doubtful, []);
    }
}

/// The next part starts on the other side of its place than the one before.
#[test]
fn parts_follow_each_other() {
    let mut drive = Fake::new(&[130, 2]);
    drive.jitter = 2000;
    drive.starts = RefCell::new([1800, 1700, -1200, -1100].into());
    assert_eq!(drive.shifted(1, true), (fine(2), 1800));
}

/// At a deep scratch, a drive can go on in another turn of the disc, until it is asked for another place.
#[test]
fn a_part_that_does_not_go_on_from_the_one_before_is_listed() {
    let turn = 18 * i64::from(FRAMES);
    for (again, readings) in [(false, 1), (true, 2)] {
        let mut drive = Fake::new(&[130, 2]);
        drive.jitter = 1;
        let starts = [vec![turn; readings], vec![0; readings]].concat();
        drive.starts = RefCell::new(starts.into());
        let (outcome, _) = drive.song(1, again).unwrap();
        let next = 65 * SECTORS_IN_A_SECOND;
        assert_eq!(outcome.doubtful, [duration(next)..duration(next + 1)]);
        assert_eq!(outcome.readings, readings);
    }
}

/// Those that start too early do not have the last frames of the disc.
#[test]
fn what_is_not_read_is_not_silence() {
    let mut drive = Fake::new(&[3]);
    drive.jitter = 6;
    drive.starts = RefCell::new([0, -6, -6, -6, -6].into());
    let (outcome, shift) = drive.shifted(1, true);
    assert_eq!((outcome.readings, shift), (MOST, 0));
    assert_eq!(outcome.doubtful, [duration(224)..duration(225)]);
}

#[test]
fn a_drive_can_lose_its_place_while_it_reads() {
    // In the first or the second reading, in the silence or later.
    for after in [40, 300, 1200, 4600, 4700, 6000] {
        for by in [-13, 700] {
            let mut drive = Fake::new(&[30, 30]);
            drive.slips = Some((after, by));
            let (outcome, shift) = drive.shifted(1, true);
            assert_eq!(outcome.doubtful, [], "after {after} by {by}");
            assert!([0, by].contains(&shift), "{shift} after {after} by {by}");
        }
    }
}

#[test]
fn what_is_wrong_once_is_read_again() {
    let mut drive = Fake::new(&[3, 5, 70]);
    // It would only repeat the mistakes.
    drive.keeps = 3500;
    let wrong = [225, 300, 301, 450, 599];
    drive.wrong = RefCell::new(wrong.map(|sector| (sector, 1)).into());
    assert_eq!(drive.shifted(2, true), (fine(3), 0));
}

#[test]
fn places_that_are_never_the_same_are_listed() {
    let drive = Fake::new(&[1, 90]);
    let start = SECTORS_IN_A_SECOND;
    let wrong = [750, 751, 800, 6000].map(|sector| (start + sector, usize::MAX));
    drive.wrong.replace(wrong.into());
    let (outcome, _) = drive.song(2, true).unwrap();
    assert_eq!(outcome.readings, MOST);
    let place = |from, to| duration(from)..duration(to);
    assert_eq!(outcome.doubtful, [place(750, 801), place(6000, 6001)]);
    assert_eq!(outcome.doubtful[1].start, Duration::from_secs(80));
    // One reading does not tell.
    assert_eq!(drive.song(2, false).unwrap().0, fine(1));
}

/// A disc with a scratch over 60 sectors of its second song.
fn scratched() -> Fake {
    let mut drive = Fake::new(&[2, 70]);
    drive.scratched = 1000..1060;
    drive.marks = true;
    drive
}

#[test]
fn a_scratch_is_repaired_with_the_marks_of_a_drive() {
    for again in [false, true] {
        let mut drive = scratched();
        let (outcome, _) = drive.shifted(2, again);
        assert_eq!((outcome.again, &outcome.doubtful), (again, &vec![]));
        let least = if again { 3 } else { 2 };
        assert!((least..12).contains(&outcome.readings), "{outcome:?}");

        // Also if it starts beside the place each time.
        drive.jitter = 1500;
        assert_eq!(drive.shifted(2, again).0.doubtful, []);

        // Songs without a scratch are not read more often.
        assert_eq!(drive.shifted(1, again).0, fine(if again { 2 } else { 1 }));
    }
}

/// The drive makes up the same each time, so there could be two readings with the same wrong sound.
#[test]
fn single_frames_do_not_count_without_marks() {
    let mut drive = scratched();
    drive.marks = false;
    let (outcome, _) = drive.song(2, true).unwrap();
    let place = duration(1000 - 150)..duration(1060 - 150);
    let expected = Outcome {
        doubtful: vec![place],
        ..fine(MOST)
    };
    assert_eq!(outcome, expected);
    assert_eq!(drive.song(2, false).unwrap().0, fine(1));
}

#[test]
fn what_is_always_marked_is_listed() {
    for again in [false, true] {
        let mut drive = scratched();
        drive.hole = Some(1040);
        let (outcome, file) = drive.song(2, again).unwrap();
        let place = duration(1040 - 150)..duration(1041 - 150);
        assert_eq!(outcome.doubtful, [place]);
        // It does not go on for long when only that is left.
        let most = MOST_WITH_MARKS - 2;
        assert!(outcome.readings < most, "{} readings", outcome.readings);
        // All else is right, and that frame has what the drive made up for it.
        let frame = (1040 * FRAMES) as usize;
        drive.sound[frame] = drive.sound[frame].map(|byte| !byte);
        assert!(file[44..] == *drive.sound[(150 * FRAMES) as usize..].as_flattened());
    }
}

#[test]
fn what_cannot_be_read_is_silent() {
    for (again, readings) in [(false, 1), (true, 2)] {
        let mut drive = Fake::new(&[1, 4]);
        drive.broken = 200..203;
        let (outcome, file) = drive.song(2, again).unwrap();
        let place = duration(125)..duration(128);
        let lost = vec![place];
        let expected = Outcome {
            lost,
            ..fine(readings)
        };
        assert_eq!(outcome, expected);
        // Once with others, and once alone.
        assert_eq!(drive.tries.get(), readings * 4);
        let first = drive.contents.tracks[1].start * FRAMES;
        drive.sound[(200 * FRAMES) as usize..(203 * FRAMES) as usize].fill(Frame::default());
        let is_same = file[44..] == *drive.sound[first as usize..].as_flattened();
        assert!(is_same);
    }
}

#[test]
fn reading_ends_without_the_disc() {
    for (disc, reason) in [
        (None, "the disc is no longer in the drive"),
        (Some(songs(&[9])), "another disc is in the drive now"),
    ] {
        // While it is read, or before the first part is written.
        for after in [100, 4500] {
            let mut drive = Fake::new(&[2, 140]);
            drive.changes = Some((after, disc.clone()));
            assert_eq!(drive.song(2, false), Err(End::from(reason)));
        }
    }
    let drive = Fake::new(&[2]);
    let reading = Reading {
        contents: &drive.contents,
        number: 1,
        to: Path::new(""),
        again: true,
        raw: false,
    };
    let stop = AtomicBool::new(false);
    let tell = |_| stop.store(true, Ordering::Relaxed);
    let outcome = reading.read(&drive, &mut Vec::new(), &stop, tell);
    assert_eq!(outcome, Err(End::Stopped));
    assert_eq!(drive.read.get(), AT_ONCE as usize);
}

#[test]
fn tracks_with_files_are_no_songs() {
    let table = |tracks: &[_], session| Table {
        tracks: tracks.to_vec(),
        end: 30_000,
        session,
    };
    let lengths = |contents: &Contents| -> Vec<_> {
        let tracks = contents.tracks.iter();
        tracks.map(|track| track.length).collect()
    };
    // The files of a game, and then its songs.
    let mixed = [(1, 0, DATA), (2, 9000, 0), (3, 15_000, 0)];
    let mixed = Contents::from(table(&mixed, None));
    assert_eq!(lengths(&mixed), [9000, 6000, 15_000]);
    assert_eq!(mixed.around(&mixed.tracks[1]), 9000..30_000);
    // The videos to an album are in a session of their own, far behind the last song.
    let more = [(1, 0, 0), (2, 5000, 0), (3, 20_000, DATA)];
    let more = Contents::from(table(&more, Some(20_000)));
    assert_eq!(lengths(&more), [5000, 3600, 10_000]);
    assert_eq!(more.around(&more.tracks[0]), 0..8600);
    assert_ne!(more, mixed);
}

#[test]
fn a_track_says_if_its_treble_is_raised() {
    // Copying can be allowed, and a track with files uses the same bit for something else.
    let tracks = [
        (1, 0),
        (2, EMPHASIS),
        (3, EMPHASIS | 2),
        (4, 2),
        (5, DATA | EMPHASIS),
    ];
    let tracks = tracks.map(|(number, bits)| (number, u32::from(number) * 1000, bits));
    let contents = Contents::from(Table {
        tracks: tracks.to_vec(),
        end: 6000,
        session: None,
    });
    let raised = contents.tracks.iter().filter(|track| track.emphasis);
    assert_eq!(raised.map(|track| track.number).collect::<Vec<_>>(), [2, 3]);
    assert_eq!(contents.songs().count(), 4);
}

#[test]
fn raised_treble_is_turned_down_unless_the_file_is_to_have_it() {
    // The second song is read in several parts.
    let mut fake = Fake::new(&[3, 130, 2]);
    let (_, raised) = fake.song(2, false).unwrap();
    let (_, first) = fake.song(1, false).unwrap();
    fake.contents.tracks[1].emphasis = true;
    let mut wanted = raised.clone();
    Treble::default().turn_down(wanted[44..].as_chunks_mut().0);
    assert!(wanted != raised);
    let (outcome, file) = fake.song(2, true).unwrap();
    assert_eq!((outcome, file == wanted), (fine(2), true));
    let (_, file) = fake.song_or_raw(2, false, true).unwrap();
    assert!(file == raised);
    let (_, file) = fake.song(1, false).unwrap();
    assert!(file == first);

    let mut song = Song::new(&fake, 2).unwrap();
    let mut played = Vec::new();
    song.read_to_end(&mut played).unwrap();
    assert!(played == wanted);
    // From another place on, the sound is the same after a moment.
    let place = 44 + 1_000_000 * 4;
    let mut part = vec![0; 400_000];
    song.seek(SeekFrom::Start(place as u64)).unwrap();
    song.read_exact(&mut part).unwrap();
    assert!(part[400..] == wanted[place..][400..part.len()]);
}

/// A live recording has no pause between two songs, and none is to be heard there.
#[test]
fn raised_treble_is_turned_down_as_if_the_songs_were_one() {
    let mut fake = Fake::new(&[3, 5, 2]);
    // No song starts with silence.
    fake.sound.iter_mut().zip(0_u32..).for_each(|(frame, at)| {
        *frame = at.wrapping_mul(0x9e37_79b9).to_le_bytes();
    });
    for track in &mut fake.contents.tracks[..2] {
        track.emphasis = true;
    }
    let mut wanted = fake.sound.clone();
    let third = (8 * SECTORS_IN_A_SECOND * FRAMES) as usize;
    Treble::default().turn_down(&mut wanted[..third]);
    let wanted = wanted.as_flattened();
    let mut place = 0;
    for number in 1..=3 {
        let (_, file) = fake.song(number, false).unwrap();
        let end = place + file.len() - 44;
        assert!(
            file[44..] == wanted[place..end],
            "the file of song {number}"
        );
        let mut song = Song::new(&fake, number).unwrap();
        let mut played = Vec::new();
        song.read_to_end(&mut played).unwrap();
        assert!(played == file, "playing song {number}");
        // It sounds the same after a jump.
        song.seek(SeekFrom::Start(44 + 300_000)).unwrap();
        let mut part = vec![0; 50_000];
        song.read_exact(&mut part).unwrap();
        assert!(part == file[44 + 300_000..][..part.len()]);
        place = end;
    }
}

/// Give everything that is asked of a drive to one that others look at as well.
impl Source for &Fake {
    fn contents(&self) -> io::Result<Contents> {
        Fake::contents(self)
    }

    fn read(&self, start: u32, sound: &mut [Frame]) -> io::Result<()> {
        Fake::read(self, start, sound)
    }

    fn read_marked(&self, start: u32, sound: &mut [Frame], marks: &mut [bool]) -> io::Result<()> {
        Fake::read_marked(self, start, sound, marks)
    }
}

#[test]
fn a_song_can_be_read_from_any_place_on() {
    let fake = Fake::new(&[3, 5, 2]);
    let (_, file) = fake.song(2, false).unwrap();
    let mut song = Song::new(&fake, 2).unwrap();
    assert_eq!(song.size(), file.len() as u64);
    let mut whole = Vec::new();
    song.read_to_end(&mut whole).unwrap();
    assert!(whole == file);
    let mut random = Rng::with_seed(3);
    for _ in 0..50 {
        let place = random.usize(..file.len());
        let mut part = vec![0; random.usize(1..200_000)];
        assert_eq!(
            song.seek(SeekFrom::Start(place as u64)).unwrap(),
            place as u64
        );
        let wanted = &file[place..file.len().min(place + part.len())];
        song.read_exact(&mut part[..wanted.len()]).unwrap();
        assert!(
            part[..wanted.len()] == *wanted,
            "{} bytes from {place}",
            wanted.len()
        );
    }
    assert_eq!(song.seek(SeekFrom::End(0)).unwrap(), file.len() as u64);
    assert_eq!(song.read(&mut [0]).unwrap(), 0);
    assert_eq!(song.seek(SeekFrom::Start(u64::MAX)).unwrap(), u64::MAX);
    assert_eq!(song.read(&mut [0]).unwrap(), 0);
    for number in [0, 4] {
        assert!(Song::new(&fake, number).is_err(), "{number}");
    }
}

#[test]
fn a_song_is_silent_where_the_disc_is_scratched() {
    let mut fake = Fake::new(&[5, 5]);
    let (_, good) = fake.song(1, false).unwrap();
    let broken = 200;
    fake.broken = broken..broken + 1;
    let mut read = Vec::new();
    Song::new(&fake, 1).unwrap().read_to_end(&mut read).unwrap();
    let place = |sector: u32| (sector * FRAMES * 4) as usize;
    let silent = place(broken / AT_ONCE * AT_ONCE)..place((broken / AT_ONCE + 1) * AT_ONCE);
    let (header, sound) = read.split_at(44);
    assert_eq!(*header, good[..44]);
    assert!(sound[..silent.start] == good[44..44 + silent.start]);
    assert!(sound[silent.clone()].iter().all(|byte| *byte == 0));
    assert!(sound[silent.end..] == good[44 + silent.end..]);

    // If that is so right at the start, there is something else the matter.
    fake.broken = 0..1;
    assert!(Song::new(&fake, 1).is_err());
    assert!(Song::new(&fake, 2).is_ok());
}

#[test]
fn a_song_ends_with_its_disc() {
    for next in [None, Some(songs(&[4, 6]))] {
        let mut fake = Fake::new(&[5, 5]);
        fake.changes = Some((100, next));
        fake.broken = 100..u32::MAX;
        let mut read = Vec::new();
        let result = Song::new(&fake, 1).unwrap().read_to_end(&mut read);
        assert!(result.is_err());
        assert!(read.len() < 44 + (100 + AT_ONCE as usize) * FRAMES as usize * 4);
    }
}

/// The drive reads the other disc without a word.
#[test]
fn a_song_ends_if_another_disc_came_during_a_pause() {
    for (next, ends) in [(songs(&[4, 6]), true), (songs(&[5, 5]), false)] {
        let mut fake = Fake::new(&[5, 5]);
        fake.changes = Some((1, Some(next)));
        // The first question of what is on the disc comes before that.
        let mut song = Song::new(&fake, 1).unwrap();
        song.read_exact(&mut vec![0; 100_000]).unwrap();
        song.read -= Duration::from_secs(3);
        assert_eq!(song.read_to_end(&mut Vec::new()).is_err(), ends);
    }
}

/// A drive whose marks are not asked for.
struct WithoutMarks(Drive);

impl Source for WithoutMarks {
    fn contents(&self) -> io::Result<Contents> {
        self.0.contents()
    }

    fn read(&self, start: u32, sound: &mut [Frame]) -> io::Result<()> {
        self.0.read(start, sound)
    }
}

/// Read all songs of a CD that is in a drive, given by `CD`, into the folder `CD_SONGS`, or only the one
/// with the number `CD_SONG`. With `CD_WITHOUT_MARKS`, the drive is not asked for its marks.
#[test]
#[ignore = "it needs a drive with a music CD"]
fn the_cd_in_a_drive_is_read() {
    let path = |name| PathBuf::from(env::var_os(name).expect(name));
    let drive = Drive::open(&path("CD")).unwrap();
    let contents = drive.contents().unwrap();
    println!("{contents:?}");
    let source: Box<dyn Source> = match env::var_os("CD_WITHOUT_MARKS") {
        Some(_) => Box::new(WithoutMarks(drive)),
        None => Box::new(drive),
    };
    let only = env::var("CD_SONG").map(|number| number.parse::<u8>().unwrap());
    for song in contents.songs() {
        if only.as_ref().is_ok_and(|only| *only != song.number) {
            continue;
        }
        for again in [false, true] {
            let name = format!("{}-{again}.wav", song.number);
            let reading = Reading {
                contents: &contents,
                number: song.number,
                to: &path("CD_SONGS").join(name),
                again,
                raw: false,
            };
            let start = Instant::now();
            let outcome = reading.run(&*source, &AtomicBool::new(false), |_| ());
            let length = song.duration().as_secs_f64();
            let speed = length / start.elapsed().as_secs_f64();
            println!("{} ({length} s) at {speed:.1}x: {outcome:?}", song.number);
        }
    }
}
