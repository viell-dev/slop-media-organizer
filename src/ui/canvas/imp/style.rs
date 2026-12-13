use gtk::{gdk, graphene, prelude::*};

use super::{Widget, unit};

pub(super) struct Palette {
    pub background: gdk::RGBA,
    pub header: gdk::RGBA,
    pub line: gdk::RGBA,
    pub selection: gdk::RGBA,
    pub selected_text: gdk::RGBA,
}

impl Palette {
    #[expect(
        deprecated,
        reason = "GTK 4.12 exposes named theme colors through StyleContext"
    )]
    pub(super) fn new(widget: &Widget) -> Self {
        let style = widget.style_context();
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
        Self {
            background,
            header,
            line: color(&["borders", "theme_borders_color"], text),
            selection: color(&["accent_bg_color", "theme_selected_bg_color"], text),
            selected_text: color(&["accent_fg_color", "theme_selected_fg_color"], background),
        }
    }
}

/// Snap in surface coordinates, including the grid's offset in its window.
pub(super) struct Rules {
    scale: f32,
    origin: graphene::Point,
}

impl Rules {
    #[expect(clippy::cast_possible_truncation, reason = "GSK coordinates are f32")]
    pub(super) fn new(widget: &Widget) -> Self {
        let native = widget.native();
        let zero = graphene::Point::new(0.0, 0.0);
        Self {
            scale: native
                .as_ref()
                .and_then(NativeExt::surface)
                .map_or(1.0, |s| s.scale() as f32),
            origin: native
                .and_then(|n| widget.compute_point(&n, &zero))
                .unwrap_or(zero),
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

#[test]
fn fractional_rules_cover_one_device_pixel() {
    for scale in [1.0, 1.25, 1.5, 2.0] {
        let rules = Rules {
            scale,
            origin: graphene::Point::new(7.0, 15.0),
        };
        let v = rules.vertical(102, 0, 300);
        let h = rules.horizontal(77, 300);
        for (start, width) in [(v.x() + 7.0, v.width()), (h.y() + 15.0, h.height())] {
            assert!((start * scale).fract().abs() < 0.0001);
            assert!((width * scale - 1.0).abs() < 0.0001);
        }
    }
}
