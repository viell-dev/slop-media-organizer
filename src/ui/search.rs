//! A field above a list that searches it.

use gtk::{gdk, glib, prelude::*};
use media_organizer::tr;

/// Search each row by the label the user sees and, for tags, also by the English name.
pub(super) fn field(
    list: &gtk::ListBox,
    label: impl Fn(&gtk::ListBoxRow) -> Option<gtk::Label> + 'static,
    english: impl Fn(usize) -> Option<&'static str> + 'static,
) -> gtk::SearchEntry {
    let search = gtk::SearchEntry::builder()
        .placeholder_text(tr!("Search"))
        .build();
    list.set_filter_func({
        let search = search.downgrade();
        move |row| {
            let text = search.upgrade().map(|search| search.text().to_lowercase());
            let (Some(text), Some(label)) = (text, label(row)) else {
                return true;
            };
            let alias = usize::try_from(row.index()).ok().and_then(&english);
            matches(&text, &label.text(), alias)
        }
    });
    // Not `search-changed`, which comes later. Enter would find what was there before.
    search.connect_changed(glib::clone!(
        #[weak]
        list,
        move |_| {
            list.invalidate_filter();
            select_found(&list);
        }
    ));
    // Enter takes the first one that is found, and the arrow leads to the list.
    search.connect_activate(glib::clone!(
        #[weak]
        list,
        move |_| {
            if let Some(row) = found(&list).next() {
                row.activate();
            }
        }
    ));
    let keys = gtk::EventControllerKey::new();
    keys.connect_key_pressed(glib::clone!(
        #[weak]
        list,
        #[upgrade_or]
        glib::Propagation::Proceed,
        move |_, key, _, _| {
            if !matches!(key, gdk::Key::Down | gdk::Key::KP_Down) {
                return glib::Propagation::Proceed;
            }
            if let Some(row) = found(&list).next() {
                row.grab_focus();
            }
            glib::Propagation::Stop
        }
    ));
    search.add_controller(keys);
    search
}

fn matches(query: &str, shown: &str, english: Option<&str>) -> bool {
    let shown = shown.to_lowercase();
    let english = english.unwrap_or_default().to_lowercase();
    query
        .split_whitespace()
        .all(|word| shown.contains(word) || english.contains(word))
}

/// Have a list that selects rows select one that is found, the same one as before if it is.
pub(super) fn select_found(list: &gtk::ListBox) {
    let selected = list.selected_row();
    if list.selection_mode() != gtk::SelectionMode::None
        && !selected.is_some_and(|row| row.is_child_visible())
    {
        let first = found(list).next();
        list.select_row(first.as_ref());
    }
}

/// The rows that are found.
pub(super) fn found(list: &gtk::ListBox) -> impl Iterator<Item = gtk::ListBoxRow> + '_ {
    let rows = (0..).map_while(|index| list.row_at_index(index));
    rows.filter(WidgetExt::is_child_visible)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_for_a_tag_by_either_name() {
        let found = |query| matches(query, "Albumkünstler", Some("Album artist"));
        assert!(found("album artist"));
        assert!(found("künstler"));
        assert!(!found("title"));
        assert!(!matches("artist", "Studio", None));
    }
}
