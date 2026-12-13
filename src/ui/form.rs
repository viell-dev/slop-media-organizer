use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

use gtk::{gdk, glib, prelude::*, subclass::prelude::ObjectSubclassIsExt};
use slop_media_organizer::grid::{FieldId, FormSummary, SharedValue};

use super::Canvas;

const ROWS_PER_TICK: usize = 4096;

type Selection = (u64, u64);

fn selection(canvas: &Canvas) -> Selection {
    let imp = canvas.imp();
    (
        imp.grid_generation.get(),
        imp.grid().borrow().selection_revision(),
    )
}

struct Row {
    field: FieldId,
    entry: gtk::Entry,
    baseline: Rc<RefCell<String>>,
    dirty: Rc<Cell<bool>>,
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
        entry.update_relation(&[gtk::accessible::Relation::LabelledBy(&[label.upcast_ref()])]);
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        row.append(&label);
        row.append(&entry);
        content.append(&row);

        let dirty = Rc::new(Cell::new(false));
        entry.connect_changed({
            let dirty = Rc::clone(&dirty);
            move |_| dirty.set(true)
        });
        let baseline = Rc::new(RefCell::new(String::new()));
        let commit = {
            let canvas = canvas.downgrade();
            let dirty = Rc::clone(&dirty);
            let displayed = Rc::clone(displayed);
            let baseline = Rc::clone(&baseline);
            move |entry: &gtk::Entry| {
                if dirty.replace(false)
                    && let Some(canvas) = canvas.upgrade()
                    && displayed.get() == Some(selection(&canvas))
                {
                    let text = entry.text();
                    canvas
                        .imp()
                        .run_bulk(|grid| grid.apply_form_field(field, &text));
                    *baseline.borrow_mut() = text.to_string();
                    entry.set_placeholder_text(None);
                }
            }
        };
        entry.connect_activate(commit.clone());
        let focus = gtk::EventControllerFocus::new();
        focus.connect_leave(glib::clone!(
            #[weak]
            entry,
            move |_| commit(&entry)
        ));
        entry.add_controller(focus);

        let keys = gtk::EventControllerKey::new();
        keys.connect_key_pressed({
            let dirty = Rc::clone(&dirty);
            let baseline = Rc::clone(&baseline);
            let entry = entry.downgrade();
            move |_, key, _, _| {
                if let Some(entry) = entry.upgrade() {
                    if key == gdk::Key::Escape {
                        entry.set_text(&baseline.borrow());
                        dirty.set(false);
                        return glib::Propagation::Stop;
                    }
                    if matches!(key, gdk::Key::Delete | gdk::Key::BackSpace)
                        && entry.is_editable()
                        && entry.text().is_empty()
                        && entry.placeholder_text().is_some()
                    {
                        dirty.set(true);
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
            baseline,
            dirty,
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

    let displayed = Rc::new(Cell::new(None));
    let mut rows: Vec<Row> = Vec::new();
    let mut revision = None;
    let mut summary: Option<FormSummary> = None;
    glib::timeout_add_local(Duration::from_millis(8), {
        let canvas = canvas.downgrade();
        let panel = panel.downgrade();
        move || {
            let (Some(canvas), Some(panel)) = (canvas.upgrade(), panel.upgrade()) else {
                return glib::ControlFlow::Break;
            };
            if !panel.is_mapped() {
                revision = None;
                summary = None;
                return glib::ControlFlow::Continue;
            }
            let imp = canvas.imp();
            let target = selection(&canvas);
            let current = (target.0, imp.grid_revision.get());
            let grid = imp.grid().borrow();
            if revision != Some(current) {
                if revision.is_none_or(|old| old.0 != current.0) {
                    while let Some(child) = status.next_sibling() {
                        content.remove(&child);
                    }
                    rows = grid
                        .tag_fields()
                        .map(|field| {
                            Row::new(&canvas, &content, field, &grid.title(field), &displayed)
                        })
                        .collect();
                }
                if displayed.get() != Some(target) {
                    for row in &rows {
                        row.dirty.set(false);
                        row.entry.set_editable(false);
                    }
                }
                status.set_text("Reading selected tags…");
                revision = Some(current);
                summary = Some(grid.form_summary());
            }
            if let Some(fields) = summary
                .as_mut()
                .and_then(|summary| summary.advance(&grid, ROWS_PER_TICK))
            {
                for (row, (field, state)) in rows.iter().zip(fields) {
                    debug_assert_eq!(row.field, *field);
                    if !row.dirty.get() {
                        let value = match &state.value {
                            SharedValue::Shared(value) => value.replace('\0', "␀"),
                            _ => String::new(),
                        };
                        row.entry.set_text(&value);
                        *row.baseline.borrow_mut() = value;
                        row.entry.set_placeholder_text(
                            (state.value == SharedValue::Mixed).then_some("Multiple values"),
                        );
                        row.dirty.set(false);
                    }
                    row.entry.set_editable(state.editable);
                }
                displayed.set(Some(target));
                status.set_text(if rows.is_empty() || grid.rows() == 0 {
                    "No files selected"
                } else {
                    "Selected files’ tags"
                });
                summary = None;
            }
            glib::ControlFlow::Continue
        }
    });
    panel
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
    title.set_text("New title");
    title.emit_activate();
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
