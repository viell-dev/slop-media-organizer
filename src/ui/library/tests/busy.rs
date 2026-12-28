//! Folders are added while a refresh goes on, and their rows say what is done with them.

use std::{
    fs,
    path::{Path, PathBuf},
    rc::Rc,
    sync::mpsc,
};

use gtk::prelude::*;
use media_organizer::library::{Content, Event, Listing, Refresh, RootId};

use super::{
    super::{Job, Library},
    build, my_library, names, paths, respond, settled, wait_for, wait_for_library,
};

pub(super) fn round_trip(app: &gtk::Application) {
    let dir = tempfile::tempdir().unwrap();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tone.flac");
    let folder = |name: &str| {
        let folder = dir.path().join(name);
        fs::create_dir(&folder).unwrap();
        for file in ["1.flac", "2.flac"] {
            fs::copy(&fixture, folder.join(format!("{name} {file}"))).unwrap();
        }
        folder
    };
    let (window, library) = build(app, &paths(dir.path()), Some(folder("A")));
    window.present();
    wait_for_library(&library, 2, 0);
    let work = |name: &str| library.navigation.work(&["My Library", name]);
    assert_eq!(work("A"), None);

    // From here on, the test has the jobs of the index thread.
    let (jobs, inbox) = mpsc::channel();
    let thread = library.state.borrow_mut().jobs.replace(jobs).unwrap();
    let refreshed = || match inbox.recv().unwrap().0 {
        Job::Refresh(Refresh {
            folders: Some(folders),
            ..
        }) => folders,
        _ => panic!("the folder is refreshed"),
    };
    let add = |name: &str| -> RootId {
        let count = library.state.borrow().roots.len();
        library.show_folder(folder(name));
        wait_for(|| library.state.borrow().roots.len() > count);
        assert_eq!(library.navigation.name(), name, "it shows at once");
        let id = library.state.borrow().roots.last().unwrap().id;
        assert_eq!(refreshed(), [(id, PathBuf::new())]);
        id
    };
    let waiting = Some((false, "Waiting for its turn".to_owned()));
    let looking = Some((true, "Looking for files".to_owned()));
    let first = add("B");
    assert_eq!(work("B"), None, "most are done before anyone looks");
    library.apply(Event::Looking(first));
    wait_for(|| work("B") == looking);
    let second = add("C");
    wait_for(|| work("C") == waiting);
    assert_eq!((work("A"), work("B")), (None, looking.clone()));

    // The row of the library has it while the others are not in view.
    let of_library = || library.navigation.work(&["My Library"]);
    assert_eq!(of_library(), None);
    library.navigation.expand(0, "My Library", false);
    assert_eq!(of_library(), looking);
    library.navigation.expand(0, "My Library", true);
    assert_eq!(of_library(), None);

    // One that cannot be added is refused at once.
    library.show_folder(dir.path().to_owned());
    respond("_Close");
    assert_eq!(library.state.borrow().roots.len(), 3);
    assert!(inbox.try_recv().is_err());

    reads_a_file(&library, first);

    // A folder that waits is removed, and the index thread gets its jobs back. One that would have
    // the removed folder in it waits for that.
    let folder = dir.path().join("C").to_variant();
    let remove = library.action("remove-from-library").unwrap();
    remove.activate(Some(&folder));
    respond("Remove from Library");
    wait_for(|| library.state.borrow().is_removing());
    let removed = |job: &Job| matches!(job, Job::Remove(root, _) if *root == second);
    let after: Vec<_> = std::iter::from_fn(|| inbox.try_recv().ok()).collect();
    assert!(removed(&after[0].0) && after.len() == 3, "then the others");
    let above = dir.path().join("Above");
    library.show_folder(above.clone());
    assert_eq!(library.state.borrow().deferred.as_ref(), Some(&above));
    fs::create_dir(&above).unwrap();
    let mut state = library.state.borrow_mut();
    // The two refreshes that the test has taken are over.
    state.pending.drain(..2);
    state.jobs = Some(thread.clone());
    drop(state);
    for job in after {
        thread.send(job).unwrap();
    }
    wait_for(|| settled(&library, 4, 0) && library.navigation.name() == "Above");
    let state = library.state.borrow();
    let roots = state.roots.iter().map(|root| root.path.file_name());
    let roots: Vec<_> = roots.map(|name| name.unwrap().to_str().unwrap()).collect();
    assert_eq!(roots, ["A", "B", "Above"]);
    drop(state);
    assert_eq!((work("A"), work("B"), work("Above")), (None, None, None));
    assert!(library.navigation.select(&my_library(&library)));
    assert_eq!(
        names(&library),
        ["A 1.flac", "A 2.flac", "B 1.flac", "B 2.flac"]
    );
    window.close();
    wait_for(|| !window.is_visible());
}

/// The files of the folder B, which is `root`, are read once all have been found.
fn reads_a_file(library: &Rc<Library>, root: RootId) {
    let folder = ["My Library", "B"];
    let work = |row: &[&str]| library.navigation.work(row);
    let looking = Some((true, "Looking for files".to_owned()));
    let file = {
        let state = library.state.borrow();
        let mut file = media_organizer::library::Entry::clone(&state.entries[0]);
        (file.id.0, file.root, file.path) = (file.id.0 + 100, root, "B 1.flac".into());
        file
    };
    let read = (file.id, file.stamp.unwrap(), Content::Unread);
    library.apply(Event::Found(vec![file]));
    library.show_work();
    assert_eq!(work(&folder), looking);
    library.apply(Event::Listed(Listing {
        root,
        folder: PathBuf::new(),
        added: Vec::new(),
        changed: Vec::new(),
        to_read: 1,
        unlisted: Vec::new(),
    }));
    let reading = |read: usize| Some((true, format!("Reading tags: {read} of 2 files")));
    wait_for(|| work(&folder) == reading(0));
    library.navigation.expand(0, "My Library", false);
    assert_eq!(work(&folder[..1]), reading(0));
    library.navigation.expand(0, "My Library", true);
    let id = read.0;
    library.apply(Event::Read(vec![read]));
    wait_for(|| work(&folder) == reading(1));
    library.apply(Event::Forgotten(vec![id]));
}
