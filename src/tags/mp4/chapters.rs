//! Nero chapters and `QuickTime` text tracks in M4A. Some encoders write both.

use std::{
    fs::File,
    io::{self, BufReader},
    path::Path,
    sync::Arc,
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
        chapters::{Binary, Kind, Write, nero},
    },
    tags::{Error, Result},
};

struct Lists {
    movie: Movie,
    nero: Option<(Atom, Atom, Vec<u8>)>,
    text: Option<Text>,
}

impl Lists {
    fn read(file: &File, movie: Option<Movie>) -> io::Result<Self> {
        let mut reader = BufReader::new(file);
        let movie = match movie {
            Some(movie) => movie,
            None => Movie::read(&mut reader)?.ok_or_else(invalid)?,
        };
        let mut nero = None;
        let unique = |atoms: &[Atom], name| {
            let mut matching = atoms.iter().filter(|atom| atom.name == name);
            let first = matching.next().copied();
            matching
                .next()
                .is_none()
                .then_some(first)
                .ok_or_else(invalid)
        };
        if let Some(user) = unique(&movie.atoms, *b"udta")?
            && let Some(atom) = unique(&user.children(&mut reader)?, *b"chpl")?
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
                replaceable: self.can_replace(),
                songs,
            });
        }
        Some(Binary {
            kind: Kind::QuickTime,
            replaceable: false,
            songs: self.text.as_ref()?.songs.clone(),
        })
    }

    fn can_replace(&self) -> bool {
        self.movie.ordinary() && self.movie.tracks.iter().all(|t| t.chapters.is_empty())
    }

    fn replace(&self, file: &File, list: Option<&[u8]>) -> io::Result<()> {
        if !self.can_replace() {
            return Err(invalid());
        }
        let atom = |kind: &[u8; 4], bytes: &[u8]| -> io::Result<Vec<u8>> {
            let size = u32::try_from(bytes.len() + 8).map_err(|_| invalid())?;
            Ok([&size.to_be_bytes()[..], kind, bytes].concat())
        };
        let moov = self.movie.moov;
        let mut bytes = list
            .map(|data| atom(b"chpl", data))
            .transpose()?
            .unwrap_or_default();
        let mut parents = vec![moov];
        let range = if let Some((user, old, data)) = &self.nero {
            nero::read(data).ok_or_else(invalid)?;
            parents.push(*user);
            old.start..old.end
        } else if let Some(user) = one(&self.movie.atoms, *b"udta") {
            parents.push(user);
            user.data..user.data
        } else {
            bytes = atom(b"udta", &bytes)?;
            let at = one(&self.movie.atoms, *b"mvhd").ok_or_else(invalid)?.end;
            at..at
        };
        self.movie.write(
            file,
            vec![Edit {
                range,
                bytes,
                parents,
                samples: Vec::new(),
            }],
        )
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
                samples: Vec::new(),
            });
        }
        if let Some(text) = &self.text {
            changes.extend(text.changes(&self.movie, file, edits)?);
        }
        self.movie.write(file, changes)
    }
}

#[derive(Default)]
pub(in crate::tags) struct Chapters {
    pub list: Option<Arc<Binary>>,
    pub blocked: bool,
}

pub(in crate::tags) fn read(file: &File, movie: Option<Movie>) -> io::Result<Chapters> {
    match Lists::read(file, movie) {
        Ok(lists) => {
            let list = lists.list().map(Arc::new);
            // A conflicting pair of lists is not an empty place for a new one.
            let blocked = !lists.movie.ordinary()
                || list.is_none() && (lists.nero.is_some() || !lists.can_replace());
            Ok(Chapters { list, blocked })
        }
        Err(error) if error.kind() == io::ErrorKind::InvalidData => Ok(Chapters {
            list: None,
            blocked: true,
        }),
        Err(error) => Err(error),
    }
}

pub(in crate::tags) fn write(path: &Path, write: &Write) -> Result<()> {
    let file = File::options().read(true).write(true).open(path)?;
    Lists::read(&file, None)
        .and_then(|lists| match write {
            Write::Edit(edits) => lists.edit(&file, edits),
            Write::Nero(list) => lists.replace(&file, list.as_deref()),
            _ => Err(invalid()),
        })
        .map_err(|error| {
            if error.kind() == io::ErrorKind::InvalidData {
                Error::Write("The app cannot safely move the chapters in this MP4 file".into())
            } else {
                error.into()
            }
        })
}
