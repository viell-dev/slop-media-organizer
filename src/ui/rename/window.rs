//! The **Rename Files** window itself.

use std::{
    cell::{Cell, RefCell},
    path::PathBuf,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use gtk::{
    accessible::{Property, Relation},
    gio, glib,
    prelude::*,
};
use media_organizer::{
    rename::{
        Action, Failure, HALFWAY, Last, Place, Plan, Progress, Refused, Replacements, Selection,
        Template,
    },
    tags::Custom,
    tr, tr_count,
};

use super::{
    Opening, Renamed, Renaming, editor,
    templates::Templates,
    tree::{State, Tree, problems},
};
use crate::ui::{appearance::Panel, dialog, icons::Icon, session::Hold, soon, template_file};

/// How long the names can take to be worked out before the window says that they take a while. Most
/// take less.
const PATIENCE: Duration = Duration::from_millis(200);

/// Runs a job of the library, and returns what stops it.
type Run = Box<dyn Fn(Renaming) -> Arc<AtomicBool>>;

pub(in crate::ui) struct RenameFiles {
    window: glib::WeakRef<gtk::Window>,
    /// Whether it was shown. It may be closed again by now.
    shown: Cell<bool>,
    run: Run,
    templates: RefCell<Templates>,
    replacements: Replacements,
    custom: Custom,
    /// The library folders.
    folders: Vec<PathBuf>,
    /// The files, while their new names are not being worked out.
    selection: RefCell<Option<Selection>>,
    /// What the chosen template does with them, once that is known.
    plan: RefCell<Option<Plan>>,
    /// Whether they are renamed, moved or copied. If they cannot be moved, that is not what the
    /// template says.
    action: Cell<Action>,
    /// Whether another template was chosen while the names for the one before were worked out.
    stale: Cell<bool>,
    /// What stops the job that runs now, if one does.
    running: RefCell<Option<(Arc<AtomicBool>, Hold)>>,
    /// The last rename, if it can be undone.
    last: Cell<Option<Last>>,
    /// What went wrong, until the names are worked out again.
    message: RefCell<Option<Message>>,
    /// Whether some of the files are in the library.
    in_library: bool,
    tree: Tree,
    widgets: Widgets,
}

/// Something that the panel says about an attempt.
struct Message {
    title: String,
    lines: Vec<String>,
    /// Whether an earlier rename is still halfway, which the user can decide to forget.
    halfway: bool,
}

struct Widgets {
    choice: gtk::DropDown,
    delete: gtk::Button,
    /// What the template does, in a line.
    about: gtk::Label,
    /// Everything that waits while files are renamed.
    top: gtk::Box,
    /// Stands in the place of the names while they are worked out.
    working: gtk::Label,
    /// What is wrong with the selected file, or with the last attempt.
    panel: gtk::Box,
    /// The number of files with errors and with warnings.
    errors: gtk::Button,
    warnings: gtk::Button,
    /// Why there is nothing to do.
    note: gtk::Label,
    bar: gtk::ProgressBar,
    undo: gtk::Button,
    cancel: gtk::Button,
    commit: gtk::Button,
}

/// A line of the panel, and whether it is an error.
type Line = (State, String);

impl Widgets {
    fn new() -> Self {
        let counter = |class: &str| {
            let button = gtk::Button::builder()
                .tooltip_text(tr!("Go to the next one"))
                .css_classes(["flat", "counter", class])
                .visible(false)
                .build();
            crate::ui::show_hand(&button);
            button
        };
        let line = || {
            let label = gtk::Label::builder().xalign(0.0).build();
            label.add_css_class("dim-label");
            dialog::shorten(&label);
            label
        };
        Self {
            choice: gtk::DropDown::builder().hexpand(true).build(),
            delete: gtk::Button::with_mnemonic(tr!("_Delete")),
            about: line(),
            top: gtk::Box::new(gtk::Orientation::Vertical, 12),
            working: gtk::Label::builder()
                .label(tr!("Working out the new names…"))
                .css_classes(["dim-label"])
                .halign(gtk::Align::Center)
                .valign(gtk::Align::Center)
                .visible(false)
                .build(),
            panel: gtk::Box::builder()
                .orientation(gtk::Orientation::Vertical)
                .spacing(4)
                .css_classes(["file-panel"])
                .visible(false)
                .build(),
            errors: counter("error"),
            warnings: counter("warning"),
            note: line(),
            bar: gtk::ProgressBar::builder()
                .valign(gtk::Align::Center)
                .hexpand(true)
                .visible(false)
                .build(),
            undo: gtk::Button::with_mnemonic(tr!("_Undo Last Rename")),
            cancel: gtk::Button::with_label(tr!("Cancel")),
            commit: gtk::Button::with_label(verb(Action::Rename)),
        }
    }

    /// Put them in the window, around the tree.
    fn arrange(&self, content: &gtk::Box, tree: &Tree, edit: &gtk::Box) -> gtk::Button {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let label = gtk::Label::with_mnemonic(tr!("_Template"));
        label.set_mnemonic_widget(Some(&self.choice));
        self.choice
            .update_relation(&[Relation::LabelledBy(&[label.upcast_ref()])]);
        self.choice
            .update_relation(&[Relation::DescribedBy(&[self.about.upcast_ref()])]);
        row.append(&label);
        row.append(&self.choice);
        let new = gtk::Button::with_mnemonic(tr!("_New"));
        row.append(edit);
        row.append(&new);
        row.append(&self.delete);
        let choice = gtk::Box::new(gtk::Orientation::Vertical, 6);
        choice.append(&row);
        choice.append(&self.about);
        self.top.append(&choice);

        let view = gtk::Box::new(gtk::Orientation::Vertical, 0);
        let names = dialog::scrolled(&tree.list)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .build();
        let names = gtk::Overlay::builder().child(&names).build();
        names.add_overlay(&self.working);
        view.append(&names);
        view.append(&self.panel);
        let frame = gtk::Frame::builder().child(&view).vexpand(true).build();
        self.top.append(&frame);
        content.append(&self.top);

        let bottom = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        self.note.set_hexpand(true);
        self.note.set_xalign(1.0);
        self.note.set_wrap(true);
        self.note.set_lines(2);
        bottom.append(&self.undo);
        bottom.append(&self.note);
        bottom.append(&self.bar);
        for button in [&self.errors, &self.warnings, &self.cancel, &self.commit] {
            bottom.append(button);
        }
        content.append(&bottom);
        new
    }

    /// Show the panel with this, or hide it if there is nothing to say.
    fn say(&self, title: &str, lines: &[Line]) {
        while let Some(child) = self.panel.first_child() {
            self.panel.remove(&child);
        }
        self.panel.set_visible(!lines.is_empty());
        let label = |text: &str, class: &str| {
            let label = gtk::Label::builder()
                .label(text)
                .xalign(0.0)
                .wrap(true)
                .wrap_mode(gtk::pango::WrapMode::WordChar)
                .selectable(true)
                .css_classes([class])
                .build();
            self.panel.append(&label);
        };
        label(title, "field-name");
        for (state, text) in lines {
            label(text, state.class().unwrap_or("dim-label"));
        }
    }

    /// Show how many files have something wrong.
    fn count(&self, plan: Option<&Plan>) {
        let numbers = plan.map_or((0, 0), |plan| (plan.errors(), plan.warnings()));
        let errors = tr_count!(
            "{files} file with errors",
            "{files} files with errors",
            files = numbers.0
        );
        let warnings = tr_count!(
            "{files} file with warnings",
            "{files} files with warnings",
            files = numbers.1
        );
        for (button, number, label) in [
            (&self.errors, numbers.0, errors),
            (&self.warnings, numbers.1, warnings),
        ] {
            button.set_visible(number > 0);
            button.set_label(&label);
        }
    }
}

/// Open the window on files. `run` has the library do something, after which it calls
/// [`RenameFiles::ended`]. `closed` runs once the window has closed.
pub(in crate::ui) fn open(
    parent: &gtk::Window,
    opening: Opening,
    run: impl Fn(Renaming) -> Arc<AtomicBool> + 'static,
    closed: impl FnOnce() + 'static,
) -> Rc<RenameFiles> {
    let (window, content) = dialog::titled(parent, Icon::Rename, tr!("Rename Files"), 760);
    dialog::set_height(&window, 620);
    dialog::set_panel(&window, Panel::Files);
    let in_library = opening.songs.iter().any(|song| song.in_library);
    let this = Rc::new(RenameFiles {
        window: window.downgrade(),
        shown: Cell::new(false),
        run: Box::new(run),
        templates: RefCell::new(Templates::load(opening.templates)),
        replacements: opening.replacements,
        custom: opening.custom.clone(),
        folders: opening.folders.clone(),
        selection: RefCell::new(Some(Selection::new(
            opening.songs,
            opening.custom,
            opening.shared,
            opening.folders,
        ))),
        plan: RefCell::default(),
        action: Cell::new(Action::Rename),
        stale: Cell::new(false),
        running: RefCell::default(),
        last: Cell::new(opening.last),
        message: RefCell::default(),
        in_library,
        tree: Tree::new(),
        widgets: Widgets::new(),
    });
    let edit = gtk::Button::with_mnemonic(tr!("_Edit"));
    let actions = template_file::buttons(
        &edit,
        glib::clone!(
            #[weak]
            this,
            move || this.export_template()
        ),
        glib::clone!(
            #[weak]
            this,
            move || this.import_template()
        ),
    );
    let new = this.widgets.arrange(&content, &this.tree, &actions);
    window.set_default_widget(Some(&this.widgets.commit));
    this.connect(&edit, &new);
    this.list_templates();
    this.show_last();
    if opening.halfway {
        // What stands in the way is said now, and not after the user has looked at all the names.
        this.present();
        this.start(Renaming::Recover);
    } else {
        this.update();
    }
    let closed = Cell::new(Some(closed));
    let held = Rc::clone(&this);
    window.connect_close_request(move |_| {
        if held.stop() {
            return glib::Propagation::Stop;
        }
        if let Some(closed) = closed.take() {
            soon(closed);
        }
        glib::Propagation::Proceed
    });
    this
}

impl RenameFiles {
    pub(in crate::ui) fn window(&self) -> Option<gtk::Window> {
        self.window.upgrade()
    }

    fn present(&self) {
        if !self.shown.replace(true)
            && let Some(window) = self.window()
        {
            window.present();
        }
    }

    fn connect(self: &Rc<Self>, edit: &gtk::Button, new: &gtk::Button) {
        let widgets = &self.widgets;
        let click = |button: &gtk::Button, run: fn(&Rc<Self>)| {
            button.connect_clicked(glib::clone!(
                #[weak(rename_to = this)]
                self,
                move |_| run(&this)
            ));
        };
        click(edit, |this| this.edit(false));
        click(new, |this| this.edit(true));
        click(&widgets.delete, Self::delete);
        click(&widgets.undo, |this| this.start(Renaming::Undo));
        click(&widgets.cancel, |this| {
            if let Some(window) = this.window() {
                window.close();
            }
        });
        click(&widgets.commit, Self::commit);
        click(&widgets.errors, |this| this.tree.go_to_next(State::Error));
        click(&widgets.warnings, |this| {
            this.tree.go_to_next(State::Warning);
        });
        widgets.choice.connect_selected_notify(glib::clone!(
            #[weak(rename_to = this)]
            self,
            move |choice| {
                let before = this.templates.borrow().index();
                this.templates
                    .borrow_mut()
                    .choose(choice.selected() as usize);
                if this.templates.borrow().index() != before {
                    this.update();
                }
            }
        ));
        self.tree.connect_selected(glib::clone!(
            #[weak(rename_to = this)]
            self,
            move |file| this.show_file(file)
        ));
    }

    /// Offer the templates there are.
    fn list_templates(&self) {
        let templates = self.templates.borrow();
        let names: Vec<_> = templates.titles().collect();
        let (built_in, own) = names.split_at(templates.built_in());
        let groups = gio::ListStore::new::<gtk::StringList>();
        for group in [built_in, own] {
            if !group.is_empty() {
                groups.append(&gtk::StringList::new(group));
            }
        }
        let model = gtk::FlattenListModel::new(Some(groups));
        let (index, first) = (templates.index(), templates.built_in());
        drop(templates);
        let choice = &self.widgets.choice;
        choice.set_header_factory(Some(&headers(first)));
        // This selects the first one, which is not what the user has chosen.
        self.templates.borrow_mut().choose(0);
        choice.set_model(Some(&model));
        self.templates.borrow_mut().choose(index);
        choice.set_selected(u32::try_from(index).unwrap_or(0));
    }

    /// Work out what the chosen template does with the files, and show that.
    fn update(self: &Rc<Self>) {
        let (template, own) = {
            let templates = self.templates.borrow();
            (templates.chosen().clone(), templates.is_own())
        };
        self.widgets.delete.set_sensitive(own);
        self.action.set(template.action);
        self.widgets.about.set_text(&self.about(&template));
        self.plan.take();
        self.widgets.commit.set_sensitive(false);
        self.widgets.commit.set_label(verb(template.action));
        let Some(mut selection) = self.selection.take() else {
            self.stale.set(true);
            return;
        };
        self.stale.set(false);
        self.wait();
        let replacements = self.replacements.clone();
        let this = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let work = gio::spawn_blocking(move || {
                let plan = selection.plan(&template, &replacements);
                (selection, plan)
            });
            let (selection, plan) = work.await.expect("working out names does not panic");
            let Some(this) = this.upgrade() else { return };
            this.selection.replace(Some(selection));
            if this.stale.get() {
                this.update();
            } else {
                this.show(plan);
            }
        });
    }

    /// Say that the names are being worked out if that takes a while. The files can be on a network
    /// drive that has other things to do.
    fn wait(self: &Rc<Self>) {
        glib::timeout_add_local_once(
            PATIENCE,
            glib::clone!(
                #[weak(rename_to = this)]
                self,
                move || {
                    if this.selection.borrow().is_none() {
                        this.tree.clear();
                        this.widgets.count(None);
                        this.widgets.note.set_text("");
                        this.widgets.working.set_visible(true);
                        this.present();
                    }
                }
            ),
        );
    }

    fn show(self: &Rc<Self>, plan: Plan) {
        let widgets = &self.widgets;
        widgets.working.set_visible(false);
        self.tree.show(&plan, &self.folders);
        let changed = plan.changed();
        let names = if changed == 0 {
            plan.songs.len()
        } else {
            changed
        };
        self.action.set(plan.action());
        let about = self.about(self.templates.borrow().chosen());
        widgets.about.set_text(&about);
        // It does not read as if it could be used while something is in the way.
        let failed = plan.errors() > 0;
        if failed || plan.trouble.is_some() {
            widgets.commit.set_label(verb(plan.action()));
        } else {
            widgets.commit.set_label(&command(plan.action(), names));
        }
        widgets.count(Some(&plan));
        // A file that stays for another reason has no new name.
        let all_go = plan.songs.iter().all(|row| row.to.is_some());
        let same = plan.trouble.is_none() && !failed && changed == 0 && all_go;
        widgets.note.set_text(if same {
            tr!("All files have these names already.")
        } else if failed {
            tr!("Correct the errors first.")
        } else {
            ""
        });
        let trouble = plan.trouble.clone().map(|trouble| Message {
            title: tr!("This template cannot be used now").to_owned(),
            lines: vec![trouble],
            halfway: false,
        });
        let message = self.message.take().or(trouble);
        self.tell(message.as_ref());
        self.plan.replace(Some(plan));
        // This says at once why no file can be renamed.
        if failed && message.is_none() {
            self.tree.go_to_next(State::Error);
        }
        self.update_buttons();
        self.present();
    }

    /// Show what is wrong with a file, if anything is.
    fn show_file(&self, file: Option<usize>) {
        let plan = self.plan.borrow();
        let Some(row) = file.and_then(|index| plan.as_ref()?.rows().nth(index)) else {
            self.widgets.say("", &[]);
            return;
        };
        let path = crate::ui::library::printable(&row.from.to_string_lossy());
        self.widgets
            .say(&path, &problems(row).collect::<Vec<Line>>());
    }

    /// What a template does, in a line.
    fn about(&self, template: &Template) -> String {
        let action = self.action.get();
        let Place::Folder(folder) = &template.place else {
            return match action {
                Action::Rename => only_renames(),
                Action::Move => {
                    tr!("Moves and renames inside the library folder that each file is in.")
                }
                Action::Copy => {
                    tr!("Copies and renames inside the library folder that each file is in.")
                }
            }
            .to_owned();
        };
        let outside = !self.folders.iter().any(|root| folder.starts_with(root));
        let library = editor::library_name(folder, &self.folders);
        let folder = folder.display();
        match (action, library) {
            (Action::Rename, _) => only_renames().to_owned(),
            (Action::Move, Some(library)) => {
                tr!(
                    "Moves and renames into the library folder {library}.",
                    library
                )
            }
            (Action::Move, None) if outside && self.in_library => tr!(
                "Moves and renames into {folder}. The files leave the library.",
                folder
            ),
            (Action::Move, None) => tr!("Moves and renames into {folder}.", folder),
            (Action::Copy, Some(library)) if action != template.action => tr!(
                "Copies and renames into the library folder {library}, as these files cannot be \
                 moved.",
                library
            ),
            (Action::Copy, None) if action != template.action => tr!(
                "Copies and renames into {folder}, as these files cannot be moved.",
                folder
            ),
            (Action::Copy, Some(library)) => tr!(
                "Copies and renames into the library folder {library}.",
                library
            ),
            (Action::Copy, None) => tr!("Copies and renames into {folder}.", folder),
        }
    }

    /// Say what **Undo Last Rename** does.
    fn show_last(&self) {
        let undo = &self.widgets.undo;
        undo.set_tooltip_text(Some(&match self.last.get() {
            None => tr!("There is nothing to undo").to_owned(),
            Some(Last {
                copies: true,
                songs,
            }) => tr_count!(
                // Translators: “The last one” is the last rename, which has copied files.
                "Delete the {copies} copy that the last one has made",
                "Delete the {copies} copies that the last one has made",
                copies = songs
            ),
            Some(Last { songs, .. }) => tr_count!(
                "Give the {files} file its old name and folder back",
                "Give the {files} files their old names and folders back",
                files = songs
            ),
        }));
        self.update_buttons();
    }

    fn update_buttons(&self) {
        let widgets = &self.widgets;
        let idle = self.running.borrow().is_none();
        let ready = self.plan.borrow().as_ref().is_some_and(Plan::is_ready);
        widgets.top.set_sensitive(idle);
        widgets
            .undo
            .set_sensitive(idle && self.last.get().is_some());
        widgets.commit.set_sensitive(idle && ready);
        for button in [&widgets.errors, &widgets.warnings] {
            button.set_sensitive(idle);
        }
    }

    /// Edit the chosen template, or make a new one.
    fn edit(self: &Rc<Self>, new: bool) {
        let Some(window) = self.window() else { return };
        let templates = self.templates.borrow();
        let replaces = !new && templates.is_own();
        let template = if replaces {
            templates.chosen().clone()
        } else if new {
            templates.copy(&Template::built_in()[0])
        } else {
            templates.copy(templates.chosen())
        };
        drop(templates);
        let known = editor::Known {
            custom: self.custom.clone(),
            folders: self.folders.clone(),
        };
        let taken = glib::clone!(
            #[weak(rename_to = this)]
            self,
            #[upgrade_or]
            false,
            move |name: &str| this.templates.borrow().is_taken(name, replaces)
        );
        let save = glib::clone!(
            #[weak(rename_to = this)]
            self,
            #[upgrade_or]
            Ok(()),
            move |template| {
                this.templates.borrow_mut().save(template, replaces)?;
                this.list_templates();
                this.update();
                Ok(())
            }
        );
        editor::open(&window, template, replaces, &known, taken, save);
    }

    fn export_template(&self) {
        let Some(window) = self.window() else { return };
        let list = self.templates.borrow();
        template_file::export(
            window,
            list.chosen().name.clone(),
            list.export(&self.custom),
        );
    }

    fn import_template(self: &Rc<Self>) {
        let Some(window) = self.window() else { return };
        template_file::import(
            window,
            glib::clone!(
                #[weak(rename_to = this)]
                self,
                #[upgrade_or]
                Ok(None),
                move |text| {
                    let note = this.templates.borrow_mut().import(text, &this.custom)?;
                    this.list_templates();
                    this.update();
                    Ok(note)
                }
            ),
        );
    }

    /// Delete the chosen template.
    fn delete(self: &Rc<Self>) {
        let deleted = self.templates.borrow_mut().delete();
        if let Err(error) = deleted {
            self.tell(Some(&Message {
                title: tr!("Could not delete the template").to_owned(),
                lines: vec![error],
                halfway: false,
            }));
            return;
        }
        self.list_templates();
        self.update();
    }

    /// Say what went wrong, or nothing.
    fn tell(self: &Rc<Self>, message: Option<&Message>) {
        let Some(message) = message else {
            self.widgets.say("", &[]);
            return;
        };
        let lines = message.lines.iter();
        let lines: Vec<_> = lines.map(|line| (State::Error, line.clone())).collect();
        self.widgets.say(&message.title, &lines);
        if message.halfway {
            let abandon = gtk::Button::builder()
                .label(tr!("Leave the Files as They Are"))
                .tooltip_text(tr!(
                    // Translators: {start} is how the names of these files start, in every language.
                    "Forget the earlier rename. Its files stay where they are now, and some can \
                     have names that start with {start}",
                    start = HALFWAY
                ))
                .halign(gtk::Align::Start)
                .margin_top(4)
                .build();
            abandon.connect_clicked(glib::clone!(
                #[weak(rename_to = this)]
                self,
                move |_| this.start(Renaming::Abandon)
            ));
            self.widgets.panel.append(&abandon);
        }
    }

    fn commit(self: &Rc<Self>) {
        let Some(plan) = self.plan.take().filter(Plan::is_ready) else {
            return;
        };
        self.templates.borrow().remember();
        self.start(Renaming::Do(Box::new(plan)));
    }

    fn start(&self, what: Renaming) {
        self.widgets.say("", &[]);
        let hold = Hold::new(self.window().as_ref(), tr!("Files are being renamed"));
        self.running.replace(Some(((self.run)(what), hold)));
        self.widgets.cancel.set_label(tr!("Stop"));
        self.update_buttons();
        // It stays where it is, and nothing gets the focus. A second click or Enter would stop it
        // otherwise.
        if let Some(window) = self.window() {
            gtk::prelude::GtkWindowExt::set_focus(&window, None::<&gtk::Widget>);
        }
    }

    /// Stop what runs now, if anything does. The window stays until it has ended.
    fn stop(&self) -> bool {
        let running = self.running.borrow();
        if let Some((stop, _)) = &*running {
            stop.store(true, Ordering::Relaxed);
            self.widgets.cancel.set_sensitive(false);
        }
        running.is_some()
    }

    /// Show how far the writing of files has got.
    pub(in crate::ui) fn progress(&self, progress: Progress) {
        let widgets = &self.widgets;
        widgets.bar.set_visible(true);
        widgets.note.set_visible(false);
        #[expect(clippy::cast_precision_loss, reason = "it is only drawn")]
        widgets
            .bar
            .set_fraction(progress.done as f64 / progress.total.max(1) as f64);
        let about = tr!("Copying and comparing the files");
        widgets.bar.set_tooltip_text(Some(about));
        widgets.bar.update_property(&[Property::Label(about)]);
    }

    /// The files have their new names, and it is too late to stop.
    pub(in crate::ui) fn committed(&self) {
        self.widgets.cancel.set_sensitive(false);
    }

    /// Take what came of a job. The window closes once the files have their new names.
    pub(in crate::ui) fn ended(self: &Rc<Self>, renamed: &Renamed, last: Option<Last>) {
        self.running.take();
        self.last.set(last);
        let widgets = &self.widgets;
        widgets.bar.set_visible(false);
        widgets.note.set_visible(true);
        widgets.cancel.set_label(tr!("Cancel"));
        widgets.cancel.set_sensitive(true);
        self.show_last();
        let message = match renamed {
            Renamed::Done { .. } => {
                if let Some(window) = self.window() {
                    window.close();
                }
                return;
            }
            Renamed::Recovered | Renamed::Abandoned | Renamed::Refused(Refused::NotReady) => None,
            // The preview is made again below, of the files as they are now.
            Renamed::Refused(Refused::Outdated(changed)) => Some(Message {
                title: tr!("The files have changed").to_owned(),
                lines: vec![changed.clone()],
                halfway: false,
            }),
            Renamed::NotUndone(reasons) => Some(Message {
                title: tr!("The last rename cannot be undone").to_owned(),
                lines: reasons.clone(),
                halfway: false,
            }),
            Renamed::Failed(failure) => Some(self.explain(failure)),
        };
        self.message.replace(message);
        // The files may have changed.
        if let Some(selection) = &mut *self.selection.borrow_mut() {
            selection.refresh();
        }
        self.update();
    }

    fn explain(&self, failure: &Failure) -> Message {
        let (title, text) = match failure {
            Failure::Stopped => (
                tr!("Stopped").to_owned(),
                tr!("Nothing was changed.").to_owned(),
            ),
            Failure::Space {
                needed,
                left,
                place,
            } => {
                let [needed, left] = [needed, left].map(|size| glib::format_size(*size));
                let text = tr!(
                    // Translators: {needed} and {left} are sizes such as 2.5 GB. {place} is the path
                    // of a folder.
                    "The files need {needed}, and {place} has {left} left. Nothing was changed.",
                    needed,
                    place = place.display(),
                    left
                );
                (tr!("Not enough space").to_owned(), text)
            }
            Failure::Failed { path, reason } => (
                match self.action.get() {
                    Action::Rename => tr!("Could not rename the files"),
                    Action::Move => tr!("Could not move the files"),
                    Action::Copy => tr!("Could not copy the files"),
                }
                .to_owned(),
                tr!(
                    "{path}: {reason}. Nothing was changed.",
                    path = path.display(),
                    reason
                ),
            ),
            Failure::Stuck(reason) => (
                tr!("An earlier rename is still halfway").to_owned(),
                tr!(
                    "The app was interrupted, and cannot finish it or put its files back now: \
                     {reason}. It tries again when you open this window, when the library is \
                     refreshed (F5), and when it starts.",
                    reason
                ),
            ),
        };
        Message {
            title,
            lines: vec![text],
            halfway: matches!(failure, Failure::Stuck(_)),
        }
    }
}

fn only_renames() -> &'static str {
    tr!("Only renames. The files stay in their folders.")
}

fn verb(action: Action) -> &'static str {
    match action {
        Action::Rename => tr!("Rename"),
        Action::Move => tr!("Move"),
        Action::Copy => tr!("Copy"),
    }
}

/// What the button says for this many files.
fn command(action: Action, files: usize) -> String {
    match action {
        Action::Rename => tr_count!("Rename {files} File", "Rename {files} Files", files),
        Action::Move => tr_count!("Move {files} File", "Move {files} Files", files),
        Action::Copy => tr_count!("Copy {files} File", "Copy {files} Files", files),
    }
}

/// The headings of the choice, for the templates before and from `first` on.
fn headers(first: usize) -> gtk::SignalListItemFactory {
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_bind(move |_, header| {
        let header = header.downcast_ref::<gtk::ListHeader>().expect("header");
        let name = if (header.start() as usize) < first {
            tr!(
                // Translators: The heading of the templates that come with the app.
                "Built-in"
            )
        } else {
            tr!(
                // Translators: The heading of the templates that the user has made.
                "Your own"
            )
        };
        let label = gtk::Label::builder()
            .label(name)
            .xalign(0.0)
            .css_classes(["dim-label"])
            .build();
        header.set_child(Some(&label));
    });
    factory
}
