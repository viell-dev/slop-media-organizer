//! Nero chapters and `QuickTime` text tracks in M4A. Some encoders write both.

use std::{
    fs::File,
    io::{self, BufReader},
    path::Path,
};

use super::{
    Atom, Movie,
    atoms::{invalid, one},
    quicktime::Text,
    rewrite::Edit,
};
use crate::{
    subtracks::{
        SongEdits,
        chapters::{Binary, Kind, nero},
    },
    tags::{Error, Result},
};

struct Lists {
    movie: Movie,
    nero: Option<(Atom, Atom, Vec<u8>)>,
    text: Option<Text>,
}

impl Lists {
    fn read(file: &File) -> io::Result<Self> {
        let mut reader = BufReader::new(file);
        let movie = Movie::read(&mut reader)?.ok_or_else(invalid)?;
        let mut nero = None;
        if let Some(user) = one(&movie.atoms, *b"udta")
            && let Some(atom) = one(&user.children(&mut reader)?, *b"chpl")
        {
            nero = Some((user, atom, atom.bytes(&mut reader, 1 << 20)?));
        }
        for id in movie.tracks.iter().flat_map(|t| &t.chapters) {
            let mut matching = movie.tracks.iter().filter(|t| t.number == Some(*id));
            let track = matching.next().ok_or_else(invalid)?;
            if matching.next().is_some() || !matches!(track.kind.as_ref(), Some(b"text" | b"vide"))
            {
                return Err(invalid());
            }
        }
        let mut tracks = movie
            .tracks
            .iter()
            .filter(|t| movie.chapter(t) && t.kind == Some(*b"text"));
        let text = tracks
            .next()
            .map(|t| Text::read(&movie, &mut reader, t))
            .transpose()?;
        if tracks.next().is_some() {
            return Err(invalid());
        }
        Ok(Self { movie, nero, text })
    }

    fn list(&self) -> Option<Binary> {
        if let Some((_, _, bytes)) = &self.nero {
            let songs = nero::read(bytes)?;
            if let Some(text) = &self.text {
                // Both lists must describe the same songs before we can edit them together.
                let pairs = songs.songs.iter().zip(&text.songs.songs);
                if songs.songs.len() != text.songs.songs.len()
                    || !pairs.into_iter().all(|(a, b)| {
                        a.start.time().abs_diff(b.start.time())
                            <= std::time::Duration::from_millis(1)
                            && a.values == b.values
                    })
                {
                    return None;
                }
            }
            return Some(Binary {
                kind: Kind::Nero,
                songs,
            });
        }
        Some(Binary {
            kind: Kind::QuickTime,
            songs: self.text.as_ref()?.songs.clone(),
        })
    }

    fn edit(&self, file: &File, edits: &SongEdits) -> io::Result<()> {
        self.list().ok_or_else(invalid)?;
        let mut changes = Vec::new();
        if let Some((user, atom, bytes)) = &self.nero {
            let bytes = nero::edit(bytes, edits).ok_or_else(invalid)?;
            changes.push(Edit {
                parents: vec![self.movie.moov, *user, *atom],
                range: atom.content(),
                bytes,
            });
        }
        if let Some(text) = &self.text {
            changes.extend(text.changes(&self.movie, file, edits)?);
        }
        self.movie.write(file, changes)
    }
}

pub(in crate::tags) fn read(file: &File) -> Option<Binary> {
    Lists::read(file).ok()?.list()
}

pub(in crate::tags) fn edit(path: &Path, edits: &SongEdits) -> Result<()> {
    let file = File::options().read(true).write(true).open(path)?;
    Lists::read(&file)
        .and_then(|lists| lists.edit(&file, edits))
        .map_err(|error| {
            if error.kind() == io::ErrorKind::InvalidData {
                Error::Write("The app cannot safely move the chapters in this MP4 file".into())
            } else {
                error.into()
            }
        })
}
