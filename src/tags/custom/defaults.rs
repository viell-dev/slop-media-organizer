//! How the lists of the user keep up with the keys that the app has for a tag by default.

use super::{Custom, Field, Location, NativeKey, RELEASE, Use, built_in, together};
use crate::{tags::keys::release_key, tr};

/// Put a default key of a field where the app has it: behind the one before it. If the user leaves it
/// to the app, that is the last one before it which they left to the app too, as the others can be
/// anywhere.
pub(super) fn place(keys: &mut Vec<NativeKey>, field: Field, key: NativeKey) {
    let usual = built_in(field);
    let index = usual.iter().position(|usual| usual.same(&key));
    let mut before = usual[..index.unwrap_or(0)].iter().rev();
    let position = before.find_map(|before| {
        let mut keys = keys.iter();
        keys.position(|listed| (listed.default || !key.default) && listed.same(before))
    });
    keys.insert(position.map_or(0, |position| position + 1), key);
}

impl Custom {
    /// These keys for a field with the default ones that another tag was given, as they are.
    pub(super) fn with_taken(&self, field: Field, mut keys: Vec<NativeKey>) -> Vec<NativeKey> {
        let all = self.chosen(field).unwrap_or_else(|| built_in(field));
        let taken = all.iter().filter(|key| {
            let mut listed = self.keys(field);
            !listed.any(|listed| listed.same(key))
        });
        for key in taken {
            if !keys.iter().any(|listed| listed.same(key)) {
                place(&mut keys, field, key.clone());
            }
        }
        keys
    }

    /// Leave a key of a standard tag to the app again: its use and its place in the list.
    pub fn use_default(&mut self, field: Field, key: &NativeKey) {
        let Some(usual) = key.usual_of(field) else {
            return;
        };
        let mut keys: Vec<_> = self.keys(field).cloned().collect();
        keys.retain(|listed| !listed.same(key));
        place(&mut keys, field, usual.clone());
        self.choose(field, Some(keys));
    }

    /// Whether every key of these tags can be left to the app, as custom tags have no defaults.
    ///
    /// # Errors
    /// Returns why not, naming the first tag that rules it out.
    pub fn check_defaults(&self, tags: &[Field]) -> Result<(), String> {
        let mut tags = tags.iter();
        match tags.find(|tag| matches!(tag, Field::Custom(_))) {
            Some(&tag) => Err(tr!(
                "{tag} is a custom tag, which has no defaults.",
                tag = self.display_name(tag)
            )),
            None => Ok(()),
        }
    }

    /// Give these standard tags their default keys, in their order, without any others.
    pub fn reset(&mut self, tags: &[Field]) {
        self.change(|definitions| {
            let standard = |tag: &&Field| !matches!(tag, Field::Custom(_));
            for tag in tags.iter().filter(standard) {
                for part in tag.panels() {
                    definitions.change(part, None);
                }
            }
        });
    }

    /// These definitions with the default keys that a list of the user lacks, as an earlier version
    /// did not have them. What a save does to files and what a tag shows stays the same, except in
    /// kinds of files that the app did not know: those are left to the app.
    #[must_use]
    pub(crate) fn completed(&self) -> Self {
        let mut lists = Vec::new();
        for field in Field::ALL {
            let Some(chosen) = self.chosen(field) else {
                continue;
            };
            let mut keys = chosen.to_vec();
            for usual in built_in(field) {
                if keys.iter().any(|key| key.same(usual)) {
                    continue;
                }
                // The app came to know these files when every list already had all default keys.
                let new = usual.location.defaults_for_old_lists()
                    && !chosen.iter().any(|key| key.location == usual.location);
                let missing = if new {
                    usual.clone()
                } else {
                    usual.clone().with(self.unlisted(usual))
                };
                place(&mut keys, field, missing);
            }
            if keys.len() > chosen.len() {
                lists.push((field, keys));
            }
        }
        let mut completed = self.clone();
        completed.choose_many(lists);
        completed
    }

    /// What a save does with a key that a list does not have.
    fn unlisted(&self, key: &NativeKey) -> Use {
        let mut listed = self.0.slots.values().flatten().map(|slot| &slot.key);
        if listed.clone().any(|listed| listed.same(key)) {
            // It is up to the other tag.
            return Use::Ignore;
        }
        let rest = key.family().filter(|id| *id != key.name);
        let rest = rest.and_then(|id| listed.find(|listed| listed.is(Location::Id3, id)));
        if rest.map_or(self.rules().remove_unmapped, |rest| rest.usage.removes()) {
            Use::Remove
        } else {
            Use::Ignore
        }
    }

    /// The same key in the list of another tag that [shares](RELEASE) it, with one use for all.
    pub(super) fn shared(&self, field: Field, key: &NativeKey) -> Option<&NativeKey> {
        if !RELEASE.contains(&field) || !release_key(key.location, &key.name) {
            return None;
        }
        let others = RELEASE.into_iter().filter(|other| *other != field);
        let mut keys = others.flat_map(|other| self.keys(other));
        keys.find(|other| other.same(key))
    }

    /// These definitions of an index before version 8 with one use for a key that [several](RELEASE)
    /// tags share. It was only stored in the lists that the user had changed.
    #[must_use]
    pub(crate) fn with_shared_uses(mut self) -> Self {
        self.change(|definitions| {
            // Sharing them makes lists of the tags without one, which hold no choice of the user.
            let stored = RELEASE.map(|field| (field, definitions.chosen.get(&field).cloned()));
            for (field, keys) in stored {
                definitions.share(field, &keys.unwrap_or_default());
            }
        });
        self
    }

    /// These definitions with every choice of an older index left to the app that is the default.
    #[must_use]
    pub(crate) fn with_defaults_recognized(mut self) -> Self {
        let changed = self.0.chosen.iter();
        let lists: Vec<_> = changed
            .map(|(&field, keys)| {
                let mut keys = keys.clone();
                for key in &mut keys {
                    key.default = true;
                }
                (field, keys)
            })
            .collect();
        self.choose_many(lists);
        self
    }

    /// These definitions with every key that was given to several tags left to one, for an index that
    /// another build may have changed. The tag that was created first keeps it.
    #[must_use]
    pub fn settled(mut self) -> Self {
        let in_turn: Vec<_> = self.custom_first().collect();
        let mut taken: Vec<(Field, NativeKey)> = Vec::new();
        for field in in_turn {
            let Some(keys) = self.chosen(field).map(<[NativeKey]>::to_vec) else {
                continue;
            };
            // Its default keys give way by themselves.
            let given = |key: &NativeKey| key.usual_of(field).is_none();
            let free = |key: &NativeKey| {
                let mut taken = taken.iter();
                !given(key)
                    || !taken.any(|(other, taken)| {
                        taken.same(key) && !together(*other, field, key.location, &key.name)
                    })
            };
            let (free, lost): (Vec<_>, Vec<_>) = keys.into_iter().partition(free);
            let given = free.iter().filter(|key| given(key));
            taken.extend(given.map(|key| (field, key.clone())));
            if !lost.is_empty() {
                self.choose_many([(field, free)]);
            }
        }
        self
    }
}
