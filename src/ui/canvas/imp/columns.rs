use std::collections::HashMap;

use slop_media_organizer::grid::{FieldId, Grid};

use super::{DEFAULT_WIDTH, GUTTER};

pub(super) struct ColumnLayout {
    edges: Vec<i32>,
}

impl ColumnLayout {
    pub(super) fn new(grid: &Grid, widths: &HashMap<FieldId, i32>) -> Self {
        let mut edges = vec![0];
        for column in 0..grid.columns() {
            let width = widths
                .get(&grid.field(column))
                .copied()
                .unwrap_or(DEFAULT_WIDTH);
            edges.push(edges[column] + width);
        }
        Self { edges }
    }

    pub(super) fn extent(&self) -> i32 {
        self.edges[self.edges.len() - 1]
    }

    pub(super) fn bounds(&self, column: usize, left: i32) -> (i32, i32) {
        let start = self.edges[column];
        (GUTTER + start - left, self.edges[column + 1] - start)
    }

    /// Columns overlapping the `width` pixels of body that start at scroll offset `left`.
    pub(super) fn visible(&self, left: i32, width: i32) -> impl Iterator<Item = (usize, i32, i32)> {
        let first = self
            .edges
            .partition_point(|&edge| edge <= left)
            .saturating_sub(1);
        let end = if width > 0 {
            self.edges
                .partition_point(|&edge| edge < left.saturating_add(width))
                .min(self.edges.len() - 1)
        } else {
            first
        };
        (first..end.max(first)).map(move |column| {
            let (x, column_width) = self.bounds(column, left);
            (column, x, column_width)
        })
    }

    pub(super) fn hit(&self, x: i32, left: i32) -> Option<(usize, i32, i32)> {
        let offset = x.checked_sub(GUTTER)?.checked_add(left)?;
        if x < GUTTER || offset >= self.extent() {
            return None;
        }
        let column = self.edges.partition_point(|&edge| edge <= offset) - 1;
        let (x, width) = self.bounds(column, left);
        Some((column, x, width))
    }
}

#[cfg(test)]
mod tests {
    use slop_media_organizer::synthetic::Synthetic;

    use super::*;

    #[test]
    fn layout_tracks_field_order_and_clips_at_column_edges() {
        let mut grid = Grid::new(Box::new(Synthetic::new(1)));
        let widths = HashMap::from([(grid.field(0), 200)]);
        grid.move_column(0, 1);
        let layout = ColumnLayout::new(&grid, &widths);
        assert_eq!(layout.extent(), 14 * DEFAULT_WIDTH + 200);
        assert_eq!(layout.bounds(1, DEFAULT_WIDTH), (GUTTER, 200));
        assert_eq!(layout.hit(GUTTER - 1, DEFAULT_WIDTH), None);
        assert_eq!(layout.hit(GUTTER, DEFAULT_WIDTH), Some((1, GUTTER, 200)));
        assert_eq!(layout.hit(GUTTER, layout.extent()), None);
        assert_eq!(
            layout.visible(DEFAULT_WIDTH + 10, 190).collect::<Vec<_>>(),
            [(1, GUTTER - 10, 200)]
        );
        assert_eq!(layout.visible(1, 0).count(), 0);
    }
}
