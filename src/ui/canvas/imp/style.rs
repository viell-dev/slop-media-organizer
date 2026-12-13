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
        reason = "GTK 4.14 exposes named theme colors through StyleContext"
    )]
    pub(super) fn new(widget: &Widget) -> Self {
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
        Self {
            background,
            header,
            line: color(&["borders"], text),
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
