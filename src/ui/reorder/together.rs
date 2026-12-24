//! Lists where all selected rows move at once: with buttons, with Alt+Up and Alt+Down, and by
//! dragging one of them. The rows stay the same widgets, so the selection, the focus and the scroll
//! position stay too.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
};

use gtk::{gdk, glib, prelude::*};

/// How close to the end of the visible part of the list a drag scrolls it.
const SCROLL_ZONE: f64 = 24.0;

/// The row that a drag would insert the others before, or after for the end of the list.
const MARKS: [&str; 2] = ["insert-before", "insert-after"];

/// A drag of the selected rows.
#[derive(Clone, Copy)]
struct Drag {
    /// Where the pointer is below the top of the visible part.
    y: f64,
    /// How many rows are above the place where the selected ones would go.
    gap: usize,
}

/// Moves the selected rows of a list.
pub(in crate::ui) struct Together {
    list: gtk::ListBox,
    /// Where the button was pressed, for as long as it can drag.
    pressed: Cell<Option<f64>>,
    drag: Cell<Option<Drag>>,
    moved: RefCell<Option<Box<dyn Fn()>>>,
    /// The buttons, and whether each moves rows up.
    buttons: RefCell<Vec<(gtk::Button, bool)>>,
}

impl Together {
    pub(in crate::ui) fn new(list: &gtk::ListBox) -> Rc<Self> {
        list.set_selection_mode(gtk::SelectionMode::Multiple);
        let this = Rc::new(Self {
            list: list.clone(),
            pressed: Cell::default(),
            drag: Cell::default(),
            moved: RefCell::default(),
            buttons: RefCell::default(),
        });
        list.connect_selected_rows_changed(glib::clone!(
            #[weak]
            this,
            move |_| this.update_buttons()
        ));
        this.install_drag();
        this
    }

    /// Call `moved` after rows were moved.
    pub(in crate::ui) fn connect_moved(&self, moved: impl Fn() + 'static) {
        self.moved.replace(Some(Box::new(moved)));
    }

    /// Buttons that move the selected rows up and down, while there is room for that.
    pub(in crate::ui) fn buttons(self: &Rc<Self>, up: &str, down: &str) -> [gtk::Button; 2] {
        [("Move Up", up, true), ("Move Down", down, false)].map(|(label, tooltip, up)| {
            let button = gtk::Button::builder()
                .label(label)
                .tooltip_text(tooltip)
                .build();
            button.connect_clicked(glib::clone!(
                #[weak(rename_to = this)]
                self,
                move |_| this.step(up)
            ));
            self.buttons.borrow_mut().push((button.clone(), up));
            self.update_buttons();
            button
        })
    }

    fn update_buttons(&self) {
        let selected = self.selected();
        for (button, up) in &*self.buttons.borrow() {
            button.set_sensitive(stepped(&selected, *up).is_some());
        }
    }

    /// Alt+Up and Alt+Down, and Escape for a drag, for the window that the list is in.
    pub(in crate::ui) fn keys(self: &Rc<Self>) -> gtk::EventControllerKey {
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        keys.connect_key_pressed(glib::clone!(
            #[weak(rename_to = this)]
            self,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_, key, _, modifiers| {
                let alt = modifiers.contains(gdk::ModifierType::ALT_MASK);
                match key {
                    gdk::Key::Escape if this.drag.get().is_some() => {
                        this.stop_drag();
                        // The button is still held.
                        this.pressed.set(None);
                    }
                    gdk::Key::Up | gdk::Key::KP_Up if alt => this.step(true),
                    gdk::Key::Down | gdk::Key::KP_Down if alt => this.step(false),
                    _ => return glib::Propagation::Proceed,
                }
                glib::Propagation::Stop
            }
        ));
        keys
    }

    /// Whether each row is selected.
    fn selected(&self) -> Vec<bool> {
        rows(&self.list).map(|row| row.is_selected()).collect()
    }

    /// Move each selected row by one. Those that are already at that end stay.
    fn step(&self, up: bool) {
        let Some(order) = stepped(&self.selected(), up) else {
            return;
        };
        self.move_rows(&order);
        // Follow the first of them in that direction, as far as it would leave the view.
        let mut selected = self.list.selected_rows().into_iter();
        let row = if up { selected.next() } else { selected.last() };
        if let (Some(row), Some(view)) = (row, self.list.adjustment())
            && let Some(bounds) = row.compute_bounds(&self.list)
        {
            // The rows get their new places later, but they all have the same height.
            let height = f64::from(bounds.height());
            let top = f64::from(row.index()) * height;
            view.clamp_page(top, top + height);
        }
    }

    /// Move the rows as the user wants. The order has their present places.
    fn move_rows(&self, order: &[usize]) {
        let rows: Vec<_> = rows(&self.list).collect();
        self.arrange(order.iter().map(|&index| rows[index].clone()));
        if let Some(moved) = &*self.moved.borrow() {
            moved();
        }
    }

    /// Put all rows in this order. They stay selected and focused as they are.
    pub(in crate::ui) fn arrange(&self, order: impl Iterator<Item = gtk::ListBoxRow>) {
        let places: HashMap<_, usize> = order.zip(0..).collect();
        self.list
            .set_sort_func(move |a, b| places[a].cmp(&places[b]).into());
        self.list.unset_sort_func();
        self.update_buttons();
    }

    fn install_drag(self: &Rc<Self>) {
        let drag = gtk::GestureDrag::new();
        drag.set_button(gdk::BUTTON_PRIMARY);
        drag.connect_drag_begin(glib::clone!(
            #[weak(rename_to = this)]
            self,
            move |_, _, y| this.pressed.set(Some(y))
        ));
        drag.connect_drag_update(glib::clone!(
            #[weak(rename_to = this)]
            self,
            move |gesture, dx, dy| {
                let Some(y) = this.pressed.get() else {
                    return;
                };
                if this.drag.get().is_none() {
                    let (dx, dy) = (pixel(dx), pixel(dy));
                    if !this.list.drag_check_threshold(0, 0, dx, dy) || !this.start_drag(y) {
                        return;
                    }
                    gesture.set_state(gtk::EventSequenceState::Claimed);
                }
                this.drag_to(y + dy);
            }
        ));
        drag.connect_drag_end(glib::clone!(
            #[weak(rename_to = this)]
            self,
            move |_, _, _| {
                if let Some(Drag { gap, .. }) = this.drag.get() {
                    this.stop_drag();
                    if let Some(order) = inserted(&this.selected(), gap) {
                        this.move_rows(&order);
                    }
                }
            }
        ));
        drag.connect_cancel(glib::clone!(
            #[weak(rename_to = this)]
            self,
            move |_, _| this.stop_drag()
        ));
        self.list.add_controller(drag);
    }

    /// Start to drag the selected rows by the one at `y`, or only that one if it is not selected.
    fn start_drag(self: &Rc<Self>, y: f64) -> bool {
        let Some(row) = self.list.row_at_y(pixel(y)) else {
            return false;
        };
        if !row.is_selected() {
            self.list.unselect_all();
            self.list.select_row(Some(&row));
        }
        self.drag.set(Some(Drag { y: 0.0, gap: 0 }));
        self.list.set_cursor_from_name(Some("grabbing"));
        let this = Rc::downgrade(self);
        self.list.add_tick_callback(move |_, _| {
            this.upgrade()
                .map_or(glib::ControlFlow::Break, |this| this.scroll())
        });
        true
    }

    /// How far the list is scrolled.
    fn top(&self) -> f64 {
        self.list.adjustment().map_or(0.0, |view| view.value())
    }

    /// Follow the pointer to `y` in the list.
    fn drag_to(&self, y: f64) {
        let mut gap = 0;
        for row in rows(&self.list) {
            row.remove_css_class(MARKS[0]);
            row.remove_css_class(MARKS[1]);
            let bounds = row.compute_bounds(&self.list);
            if bounds.is_some_and(|bounds| f64::from(bounds.center().y()) < y) {
                gap += 1;
            }
        }
        let index = i32::try_from(gap).expect("a list has few rows");
        if let Some(row) = self.list.row_at_index(index) {
            row.add_css_class(MARKS[0]);
        } else if let Some(row) = self.list.row_at_index(index - 1) {
            row.add_css_class(MARKS[1]);
        }
        let y = y - self.top();
        self.drag.set(Some(Drag { y, gap }));
    }

    /// Scroll on every frame while the pointer is near an end of the visible part. The place moves
    /// with the list also when the wheel turns.
    fn scroll(&self) -> glib::ControlFlow {
        let Some(Drag { y, .. }) = self.drag.get() else {
            return glib::ControlFlow::Break;
        };
        if let Some(view) = self.list.adjustment() {
            let beyond =
                (y - (view.page_size() - SCROLL_ZONE)).max(0.0) + (y - SCROLL_ZONE).min(0.0);
            view.set_value(view.value() + beyond.clamp(-SCROLL_ZONE, SCROLL_ZONE) / 3.0);
        }
        self.drag_to(y + self.top());
        glib::ControlFlow::Continue
    }

    fn stop_drag(&self) {
        self.drag.set(None);
        self.list.set_cursor(None);
        for row in rows(&self.list) {
            row.remove_css_class(MARKS[0]);
            row.remove_css_class(MARKS[1]);
        }
    }
}

fn rows(list: &gtk::ListBox) -> impl Iterator<Item = gtk::ListBoxRow> {
    (0..).map_while(glib::clone!(
        #[strong]
        list,
        move |index| list.row_at_index(index)
    ))
}

/// The order after each selected item has moved by one place, or `None` if none can. Those that are
/// already at that end stay.
fn stepped(selected: &[bool], up: bool) -> Option<Vec<usize>> {
    let mut order: Vec<_> = (0..selected.len()).collect();
    let mut moved = false;
    for step in 1..order.len() {
        // From the end that they move to, so that an item makes room for the one behind it.
        let (to, from) = if up {
            (step - 1, step)
        } else {
            (order.len() - step, order.len() - step - 1)
        };
        if selected[order[from]] && !selected[order[to]] {
            order.swap(from, to);
            moved = true;
        }
    }
    moved.then_some(order)
}

/// The order after all selected items were put together where `gap` items are above, or `None` if
/// that changes nothing.
fn inserted(selected: &[bool], gap: usize) -> Option<Vec<usize>> {
    let items = |range: std::ops::Range<usize>, wanted| {
        range.filter(move |&index| selected[index] == wanted)
    };
    let order: Vec<_> = items(0..gap, false)
        .chain(items(0..selected.len(), true))
        .chain(items(gap..selected.len(), false))
        .collect();
    (!order.is_sorted()).then_some(order)
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "pointer positions are small"
)]
fn pixel(value: f64) -> i32 {
    value.round() as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The letters of a list, where the selected ones are uppercase, in another order.
    fn after(list: &str, order: Option<Vec<usize>>) -> Option<String> {
        let letters: Vec<_> = list.chars().collect();
        Some(order?.into_iter().map(|index| letters[index]).collect())
    }

    fn selected(list: &str) -> Vec<bool> {
        list.chars().map(char::is_uppercase).collect()
    }

    #[test]
    fn selected_items_move_by_one_and_wait_at_the_end() {
        let step = |list: &str, up| after(list, stepped(&selected(list), up));
        assert_eq!(step("aBcDe", true).as_deref(), Some("BaDce"));
        assert_eq!(step("BaDce", true).as_deref(), Some("BDace"));
        assert_eq!(step("BDace", true), None);
        assert_eq!(step("aBCde", false).as_deref(), Some("adBCe"));
        assert_eq!(step("abC", false), None);
        assert_eq!(step("abc", false), None);
        assert_eq!(step("", true), None);
    }

    #[test]
    fn dropped_items_come_together_at_the_gap() {
        let insert = |list: &str, gap| after(list, inserted(&selected(list), gap));
        assert_eq!(insert("aBcDe", 0).as_deref(), Some("BDace"));
        // The rows above the gap that move do not count.
        assert_eq!(insert("aBcDe", 3).as_deref(), Some("acBDe"));
        assert_eq!(insert("aBcDe", 5).as_deref(), Some("aceBD"));
        for gap in 1..=3 {
            assert_eq!(insert("aBCd", gap), None, "they are already there");
        }
    }
}
