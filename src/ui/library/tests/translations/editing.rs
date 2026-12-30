//! The windows that edit tags, the settings, and what these open. Each is opened once.

use std::{fs, path::Path};

use gtk::prelude::*;
use media_organizer::{
    VERSION,
    folder::{Column, splitting, values},
    grid::{Grid, Position, Select},
    tags::{Field, Fields, Format, pictures::Kind},
};

use super::{
    super::{activate, enabled, field},
    check_except, wait_for, wait_or_tell,
};
use crate::ui::{
    canvas::Canvas,
    editor::APP_NAME,
    library::Library,
    testing::{unmarked, widgets},
};

/// Tags with brackets around their values, as the texts of the app have in the test language. A
/// window that shows them has no unmarked texts for that. The lyrics are in a file of their own.
pub(super) fn tags() -> Fields {
    Fields::from(
        [
            (Field::Artist, "⟦Nora Vale⟧ feat. ⟦Tom Reed⟧"),
            (Field::Genre, "⟦Rock⟧/⟦Pop⟧"),
        ]
        .map(|(tag, value)| (tag, vec![value.to_owned()])),
    )
}

/// Every one of the windows, for the only file. The file of the templates is at `templates`.
pub(super) fn windows(window: &gtk::Window, library: &Library, templates: &Path) {
    let canvas = &library.canvas;
    canvas.activate_action("grid.select-all", None).unwrap();
    wait_for(|| enabled(library, "edit-tags"));
    activate(library, "edit-tags");
    let editor = titled("⟦Edit Tags of 1 File");
    check(&editor, 30);
    cells(&editor);
    editor.close();
    wait_for(|| !editor.is_visible());
    columns(window, library);
    replay_gain(window, library);
    wizard(library, templates);
    settings(library);
}

/// The dialogs for the cells of the tag editor.
fn cells(editor: &gtk::Window) {
    let canvas = widgets::<Canvas>(editor).remove(0);
    canvas.with_grid(|grid| {
        let columns = grid.column_layout().map(|(field, _)| (field, true));
        let columns: Vec<_> = columns.collect();
        grid.set_column_layout(columns);
    });
    let artist = position(&canvas, Field::Artist);
    let is_read = |grid: &Grid| grid.editable(grid.cell(artist));
    wait_for(|| canvas.read_grid(is_read));
    for (tag, action, least) in [
        (Field::Artist, "grid.fill", 4),
        (Field::Artist, "grid.number", 5),
        (Field::Artist, "grid.replace", 8),
        (Field::Artist, "grid.split", 25),
        (Field::Genre, "grid.split", 8),
        (Field::Artist, "grid.credits", 20),
        (Field::Lyrics, "grid.edit", 8),
        (Field::Pictures, "grid.edit", 15),
        (Field::Bpm, "batch.calculate-bpm", 5),
        (Field::Bpm, "batch.tap-bpm", 6),
        (Field::Title, "grid.from-name", 100),
        (Field::Title, "grid.look-up", 15),
    ] {
        let at = position(&canvas, tag);
        canvas.with_grid(|grid| grid.select(at, Select::Replace));
        assert_dialog(editor, least, || {
            canvas.activate_action(action, None).unwrap();
        });
    }
}

/// The cell with a tag of the only file.
#[track_caller]
fn position(canvas: &Canvas, tag: Field) -> Position {
    let wanted = field(Column::Tag(tag));
    let find = |grid: &Grid| (0..grid.columns()).find(|&index| grid.field(index) == wanted);
    let column = canvas.read_grid(find);
    let column = column.unwrap_or_else(|| panic!("{tag:?} is shown"));
    Position { row: 0, column }
}

/// **Manage Columns** of the list of files, and the window for a computed column that it opens.
fn columns(window: &gtk::Window, library: &Library) {
    let columns = opened_from(window, || {
        let canvas = &library.canvas;
        canvas.activate_action("grid.manage-columns", None).unwrap();
    });
    check(&columns, 100);
    assert_dialog(&columns, 90, || press(&columns, "⟦New"));
    // A column that comes with the app keeps its English name in the file, however it is shown.
    let mut rows = widgets::<gtk::ListBoxRow>(&columns).into_iter();
    let title = "⟦Full title";
    let has_title = |row: &gtk::ListBoxRow| {
        let mut labels = widgets::<gtk::Label>(row).into_iter();
        labels.any(|label| label.text().starts_with(title))
    };
    let row = rows.find(has_title).unwrap();
    let list = row.parent().and_downcast::<gtk::ListBox>().unwrap();
    list.unselect_all();
    list.select_row(Some(&row));
    let dialog = opened_from(&columns, || press(&columns, "⟦Edit"));
    assert!(widgets::<gtk::Entry>(&dialog)[0].text().starts_with(title));
    press(&dialog, "⟦Save");
    wait_for(|| !dialog.is_visible());
    assert_eq!(library.computed.current()[0].name, "Full title");
    columns.close();
    wait_for(|| !columns.is_visible());
}

/// **Calculate `ReplayGain`** of the list of files, which asks first.
fn replay_gain(window: &gtk::Window, library: &Library) {
    let action = library.action("calculate-replaygain").unwrap();
    wait_for(|| action.is_enabled());
    let dialog = opened_from(window, || action.activate(Some(&"tracks".to_variant())));
    // Before that, it can show how far the reading is.
    wait_for(|| button(&dialog, "⟦Calculate and Save").is_sensitive());
    check_and_close(&dialog, 6);
}

/// The tag wizard with every tab of its template, and the window for templates.
fn wizard(library: &Library, templates: &Path) {
    wait_for(|| enabled(library, "edit-in-wizard"));
    activate(library, "edit-in-wizard");
    let wizard = titled("⟦Edit Tags (wizard)");
    let says = |start: &str| {
        let mut labels = widgets::<gtk::Label>(&wizard).into_iter();
        labels.any(|label| label.text().starts_with(start))
    };
    // The name of the picture in the file, which is in English in the index.
    wait_for(|| says("⟦Cover (front)"));
    check(&wizard, 150);
    assert_dialog(&wizard, 50, || press(&wizard, "⟦E_dit"));
    // The tabs of a copy keep their English names in the file, and are shown in each language.
    let copy = opened_from(&wizard, || press(&wizard, "⟦E_dit"));
    press(&copy, "⟦_Save");
    wait_for(|| !copy.is_visible());
    let kept = fs::read_to_string(templates).unwrap();
    assert!(kept.lines().any(|line| line == "tab-1=Song"), "{kept}");
    assert!(says("⟦Song"));
    wizard.close();
    wait_for(|| !wizard.is_visible());
}

/// All pages of the settings, which are in the window from the start, and the window for a tag.
fn settings(library: &Library) {
    wait_for(|| enabled(library, "settings"));
    activate(library, "settings");
    let settings = titled("⟦Settings");
    let artists = splitting::Rules::default();
    let values = values::Rules::default();
    let joiners = artists.joiners.iter().map(|joiner| &*joiner.text);
    let names = artists.whole.with("").into_iter();
    let names: Vec<_> = names.chain(values.whole.with("")).chain(joiners).collect();
    // The page About names the app and its version.
    let version = format!("{APP_NAME} {VERSION}");
    check_except("the settings", unmarked(&settings), 1000, |text| {
        let is_quoted = text.starts_with('“') && text.ends_with('”');
        is_quoted || names.contains(&text) || text == version || is_known(text)
    });
    assert_dialog(&settings, 50, || press(&settings, "⟦Add C_ustom Tag"));
    settings.close();
    wait_for(|| !settings.is_visible());
}

/// Expect only marked texts in the window that `open` opens from another one, and close it.
#[track_caller]
fn assert_dialog(parent: &gtk::Window, least: usize, open: impl FnOnce()) {
    check_and_close(&opened_from(parent, open), least);
}

#[track_caller]
fn check_and_close(dialog: &gtk::Window, least: usize) {
    check(dialog, least);
    dialog.close();
    wait_for(|| !dialog.is_visible());
}

#[track_caller]
fn check(window: &gtk::Window, least: usize) {
    let title = window.title().unwrap_or_default();
    check_except(&title, unmarked(window), least, is_known);
}

/// Whether a text is data, a name that is the same in every language, or in the list.
fn is_known(text: &str) -> bool {
    let is_pattern = text.starts_with('%') && text.ends_with('%');
    let metadata = |format: Format| {
        format
            .metadata()
            .iter()
            .map(|(location, _)| location.title())
    };
    let is_format =
        |format: Format| format.title() == text || metadata(format).any(|it| it == text);
    let is_kind = |kind: Kind| kind.title() == text;
    // The mark of a computed column is beside its name.
    let is_computed = text.starts_with('⟦') && text.ends_with("⟧ ƒ");
    is_pattern
        || is_computed
        || Format::ALL.into_iter().any(is_format)
        || Kind::all().any(is_kind)
        || DATA.contains(&text)
        || UNTRANSLATED.contains(&text)
}

/// What the windows show of the only file and of made-up songs, and the names of fields, programs
/// and languages, which are the same in every language.
const DATA: &[&str] = &[
    "8000 Hz",
    "ARTIST",
    "Ada Fern",
    "Brass Atlas",
    "English (United States)",
    "FFmpeg",
    "GENRE",
    "Glass Harbor",
    "Harbor Line",
    "ID3v2.3",
    "ID3v2.4",
    "Paper Lanterns",
    "ReplayGain",
    "Slow Tide",
    "a",
    "a.flac",
    "Alt+Down",
    "Alt+Up",
    "Ctrl+D",
    "Ctrl+H",
    "F4",
    // The picture among the fields of the sample file, as the index has it.
    "METADATA_BLOCK_PICTURE",
    "Cover (front)",
];

/// The parts of a computed column, which get their marks with those of **Rename Files**.
const UNTRANSLATED: &[&str] = &[
    "About the file",
    "Add Tag",
    "Add Text",
    "Delete",
    "Edit",
    "Move Left",
    "Move Right",
    "Remove",
    "Tags",
];

/// The window whose title starts with `start`, once it shows. The end of a title is made longer.
fn titled(start: &str) -> gtk::Window {
    let find = || {
        let windows = gtk::Window::list_toplevels().into_iter();
        let mut windows = windows.filter_map(|window| window.downcast::<gtk::Window>().ok());
        windows.find(|window| {
            let title = window.title().unwrap_or_default();
            window.is_visible() && title.starts_with(start)
        })
    };
    wait_or_tell(
        || find().is_some(),
        || format!("no window is called {start}"),
    );
    find().unwrap()
}

/// The window that `open` opens from another one.
#[track_caller]
fn opened_from(parent: &gtk::Window, open: impl FnOnce()) -> gtk::Window {
    open();
    let find = || {
        let windows = gtk::Window::list_toplevels().into_iter();
        let mut windows = windows.filter_map(|window| window.downcast::<gtk::Window>().ok());
        windows
            .find(|window| window.is_visible() && window.transient_for().as_ref() == Some(parent))
    };
    let shown = || -> Vec<_> {
        let labels = widgets::<gtk::Label>(parent).into_iter();
        labels.map(|label| label.text()).collect()
    };
    wait_or_tell(
        || find().is_some(),
        || format!("no window opened, but the first one has {:?}", shown()),
    );
    find().unwrap()
}

/// The button whose label starts like this. The end is made longer.
#[track_caller]
fn button(window: &gtk::Window, label: &str) -> gtk::Button {
    let mut buttons = widgets::<gtk::Button>(window).into_iter();
    let is_wanted = |button: &gtk::Button| button.label().is_some_and(|it| it.starts_with(label));
    let button = buttons.find(is_wanted);
    button.unwrap_or_else(|| panic!("no button {label}"))
}

#[track_caller]
fn press(window: &gtk::Window, label: &str) {
    button(window, label).emit_clicked();
}
