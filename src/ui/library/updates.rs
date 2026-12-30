//! The button in the title bar that offers a newer version of the app, and its window.

use std::{
    cell::{Cell, OnceCell, RefCell},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Duration,
};

use gtk::{gio, glib, prelude::*};
pub(in crate::ui) use media_organizer::update::App;
use media_organizer::{
    VERSION, tr, tr_in,
    update::{Control, Failure, RELEASES_PAGE, Update},
};

use super::Library;
use crate::ui::{announce, appearance::Panel, dialog, icons::Icon, markdown, show_hand};

/// How often to look for a newer version while the app is open.
const DAY: Duration = Duration::from_hours(24);

/// How often the progress of a download shows.
const PACE: Duration = Duration::from_millis(100);

/// Whether a new version is only installed by a restart, as Windows lets nobody replace a program
/// that runs.
const INSTALLS_LATER: bool = cfg!(windows);

/// What the app knows about newer versions. Not every copy of the app has this.
pub(in crate::ui) struct Updates {
    /// What a restart starts, which is newer than what runs after an update.
    pub(super) installed: RefCell<App>,
    found: RefCell<Option<Update>>,
    /// What came of the last look.
    said: RefCell<String>,
    /// Whether the user wants the app to look by itself.
    wanted: Cell<bool>,
    /// Whether the user has asked for the look that goes on, or for the next one.
    asked: Cell<bool>,
    /// Whether the app looks right now.
    looking: Cell<bool>,
    /// Where the settings say what is known.
    about: glib::WeakRef<gtk::Label>,
    pub(super) button: gtk::Button,
    /// Called to have the app start again as the installed version once it has ended.
    restart: OnceCell<Box<dyn Fn(App)>>,
}

impl Updates {
    /// Look for newer versions if that is `wanted`, now and once a day.
    pub(super) fn new(app: App, wanted: bool) -> Rc<Self> {
        let button = gtk::Button::builder()
            .visible(false)
            .valign(gtk::Align::Center)
            .focus_on_click(false)
            .action_name("win.update")
            .css_classes(["suggested-action", "update"])
            .build();
        show_hand(&button);
        let updates = Rc::new(Self {
            installed: RefCell::new(app),
            found: RefCell::default(),
            said: RefCell::default(),
            wanted: Cell::new(false),
            asked: Cell::new(false),
            looking: Cell::new(false),
            about: glib::WeakRef::new(),
            button,
            restart: OnceCell::new(),
        });
        updates.set_wanted(wanted);
        let weak = Rc::downgrade(&updates);
        glib::timeout_add_local(DAY, move || match weak.upgrade() {
            Some(updates) => {
                if updates.wanted.get() {
                    updates.look();
                }
                glib::ControlFlow::Continue
            }
            None => glib::ControlFlow::Break,
        });
        updates
    }

    /// Have `restart` called for the version that the app is to start again as.
    pub(super) fn connect_restart(&self, restart: impl Fn(App) + 'static) {
        let set = self.restart.set(Box::new(restart));
        assert!(set.is_ok(), "the app starts again in one way");
    }

    pub(super) fn set_wanted(self: &Rc<Self>, wanted: bool) {
        let before = self.wanted.replace(wanted);
        if wanted && !before {
            self.look();
        } else if before && !wanted {
            self.said.take();
            // The notes of an installed version are still of use.
            if !self.is_updated() {
                self.found.take();
            }
        }
        self.show();
    }

    /// Look for newer versions now, also if the app does not do that by itself.
    pub(in crate::ui) fn check(self: &Rc<Self>) {
        self.asked.set(true);
        self.look();
        self.show();
    }

    fn look(self: &Rc<Self>) {
        if self.looking.replace(true) {
            return;
        }
        let updates = Rc::downgrade(self);
        let app = self.installed.borrow().clone();
        glib::spawn_future_local(async move {
            let asked = app.clone();
            let looked = gio::spawn_blocking(move || asked.look()).await;
            let Some(updates) = updates.upgrade() else {
                return;
            };
            updates.looking.set(false);
            let asked = updates.asked.take() || updates.wanted.get();
            // An update that came meanwhile makes the answer an old one.
            if asked && updates.installed.borrow().version() == app.version() {
                updates.keep(looked.expect("looking does not panic"));
            }
            updates.show();
        });
    }

    /// Keep what came of a look.
    fn keep(&self, looked: Result<Option<Update>, String>) {
        let said = match looked {
            Ok(found) => {
                let said = match &found {
                    Some(update) => tr!(
                        "Version {version} is available. Choose Update in the title bar to see \
                         what is new.",
                        version = update.version
                    ),
                    // Translators: This is about the version that the user has.
                    None => tr!("It is the newest one.").to_owned(),
                };
                // The notes of an installed version are still of use.
                if found.is_some() || !self.is_updated() {
                    self.found.replace(found);
                }
                said
            }
            Err(error) => error,
        };
        self.said.replace(said);
    }

    /// Whether a restart starts a newer version than the one that runs.
    fn is_updated(&self) -> bool {
        self.installed.borrow().version().to_string() != VERSION
    }

    /// The newer version to be offered, if a restart does not start it anyway.
    fn newer(&self) -> Option<Update> {
        let found = self.found.borrow().clone();
        found.filter(|found| !self.has(found))
    }

    /// Whether a restart starts this version, or a newer one.
    fn has(&self, update: &Update) -> bool {
        let installed = self.installed.borrow();
        installed.version().cmp_precedence(&update.version).is_ge()
    }

    fn show(&self) {
        self.show_button();
        if let Some(label) = self.about.upgrade() {
            let about = self.about();
            if label.text() != about {
                label.set_text(&about);
                announce(&label, &about);
            }
        }
    }

    fn show_button(&self) {
        let (label, tip) = if let Some(update) = self.newer() {
            let tip = tr!("Version {version} is available", version = update.version);
            (tr!("Update"), tip)
        } else if self.is_updated() {
            let version = self.installed.borrow().version().clone();
            let tip = if INSTALLS_LATER {
                tr!("Version {version} is ready to be installed", version)
            } else {
                tr!(
                    "Version {version} is installed, and starts with the app",
                    version
                )
            };
            (tr!("Restart to Update"), tip)
        } else {
            self.button.set_visible(false);
            return;
        };
        self.button.set_label(label);
        self.button.set_tooltip_text(Some(&tip));
        self.button.set_visible(true);
    }

    /// Say in `label` which version this is and what is known about newer ones, now and whenever
    /// that changes. The label takes the place of the one before.
    pub(in crate::ui) fn describe_in(&self, label: &gtk::Label) {
        label.set_text(&self.about());
        self.about.set(Some(label));
    }

    fn about(&self) -> String {
        let mut about = vec![tr!("This is version {version}.", version = VERSION)];
        if self.is_updated() {
            let version = self.installed.borrow().version().clone();
            about.push(if INSTALLS_LATER {
                tr!("Version {version} is ready to be installed.", version)
            } else {
                tr!("Version {version} starts with the app.", version)
            });
        }
        about.push(if self.looking.get() {
            tr!("Looking for a newer one…").to_owned()
        } else {
            self.said.borrow().clone()
        });
        about.retain(|part| !part.is_empty());
        about.join(" ")
    }
}

/// What the window is at.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Stage {
    Offered,
    /// The new version is only on the page with the releases.
    ByHand,
    Running,
    Installed,
}

/// The window about a newer version.
struct Offer {
    updates: Rc<Updates>,
    update: Update,
    window: glib::WeakRef<gtk::Window>,
    /// The window of the library.
    parent: glib::WeakRef<gtk::ApplicationWindow>,
    text: gtk::Label,
    bar: gtk::ProgressBar,
    /// Why there was no update.
    error: gtk::Label,
    /// Closes the window, or stops the update.
    cancel: gtk::Button,
    commit: gtk::Button,
    stop: Arc<AtomicBool>,
    stage: Cell<Stage>,
}

impl Library {
    /// Show what there is to do about a newer version.
    pub(super) fn offer_update(&self) {
        let Some((window, updates)) = self.window.upgrade().zip(self.updates.clone()) else {
            return;
        };
        let update = updates.found.borrow().clone();
        if let Some(update) = update {
            open(&window, updates, update);
        }
    }
}

fn open(parent: &gtk::ApplicationWindow, updates: Rc<Updates>, update: Update) -> gtk::Window {
    let (window, content) = dialog::titled(
        parent.upcast_ref(),
        Icon::App,
        tr_in!("window title", "Update"),
        620,
    );
    dialog::set_panel(&window, Panel::Files);
    dialog::set_height(&window, 560);
    let label = || gtk::Label::builder().wrap(true).xalign(0.0).build();
    let (text, error) = (label(), label());
    error.add_css_class("error");
    error.set_selectable(true);
    let notes = gtk::Box::new(gtk::Orientation::Vertical, 12);
    for (version, note) in &update.notes {
        let part = label();
        part.set_markup(&format!(
            "<big><b>{version}</b></big>\n\n{}",
            markdown::markup(note)
        ));
        notes.append(&part);
    }
    notes.add_css_class("release-notes");
    let bar = gtk::ProgressBar::builder().show_text(true).build();
    content.append(&text);
    content.append(&dialog::scrolled(&notes).vexpand(true).build());
    content.append(&bar);
    content.append(&error);
    let commit = gtk::Button::new();
    let cancel = dialog::button_row(&window, &content, &commit);
    let offer = Rc::new(Offer {
        updates,
        update,
        window: window.downgrade(),
        parent: parent.downgrade(),
        text,
        bar,
        error,
        cancel,
        commit,
        stop: Arc::default(),
        stage: Cell::new(Stage::Offered),
    });
    offer.show_offer(None);
    let weak = Rc::downgrade(&offer);
    offer.commit.connect_clicked(move |_| {
        let Some(offer) = weak.upgrade() else { return };
        if offer.stage.get() == Stage::Installed {
            offer.restart();
        } else {
            glib::spawn_future_local(offer.run());
        }
    });
    let weak = Rc::downgrade(&offer);
    offer.cancel.connect_clicked(move |_| {
        let Some(offer) = weak.upgrade() else { return };
        if offer.stage.get() == Stage::Running {
            offer.stop.store(true, Ordering::Relaxed);
            offer.cancel.set_sensitive(false);
        } else if let Some(window) = offer.window.upgrade() {
            window.close();
        }
    });
    window.connect_close_request(move |_| {
        // If it is too late for that, the button in the title bar says so.
        offer.stop.store(true, Ordering::Relaxed);
        glib::Propagation::Proceed
    });
    window.present();
    window
}

impl Offer {
    /// Show what there is to do, and why the last try has failed.
    fn show_offer(&self, error: Option<&str>) {
        // An earlier try can have been too late to stop, whatever this one says.
        let there = self.updates.has(&self.update);
        self.stage.set(if there {
            Stage::Installed
        } else if self.update.download.is_some() {
            Stage::Offered
        } else {
            Stage::ByHand
        });
        self.show(error.filter(|_| !there));
    }

    fn show(&self, error: Option<&str>) {
        let (stage, version) = (self.stage.get(), &self.update.version);
        self.text.set_text(&match stage {
            Stage::Offered => tr!(
                "Version {version} is available. You have {current}.",
                version,
                current = VERSION
            ),
            Stage::ByHand => tr!(
                "Version {version} is available. You have {current}, which cannot install it by \
                 itself. Download it from {website}",
                version,
                current = VERSION,
                website = RELEASES_PAGE
            ),
            Stage::Running => tr!("Downloading version {version}…", version),
            Stage::Installed => {
                let version = self.updates.installed.borrow().version().clone();
                if INSTALLS_LATER {
                    tr!(
                        "Version {version} is ready. If you restart, the app closes, installs it \
                         and opens again.",
                        version
                    )
                } else {
                    tr!(
                        "Version {version} is installed. It starts the next time you open the \
                         app, or now if you restart.",
                        version
                    )
                }
            }
        });
        // The address is there to be copied.
        self.text.set_selectable(stage == Stage::ByHand);
        self.error.set_text(error.unwrap_or_default());
        self.error.set_visible(error.is_some());
        self.bar.set_visible(stage == Stage::Running);
        // Translators: The button that installs the new version now.
        let update = tr_in!("button", "Update");
        let (cancel, commit) = match stage {
            Stage::Offered if error.is_some() => (tr!("Later"), tr!("Try Again")),
            Stage::Offered | Stage::ByHand => (tr!("Later"), update),
            Stage::Running => (tr!("Cancel"), update),
            Stage::Installed => (tr!("Later"), tr!("Restart Now")),
        };
        self.cancel.set_label(cancel);
        self.cancel.set_sensitive(true);
        self.commit.set_label(commit);
        self.commit.set_visible(stage != Stage::ByHand);
        self.commit.set_sensitive(stage != Stage::Running);
    }

    /// Get the new version.
    async fn run(self: Rc<Self>) {
        self.stop.store(false, Ordering::Relaxed);
        self.stage.set(Stage::Running);
        self.show(None);
        let there = Arc::new(AtomicU64::new(0));
        self.progress(0);
        let ticks = glib::timeout_add_local(
            PACE,
            glib::clone!(
                #[strong(rename_to = offer)]
                self,
                #[strong]
                there,
                move || {
                    offer.progress(there.load(Ordering::Relaxed));
                    glib::ControlFlow::Continue
                }
            ),
        );
        let app = self.updates.installed.borrow().clone();
        let (update, stop) = (self.update.clone(), Arc::clone(&self.stop));
        let installed = gio::spawn_blocking(move || {
            let control = Control {
                stop: &stop,
                progress: &|bytes| there.store(bytes, Ordering::Relaxed),
            };
            app.install(&update, &control)
        });
        let installed = installed.await.expect("an update does not panic");
        ticks.remove();
        let error = match installed {
            Ok(app) => {
                self.updates.installed.replace(app);
                self.updates.said.take();
                self.updates.show();
                None
            }
            Err(Failure::Stopped) => None,
            Err(Failure::Failed(reason)) => Some(reason),
        };
        self.show_offer(error.as_deref());
    }

    fn progress(&self, bytes: u64) {
        let size = self
            .update
            .download
            .as_ref()
            .map_or(0, |download| download.size);
        #[expect(clippy::cast_precision_loss, reason = "no bar shows the difference")]
        self.bar.set_fraction(bytes as f64 / size.max(1) as f64);
        let [done, all] = [bytes, size].map(|bytes| bytes.div_ceil(1_000_000));
        self.bar
            .set_text(Some(&tr!("{done} of {all} MB", done, all)));
    }

    /// Close the app, which then starts again as the new version.
    fn restart(&self) {
        let installed = self.updates.installed.borrow().clone();
        // The user can have moved or replaced it since.
        if let Err(Failure::Failed(reason)) = installed.check() {
            self.show(Some(&reason));
            return;
        }
        if let Some(window) = self.window.upgrade() {
            window.close();
            // GTK 4.14 uses the parent once more when it frees this window, which can be later.
            window.set_transient_for(None::<&gtk::Window>);
        }
        let Some(parent) = self.parent.upgrade() else {
            return;
        };
        parent.close();
        // It stays if the tag editor has opened meanwhile, which only closes then.
        if !parent.is_visible()
            && let Some(restart) = self.updates.restart.get()
        {
            restart(installed);
        }
    }
}
