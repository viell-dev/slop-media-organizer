//! Browse files by the values of their tag fields.

use std::{cmp::Ordering, collections::HashSet, rc::Rc};

use super::{Content, Entry, Root, Scope};
use crate::{
    natural,
    tags::{Custom, Field},
};

/// The values that the files in `scope` have in `field`, a standard field, in natural order.
/// `None` comes last and stands for files without a value. Files that have not been read or
/// could not be read count for neither.
#[must_use]
pub fn values(
    entries: &[Rc<Entry>],
    roots: &[Root],
    scope: &Scope,
    field: Field,
) -> Vec<Option<String>> {
    let listed = scope.filter(roots);
    let mut found = HashSet::new();
    for entry in entries.iter().filter(|entry| listed(entry)) {
        match values_of(entry, field) {
            Some(values) if values.is_empty() => {
                found.insert(None);
            }
            Some(values) => found.extend(values.into_iter().map(Some)),
            None => {}
        }
    }
    let mut found: Vec<_> = found.into_iter().collect();
    found.sort_unstable_by(|a, b| match (a, b) {
        (Some(a), Some(b)) => natural::compare(a, b),
        (None, None) => Ordering::Equal,
        (None, _) => Ordering::Greater,
        (_, None) => Ordering::Less,
    });
    found
}

/// Whether a file has `value` among its values in `field`, or none if `value` is `None`.
pub(super) fn has(entry: &Entry, field: Field, value: Option<&str>) -> bool {
    values_of(entry, field).is_some_and(|values| match value {
        Some(value) => values.iter().any(|known| known == value),
        None => values.is_empty(),
    })
}

/// The values of a file in a field, or `None` if its tags are not known.
fn values_of(entry: &Entry, field: Field) -> Option<Vec<String>> {
    match &entry.content {
        Content::Readable(info) => Some(info.field(field, &Custom::default())),
        Content::Unread | Content::Unreadable { .. } => None,
    }
}
