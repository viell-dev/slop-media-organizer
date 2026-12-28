//! Lists where all selected rows move at once: with buttons, with Alt+Up and Alt+Down, and by
//! dragging one of them. The rows stay the same widgets, so the selection, the focus and the scroll
//! position stay too.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
};

use gtk::{gdk, glib, prelude::*};
use media_organizer::reorder::To;

use crate::ui::{check_list::check_of, icons::Icon};

/// How close to the end of the visible part of the list a drag scrolls it.
const SCROLL_ZONE: f64 = 24.0;

/// How far around a check button a press is still for that.
const BESIDE_CHECK: f32 = 8.0;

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
    grips: RefCell<Vec<gtk::Image>>,
    /// The buttons, and where each moves rows.
    buttons: RefCell<Vec<(gtk::Button, To)>>,
}

impl Together {
    pub(in crate::ui) fn new(list: &gtk::ListBox) -> Rc<Self> {
        list.set_selection_mode(gtk::SelectionMode::Multiple);
        let this = Rc::new(Self {
            list: list.clone(),
            pressed: Cell::default(),
            drag: Cell::default(),
            moved: RefCell::default(),
            grips: RefCell::default(),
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

    /// A mark for the end of a row that shows that the pointer can drag it.
    pub(in crate::ui) fn grip(&self) -> gtk::Image {
        let grip = Icon::Handle.image();
        grip.add_css_class("drag-handle");
        let mut grips = self.grips.borrow_mut();
        // The rows of the others can have been replaced.
        grips.retain(|grip| grip.parent().is_some());
        grips.push(grip.clone());
        drop(grips);
        self.show_hand(false);
        grip
    }

    /// Have the pointer look like a hand that holds a row, or that could take one by its grip.
    fn show_hand(&self, holds: bool) {
        self.list.set_cursor_from_name(holds.then_some("grabbing"));
        let name = if holds { "grabbing" } else { "grab" };
        for grip in &*self.grips.borrow() {
            grip.set_cursor_from_name(Some(name));
        }
    }

    /// Buttons that move the selected rows up and down, while there is room for that.
    pub(in crate::ui) fn buttons(self: &Rc<Self>, up: &str, down: &str) -> [gtk::Button; 2] {
        [("Move Up", up, To::Earlier), ("Move Down", down, To::Later)].map(
            |(label, tooltip, to)| {
                let button = gtk::Button::builder()
                    .label(label)
                    .tooltip_text(tooltip)
                    .build();
                button.connect_clicked(glib::clone!(
                    #[weak(rename_to = this)]
                    self,
                    move |_| this.step(to)
                ));
                self.buttons.borrow_mut().push((button.clone(), to));
                self.update_buttons();
                button
            },
        )
    }

    fn update_buttons(&self) {
        let selected = self.selected();
        for (button, to) in &*self.buttons.borrow() {
            button.set_sensitive(to.order(&selected).is_some());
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
                    gdk::Key::Up | gdk::Key::KP_Up if alt => this.step(To::Earlier),
                    gdk::Key::Down | gdk::Key::KP_Down if alt => this.step(To::Later),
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
    fn step(&self, to: To) {
        let Some(order) = to.order(&self.selected()) else {
            return;
        };
        self.move_rows(&order);
        // Follow the first of them in that direction, as far as it would leave the view.
        let mut selected = self.list.selected_rows().into_iter();
        let row = if to == To::Earlier {
            selected.next()
        } else {
            selected.last()
        };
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
            move |_, x, y| this.pressed.set((!this.is_on_check(x, y)).then_some(y))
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
                    if let Some(order) = To::Gap(gap).order(&this.selected()) {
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

    /// Whether this place is on a check button or right beside it. A press there is for the check
    /// button, also if the pointer slips.
    fn is_on_check(&self, x: f64, y: f64) -> bool {
        let row = self.list.row_at_y(pixel(y));
        let check = row.and_then(|row| check_of(&row));
        let bounds = check.and_then(|check| check.compute_bounds(&self.list));
        bounds.is_some_and(|bounds| {
            let (start, end) = (
                bounds.x() - BESIDE_CHECK,
                bounds.x() + bounds.width() + BESIDE_CHECK,
            );
            (f64::from(start)..f64::from(end)).contains(&x)
        })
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
        self.show_hand(true);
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
        self.show_hand(false);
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

#[expect(
    clippy::cast_possible_truncation,
    reason = "pointer positions are small"
)]
fn pixel(value: f64) -> i32 {
    value.round() as i32
}
