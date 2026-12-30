//! The people who worked on songs, from all tags for them.

use super::{Column, Records, values};
use crate::{
    grid::{CellId, Grid, RecordId},
    tags::{self, Custom, Field, NativeKey},
    tr,
};

/// The tags for people that every user has, in the order in which the credits show them. **Artist** and
/// **Album artist** have a dialog of their own.
const ROLES: [Field; 12] = [
    Field::Composer,
    Field::Lyricist,
    Field::Writer,
    Field::Arranger,
    Field::Conductor,
    Field::Ensemble,
    Field::Performer,
    Field::Producer,
    Field::Engineer,
    Field::Mixer,
    Field::DjMixer,
    Field::Remixer,
];

/// What someone did, which is a tag.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Role {
    /// The tag.
    pub tag: Field,
    /// What the tag is called.
    pub name: String,
    /// Whether the tag can say what someone plays.
    pub has_instrument: bool,
}

/// Someone with one role.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Person {
    /// The tag of the [role](Role::tag).
    pub role: Field,
    /// The name alone.
    pub name: String,
    /// What the person plays, or nothing.
    pub instrument: String,
}

/// A person in the list of the user.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Row {
    /// Which of the [people](Credits::people) it was at first, or `None` for a new one.
    pub was: Option<usize>,
    /// Who it is now.
    pub person: Person,
}

/// The people of one or more songs.
#[derive(Clone, Debug)]
pub struct Credits {
    songs: Vec<RecordId>,
    parts: Vec<Part>,
    people: Vec<Person>,
}

/// One role in all of the songs.
#[derive(Clone, Debug)]
struct Part {
    role: Role,
    /// The texts of each song, or `None` where the tag cannot be edited.
    texts: Vec<Option<Vec<String>>>,
    /// Those that all songs which can have the role share, as often as each of them has them.
    shared: Vec<String>,
}

impl Person {
    fn new(role: &Role, text: &str) -> Self {
        let (name, instrument) = if role.has_instrument {
            tags::musician(text)
        } else {
            (text, "")
        };
        Self {
            role: role.tag,
            name: name.to_owned(),
            instrument: instrument.to_owned(),
        }
    }

    /// How a tag has the person.
    fn text(&self, role: &Role) -> String {
        if role.has_instrument {
            tags::musician_text(&self.name, &self.instrument)
        } else {
            self.name.clone()
        }
    }
}

impl Part {
    fn new(grid: &Grid, songs: &[RecordId], role: Role) -> Option<Self> {
        let columns = grid.source::<Records>()?.columns();
        let field = columns.field(Column::Tag(role.tag))?;
        let songs = songs.iter();
        let texts = songs.map(|&record| texts(grid, CellId { record, field }));
        let texts: Vec<_> = texts.collect();
        let mut known = texts.iter().flatten();
        let mut shared = known.next()?.clone();
        for texts in known {
            let mut texts: Vec<_> = texts.iter().collect();
            shared.retain(|text| {
                let at = texts.iter().position(|other| *other == text);
                at.map(|at| texts.swap_remove(at)).is_some()
            });
        }
        Some(Self {
            role,
            texts,
            shared,
        })
    }
}

impl Credits {
    /// The people of these songs, or why there are none to edit.
    ///
    /// # Errors
    ///
    /// Returns the reason if the tags of no song are known, or none has a tag for people.
    pub fn new(grid: &Grid, songs: &[RecordId]) -> Result<Self, &'static str> {
        let unknown = tr!("The tags are not read yet, or cannot be read");
        let records = grid.source::<Records>().ok_or(unknown)?;
        let songs = songs.iter().copied();
        let songs: Vec<_> = songs.filter(|song| records.known(*song).is_ok()).collect();
        if songs.is_empty() {
            return Err(unknown);
        }
        let roles = roles(records.columns().custom()).into_iter();
        let parts = roles.filter_map(|role| Part::new(grid, &songs, role));
        let parts: Vec<_> = parts.collect();
        if parts.is_empty() {
            return Err(tr!("There is no place for people in these files"));
        }
        let people = parts.iter().flat_map(|part| {
            let shared = part.shared.iter();
            shared.map(|text| Person::new(&part.role, text))
        });
        let people = people.collect();
        Ok(Self {
            songs,
            parts,
            people,
        })
    }

    /// The roles that people can have in at least one of the songs.
    pub fn roles(&self) -> impl ExactSizeIterator<Item = &Role> {
        self.parts.iter().map(|part| &part.role)
    }

    /// The people that all songs have, by role.
    #[must_use]
    pub fn people(&self) -> &[Person] {
        &self.people
    }

    /// The number of songs whose tags are known.
    #[must_use]
    pub fn songs(&self) -> usize {
        self.songs.len()
    }

    /// The number of songs that have more people than all of them share.
    #[must_use]
    pub fn with_others(&self) -> usize {
        let has_others = |song: &usize| {
            let mut parts = self.parts.iter();
            parts.any(|part| {
                let texts = part.texts[*song].as_ref();
                texts.is_some_and(|texts| texts.len() > part.shared.len())
            })
        };
        (0..self.songs.len()).filter(has_others).count()
    }

    /// The number of songs in which the tag of a role cannot be edited.
    #[must_use]
    pub fn without(&self, role: Field) -> usize {
        let mut parts = self.parts.iter();
        let part = parts.find(|part| part.role.tag == role);
        part.map_or(0, |part| {
            part.texts.iter().filter(|texts| texts.is_none()).count()
        })
    }

    /// Give the songs the people of this list in place of those that they all had, as one step to
    /// undo. The other people of each song stay. What the first song gets also goes into the cells
    /// `alike`, each of which takes the people of its own column. Returned is the number of cells that
    /// changed.
    pub fn apply(&self, grid: &mut Grid, rows: &[Row], alike: &[CellId]) -> usize {
        let Some(records) = grid.source::<Records>() else {
            return 0;
        };
        let mut lists = Vec::new();
        for Part {
            role,
            texts,
            shared,
        } in &self.parts
        {
            let Some(field) = records.columns().field(Column::Tag(role.tag)) else {
                continue;
            };
            let of_role = |person: &Person| person.role == role.tag;
            let first = self.people.iter().position(of_role).unwrap_or_default();
            // Someone with another role now is new in that one.
            let rows = rows.iter().filter(|row| of_role(&row.person)).map(|row| {
                let was = row.was.filter(|was| of_role(&self.people[*was]));
                (was.map(|was| was - first), row.person.text(role))
            });
            let rows: Vec<_> = rows.collect();
            for (index, (&record, before)) in self.songs.iter().zip(texts).enumerate() {
                let Some(before) = before else {
                    continue;
                };
                let after = merged(before, shared, &rows);
                if after == *before {
                    continue;
                }
                let own = CellId { record, field };
                let alike = alike.iter().copied();
                let alike = alike.filter(|cell| index == 0 && cell.field == field && *cell != own);
                lists.push(([own].into_iter().chain(alike).collect::<Vec<_>>(), after));
            }
        }
        grid.in_one_step(|grid| {
            let lists = lists.iter();
            lists
                .map(|(cells, texts)| values::apply(grid, cells, texts))
                .sum()
        })
    }
}

/// Whether a tag is a role that people can have. A custom tag is one if its field in ID3 is a role in
/// the list of all people, or the list of musicians.
#[must_use]
pub fn is_role(custom: &Custom, tag: Field) -> bool {
    let is_own = |key: &NativeKey| key.is_role() || key.is_musicians();
    ROLES.contains(&tag) || (matches!(tag, Field::Custom(_)) && in_id3(custom, tag, is_own))
}

/// Whether a tag is read from an ID3 field for which this is true.
fn in_id3(custom: &Custom, tag: Field, test: impl Fn(&NativeKey) -> bool) -> bool {
    let mut keys = custom.keys(tag);
    keys.any(|key| key.usage.reads() && test(key))
}

/// The tags for people that the user has not hidden.
fn roles(custom: &Custom) -> Vec<Role> {
    let own = custom.columns().filter(|tag| !ROLES.contains(tag));
    let own = own.filter(|tag| is_role(custom, *tag));
    let shown = ROLES.into_iter().filter(|tag| !custom.hidden(*tag));
    let roles = shown.chain(own).map(|tag| Role {
        tag,
        name: custom.display_name(tag).to_owned(),
        has_instrument: tag == Field::Performer || in_id3(custom, tag, NativeKey::is_musicians),
    });
    roles.collect()
}

/// The texts of a cell, with one for each person.
fn texts(grid: &Grid, cell: CellId) -> Option<Vec<String>> {
    let values = values::current(grid, cell)?;
    if values.iter().any(|value| value.contains('\0')) {
        return None;
    }
    Some(match &values[..] {
        // A file that can only hold one text has all of them in it.
        [text] if grid.values_edit(cell).is_none() => tags::musicians_in(text),
        _ => values,
    })
}

/// The texts of one song, in which the people that all songs share are now those of `rows`. Each of
/// these has its former place in `shared`, or `None` if it is new.
///
/// The others stay where they are, and the shared ones only change places if the user has moved them.
/// Someone new comes after the row before, and nobody comes twice.
fn merged(own: &[String], shared: &[String], rows: &[(Option<usize>, String)]) -> Vec<String> {
    let mut free: Vec<_> = shared.iter().map(Some).collect();
    let places = own.iter().map(|text| {
        let at = free.iter().position(|shared| *shared == Some(text));
        if let Some(at) = at {
            free[at] = None;
        }
        (at, text)
    });
    let mut list: Vec<_> = places.collect();
    let is_other = |text: &String| {
        list.iter()
            .any(|(at, other)| at.is_none() && *other == text)
    };
    let rows: Vec<_> = rows
        .iter()
        .filter(|(was, text)| was.is_some_and(|was| shared[was] == *text) || !is_other(text))
        .collect();
    let stays = |place| rows.iter().any(|(was, _)| *was == place);
    list.retain(|(at, _)| at.is_none() || stays(*at));
    let kept = rows.iter().filter_map(|(was, _)| *was);
    if !kept.clone().is_sorted() {
        let slots = list.iter_mut().filter(|(at, _)| at.is_some());
        for (slot, was) in slots.zip(kept.clone()) {
            slot.0 = Some(was);
        }
    }
    let place = |list: &[(Option<usize>, _)], was| list.iter().position(|(at, _)| *at == Some(was));
    let mut next = kept.clone().next().and_then(|was| place(&list, was));
    for (was, text) in &rows {
        let at = was.and_then(|was| place(&list, was));
        let at = if let Some(at) = at {
            list[at].1 = text;
            at
        } else {
            let at = next.unwrap_or(list.len());
            list.insert(at, (None, text));
            at
        };
        next = Some(at + 1);
    }
    list.into_iter().map(|(_, text)| text.clone()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The names of a song after the user has made `rows` of the shared ones. A row is a new name, or
    /// the place of a shared one, with a name behind it if that has changed.
    #[track_caller]
    fn assert_merged(own: &str, shared: &str, rows: &str, expected: &str) {
        let names =
            |text: &str| -> Vec<String> { text.split_whitespace().map(str::to_owned).collect() };
        let shared = names(shared);
        let rows = rows.split_whitespace().map(|row| {
            let (was, name) = row.split_once('=').unwrap_or((row, ""));
            match was.parse::<usize>() {
                Ok(was) if name.is_empty() => (Some(was), shared[was].clone()),
                Ok(was) => (Some(was), name.to_owned()),
                Err(_) => (None, row.to_owned()),
            }
        });
        let rows: Vec<_> = rows.collect();
        assert_eq!(merged(&names(own), &shared, &rows), names(expected));
    }

    #[test]
    fn a_song_alone_gets_the_rows() {
        for (rows, expected) in [
            ("0 1 2", "A B C"),
            ("2 0 1", "C A B"),
            ("0 New 1=Bea 2", "A New Bea C"),
            ("New 2 More 1", "New C More B"),
            ("1", "B"),
            ("New", "New"),
            ("", ""),
        ] {
            assert_merged("A B C", "A B C", rows, expected);
        }
        assert_merged("", "", "New More", "New More");
        assert_merged("A B A", "A B A", "2 0 New", "A A New");
    }

    #[test]
    fn other_people_stay_where_they_are() {
        for (rows, expected) in [
            ("0 1", "x B y A z"),
            // Each one is changed where this song has it.
            ("0=Ann 1", "x B y Ann z"),
            ("0", "x y A z"),
            ("1", "x B y z"),
            ("", "x y z"),
            ("1 0", "x B y A z"),
            ("0 1 New", "x B New y A z"),
            ("New 0 1", "x B y New A z"),
        ] {
            assert_merged("x B y A z", "A B", rows, expected);
        }
        assert_merged("A x B", "A B", "1 0", "B x A");
        assert_merged("x y", "", "New More", "x y New More");
    }

    #[test]
    fn nobody_is_added_twice() {
        assert_merged("A x", "A", "0 x", "A x");
        assert_merged("A x B", "A B", "0=x New 1", "x New B");
        assert_merged("A A", "A", "0", "A A");
    }
}
