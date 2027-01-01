//! Planning a save that gives a recording another list of its songs.

use std::{ffi::OsStr, iter};

use crate::{
    subtracks::{
        self, Around, Arranged, Beside, Gone, KeptSong, KeptSongs, Listed, NewList, SheetChange,
        Source, Taken, kept_in_new,
    },
    tags::{self, Error, Field, Fields, Found, Kept, Metadata, Plan, Use, pictures},
    tr_mark, translation,
};

const NOT_TAKEN: &str = tr_mark!(
    "The settings do not let a save write or remove the subtracks in the tags of \
     this file"
);

/// What a save of a [`NewList`] is to do.
pub(crate) struct ListPlan {
    pub arranged: Arranged,
    /// What becomes of the file, if its tags change.
    pub tags: Option<Plan>,
    pub kept: KeptSongs,
    /// The lists that move, as the settings say so.
    pub taken: Vec<Taken>,
    /// Those in the tags that go, which these are among.
    pub gone: Vec<Gone>,
}

/// What a save of a [`NewList`] does to the other lists in the tags of its file.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Effects {
    /// Those that go, as the settings say so.
    pub removed: Vec<Source>,
    /// What nothing else has of these, each as a line for the user.
    pub lost: Vec<String>,
    /// Fields that stay as they are because they have no room for these songs.
    pub no_room: Vec<Box<str>>,
}

impl Effects {
    /// Find that out as a save does, with the arguments of `plan_list`. There are none if the save
    /// would be refused.
    #[must_use]
    pub fn of(
        file: (&OsStr, &Metadata, Option<&Beside>),
        lists: (&[Listed], &NewList),
        kept: Option<&Kept>,
    ) -> Self {
        let goes = |usage| matches!(usage, Use::Take | Use::Remove);
        let mut known = subtracks::all_keys(file.1.in_file());
        if !known.any(|list| goes(list.usage) || matches!(list.source, Source::Helium(_))) {
            return Self::default();
        }
        let Ok(plan) = plan_list(file, lists, (&Fields::new(), None), kept) else {
            return Self::default();
        };
        let gone = plan.gone.into_iter().filter(|gone| goes(gone.usage));
        let (removed, lost): (_, Vec<_>) = gone.map(|gone| (gone.source, gone.lost)).unzip();
        Self {
            removed,
            lost: lost.concat(),
            no_room: plan.arranged.no_room,
        }
    }
}

/// Plan to give a recording called `name` this list of songs in place of those that it had `before`,
/// together with the edits of its own tags and pictures, or say why there cannot be one. `kept` is
/// what the library has for the file.
pub(crate) fn plan_list(
    (name, data, beside): (&OsStr, &Metadata, Option<&Beside>),
    (before, new): (&[Listed], &NewList),
    (edits, pictures): (&Fields, Option<&pictures::Edit>),
    kept: Option<&Kept>,
) -> Result<ListPlan, String> {
    let known = kept.map_or(&[][..], Kept::songs);
    let length = data.properties.duration();
    let file = shown(data, kept, edits);
    let (mut new, typed) = (new.clone(), &new.edits);
    let taken = if new.songs.len() > 1 {
        subtracks::take(
            (data.in_file(), &file),
            (beside, length),
            (&new.songs, &mut new.edits),
            known,
        )
    } else {
        Vec::new()
    };
    let arranged =
        subtracks::arrange(data, (name, &file), beside, &new, known).map_err(translation::find)?;
    let lists = arranged.tags.iter();
    let lists: Vec<_> = lists.map(|(key, text)| (key, text.as_deref())).collect();
    let others = tags::Others {
        songs: &lists,
        chapters: arranged.chapters.as_ref(),
        pictures,
        items: &[],
    };
    let changes = !lists.is_empty() || others.chapters.is_some();
    let changes = changes || !edits.is_empty() || pictures.is_some();
    let mut tags = changes
        .then(|| tags::plan_with(data, edits, kept, &others))
        .transpose()
        .map_err(|error| error.describe(&data.custom))?;

    let written = tags.as_ref().and_then(Plan::tags).unwrap_or(&data.tags);
    let written = tags::InFile {
        tags: written,
        ..data.in_file()
    };
    let sheet = arranged.sheet.as_ref();
    let sheet = sheet.map_or_else(|| beside?.text.as_deref(), SheetChange::text);
    let sheet = sheet.map(Beside::planned);
    let after = subtracks::list(written, sheet.as_ref(), length);
    let wanted = if new.songs.len() > 1 {
        new.songs.len()
    } else {
        0
    };
    let done = lists.iter().all(|(key, text)| {
        let stored = Source::Sheet((*key).clone());
        stored.text(written.tags, None) == *text
    });
    if after.len() != wanted || !done {
        return Err(translation::find(NOT_TAKEN).to_owned());
    }
    let songs = kept_in_new([before, &after], &new.songs, known, (&new.edits, &file));
    if kept.is_none() {
        let source = subtracks::find(written, sheet.as_ref(), length).next();
        let reason = source.and_then(|found| lost(&songs.after, &found.source, data));
        reason.map_or(Ok(()), Err)?;
    }
    let around = Around {
        before: (data.in_file(), beside),
        after: (written, sheet.as_ref()),
        length,
        songs: &new.songs,
        typed: (edits, typed),
        shown: &file,
        kept: &songs.after,
    };
    let gone = around.gone();
    if let Some(plan) = &mut tags {
        report(plan, data, &gone);
    }
    Ok(ListPlan {
        arranged,
        tags,
        kept: songs,
        taken,
        gone,
    })
}

/// What the user sees of the values of a file with these edits, for which the library has `kept`.
pub(super) fn shown(data: &Metadata, kept: Option<&Kept>, edits: &Fields) -> Fields {
    let mut file = data.fields.clone();
    for (field, _) in kept.into_iter().flat_map(Kept::iter) {
        let own = file.entry(field).or_default();
        if let Some(values) = kept.and_then(|kept| kept.values(field, own)) {
            *own = values.to_vec();
        }
    }
    file.extend(edits.clone());
    file
}

/// Add what goes with these lists to what the file loses.
pub(super) fn report(plan: &mut Plan, data: &Metadata, gone: &[Gone]) {
    for Gone { source, lost, .. } in gone.iter().filter(|gone| !gone.lost.is_empty()) {
        let Some((tag, _)) = source.key().and_then(|key| data.tags.get(key.location)) else {
            continue;
        };
        plan.lost.extend(iter::once(Found {
            tag,
            field: Some(Field::Subtracks),
            name: data.custom.display_name(Field::Subtracks).to_owned(),
            values: lost.clone(),
        }));
    }
    // The issues have those of one kind of metadata together.
    plan.lost.sort_by_key(|found| found.tag.location());
}

/// Say that a file outside the library cannot have a value, if there is one that only a library could
/// keep, as the list has no room for it.
fn lost(songs: &[KeptSong], list: &Source, data: &Metadata) -> Option<String> {
    let song = songs.first()?;
    let (field, value) = song.kept.iter().next()?;
    let value = value.values.join(tags::SEPARATOR);
    let reason = list.misfit(field, &value).unwrap_or(NOT_TAKEN);
    Some(Error::invalid(field, reason).describe(&data.custom))
}
