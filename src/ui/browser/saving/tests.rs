use super::*;
use slop_media_organizer::tags::{self, Field};
use std::{fs, path::Path};

fn fixture(root: &Path, name: &str) -> PathBuf {
    let path = root.join(name);
    fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tone.flac"),
        &path,
    )
    .unwrap();
    path
}

fn job(row: u32, path: &Path, target: &str, title: Option<&str>) -> Job {
    let mut edits = Fields::new();
    if let Some(text) = title {
        edits.insert(Field::Title, vec![text.to_owned()]);
    }
    Job {
        record: RecordId(row),
        path: path.to_owned(),
        target: Some(path.with_file_name(target)),
        change: Change::new(&tags::read(path).unwrap(), edits),
    }
}

fn run(jobs: Vec<Job>, undo: bool) -> Vec<Outcome> {
    let (tx, rx) = mpsc::sync_channel(jobs.len());
    write_jobs(jobs, undo, &tx);
    drop(tx);
    rx.into_iter().collect()
}

fn one(job: Job, undo: bool) -> Outcome {
    run(vec![job], undo).pop().unwrap()
}

#[test]
fn rename_and_undo_without_overwrite() {
    for title in [None, Some("New")] {
        let dir = tempfile::tempdir().unwrap();
        let path = fixture(dir.path(), "tone.flac");
        let before = fs::read(&path).unwrap();
        let renamed = dir.path().join("Renamed.flac");
        let saved = one(job(0, &path, "Renamed.flac", title), false);
        assert!(saved.error.is_none());
        assert!(!path.exists());
        if title.is_none() {
            assert_eq!(fs::read(&renamed).unwrap(), before);
        } else {
            assert_eq!(tags::read(&renamed).unwrap().fields[&Field::Title], ["New"]);
        }
        fs::write(&path, "occupied").unwrap();
        let blocked = one(saved.next.unwrap(), true);
        assert!(blocked.error.is_some());
        assert_eq!(fs::read(&path).unwrap(), b"occupied");
        assert!(tags::read(&renamed).unwrap().fields.is_empty());
        fs::remove_file(&path).unwrap();
        let retry = blocked.next.unwrap();
        assert!(!retry.change.has_edits());
        assert!(one(retry, true).error.is_none());
        assert!(path.exists() && !renamed.exists());
    }
}

#[test]
fn refuse_overlapping_renames_in_either_order() {
    let dir = tempfile::tempdir().unwrap();
    let a = fixture(dir.path(), "a.flac");
    let b = fixture(dir.path(), "b.flac");
    for (first, second) in [
        ("b.flac", "a.flac"),
        ("b.flac", "c.flac"),
        ("c.flac", "C.flac"),
    ] {
        for reverse in [true, false] {
            let mut jobs = vec![job(0, &a, first, None), job(1, &b, second, None)];
            if reverse {
                jobs.reverse();
            }
            let results = run(jobs, false);
            assert_eq!(results.len(), 2);
            assert!(
                results
                    .iter()
                    .all(|r| r.error.is_some() && r.next.is_none())
            );
            assert!(a.exists() && b.exists());
        }
    }
}

#[test]
fn failed_write_stops_rename() {
    let dir = tempfile::tempdir().unwrap();
    let path = fixture(dir.path(), "a.flac");
    let before = fs::read(&path).unwrap();
    let failed = one(job(0, &path, "b.flac", Some("")), false);
    assert!(failed.error.is_some() && failed.next.is_none());
    assert_eq!(fs::read(&path).unwrap(), before);
    assert!(!dir.path().join("b.flac").exists());
}

#[test]
fn occupied_target_keeps_tag_undo() {
    let dir = tempfile::tempdir().unwrap();
    let path = fixture(dir.path(), "a.flac");
    let occupied = dir.path().join("b.flac");
    fs::write(&occupied, "occupied").unwrap();
    let saved = one(job(0, &path, "b.flac", Some("Changed")), false);
    assert!(saved.error.is_some());
    assert_eq!(saved.data.unwrap().fields[&Field::Title], ["Changed"]);
    let undo = saved.next.unwrap();
    assert!(undo.target.is_none());
    assert!(one(undo, true).error.is_none());
    assert!(tags::read(&path).unwrap().fields.is_empty());
    assert_eq!(fs::read(occupied).unwrap(), b"occupied");
}

#[test]
fn case_only_rename_preserves_spelling() {
    let dir = tempfile::tempdir().unwrap();
    let path = fixture(dir.path(), "tone.flac");
    // Both spellings can resolve to the same file. Inspect the actual directory entry.
    let spelling = || {
        let mut files = fs::read_dir(dir.path()).unwrap();
        let name = files.next().unwrap().unwrap().file_name();
        assert!(files.next().is_none());
        name
    };
    let saved = one(job(0, &path, "Tone.flac", None), false);
    assert!(saved.error.is_none());
    assert_eq!(spelling(), "Tone.flac");
    assert!(one(saved.next.unwrap(), true).error.is_none());
    assert_eq!(spelling(), "tone.flac");
}
