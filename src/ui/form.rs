use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

use gtk::{gdk, glib, prelude::*, subclass::prelude::ObjectSubclassIsExt};
use slop_media_organizer::grid::{FieldId, FormSummary, SharedValue};

use super::Canvas;

const ROWS_PER_TICK: usize = 4096;

// The displayed summary can lag selection changes until the deferred refresh.
type Selection = (u64, u64);

fn selection(canvas: &Canvas) -> Selection {
    let imp = canvas.imp();
    (
        imp.grid_generation.get(),
        imp.grid().borrow().selection_revision(),
    )
}

const MIXED: &str = "Multiple values";

#[derive(Default)]
struct Edit {
    baseline: RefCell<Option<String>>,
    clear: Cell<bool>,
}

impl Edit {
    fn changed(&self, entry: &gtk::Entry) -> bool {
        self.clear.get()
            || entry.text().as_str() != self.baseline.borrow().as_deref().unwrap_or_default()
    }

    fn restore(&self, entry: &gtk::Entry) {
        let baseline = self.baseline.borrow().clone();
        entry.set_text(baseline.as_deref().unwrap_or_default());
        self.clear.set(false);
        entry.set_placeholder_text(baseline.is_none().then_some(MIXED));
    }
}

struct Row {
    field: FieldId,
    entry: gtk::Entry,
    edit: Rc<Edit>,
    commit: Box<dyn Fn(&gtk::Entry)>,
}

impl Row {
    fn new(
        canvas: &Canvas,
        content: &gtk::Box,
        field: FieldId,
        title: &str,
        displayed: &Rc<Cell<Option<Selection>>>,
    ) -> Self {
        let label = gtk::Label::builder()
            .label(title)
            .xalign(0.0)
            .width_chars(13)
            .wrap(true)
            .build();
        let entry = gtk::Entry::builder()
            .width_chars(15)
            .hexpand(true)
            .editable(false)
            .build();
        label.set_mnemonic_widget(Some(&entry));
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        row.append(&label);
        row.append(&entry);
        content.append(&row);

        let edit = Rc::new(Edit::default());
        entry.connect_changed({
            let edit = Rc::clone(&edit);
            move |entry| {
                edit.clear.set(false);
                entry.set_placeholder_text(edit.baseline.borrow().is_none().then_some(MIXED));
            }
        });
        let commit = {
            let canvas = canvas.downgrade();
            let displayed = Rc::clone(displayed);
            let edit = Rc::clone(&edit);
            move |entry: &gtk::Entry| {
                if entry.is_editable()
                    && edit.changed(entry)
                    && let Some(canvas) = canvas.upgrade()
                    && displayed.get() == Some(selection(&canvas))
                {
                    let text = entry.text();
                    edit.clear.set(false);
                    *edit.baseline.borrow_mut() = Some(text.to_string());
                    entry.set_placeholder_text(None);
                    canvas.imp().apply_form_field(field, &text);
                }
            }
        };
        entry.connect_activate({
            let canvas = canvas.downgrade();
            let commit = commit.clone();
            move |entry| {
                commit(entry);
                // Enter gives no other command that a refusal could stop.
                if let Some(canvas) = canvas.upgrade() {
                    canvas.imp().note_refusal(true);
                }
            }
        });
        let focus = gtk::EventControllerFocus::new();
        focus.connect_leave(glib::clone!(
            #[weak]
            entry,
            #[strong]
            commit,
            move |_| commit(&entry)
        ));
        entry.add_controller(focus);

        let keys = gtk::EventControllerKey::new();
        keys.connect_key_pressed({
            let edit = Rc::clone(&edit);
            let entry = entry.downgrade();
            move |_, key, _, _| {
                if let Some(entry) = entry.upgrade() {
                    if key == gdk::Key::Escape {
                        edit.restore(&entry);
                        return glib::Propagation::Stop;
                    }
                    if matches!(key, gdk::Key::Delete | gdk::Key::BackSpace)
                        && entry.is_editable()
                        && entry.text().is_empty()
                        && edit.baseline.borrow().is_none()
                    {
                        edit.clear.set(true);
                        entry.set_placeholder_text(None);
                        return glib::Propagation::Stop;
                    }
                }
                glib::Propagation::Proceed
            }
        });
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        entry.add_controller(keys);
        Self {
            field,
            entry,
            edit,
            commit: Box::new(commit),
        }
    }
}

pub(super) fn panel(
    canvas: &Canvas,
    toggle: &gtk::ToggleButton,
    layout: &gtk::Box,
) -> gtk::ScrolledWindow {
    let content = gtk::Box::new(gtk::Orientation::Vertical, 6);
    content.set_margin_top(8);
    content.set_margin_bottom(8);
    content.set_margin_start(10);
    content.set_margin_end(10);
    let status = gtk::Label::new(None);
    status.set_wrap(true);
    content.append(&status);
    let panel = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .min_content_width(295)
        .visible(false)
        .child(&content)
        .build();
    panel.update_property(&[gtk::accessible::Property::Label("Selected files’ tags")]);

    bind_toggle(canvas, toggle, layout, &panel);

    watch_grid(canvas, &panel, &content, &status);
    panel
}

fn watch_grid(
    canvas: &Canvas,
    panel: &gtk::ScrolledWindow,
    content: &gtk::Box,
    status: &gtk::Label,
) {
    let rows = Rc::new(RefCell::new(Vec::<Row>::new()));
    bind_commit(canvas, &rows);
    let source = Rc::new(RefCell::new(None::<glib::SourceId>));
    let displayed = Rc::new(Cell::new(None));
    let generation = Rc::new(Cell::new(None));
    let schedule = {
        let canvas = canvas.downgrade();
        let panel = panel.downgrade();
        let content = content.clone();
        let status = status.clone();
        let source = Rc::clone(&source);
        move || {
            if source.borrow().is_some() || !panel.upgrade().is_some_and(|panel| panel.is_mapped())
            {
                return;
            }
            let canvas = canvas.clone();
            let content = content.clone();
            let status = status.clone();
            let rows = Rc::clone(&rows);
            let displayed = Rc::clone(&displayed);
            let generation = Rc::clone(&generation);
            let active = Rc::clone(&source);
            let mut revision = None;
            let mut summary: Option<FormSummary> = None;
            source.replace(Some(glib::timeout_add_local(
                Duration::from_millis(8),
                move || {
                    let Some(canvas) = canvas.upgrade() else {
                        active.take();
                        return glib::ControlFlow::Break;
                    };
                    let imp = canvas.imp();
                    let current = imp.grid_revision.get();
                    let grid_generation = imp.grid_generation.get();
                    let rebuild = generation.get() != Some(grid_generation);
                    let (target, fields, finished) = {
                        let grid = imp.grid().borrow();
                        let target = (grid_generation, grid.selection_revision());
                        let fields = rebuild.then(|| {
                            grid.tag_fields()
                                .map(|field| (field, grid.title(field).into_owned()))
                                .collect::<Vec<_>>()
                        });
                        if revision != Some(current) {
                            revision = Some(current);
                            summary = Some(grid.form_summary());
                        }
                        let summary = summary.as_mut().expect("a summary is pending");
                        let finished = summary.advance(&grid, ROWS_PER_TICK).is_some();
                        (target, fields, finished.then(|| grid.rows() == 0))
                    };
                    let mut rows = rows.borrow_mut();
                    if let Some(fields) = fields {
                        while let Some(child) = status.next_sibling() {
                            content.remove(&child);
                        }
                        *rows = fields
                            .into_iter()
                            .map(|(field, title)| {
                                Row::new(&canvas, &content, field, &title, &displayed)
                            })
                            .collect();
                        generation.set(Some(grid_generation));
                    }
                    let Some(empty) = finished else {
                        if displayed.get() != Some(target) {
                            for row in rows.iter() {
                                row.entry.set_editable(false);
                            }
                        }
                        status.set_text("Reading selected tags…");
                        return glib::ControlFlow::Continue;
                    };
                    let completed = summary.take().expect("a summary is pending");
                    show_summary(&rows, &displayed, target, &status, completed, empty);
                    if imp.grid_revision.get() == current {
                        active.take();
                        glib::ControlFlow::Break
                    } else {
                        glib::ControlFlow::Continue
                    }
                },
            )));
        }
    };
    panel.connect_map({
        let schedule = schedule.clone();
        move |_| schedule()
    });
    panel.connect_unmap(move |_| {
        if let Some(source) = source.take() {
            source.remove();
        }
    });
    canvas.connect_local("grid-changed", false, move |_| {
        schedule();
        None
    });
}

fn bind_commit(canvas: &Canvas, rows: &Rc<RefCell<Vec<Row>>>) {
    canvas.connect_local("commit-form", false, {
        let rows = Rc::downgrade(rows);
        move |_| {
            if let Some(rows) = rows.upgrade() {
                for row in rows.borrow().iter() {
                    if row.edit.changed(&row.entry) {
                        (row.commit)(&row.entry);
                    }
                }
            }
            None
        }
    });
}

fn show_summary(
    rows: &[Row],
    displayed: &Cell<Option<Selection>>,
    target: Selection,
    status: &gtk::Label,
    summary: FormSummary,
    empty: bool,
) {
    for (row, (field, state)) in rows.iter().zip(summary.into_fields()) {
        debug_assert_eq!(row.field, field);
        if displayed.get() != Some(target) || !row.edit.changed(&row.entry) {
            *row.edit.baseline.borrow_mut() = match state.value {
                SharedValue::Shared(value) => Some(value.replace('\0', "␀")),
                SharedValue::Empty => Some(String::new()),
                SharedValue::Mixed => None,
            };
            row.edit.restore(&row.entry);
        }
        row.entry.set_editable(state.editable);
    }
    displayed.set(Some(target));
    status.set_text(if rows.is_empty() || empty {
        "No files selected"
    } else {
        "Selected files’ tags"
    });
}

fn bind_toggle(
    canvas: &Canvas,
    toggle: &gtk::ToggleButton,
    layout: &gtk::Box,
    panel: &gtk::ScrolledWindow,
) {
    toggle.connect_toggled(glib::clone!(
        #[weak]
        panel,
        #[weak]
        canvas,
        move |toggle| {
            if toggle.is_active() {
                canvas.commit_edit();
                panel.set_visible(true);
            } else {
                canvas.grab_focus();
                panel.set_visible(false);
            }
        }
    ));
    let shortcut = gtk::ShortcutController::new();
    shortcut.set_scope(gtk::ShortcutScope::Managed);
    shortcut.add_shortcut(gtk::Shortcut::new(
        gtk::ShortcutTrigger::parse_string("<Control><Shift>e"),
        Some(gtk::CallbackAction::new(glib::clone!(
            #[weak]
            toggle,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_, _| {
                toggle.set_active(!toggle.is_active());
                glib::Propagation::Stop
            }
        ))),
    ));
    layout.add_controller(shortcut);
}

#[cfg(test)]
pub(super) fn smoke() {
    use slop_media_organizer::{
        grid::{Grid, Position, Select},
        synthetic::Synthetic,
    };

    let view = super::build(Grid::new(Box::new(Synthetic::new(3))));
    let window = gtk::Window::builder().child(&view.layout).build();
    let workspace = view.layout.first_child().unwrap();
    let panel = workspace
        .last_child()
        .and_downcast::<gtk::ScrolledWindow>()
        .unwrap();
    let content = panel
        .child()
        .and_downcast::<gtk::Viewport>()
        .unwrap()
        .child()
        .unwrap();
    let artist = |row| Position { row, column: 2 };
    view.canvas.with_grid(|grid| {
        grid.select(artist(0), Select::Replace);
        grid.select(artist(1), Select::Extend);
    });
    let original = view.canvas.with_grid(|grid| {
        [
            grid.text(artist(0)).into_owned(),
            grid.text(artist(1)).into_owned(),
        ]
    });
    window.present();
    panel.set_visible(true);
    super::wait_for(|| content.first_child().unwrap().next_sibling().is_some());
    let title = content
        .first_child()
        .unwrap()
        .next_sibling()
        .unwrap()
        .last_child()
        .and_downcast::<gtk::Entry>()
        .unwrap();
    assert_eq!(title.placeholder_text().as_deref(), Some("Multiple values"));
    assert!(title.is_editable());
    assert!(gtk::test_accessible_has_relation(
        &title,
        gtk::AccessibleRelation::LabelledBy
    ));
    let controllers = title.observe_controllers();
    let keys = (0..controllers.n_items())
        .find_map(|index| {
            controllers
                .item(index)
                .and_downcast::<gtk::EventControllerKey>()
        })
        .unwrap();
    let press = |key: gdk::Key| {
        assert!(
            keys.emit_by_name::<bool>("key-pressed", &[&key, &0_u32, &gdk::ModifierType::empty()],)
        );
    };
    title.set_text("x");
    title.set_text("");
    assert_eq!(title.placeholder_text().as_deref(), Some(MIXED));
    title.emit_activate();
    assert_eq!(view.canvas.pending_edits(), 0);

    press(gdk::Key::Delete);
    assert_eq!(title.placeholder_text().as_deref().unwrap_or_default(), "");
    press(gdk::Key::Escape);
    assert_eq!(title.placeholder_text().as_deref(), Some(MIXED));
    title.emit_activate();
    assert_eq!(view.canvas.pending_edits(), 0);

    press(gdk::Key::BackSpace);
    assert_eq!(title.placeholder_text().as_deref().unwrap_or_default(), "");
    title.emit_activate();
    view.canvas.with_grid(|grid| {
        assert_eq!(grid.pending_edits(), 2);
        for row in 0..2 {
            assert_eq!(grid.text(Position { row, column: 1 }), "");
        }
        assert_eq!(grid.undo(), 2);
    });
    super::wait_for(|| title.placeholder_text().as_deref() == Some(MIXED));

    title.set_text("New title");
    assert_eq!(view.canvas.pending_edits(), 0);
    view.canvas.commit_edit();
    view.canvas.with_grid(|grid| {
        assert_eq!(grid.pending_edits(), 2);
        for row in 0..2 {
            assert_eq!(grid.text(Position { row, column: 1 }), "New title");
            assert_eq!(grid.text(artist(row)), original[row as usize]);
        }
        assert_eq!(grid.undo(), 2);
    });
    super::wait_for(|| title.placeholder_text().as_deref() == Some("Multiple values"));
    window.close();
}
