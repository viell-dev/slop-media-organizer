//! Where the selected items of a list go when the user moves them.

/// Where to move all selected items of a list.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum To {
    /// Each by one place towards the start. Those that are already there stay.
    Earlier,
    /// Each by one place towards the end. Those that are already there stay.
    Later,
    /// Together to where this many items are before them now.
    Gap(usize),
}

impl To {
    /// The places that the items have now, in their new order, or `None` if nothing moves.
    #[must_use]
    pub fn order(self, selected: &[bool]) -> Option<Vec<usize>> {
        match self {
            Self::Earlier => stepped(selected, true),
            Self::Later => stepped(selected, false),
            Self::Gap(gap) => inserted(selected, gap),
        }
    }
}

/// The order after each selected item has moved by one place, or `None` if none can. Those that are
/// already at that end stay.
fn stepped(selected: &[bool], up: bool) -> Option<Vec<usize>> {
    let mut order: Vec<_> = (0..selected.len()).collect();
    let mut moved = false;
    for step in 1..order.len() {
        // From the end that they move to, so that an item makes room for the one behind it.
        let (to, from) = if up {
            (step - 1, step)
        } else {
            (order.len() - step, order.len() - step - 1)
        };
        if selected[order[from]] && !selected[order[to]] {
            order.swap(from, to);
            moved = true;
        }
    }
    moved.then_some(order)
}

/// The order after all selected items were put together where `gap` items are above, or `None` if
/// that changes nothing.
fn inserted(selected: &[bool], gap: usize) -> Option<Vec<usize>> {
    let items = |range: std::ops::Range<usize>, wanted| {
        range.filter(move |&index| selected[index] == wanted)
    };
    let order: Vec<_> = items(0..gap, false)
        .chain(items(0..selected.len(), true))
        .chain(items(gap..selected.len(), false))
        .collect();
    (!order.is_sorted()).then_some(order)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The letters of a list, where the selected ones are uppercase, in another order.
    fn after(list: &str, order: Option<Vec<usize>>) -> Option<String> {
        let letters: Vec<_> = list.chars().collect();
        Some(order?.into_iter().map(|index| letters[index]).collect())
    }

    fn selected(list: &str) -> Vec<bool> {
        list.chars().map(char::is_uppercase).collect()
    }

    #[test]
    fn selected_items_move_by_one_and_wait_at_the_end() {
        let step = |list: &str, to: To| after(list, to.order(&selected(list)));
        assert_eq!(step("aBcDe", To::Earlier).as_deref(), Some("BaDce"));
        assert_eq!(step("BaDce", To::Earlier).as_deref(), Some("BDace"));
        assert_eq!(step("BDace", To::Earlier), None);
        assert_eq!(step("aBCde", To::Later).as_deref(), Some("adBCe"));
        assert_eq!(step("abC", To::Later), None);
        assert_eq!(step("abc", To::Later), None);
        assert_eq!(step("", To::Earlier), None);
    }

    #[test]
    fn dropped_items_come_together_at_the_gap() {
        let insert = |list: &str, gap| after(list, To::Gap(gap).order(&selected(list)));
        assert_eq!(insert("aBcDe", 0).as_deref(), Some("BDace"));
        // The rows above the gap that move do not count.
        assert_eq!(insert("aBcDe", 3).as_deref(), Some("acBDe"));
        assert_eq!(insert("aBcDe", 5).as_deref(), Some("aceBD"));
        for gap in 1..=3 {
            assert_eq!(insert("aBCd", gap), None, "they are already there");
        }
    }
}
