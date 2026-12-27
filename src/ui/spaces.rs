//! Texts in which a space at the end matters, where it is easy to miss.

use gtk::{glib, pango, prelude::*};
use media_organizer::folder::names::visible;

/// What Pango shows for a space.
const SYMBOL: char = '␣';

/// Show a text in a label, with its spaces as a symbol.
pub(super) fn show(label: &gtk::Label, text: &str) {
    label.set_text(text);
    label.set_attributes(Some(&symbols(&label.pango_context(), text)));
}

/// A field that shows spaces, and describes its text with them.
pub(super) fn entry() -> gtk::Entry {
    let entry = gtk::Entry::builder().hexpand(true).build();
    let describe = |entry: &gtk::Entry| {
        let text = entry.text();
        entry.set_attributes(&symbols(&entry.pango_context(), &text));
        let about = visible(&text);
        entry.update_property(&[gtk::accessible::Property::Description(&about)]);
    };
    describe(&entry);
    entry.connect_changed(describe);
    entry
}

/// What shows the spaces of a text as a symbol.
///
/// Pango only looks for the symbol in the font of the space, and many fonts do not have it. GTK
/// then draws the text as if the space was not there. So each space gets a font that has it, and
/// stays as it is if there is none.
fn symbols(context: &pango::Context, text: &str) -> pango::AttrList {
    let attributes = pango::AttrList::new();
    let Some(family) = family_with_symbol(context) else {
        return attributes;
    };
    let spaces = (0..).zip(text.bytes()).filter(|(_, byte)| *byte == b' ');
    for (start, _) in spaces {
        let show = pango::AttrInt::new_show(pango::ShowFlags::SPACES);
        for mut attribute in [show.into(), pango::AttrString::new_family(&family).into()] {
            pango::Attribute::set_start_index(&mut attribute, start);
            pango::Attribute::set_end_index(&mut attribute, start + 1);
            attributes.insert(attribute);
        }
    }
    attributes
}

/// The font that Pango takes for the symbol in a text that has it.
///
/// On Linux, Pango looks in every font. On Windows it only looks in the ones it lists for a font,
/// which are none for most, so the font for symbols that comes with Windows is the second choice.
fn family_with_symbol(context: &pango::Context) -> Option<glib::GString> {
    let usual = context.font_description()?;
    let mut windows = usual.clone();
    windows.set_family("Segoe UI Symbol");
    let language = context.language()?;
    [usual, windows].iter().find_map(|font| {
        let mut family = None;
        // `Fontset::font` panics if no font has the symbol.
        context.load_fontset(font, &language)?.foreach(|_, font| {
            if font.has_char(SYMBOL) {
                family = font.describe().family();
            }
            family.is_some()
        });
        family
    })
}

/// Look at a text with spaces in fonts that do not have the symbol, as well as in the usual one.
#[cfg(test)]
pub(super) fn assert_shown(widget: &impl IsA<gtk::Widget>) {
    const TEXT: &str = " a  b ";
    let context = widget.create_pango_context();
    let fonts = context.list_families().into_iter().map(|family| {
        let mut font = pango::FontDescription::new();
        font.set_family(&family.name());
        font.set_size(11 * pango::SCALE);
        font
    });
    let without = fonts.filter(|font| {
        let font = context.load_font(font);
        font.is_some_and(|font| font.has_char('a') && !font.has_char(SYMBOL))
    });
    // GTK does not draw an empty one.
    let drawn = |layout: &pango::Layout| {
        let mut runs = layout.iter();
        let mut drawn = 0;
        while let Some(run) = runs.run() {
            let glyphs = run.glyph_string();
            let glyphs = glyphs.glyph_info().iter().map(pango::GlyphInfo::glyph);
            drawn += glyphs.filter(|glyph| *glyph != pango::GLYPH_EMPTY).count();
            runs.next_run();
        }
        drawn
    };
    let usual = context.font_description().unwrap();
    for font in [usual].into_iter().chain(without.take(5)) {
        context.set_font_description(&font);
        let layout = pango::Layout::new(&context);
        layout.set_text(TEXT);
        layout.set_attributes(Some(&symbols(&context, TEXT)));
        assert!(family_with_symbol(&context).is_some());
        assert_eq!(drawn(&layout), TEXT.len(), "{font}");
    }
}
