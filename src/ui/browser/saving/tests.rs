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
        assert!(saved.succeeded());
        assert!(!path.exists());
        if title.is_none() {
            assert_eq!(fs::read(&renamed).unwrap(), before);
        } else {
            assert_eq!(tags::read(&renamed).unwrap().fields[&Field::Title], ["New"]);
        }
        fs::write(&path, "occupied").unwrap();
        let blocked = one(saved.next.unwrap(), true);
        assert!(matches!(
            blocked.result,
            ResultKind::Failed(_) | ResultKind::Partial { .. }
        ));
        assert_eq!(fs::read(&path).unwrap(), b"occupied");
        assert!(tags::read(&renamed).unwrap().fields.is_empty());
        fs::remove_file(&path).unwrap();
        let retry = blocked.next.unwrap();
        assert!(!retry.change.has_edits());
        assert!(one(retry, true).succeeded());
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
                    .all(|r| matches!(r.result, ResultKind::Failed(_)) && r.next.is_none())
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
    assert!(matches!(failed.result, ResultKind::Failed(_)) && failed.next.is_none());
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
    let ResultKind::Partial { tags, .. } = saved.result else {
        panic!("expected partial save")
    };
    assert_eq!(tags.data.fields[&Field::Title], ["Changed"]);
    let undo = saved.next.unwrap();
    assert!(undo.target.is_none());
    assert!(one(undo, true).succeeded());
    assert!(tags::read(&path).unwrap().fields.is_empty());
    assert_eq!(fs::read(occupied).unwrap(), b"occupied");
}

#[test]
fn case_only_rename_preserves_spelling() {
    for (old, new) in [("tone.flac", "Tone.flac"), ("straße.flac", "STRASSE.flac")] {
        let dir = tempfile::tempdir().unwrap();
        let path = fixture(dir.path(), old);
        // Both spellings can resolve to the same file. Inspect the actual directory entry.
        let spelling = || {
            let mut files = fs::read_dir(dir.path()).unwrap();
            let name = files.next().unwrap().unwrap().file_name();
            assert!(files.next().is_none());
            name
        };
        let saved = one(job(0, &path, new, None), false);
        assert!(saved.succeeded());
        assert_eq!(spelling(), new);
        assert!(one(saved.next.unwrap(), true).succeeded());
        assert_eq!(spelling(), old);
    }
}

#[test]
fn symlink_rename_only() {
    check_symlink(None);
}

#[test]
fn symlink_tags_and_rename() {
    check_symlink(Some("Edited"));
}

fn check_symlink(title: Option<&str>) {
    let dir = tempfile::tempdir().unwrap();
    let path = fixture(dir.path(), "real.flac");
    let link = dir.path().join("link.flac");
    std::os::unix::fs::symlink(&path, &link).unwrap();
    let saved = one(job(0, &link, "new.flac", title), false);
    assert!(matches!(
        saved.result,
        ResultKind::Failed(_) | ResultKind::Partial { .. }
    ));
    assert_eq!(fs::read_link(&link).unwrap(), path);
    assert!(!dir.path().join("new.flac").exists());
    if title.is_some() {
        assert_eq!(tags::read(&path).unwrap().fields[&Field::Title], ["Edited"]);
        assert!(one(saved.next.unwrap(), true).succeeded());
    } else {
        assert!(saved.next.is_none());
    }
    assert!(tags::read(&path).unwrap().fields.is_empty());
}

#[test]
fn rename_only_accepts_read_only_file() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let path = fixture(dir.path(), "a.flac");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o444)).unwrap();
    assert!(one(job(0, &path, "b.flac", None), false).succeeded());
    assert!(dir.path().join("b.flac").exists());
}

impl Outcome {
    fn succeeded(&self) -> bool {
        matches!(
            self.result,
            ResultKind::Tags(_) | ResultKind::Renamed { .. }
        )
    }
}
