use gtk::{gdk, graphene, gsk, prelude::*};

use super::{PENDING_BAR, Widget, rect, unit};
use crate::ui::appearance::{self, Panel};

/// The size of the mark in the corner of a cell.
const REMARK: i32 = 7;

pub(super) struct Palette {
    pub background: gdk::RGBA,
    pub header: gdk::RGBA,
    pub line: gdk::RGBA,
    /// The outline of the cursor's cell.
    pub cursor: gdk::RGBA,
    /// The background of every other whole row.
    pub stripe: gdk::RGBA,
    /// The background of selected cells, whose text keeps its normal colour.
    pub selection: Fill,
    /// The background of a highlighted row, which is that of a selected one in the playlist.
    highlight: Fill,
    /// The outline of a highlighted row where that background would make it look selected.
    outline: gdk::RGBA,
    /// The mark on cells with unsaved edits, and the tint behind their text.
    pub pending: gdk::RGBA,
    pub pending_fill: gdk::RGBA,
    pub invalid: gdk::RGBA,
    pub invalid_fill: gdk::RGBA,
    /// The hearts.
    pub favorite: gdk::RGBA,
}

/// A background. In the app's own theme it starts with another colour at the top.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct Fill {
    pub color: gdk::RGBA,
    top: Option<gdk::RGBA>,
}

impl Fill {
    pub(super) fn draw(self, snapshot: &gtk::Snapshot, bounds: &graphene::Rect) {
        let Some(top) = self.top else {
            snapshot.append_color(&self.color, bounds);
            return;
        };
        let (start, end) = (bounds.top_left(), bounds.bottom_left());
        let stops = [
            gsk::ColorStop::new(0.0, top),
            gsk::ColorStop::new(1.0, self.color),
        ];
        snapshot.append_linear_gradient(bounds, &start, &end, &stops);
    }
}

/// Install what the app needs with every theme: the sizes of its parts, a cell editor that fits a
/// grid cell whatever the theme gives other entries, and the button that lists issues lit up while
/// there are any.
///
/// The canvas paints the editor's background. The button has colours of its own, as a theme's
/// warning colour can be too close to its background to notice.
pub(super) fn install_css() {
    let provider = gtk::CssProvider::new();
    provider.load_from_string(include_str!("../../appearance/always.css"));
    gtk::style_context_add_provider_for_display(
        &gdk::Display::default().expect("a widget class needs a display"),
        &provider,
        appearance::ALWAYS,
    );
}

impl Palette {
    /// Whether the background of a highlighted row tells it from a selected one.
    pub(super) fn fills_highlight(&self) -> bool {
        self.highlight != self.selection
    }

    pub(super) fn draw_highlight(&self, snapshot: &gtk::Snapshot, bounds: &graphene::Rect) {
        if self.fills_highlight() {
            self.highlight.draw(snapshot, bounds);
        } else {
            let outline = gsk::RoundedRect::from_rect(*bounds, 0.0);
            snapshot.append_border(&outline, &[1.0; 4], &[self.outline; 4]);
        }
    }

    pub(super) fn draw_edit(
        &self,
        snapshot: &gtk::Snapshot,
        bounds: (i32, i32, i32, i32),
        invalid: bool,
    ) {
        let (x, y, width, height) = bounds;
        let (fill, bar) = if invalid {
            (self.invalid_fill, self.invalid)
        } else {
            (self.pending_fill, self.pending)
        };
        snapshot.append_color(&fill, &rect(x, y, width, height));
        snapshot.append_color(&bar, &rect(x, y, PENDING_BAR, height));
        if invalid {
            // Distinguish invalid edits even without colour.
            snapshot.append_color(&bar, &rect(x, y + height - 3, width, 2));
        }
    }

    /// Mark the top right corner of a cell about whose value there is something to know, as
    /// spreadsheets mark a cell with a note.
    pub(super) fn draw_remark(&self, snapshot: &gtk::Snapshot, right: i32, top: i32) {
        let corner = gsk::PathBuilder::new();
        corner.move_to(unit(right - REMARK), unit(top));
        corner.line_to(unit(right), unit(top));
        corner.line_to(unit(right), unit(top + REMARK));
        corner.close();
        snapshot.append_fill(&corner.to_path(), gsk::FillRule::Winding, &self.cursor);
    }

    #[expect(
        deprecated,
        reason = "GTK 4.14 exposes named theme colors through StyleContext"
    )]
    pub(super) fn new(widget: &Widget, panel: Panel) -> Self {
        let style = widget.style_context();
        // Prefer libadwaita-style names where provided, then GTK's built-in
        // theme names. Use widget colors when neither is available.
        let color = |names: &[&str], fallback| {
            names
                .iter()
                .find_map(|name| style.lookup_color(name))
                .unwrap_or(fallback)
        };
        let text = widget.color();
        let header = color(
            &["window_bg_color", "theme_bg_color"],
            gdk::RGBA::TRANSPARENT,
        );
        let background = color(&["view_bg_color", "theme_base_color"], header);
        let named = |shade: &str| style.lookup_color(&format!("{}_{shade}", panel.key()));
        let accent = named("control").unwrap_or_else(|| {
            let of_theme = ["accent_color", "accent_bg_color", "theme_selected_bg_color"];
            color(&of_theme, text)
        });
        let pending = color(&["warning_color"], text);
        let invalid = color(&["error_color", "error_bg_color"], gdk::RGBA::RED);
        let translucent = |color: gdk::RGBA, alpha| color.with_alpha(color.alpha() * alpha);
        let selected = |panel: Panel| {
            let shade = |shade| style.lookup_color(&format!("{}_{shade}", panel.key()));
            Fill {
                color: shade("selected").unwrap_or(translucent(accent, 0.25)),
                top: shade("selected_top"),
            }
        };
        // Some dark themes have an accent barely lighter than the background.
        let cursor = mix(accent, text, 0.25);
        Self {
            background,
            stripe: named("stripe").unwrap_or(header),
            header,
            line: color(&["borders"], text),
            cursor,
            selection: selected(panel),
            highlight: selected(Panel::Playlist),
            outline: named("edge").unwrap_or(cursor),
            pending,
            pending_fill: translucent(pending, 0.15),
            invalid,
            invalid_fill: translucent(invalid, 0.2),
            favorite: color(&["favorite_color"], invalid),
        }
    }
}

/// Blend `amount` of `other` into an opaque colour.
fn mix(color: gdk::RGBA, other: gdk::RGBA, amount: f32) -> gdk::RGBA {
    let blend = |a: f32, b: f32| a + (b - a) * amount;
    gdk::RGBA::new(
        blend(color.red(), other.red()),
        blend(color.green(), other.green()),
        blend(color.blue(), other.blue()),
        color.alpha(),
    )
}

/// Snap in surface coordinates, including the grid's offset in its window.
pub(super) struct Rules {
    scale: f32,
    origin: graphene::Point,
}

impl Rules {
    pub(super) fn for_widget(widget: &Widget) -> Self {
        let zero = graphene::Point::new(0.0, 0.0);
        let Some(native) = widget.native() else {
            return Self::new(1.0, zero, (0.0, 0.0));
        };
        Self::new(
            native.surface().map_or(1.0, |s| s.scale()),
            widget.compute_point(&native, &zero).unwrap_or(zero),
            native.surface_transform(),
        )
    }

    #[expect(clippy::cast_possible_truncation, reason = "GSK coordinates are f32")]
    fn new(scale: f64, point: graphene::Point, (dx, dy): (f64, f64)) -> Self {
        Self {
            scale: scale as f32,
            origin: graphene::Point::new(point.x() + dx as f32, point.y() + dy as f32),
        }
    }

    fn start(&self, edge: i32, offset: f32) -> f32 {
        (((unit(edge) + offset) * self.scale).round() - 1.0) / self.scale - offset
    }

    pub(super) fn vertical(&self, edge: i32, y: i32, height: i32) -> graphene::Rect {
        graphene::Rect::new(
            self.start(edge, self.origin.x()),
            unit(y),
            self.scale.recip(),
            unit(height),
        )
    }

    pub(super) fn horizontal(&self, edge: i32, width: i32) -> graphene::Rect {
        graphene::Rect::new(
            0.0,
            self.start(edge, self.origin.y()),
            unit(width),
            self.scale.recip(),
        )
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::{Rules, Widget, graphene};
    use gtk::prelude::*;

    pub(in crate::ui::canvas::imp) fn widget_origin(canvas: &Widget) {
        let native = canvas.native().unwrap();
        let point = canvas
            .compute_point(&native, &graphene::Point::new(0.0, 0.0))
            .unwrap();
        assert!(point.x() > 0.0 && point.y() > 0.0);
        let (dx, dy) = native.surface_transform();
        let origin = Rules::for_widget(canvas).origin;
        assert!((f64::from(origin.x() - point.x()) - dx).abs() < 0.001);
        assert!((f64::from(origin.y() - point.y()) - dy).abs() < 0.001);
    }

    #[test]
    fn fractional_rules_cover_one_device_pixel() {
        for scale in [1.0_f32, 1.25, 1.5, 1.75, 2.0] {
            let rules = Rules::new(
                f64::from(scale),
                graphene::Point::new(7.0, 15.0),
                (14.0, 12.0),
            );
            assert_eq!(rules.origin, graphene::Point::new(21.0, 27.0));
            let v = rules.vertical(102, 0, 300);
            let h = rules.horizontal(77, 300);
            for (start, width) in [(v.x() + 21.0, v.width()), (h.y() + 27.0, h.height())] {
                assert!((start * scale).fract().abs() < 0.0001);
                assert!((width * scale - 1.0).abs() < 0.0001);
            }
        }
    }
}
