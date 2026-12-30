//! Lists whose rows the user puts in order: with buttons, with Alt+Up and Alt+Down, and by
//! dragging one onto another.

mod together;

pub(super) use self::together::Together;

use std::rc::Rc;

use gtk::{gdk, glib, prelude::*};
use media_organizer::tr;

/// Moves the rows of a list.
#[derive(Clone)]
pub(super) struct Reorder {
    list: glib::WeakRef<gtk::ListBox>,
    moved: Rc<dyn Fn(usize, usize, Motion) -> Option<usize>>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Motion {
    Step,
    Drop,
}

impl Reorder {
    /// Let the rows of `list` be dragged, and have `moved` follow each move, however it was made.
    pub(super) fn new(list: &gtk::ListBox, moved: impl Fn(usize, usize) + 'static) -> Self {
        Self::within(list, move |from, to| {
            moved(from, to);
            to
        })
    }

    /// Do the same where a row cannot be moved to every index. `moved` gets the index a row has and
    /// the one it was moved to, and returns the one it gets.
    pub(super) fn within(
        list: &gtk::ListBox,
        moved: impl Fn(usize, usize) -> usize + 'static,
    ) -> Self {
        Self::managed(list, move |from, to, _| Some(moved(from, to)))
    }

    /// Return the destination for a plain row, or None to handle selection and focus in the
    /// callback, as when moving a whole group.
    pub(super) fn managed(
        list: &gtk::ListBox,
        moved: impl Fn(usize, usize, Motion) -> Option<usize> + 'static,
    ) -> Self {
        let this = Self {
            list: list.downgrade(),
            moved: Rc::new(moved),
        };
        this.install_drag(list);
        this
    }

    /// Add the buttons that move the selected row to `buttons`. The tooltips say what that does.
    pub(super) fn add_buttons(&self, buttons: &gtk::Box, up: &str, down: &str) {
        Self::shared_buttons(std::slice::from_ref(self), buttons, up, down);
    }

    /// One set of buttons for lists that share one selection.
    pub(super) fn shared_buttons(lists: &[Self], buttons: &gtk::Box, up: &str, down: &str) {
        for (label, tooltip, step) in [(tr!("Move Up"), up, -1), (tr!("Move Down"), down, 1)] {
            let button = gtk::Button::builder()
                .label(label)
                .tooltip_text(tooltip)
                .build();
            if let [one] = lists
                && let Some(list) = one.list.upgrade()
                && list.selection_mode() == gtk::SelectionMode::Multiple
            {
                button.set_sensitive(list.selected_rows().len() == 1);
                list.connect_selected_rows_changed(glib::clone!(
                    #[weak]
                    button,
                    move |list| button.set_sensitive(list.selected_rows().len() == 1)
                ));
            }
            let lists = lists.to_vec();
            button.connect_clicked(move |_| {
                for list in &lists {
                    list.move_selected(step);
                }
            });
            buttons.append(&button);
        }
    }

    /// Alt+Up and Alt+Down, for the widget they are to work in.
    pub(super) fn keys(&self) -> gtk::EventControllerKey {
        let keys = gtk::EventControllerKey::new();
        let this = self.clone();
        keys.connect_key_pressed(move |_, key, _, modifiers| {
            let step = match key {
                _ if !modifiers.contains(gdk::ModifierType::ALT_MASK) => 0,
                gdk::Key::Up | gdk::Key::KP_Up => -1,
                gdk::Key::Down | gdk::Key::KP_Down => 1,
                _ => 0,
            };
            if step == 0 {
                return glib::Propagation::Proceed;
            }
            this.move_selected(step);
            glib::Propagation::Stop
        });
        keys
    }

    fn move_selected(&self, step: i32) {
        let row = self
            .list
            .upgrade()
            .and_then(|list| match list.selected_rows().as_slice() {
                [row] => Some(row.clone()),
                _ => None,
            });
        if let Some(row) = row {
            self.move_row(row.index(), row.index() + step, Motion::Step);
        }
    }

    /// Move a row and select it. A move past either end does nothing.
    fn move_row(&self, from: i32, to: i32, motion: Motion) {
        let Some(list) = self.list.upgrade() else {
            return;
        };
        let (Some(row), Some(_)) = (list.row_at_index(from), list.row_at_index(to)) else {
            return;
        };
        if let (Ok(source), Ok(target)) = (usize::try_from(from), usize::try_from(to))
            && source != target
        {
            let Some(target) = (self.moved)(source, target, motion) else {
                return;
            };
            if source != target {
                // GTK cannot select a row again that was selected when it left the list.
                list.unselect_row(&row);
                list.remove(&row);
                list.insert(&row, i32::try_from(target).unwrap_or(to));
            }
        }
        list.select_row(Some(&row));
        row.grab_focus();
    }

    /// Let a row be dragged onto another to take its place.
    fn install_drag(&self, list: &gtk::ListBox) {
        let source = gtk::DragSource::builder()
            .actions(gdk::DragAction::MOVE)
            .build();
        source.connect_prepare(glib::clone!(
            #[weak]
            list,
            #[upgrade_or]
            None,
            move |source, _, y| {
                let row = row_at(&list, y)?;
                source.set_icon(Some(&gtk::WidgetPaintable::new(Some(&row))), 0, 0);
                Some(gdk::ContentProvider::for_value(&row.to_value()))
            }
        ));
        list.add_controller(source);

        let target = gtk::DropTarget::new(gtk::ListBoxRow::static_type(), gdk::DragAction::MOVE);
        target.connect_motion(glib::clone!(
            #[weak]
            list,
            #[upgrade_or]
            gdk::DragAction::empty(),
            move |_, _, y| {
                match row_at(&list, y) {
                    Some(row) => list.drag_highlight_row(&row),
                    None => list.drag_unhighlight_row(),
                }
                gdk::DragAction::MOVE
            }
        ));
        target.connect_leave(glib::clone!(
            #[weak]
            list,
            move |_| list.drag_unhighlight_row()
        ));
        let this = self.clone();
        target.connect_drop(glib::clone!(
            #[weak]
            list,
            #[upgrade_or]
            false,
            move |_, value, _, y| {
                list.drag_unhighlight_row();
                let (Ok(from), Some(row)) = (value.get::<gtk::ListBoxRow>(), row_at(&list, y))
                else {
                    return false;
                };
                if from.parent().as_ref() != Some(list.upcast_ref()) {
                    return false;
                }
                this.move_row(from.index(), row.index(), Motion::Drop);
                true
            }
        ));
        list.add_controller(target);
    }
}

fn row_at(list: &gtk::ListBox, y: f64) -> Option<gtk::ListBoxRow> {
    #[expect(
        clippy::cast_possible_truncation,
        reason = "pointer positions are small"
    )]
    list.row_at_y(y.round() as i32)
}
