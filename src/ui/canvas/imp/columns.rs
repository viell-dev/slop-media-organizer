use media_organizer::grid::{FieldId, Grid};

/// How far from a column's edge the pointer can drag it.
const HANDLE: i32 = 5;

pub(super) struct ColumnLayout {
    edges: Vec<i32>,
    gutter: i32,
}

impl ColumnLayout {
    pub(super) fn new(grid: &Grid, width: impl Fn(FieldId) -> i32, gutter: i32) -> Self {
        let mut edges = vec![0];
        for column in 0..grid.columns() {
            edges.push(edges[column] + width(grid.field(column)));
        }
        Self { edges, gutter }
    }

    pub(super) fn extent(&self) -> i32 {
        self.edges[self.edges.len() - 1]
    }

    pub(super) fn bounds(&self, column: usize, left: i32) -> (i32, i32) {
        let start = self.edges[column];
        (self.gutter + start - left, self.edges[column + 1] - start)
    }

    /// How far a column starts from the first one.
    pub(super) fn start(&self, column: usize) -> i32 {
        self.edges[column]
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
        let offset = x.checked_sub(self.gutter)?.checked_add(left)?;
        if x < self.gutter || offset >= self.extent() {
            return None;
        }
        let column = self.edges.partition_point(|&edge| edge <= offset) - 1;
        let (x, width) = self.bounds(column, left);
        Some((column, x, width))
    }

    /// The column whose right edge is close enough to `x` to drag.
    pub(super) fn handle(&self, x: i32, left: i32) -> Option<usize> {
        if x < self.gutter {
            return None;
        }
        let offset = x - self.gutter + left;
        let mut ends = self.edges.iter().skip(1);
        ends.position(|&end| (end - offset).abs() <= HANDLE)
    }

    /// Where dropping a column at `x` moves it, and the edge it goes to, if it moves at all.
    pub(super) fn drop_target(&self, column: usize, x: i32, left: i32) -> Option<(usize, i32)> {
        let offset = x.saturating_sub(self.gutter).saturating_add(left);
        let middles = self
            .edges
            .windows(2)
            .map(|edges| i32::midpoint(edges[0], edges[1]));
        let edge = middles.take_while(|&middle| middle < offset).count();
        let target = edge - usize::from(edge > column);
        (target != column).then(|| (target, self.gutter + self.edges[edge] - left))
    }
}

#[cfg(test)]
mod tests {
    use media_organizer::synthetic::Synthetic;

    use super::super::{DEFAULT_WIDTH, GUTTER};
    use super::*;

    #[test]
    fn layout_tracks_field_order_and_clips_at_column_edges() {
        let mut grid = Grid::new(Box::new(Synthetic::new(1)));
        let first = grid.field(0);
        let width = |field| if field == first { 200 } else { DEFAULT_WIDTH };
        grid.move_column(0, 1);
        let layout = ColumnLayout::new(&grid, width, GUTTER);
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

    #[test]
    fn edges_take_a_resize_and_middles_a_move() {
        let grid = Grid::new(Box::new(Synthetic::new(1)));
        let layout = ColumnLayout::new(&grid, |_| DEFAULT_WIDTH, GUTTER);
        let edge = |column| GUTTER + column * DEFAULT_WIDTH;
        assert_eq!(layout.handle(edge(0), 0), None);
        for x in [edge(1) - 5, edge(1) + 5] {
            assert_eq!(layout.handle(x, 0), Some(0));
        }
        assert_eq!(layout.handle(edge(1) + 6, 0), None);
        assert_eq!(layout.handle(edge(0), DEFAULT_WIDTH), Some(0));
        assert_eq!(layout.handle(edge(0) - 1, DEFAULT_WIDTH), None);

        let middle = |column| edge(column) + DEFAULT_WIDTH / 2;
        for x in [middle(1) + 1, middle(3)] {
            assert_eq!(layout.drop_target(2, x, 0), None);
        }
        assert_eq!(layout.drop_target(2, middle(1), 0), Some((1, edge(1))));
        assert_eq!(layout.drop_target(2, i32::MIN, 0), Some((0, edge(0))));
        assert_eq!(layout.drop_target(2, middle(3) + 1, 0), Some((3, edge(4))));
        assert_eq!(layout.drop_target(2, i32::MAX, 0), Some((14, edge(15))));
        assert_eq!(
            layout.drop_target(2, middle(0), DEFAULT_WIDTH),
            Some((1, edge(0)))
        );
    }
}
