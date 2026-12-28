//! Having the index forget files that the app has deleted.

use super::{FileId, Result, RootId, Store, Update};
use crate::delete::Places;

/// What the index has forgotten.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Forgotten {
    /// Library folders that were deleted themselves. Their files are forgotten with them.
    pub roots: Vec<RootId>,
    /// Files in the other library folders.
    pub files: Vec<FileId>,
}

/// Forget the files that are `gone` because the app has deleted them, with what only the index had
/// for them. Library folders that are gone leave their library. A file that was not in its folder any
/// more is not among them, as it can be somewhere else.
///
/// # Errors
/// Returns an error if SQLite cannot read or update the index.
pub fn forget_deleted(store: &mut Store, gone: &Places) -> Result<Forgotten> {
    let mut forgotten = Forgotten::default();
    let mut roots = store.roots()?;
    for root in roots.extract_if(.., |root| gone.have(&root.path)) {
        let lost = store.kept_in(root.id)?;
        if store.remove_root(root.id, &lost)? {
            forgotten.roots.push(root.id);
        }
    }
    let known = store.tracked()?.into_iter().filter(|file| {
        let root = roots.iter().find(|root| root.id == file.root);
        root.is_some_and(|root| gone.have(&root.folder(&file.path)))
    });
    forgotten.files = known.map(|file| file.id).collect();
    let files = forgotten.files.iter();
    let updates: Vec<_> = files.map(|file| Update::Remove(*file)).collect();
    store.apply(&updates)?;
    Ok(forgotten)
}
