//! What a save makes of pictures: those that the user has edited, and those that it moves out of
//! metadata that is to be read and removed.

use std::borrow::Cow;

use super::{Planner, Work};
use crate::tags::{
    InFile, Location, TagKind, Use,
    keys::same_key,
    matroska::Attached,
    pictures::{self, Edit, Encoding, Kind, LIMIT, List, Picture},
};
use crate::{tr_in, tr_mark};

/// Why an edit of pictures cannot be saved.
const KEPT: &str = tr_mark!("The settings leave pictures alone in this kind of metadata now");
const WHOLE: &str =
    tr_mark!("The picture has no other place, and the app cannot change only a part of that tag");
/// Why a picture stays where it is.
const TAKEN: &str = tr_mark!("The file has another picture of this type in its other tag");
const ONLY: &str = tr_mark!("This type of file has no other place for pictures");
const NO_OTHER: &str =
    tr_mark!("No other kind of metadata that can have pictures is on Read and write");
const NO_FIELD: &str = tr_mark!("The settings let no save write a picture of this type elsewhere");
const NO_TYPE: &str = tr_mark!("An APE tag has no place for a picture of this type");
const LINK: &str = tr_mark!("The file has only a link to the picture");
const UNKNOWN: &str = tr_mark!("The app does not know the format of the picture");
const LARGE: &str = tr_mark!("The picture has more than 12 MB");
const UNREADABLE: &str = tr_mark!("The app cannot read this picture");
const NOT_READ: &str = tr_mark!("The app has not read the picture yet. Open the file again");

/// A picture that stays although it is to be read and removed. All of its metadata stays with it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Stuck {
    /// The metadata that has it.
    pub tag: TagKind,
    /// What it is called.
    pub name: String,
    /// Why it has no other place, in English for grouping. Translate it in the issue.
    pub reason: &'static str,
}

impl Planner<'_> {
    /// Change the pictures as an edit says. Returns what the file is to have in each kind of
    /// metadata, where those that still have to move are in their old place.
    ///
    /// # Errors
    /// Returns why a save cannot do that, such as after a change of the settings.
    pub(super) fn edit_pictures(&mut self, edit: &Edit) -> Result<Vec<List>, &'static str> {
        let file = self.file;
        let mut lists = Vec::new();
        for list in &edit.lists {
            if list.location.is_matroska() {
                lists.push(list.clone());
                continue;
            }
            let mut list = list.clone();
            let changes = list.changes();
            let mut works = self.works.iter_mut();
            let work = works.find(|work| work.kind.location() == list.location);
            // Not what the settings say, as it stays if something in it has no other place.
            let stays = self.stays.locations.contains(&list.location);
            let usage = work.as_ref().map_or(Use::Ignore, |work| work.usage);
            let Some(work) = work.filter(|_| usage.writes() || usage == Use::Take) else {
                if changes {
                    return Err(if stays { WHOLE } else { KEPT });
                }
                if usage.removes() {
                    list.after.clear();
                }
                lists.push(list);
                continue;
            };
            let kind = work.kind;
            let usage_of = |picture: &Picture| pictures::usage_in(usage, file, kind, picture);
            let (gone, new) = list.difference();
            let locked = |picture: &&Picture| {
                let usage = usage_of(picture);
                !usage.writes() && usage != Use::Take
            };
            // Only metadata that a save adds to files gets more of them than it had.
            let grows = usage != Use::Write && new.len() > gone.len();
            if grows || gone.iter().chain(&new).any(locked) {
                return Err(KEPT);
            }
            if usage == Use::Take {
                lists.push(list);
                continue;
            }
            if changes {
                if stays {
                    // The edit was for pictures on their way to another tag.
                    list.after =
                        pictures::fit(file.format, list.location, &list.before, list.after)?;
                }
                work.items = Cow::Owned(pictures::replaced(&list, &work.items));
            }
            // Those in fields that a save removes go as well.
            list.after
                .retain(|picture| usage_of(picture) != Use::Remove);
            work.pictures = changes.then(|| list.clone());
            lists.push(list);
        }
        Ok(lists)
    }

    /// Matroska attachments stay when the tags go. Only Pictures can change them.
    pub(super) fn attached_pictures(
        &mut self,
        read: Option<&[(Location, Picture)]>,
        lists: &mut Vec<List>,
    ) -> Result<(), &'static str> {
        let Some(work) = self
            .works
            .iter_mut()
            .find(|work| work.kind.location().is_matroska())
        else {
            return Ok(());
        };
        let location = work.kind.location();
        let usage = pictures::attached_use(self.file, location);
        let mut list = match lists.iter().find(|list| list.location == location) {
            Some(list) if list.changes() => {
                if !usage.writes() || usage == Use::Update && list.after.len() > list.before.len() {
                    return Err(KEPT);
                }
                list.clone()
            }
            _ if usage == Use::Remove => {
                let mut list = listed(self.file, location, read, lists).ok_or(NOT_READ)?;
                list.after.clear();
                list
            }
            _ => return Ok(()),
        };
        if list.changes() {
            self.file
                .tags
                .attached
                .as_deref()
                .unwrap_or(&Attached::default())
                .prepare(&mut list)?;
            work.items = Cow::Owned(pictures::replaced(&list, &work.items));
            work.pictures = Some(list.clone());
            put(lists, list);
        }
        Ok(())
    }

    /// Move the pictures out of metadata that is to be read and removed. `read` has those of the
    /// file, unless they are not read yet, and `lists` what an edit makes of them.
    ///
    /// Returns whether one has no other place. All of its metadata has to stay then, for which this
    /// needs another plan.
    pub(super) fn move_pictures(
        &mut self,
        read: Option<&[(Location, Picture)]>,
        lists: &mut Vec<List>,
    ) -> bool {
        let goes = self.works.iter().enumerate();
        let goes = goes.filter(|(_, work)| {
            work.usage == Use::Take
                && !work.kind.location().is_matroska()
                && pictures::holds(work.kind.location())
        });
        let goes: Vec<_> = goes.map(|(place, _)| place).collect();
        let mut more = false;
        for source in goes {
            if let Err(stay) = self.move_from(source, read, lists) {
                let location = self.works[source].kind.location();
                self.stays.locations.insert(location);
                self.stays.pictures.extend(stay);
                more = true;
            }
        }
        more
    }

    /// The same for one kind of metadata. Nothing changes if there is one that has to stay.
    fn move_from(
        &mut self,
        source: usize,
        read: Option<&[(Location, Picture)]>,
        lists: &mut Vec<List>,
    ) -> Result<(), Vec<Stuck>> {
        let file = self.file;
        let Some((tag, items)) = self.works[source].before else {
            return Ok(());
        };
        let location = tag.location();
        let stuck = |name: &str, reason| Stuck {
            tag,
            name: name.to_owned(),
            reason,
        };
        // Those in fields that a save removes or ignores go with their metadata.
        let moves = |key: &str| pictures::chosen(file, tag, key).reads();
        let Some(mut list) = listed(file, location, read, lists) else {
            let names = pictures::captions(location, items).filter(|(key, _)| moves(key));
            let stay: Vec<_> = names.map(|(_, name)| stuck(name, NOT_READ)).collect();
            return if stay.is_empty() { Ok(()) } else { Err(stay) };
        };
        let image = tr_in!("picture type", "Image");
        let unread = pictures::unread(&list, items);
        let unread = unread.into_iter().filter(|key| moves(key));
        let mut stay: Vec<_> = unread.map(|_| stuck(image, UNREADABLE)).collect();
        let mut target = self.target(location, read, lists);
        for picture in std::mem::take(&mut list.after) {
            if !picture.key(location).is_some_and(moves) {
                continue;
            }
            let added = match &mut target {
                Ok(target) => {
                    let is_described = list.describes(&picture);
                    target.add(file, &self.works[target.work], &picture, is_described)
                }
                Err(reason) => Err(*reason),
            };
            stay.extend(added.err().map(|reason| match location {
                // Such a file does not store the type.
                Location::Mp4 => stuck(image, reason),
                _ => stuck(&picture.name(), reason),
            }));
        }
        if !stay.is_empty() {
            return Err(stay);
        }
        if let Ok(Target { work, was, list }) = target {
            if list.after != was {
                let work = &mut self.works[work];
                let new = List {
                    before: was,
                    ..list.clone()
                };
                work.items = Cow::Owned(pictures::replaced(&new, &work.items));
                work.pictures = Some(list.clone());
            }
            put(lists, list);
        }
        if list.changes() {
            self.works[source].pictures = Some(list.clone());
        }
        put(lists, list);
        Ok(())
    }

    /// The metadata that pictures from this kind move to, or why there is none.
    fn target(
        &self,
        from: Location,
        read: Option<&[(Location, Picture)]>,
        lists: &[List],
    ) -> Result<Target, &'static str> {
        let mut works = self.works.iter();
        let work = works
            .position(|work| work.usage == Use::Write && pictures::holds(work.kind.location()));
        let work = work.ok_or_else(|| {
            let has_place = |other: &Location| {
                *other != from && pictures::holds(*other) && self.file.format.writes(*other)
            };
            if Location::ALL.iter().any(has_place) {
                NO_OTHER
            } else {
                ONLY
            }
        })?;
        let kind = self.works[work].kind;
        let list = listed(self.file, kind.location(), read, lists);
        let mut list = list.ok_or(NOT_READ)?;
        let goes = |picture: &Picture| {
            pictures::usage_in(Use::Write, self.file, kind, picture) == Use::Remove
        };
        list.after.retain(|picture| !goes(picture));
        Ok(Target {
            work,
            was: list.after.clone(),
            list,
        })
    }
}

/// Metadata that gets pictures from another kind.
struct Target {
    /// Its place among those of the plan.
    work: usize,
    /// Its pictures without those.
    was: Vec<Picture>,
    list: List,
}

impl Target {
    /// Add a picture, unless the same one is there already. That one gets its description if the user
    /// has edited it.
    ///
    /// # Errors
    /// Returns why it has no place there.
    fn add(
        &mut self,
        file: InFile<'_>,
        work: &Work<'_>,
        picture: &Picture,
        is_described: bool,
    ) -> Result<(), &'static str> {
        let List {
            location,
            before,
            after,
        } = &mut self.list;
        let same = |a: &Picture, b: &Picture| a.digest() == b.digest() && a.kind == b.kind;
        let twin = after.iter().position(|own| same(own, picture));
        // An edit of the other one counts more. A damaged one must not be all that is left.
        let is_enough =
            |own: &Picture| !own.is_damaged() && (!is_described || !before.contains(own));
        if after.iter().any(|own| same(own, picture) && is_enough(own)) {
            return Ok(());
        }
        let key = picture.key(*location).ok_or(NO_TYPE)?;
        if pictures::usage_in(work.usage, file, work.kind, picture) != Use::Write {
            return Err(NO_FIELD);
        }
        let mut new = after.clone();
        if let Some(twin) = twin {
            new[twin] = if is_described {
                picture.moved()
            } else {
                new[twin].repaired()
            };
            *after = pictures::fit(file.format, *location, before, new)?;
            return Ok(());
        }
        let is_kind = |own: &&Picture| own.kind == picture.kind;
        // Another description does not make it another picture.
        let stays = |own: &Picture| after.iter().any(|other| same(own, other));
        let is_taken = before.iter().filter(is_kind).any(stays);
        // The key of an APE tag tells the type also of one that cannot be read.
        let has_key = || work.items.keys().any(|own| same_key(*location, own, key));
        let is_unread = *location == Location::Ape && !before.iter().any(|own| is_kind(&own));
        if is_taken || is_unread && !after.iter().any(|own| is_kind(&own)) && has_key() {
            return Err(TAKEN);
        }
        if picture.is_link() {
            return Err(LINK);
        }
        if picture.encoding() == Encoding::Unknown {
            return Err(UNKNOWN);
        }
        if picture.size() > LIMIT {
            return Err(LARGE);
        }
        let fronts = new.iter().rposition(|own| own.kind == Kind::FRONT);
        let place = match picture.kind {
            Kind::FRONT => fronts.map_or(0, |last| last + 1),
            _ => new.len(),
        };
        new.insert(place, picture.moved());
        *after = pictures::fit(file.format, *location, before, new)?;
        Ok(())
    }
}

/// The pictures of a kind of metadata with an edit, or `None` if they are not read yet.
fn listed(
    file: InFile<'_>,
    location: Location,
    read: Option<&[(Location, Picture)]>,
    lists: &[List],
) -> Option<List> {
    if let Some(list) = lists.iter().find(|list| list.location == location) {
        return Some(list.clone());
    }
    let has_any = |items| pictures::captions(location, items).next().is_some();
    let own: Vec<_> = match read {
        Some(read) => {
            let own = read.iter().filter(|(own, _)| *own == location);
            own.map(|(_, picture)| picture.clone()).collect()
        }
        None if file
            .tags
            .get(location)
            .is_some_and(|(_, items)| has_any(items)) =>
        {
            return None;
        }
        None => Vec::new(),
    };
    Some(List {
        location,
        before: own.clone(),
        after: own,
    })
}

/// Have this list in place of the one for the same metadata.
fn put(lists: &mut Vec<List>, list: List) {
    lists.retain(|own| own.location != list.location);
    lists.push(list);
}
