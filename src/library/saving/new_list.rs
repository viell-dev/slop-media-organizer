//! Saving another list of the songs in a recording, which can move between its tags and the sheet
//! beside it.

use std::{path::PathBuf, sync::atomic::AtomicBool};

use super::{
    Edited, Entry, Failure, Job, SHEET_CHANGED, Saver, SongJob, as_saved, current, sheet_error,
    text_of,
};
use crate::{
    folder::{ListPlan, SongPlan, plan_list},
    grid::RecordId,
    subtracks::{Beside, KeptSongs, Known, Late, NewList, SheetChange},
    tags::{
        Custom, Error, Fields, KeptChanges, Metadata, Plan,
        save::{Change, Ready},
    },
    tr, tr_mark, translation,
};

const OUTDATED: &str = tr_mark!(
    "Another program has changed the subtracks of this file. Open this window \
     again to see them"
);

/// What a save of a [`NewList`] left.
#[derive(Debug)]
pub struct SavedList {
    /// The whole file as it is now.
    pub entry: Entry,
    /// The same as what has changed.
    pub file: Edited,
    /// What went wrong once one of the lists was saved, if anything.
    pub left: Option<Left>,
}

/// What a save did not do.
#[derive(Debug)]
pub struct Left {
    /// A sentence that says what, and why.
    pub reason: String,
    /// What the file has now if the list from before still counts, so that the save can be tried
    /// again.
    pub known: Option<Known>,
    /// The file and the sheet beside it as they are now.
    pub file: (Metadata, Option<Beside>),
}

/// One of the places that a save changes.
#[derive(Clone, Copy, Eq, PartialEq)]
enum Step {
    Tags,
    Sheet,
}

/// Give a recording this list of songs, unless `stop` is set before the copy of the file is done.
/// `saver` tells how far that is. `edited` says where the file is and which versions it has had so
/// far, and `known` are the lists that the user has seen in it. `entry` can be one of its songs.
///
/// # Errors
///
/// Returns a sentence that says why nothing was saved.
///
/// # Panics
///
/// Never. The plan has what each step writes.
pub fn save_new_list(
    saver: Saver,
    entry: &Entry,
    edited: Edited,
    (known, new): (&Known, &NewList),
    custom: &Custom,
    stop: &AtomicBool,
) -> Result<SavedList, String> {
    let (mut entry, data) = current(&saver.database, entry, &edited, custom)?;
    let path = edited.path.clone();
    let sheet = Beside::read(&path).map_err(|error| error.reason())?;
    if Known::new(&data, sheet.as_ref()) != *known {
        return Err(translation::find(OUTDATED).to_owned());
    }
    let indexed = entry.is_indexed();
    let kept = indexed.then_some(&entry.kept);
    let ListPlan {
        arranged,
        tags,
        kept,
        ..
    } = plan_list(
        (path.file_name().unwrap_or_default(), &data, sheet.as_ref()),
        (&known.songs, new),
        (&Fields::new(), None),
        kept,
    )?;

    let mut saving = Saving {
        saver,
        stop,
        library: indexed.then_some(edited),
        path,
        data,
        sheet,
        changes: KeptChanges::new(),
    };
    // The list that counts goes first. That is the one in the sheet as long as there is one.
    let mut steps = Vec::new();
    if arranged.sheet.is_some() {
        steps.push(Step::Sheet);
    }
    if tags.is_some() {
        let first = arranged.sheet == Some(SheetChange::PutAway);
        steps.insert(if first { 0 } else { steps.len() }, Step::Tags);
    }
    // Most of what can go wrong does so here, before anything has changed.
    let copy = tags.map(|plan| saving.prepare(plan)).transpose();
    let mut copy = copy.map_err(|failure| failure.describe(custom))?;
    let mut left = None;
    let mut songs = kept.before.clone();
    if steps.is_empty() {
        let library = saving.library.as_ref();
        let nothing = KeptChanges::new();
        let replace = None::<fn() -> Result<(), Error>>;
        let result = saving
            .saver
            .keep_and(library, (&nothing, Some(&kept)), replace);
        result.map_err(|failure| failure.describe(custom))?;
        songs.clone_from(&kept.after);
    }
    for (number, step) in steps.iter().enumerate() {
        // As long as the old sheet is beside the file, that one counts.
        let counts = *step == Step::Sheet || number + 1 == steps.len();
        let to = if counts { &kept.after } else { &kept.before };
        let around = KeptSongs {
            before: songs.clone(),
            during: kept.during.clone(),
            after: to.clone(),
        };
        let result = match step {
            Step::Tags => saving.write_tags(copy.take().expect("there is one copy"), around),
            Step::Sheet => {
                let change = arranged.sheet.as_ref().expect("the sheet changes");
                saving.write_sheet(change, new, &around)
            }
        };
        match result {
            Ok(()) => songs.clone_from(to),
            Err(failure) if number == 0 => return Err(failure.describe(custom)),
            Err(failure) => left = Some(step.left(new, &failure.describe(custom))),
        }
    }

    let Saving {
        library,
        path,
        data,
        sheet,
        changes,
        ..
    } = saving;
    entry.kept.apply(changes);
    entry.kept.set_songs(songs);
    let sheet = Beside::read(&path).unwrap_or(sheet);
    let left = left.map(|reason| {
        let now = Known::new(&data, sheet.as_ref());
        let counts = now.songs == known.songs;
        let known = counts.then_some(now);
        let file = (data.clone(), sheet.clone());
        Left {
            reason,
            known,
            file,
        }
    });
    let entry = as_saved(entry, &data, sheet, &path);
    let file = library.unwrap_or_else(|| Edited {
        file: entry.id,
        versions: vec![data.version],
        path,
    });
    Ok(SavedList { entry, file, left })
}

impl Step {
    /// Say what is left if this fails after the other one.
    fn left(self, new: &NewList, reason: &str) -> String {
        match (self, new.songs.len() > 1) {
            (Self::Tags, true) => tr!(
                "The CUE sheet beside the file has the new subtracks, but its tags could not be \
                 changed: {reason}",
                reason
            ),
            (Self::Tags, false) => tr!(
                "The CUE sheet beside the file has no subtracks any more, but its tags could not \
                 be changed: {reason}",
                reason
            ),
            (Self::Sheet, true) => tr!(
                "The tags have the new subtracks, but the CUE sheet beside the file, which comes \
                 first, is still there: {reason}",
                reason
            ),
            (Self::Sheet, false) => tr!(
                "The tags have no subtracks any more, but the CUE sheet beside the file, which \
                 comes first, is still there: {reason}",
                reason
            ),
        }
    }
}

impl Failure {
    fn describe(&self, custom: &Custom) -> String {
        match self {
            Self::Tags(error) => error.describe(custom),
            Self::Other(error) => error.clone(),
        }
    }
}

/// A file while its lists are saved.
struct Saving<'a> {
    saver: Saver,
    stop: &'a AtomicBool,
    /// The file in the library, if that has it.
    library: Option<Edited>,
    path: PathBuf,
    data: Metadata,
    /// The sheet that was beside it.
    sheet: Option<Beside>,
    /// What else the library keeps now.
    changes: KeptChanges,
}

impl Saving<'_> {
    /// Make the copy of the file that has its new tags.
    fn prepare(&self, mut plan: Plan) -> Result<(Job, Option<Ready>), Failure> {
        let kept = std::mem::take(&mut plan.library);
        let change = plan.writes().then(|| Change::new(&self.data, plan));
        let job = Job {
            record: RecordId(0),
            path: self.path.clone(),
            read: (&self.data).into(),
            edited: true,
            change: Ok(change),
            library: self.library.clone(),
            kept,
            songs: None,
        };
        let ready = self.saver.prepare(&job, self.stop)?;
        Ok((job, ready))
    }

    fn write_tags(
        &mut self,
        (mut job, ready): (Job, Option<Ready>),
        songs: KeptSongs,
    ) -> Result<(), Failure> {
        job.songs = Some(SongJob {
            plan: Ok(SongPlan {
                sheet: None,
                in_tags: true,
                also: Vec::new(),
                late: Late::default(),
                moved: Vec::new(),
                kept: songs,
            }),
            sheet: None,
        });
        let mut tags = None;
        self.changes = self.saver.save(&job, ready, &mut tags)?;
        if let Some(data) = tags {
            // The library is to know the file again.
            if let Some(library) = &mut self.library {
                library.versions.push(data.version);
            }
            self.data = data;
        }
        Ok(())
    }

    fn write_sheet(
        &mut self,
        change: &SheetChange,
        new: &NewList,
        songs: &KeptSongs,
    ) -> Result<(), Failure> {
        let known = text_of(self.sheet.as_ref()).unwrap_or_default();
        let songs = (&self.library, songs);
        let result = self
            .saver
            .change_sheet(&self.path, (change, known), new.away, songs);
        result.map_err(|failure| match failure {
            Failure::Tags(error) if error.is_outdated() => {
                Failure::Other(translation::find(SHEET_CHANGED).to_owned())
            }
            Failure::Tags(error) => Failure::Other(sheet_error(&error, &self.data.custom)),
            other @ Failure::Other(_) => other,
        })?;
        self.sheet = change.text().map(Beside::planned);
        Ok(())
    }
}
