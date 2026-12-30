//! Choices at a release cell. Each button edits the same set of cells until the popover closes.

use std::rc::Rc;

use gtk::{
    AccessibleRole as Role, AccessibleTristate as Checked,
    accessible::{Property, State},
    gdk, glib,
    prelude::*,
};
use media_organizer::{
    folder::release::{Choice, Words},
    grid::{CellId, Position},
    tags::{
        Field,
        release::{self, FURTHER},
    },
    tr, tr_count, tr_in,
};

use super::Cells;

/// The choices for the cell of a release tag, and for those of the tag that are selected with it.
pub(in crate::ui) struct Choices {
    cells: Cells,
    popup: gtk::Popover,
}

impl Choices {
    /// Show the choices in this popover, which is up to `room` high. It returns `false` if the cell
    /// has none or cannot be edited.
    pub(in crate::ui) fn show(
        cells: &Cells,
        popup: &gtk::Popover,
        at: Position,
        room: i32,
    ) -> bool {
        let Some((mut words, chosen)) = Words::at(&cells.grid(), at) else {
            return false;
        };
        cells.count_library_words(&mut words);
        cells.report("");
        let choices = Self {
            cells: cells.clone(),
            popup: popup.clone(),
        };
        choices.fill(words, chosen, room);
        true
    }

    fn fill(&self, words: Words, cells: Vec<CellId>, room: i32) {
        let popup = &self.popup;
        let tag = words.field.display_name();
        let title = match cells.len() {
            1 => tag.to_owned(),
            cells => tr_count!(
                // Translators: {tag} is the name of a tag.
                "{tag} · {cells} cell",
                "{tag} · {cells} cells",
                cells,
                tag
            ),
        };
        popup.update_property(&[Property::Label(&title)]);
        let content = gtk::Box::new(gtk::Orientation::Vertical, 6);
        let heading = gtk::Label::new(Some(&title));
        heading.add_css_class("heading");
        content.append(&heading);
        content.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
        let list = gtk::Box::new(gtk::Orientation::Vertical, 10);
        let view = gtk::Viewport::builder().child(&list).build();
        let scroll = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .propagate_natural_height(true)
            .max_content_height((room - 96).clamp(96, 420))
            .width_request(220)
            .propagate_natural_width(true)
            .child(&view)
            .build();
        content.append(&scroll);
        let buttons = self.choices(&list, words, &cells.into());
        let first = buttons
            .iter()
            .find(|b| b.is_active())
            .unwrap_or(&buttons[0])
            .clone();
        navigate(&content, buttons);
        popup.set_child(Some(&content));
        popup.popup();
        first.grab_focus();
        // The view can only scroll there once the list has its size.
        view.add_tick_callback(move |view, _| {
            if first.height() == 0 {
                return glib::ControlFlow::Continue;
            }
            view.scroll_to(&first, None);
            glib::ControlFlow::Break
        });
    }

    fn choices(
        &self,
        list: &gtk::Box,
        words: Words,
        cells: &Rc<[CellId]>,
    ) -> Vec<gtk::CheckButton> {
        let types = words.field == Field::ReleaseType;
        let mut buttons = Vec::new();
        let mut append = |name, choice, values: &[&str]| {
            let group = group(list, name, choice);
            for &word in values {
                let button = gtk::CheckButton::builder()
                    .accessible_role(if choice == Choice::Further {
                        Role::Checkbox
                    } else {
                        Role::Radio
                    })
                    .build();
                let text;
                let label = if word.is_empty() {
                    // Translators: The choice that leaves a tag such as Release type empty.
                    tr_in!("value", "None")
                } else if types {
                    text = release::display_value(word);
                    &text
                } else {
                    word
                };
                if label.chars().count() > 28 {
                    button.set_tooltip_text(Some(label));
                }
                button.update_property(&[Property::Label(label)]);
                let label = gtk::Label::builder()
                    .label(label)
                    .single_line_mode(true)
                    .ellipsize(gtk::pango::EllipsizeMode::End)
                    .max_width_chars(28)
                    .build();
                button.set_child(Some(&label));
                if choice != Choice::Further {
                    button.set_group(buttons.first());
                }
                let state = choice.state(&self.cells.grid(), cells, word);
                button.set_active(state == Some(true));
                if state.is_none() {
                    button.set_inconsistent(true);
                    button.update_state(&[State::Checked(Checked::Mixed)]);
                }
                group.append(&button);
                self.connect_choice(&button, cells, choice, word.to_owned());
                buttons.push(button);
            }
        };
        let single = if types { Choice::Main } else { Choice::Single };
        let name = if types {
            tr!("Main type")
        } else {
            tr!("Suggested values")
        };
        let mut values = vec![""];
        values.extend(words.suggested());
        append(name, single, &values);
        if types {
            append(tr!("Further Types"), Choice::Further, FURTHER);
        }
        let others = words.others();
        if !others.is_empty() {
            let choice = if types {
                Choice::Further
            } else {
                Choice::Single
            };
            let values: Vec<_> = others.iter().map(String::as_str).collect();
            append(tr!("Other Values"), choice, &values);
        }
        buttons
    }

    fn connect_choice(
        &self,
        button: &gtk::CheckButton,
        cells: &Rc<[CellId]>,
        choice: Choice,
        word: String,
    ) {
        let popup = &self.popup;
        button.connect_toggled(glib::clone!(
            #[weak(rename_to = all)]
            self.cells,
            #[weak]
            popup,
            #[strong]
            cells,
            move |button| {
                let add = button.is_active();
                if !add && choice != Choice::Further {
                    return;
                }
                if choice == Choice::Main {
                    // Choosing one main type also rules out all the other main types.
                    let mut child = button.parent().and_then(|group| group.first_child());
                    while let Some(widget) = child {
                        child = widget.next_sibling();
                        if let Some(other) = widget.downcast_ref::<gtk::CheckButton>() {
                            other.set_inconsistent(false);
                        }
                    }
                } else {
                    button.set_inconsistent(false);
                }
                all.run_bulk(|grid| choice.apply(grid, &cells, &word, add));
                if choice == Choice::Single {
                    popup.popdown();
                }
            }
        ));
        if choice == Choice::Single && button.is_active() {
            // The current value won't toggle. GTK emits activate for keys but not clicks.
            let close = glib::clone!(
                #[weak]
                popup,
                move || popup.popdown()
            );
            let click = gtk::GestureClick::new();
            click.set_propagation_phase(gtk::PropagationPhase::Capture);
            click.connect_released(glib::clone!(
                #[strong]
                close,
                move |_, _, _, _| close()
            ));
            button.add_controller(click);
            button.connect_activate(move |_| close());
        }
    }
}

fn group(list: &gtk::Box, name: &str, choice: Choice) -> gtk::Box {
    let role = if choice == Choice::Further {
        Role::Group
    } else {
        Role::RadioGroup
    };
    let group = gtk::Box::builder()
        .accessible_role(role)
        .orientation(gtk::Orientation::Vertical)
        .spacing(2)
        .margin_end(12)
        .build();
    group.update_property(&[Property::Label(name)]);
    let title = gtk::Label::new(Some(name));
    title.set_xalign(0.0);
    title.add_css_class("dim-label");
    group.append(&title);
    list.append(&group);
    group
}

/// Arrow keys move without selecting. Native radio navigation would edit on the way to a word.
fn navigate(content: &gtk::Box, buttons: Vec<gtk::CheckButton>) {
    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    keys.connect_key_pressed(move |_, key, _, _| {
        use gdk::Key;
        use glib::Propagation::{Proceed, Stop};
        let Some(i) = buttons.iter().position(WidgetExt::has_focus) else {
            return Proceed;
        };
        let last = buttons.len() - 1;
        let next = match key {
            Key::Down | Key::Right => (i + 1).min(last),
            Key::Up | Key::Left => i.saturating_sub(1),
            Key::Home => 0,
            Key::End => last,
            Key::Return | Key::KP_Enter => {
                buttons[i].emit_activate();
                return Stop;
            }
            _ => return Proceed,
        };
        buttons[next].grab_focus();
        Stop
    });
    content.add_controller(keys);
}
