//! The variables of the environment that the app changes, as that is the only way to tell some of the
//! libraries in it what to do. The programs that it starts get them as they were.

use std::{
    collections::BTreeMap,
    env,
    ffi::{OsStr, OsString},
    path::Path,
    process::Command,
    sync::{Mutex, MutexGuard, PoisonError},
};

use gtk::glib;

/// The parts of the locale that `LC_ALL` stands for, except for numbers.
const PARTS: [&str; 11] = [
    "LC_ADDRESS",
    "LC_COLLATE",
    "LC_CTYPE",
    "LC_IDENTIFICATION",
    "LC_MEASUREMENT",
    "LC_MESSAGES",
    "LC_MONETARY",
    "LC_NAME",
    "LC_PAPER",
    "LC_TELEPHONE",
    "LC_TIME",
];

/// The variables that were changed, with what each was before.
type Before = BTreeMap<&'static str, Option<OsString>>;

static BEFORE: Mutex<Before> = Mutex::new(Before::new());

fn before() -> MutexGuard<'static, Before> {
    BEFORE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Set a variable for this program, or remove it. To be called while it has a single thread.
#[expect(unsafe_code, reason = "there is no safe call for this")]
pub fn set(name: &'static str, value: Option<&OsStr>) {
    before().entry(name).or_insert_with(|| env::var_os(name));
    // SAFETY: No other thread uses the environment meanwhile.
    let done = unsafe {
        if let Some(value) = value {
            glib::setenv(name, value, true).is_ok()
        } else {
            glib::unsetenv(name);
            true
        }
    };
    if !done {
        eprintln!("Could not set {name}");
    }
}

/// Have libraries that take the locale from the environment leave numbers in the C format, which
/// libmpv needs. Java does that on Linux, for the whole program, and the menus of many Blu-ray discs
/// start it.
pub(crate) fn keep_numbers() {
    for (name, value) in without_numbers(env::var_os("LC_ALL")) {
        set(name, value.as_deref());
    }
}

/// What to change for that, if `LC_ALL` has this value.
fn without_numbers(all: Option<OsString>) -> Vec<(&'static str, Option<OsString>)> {
    let mut changes = vec![("LC_NUMERIC", Some("C".into()))];
    // It wins over all the others, and those win over `LANG`.
    if let Some(all) = all.filter(|all| !all.is_empty()) {
        changes.extend(PARTS.map(|part| (part, None)));
        changes.extend([("LANG", Some(all)), ("LC_ALL", None)]);
    }
    changes
}

/// The variables that other programs get as they were before the app changed them.
#[must_use]
pub fn inherited() -> Vec<(&'static str, Option<OsString>)> {
    before().clone().into_iter().collect()
}

/// Start another program, or this one again after an update, with its own environment.
pub(crate) fn command(path: &Path) -> Command {
    let mut child = Command::new(path);
    for (name, value) in inherited() {
        match value {
            Some(value) => child.env(name, value),
            None => child.env_remove(name),
        };
    }
    child
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The locale that the C library takes for a part, as `setlocale` describes it.
    fn locale<'a>(
        of: &str,
        before: &'a [(&str, &str)],
        changes: &'a [(&str, Option<OsString>)],
    ) -> Option<&'a str> {
        let get = |name: &str| {
            let value = match changes.iter().find(|(other, _)| *other == name) {
                Some((_, value)) => value.as_deref().and_then(OsStr::to_str),
                None => before
                    .iter()
                    .find(|(other, _)| *other == name)
                    .map(|(_, value)| *value),
            };
            value.filter(|value| !value.is_empty())
        };
        get("LC_ALL").or_else(|| get(of)).or_else(|| get("LANG"))
    }

    #[test]
    fn only_the_format_of_numbers_changes() {
        for before in [
            &[("LANG", "sv_SE.UTF-8")][..],
            &[("LANG", "en_US.UTF-8"), ("LC_NUMERIC", "sv_SE.UTF-8")],
            &[
                ("LANG", "en_US.UTF-8"),
                ("LC_TIME", "en_DK.UTF-8"),
                ("LC_ALL", ""),
            ],
            &[
                ("LANG", "en_US.UTF-8"),
                ("LC_TIME", "en_DK.UTF-8"),
                ("LC_ALL", "de_DE.UTF-8"),
            ],
            &[],
        ] {
            let all = before.iter().find(|(name, _)| *name == "LC_ALL");
            let changes = without_numbers(all.map(|(_, value)| value.into()));
            assert_eq!(locale("LC_NUMERIC", before, &changes), Some("C"));
            for part in PARTS {
                let was = locale(part, before, &[]);
                assert_eq!(locale(part, before, &changes), was, "{part} {before:?}");
            }
        }
    }
}
