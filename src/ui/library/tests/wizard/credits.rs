//! The list of all people behind a button of the form.

use super::*;

/// The window with the list, once it is open.
struct People(gtk::Window);

impl People {
    fn open(form: &Form, title: &str) -> Self {
        press(&form.window, "Edit Credits…");
        Self(opened(title))
    }

    /// The last row, which gets this text.
    fn write(&self, role: &str, name: &str, instrument: &str) {
        let list = widgets::<gtk::DropDown>(&self.0).pop().unwrap();
        let roles = list.model().unwrap();
        let mut places = (0..roles.n_items()).filter(|place| {
            let known = roles.item(*place).and_downcast::<gtk::StringObject>();
            known.unwrap().string() == role
        });
        list.set_selected(places.next().unwrap());
        let mut entries = widgets::<gtk::Entry>(&self.0);
        entries.pop().unwrap().set_text(instrument);
        entries.pop().unwrap().set_text(name);
    }

    fn names(&self) -> Vec<String> {
        let entries = widgets::<gtk::Entry>(&self.0);
        let names = entries.iter().step_by(2);
        names.map(|entry| entry.text().into()).collect()
    }

    fn answer(self, label: &str, form: &Form) {
        press(&self.0, label);
        wait_for(|| !self.0.is_visible());
        form.catch_up();
    }
}

pub(super) fn all_people(library: &Library) {
    let form = Form::open(library);
    let buttons = widgets::<gtk::Button>(&form.notebook).into_iter();
    let buttons = buttons.filter(|button| button.label().is_some_and(|l| l == "Edit Credits…"));
    assert_eq!(buttons.count(), 1, "only the tab with people has it");
    let values = |tags: [&str; 3]| tags.map(|tag| form.value(tag));
    let tags = ["Composer", "Performer", "Producer"];

    // A new row has the role that the user was at.
    let place = form
        .tag("Producer")
        .ancestor(gtk::ScrolledWindow::static_type());
    let page = form.notebook.page_num(&place.unwrap());
    assert_eq!(form.notebook.current_page(), Some(0));
    form.notebook.set_current_page(page);
    form.write("Producer", "Ida Holm");
    let people = People::open(&form, "Edit Credits of “One”");
    assert_eq!(people.names(), ["Ida Holm"], "what was typed counts");
    press(&people.0, "_Add");
    let role = widgets::<gtk::DropDown>(&people.0).pop().unwrap();
    let role = role.selected_item().and_downcast::<gtk::StringObject>();
    assert_eq!(role.unwrap().string(), "Producer");
    people.write("Performer", "Tom Reed", "drums");
    people.answer("_Apply", &form);
    assert_eq!(values(tags), ["", "Tom Reed (drums)", "Ida Holm"]);
    assert!(form.has_focus("Producer"));
    form.next();
    assert_eq!(values(tags), ["", "", ""], "the others are not locked");
    form.previous();

    // The people with a locked role are for all files.
    form.lock("Performer").emit_clicked();
    form.lock("Producer").emit_clicked();
    let people = People::open(&form, "Edit Credits of “One”");
    assert_eq!(people.names(), ["Tom Reed", "Ida Holm"]);
    press(&people.0, "_Add");
    people.write("Producer", "Kim Low", "");
    press(&people.0, "_Add");
    people.write("Composer", "Nora Vale", "");
    people.answer("_Apply", &form);
    let producers = "Ida Holm; Kim Low";
    assert_eq!(values(tags), ["Nora Vale", "Tom Reed (drums)", producers]);
    form.next();
    assert_eq!(values(tags), ["", "Tom Reed (drums)", producers]);
    assert!(form.lock("Producer").is_active() && form.lock("Performer").is_active());
    for _ in 0..5 {
        form.undo();
    }
    assert_eq!(values(tags), ["", "", ""]);

    // The menu has it for the other tabs.
    form.notebook.set_current_page(Some(0));
    let undo = button(form.layout.upcast_ref(), "Undo").unwrap();
    undo.activate_action("wizard.credits", None).unwrap();
    let people = People(opened("Edit Credits of “Two”"));
    people.answer("Cancel", &form);
    form.close();
}
