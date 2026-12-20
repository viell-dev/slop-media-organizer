//! Orders that the user has chosen, of things that can be added and go away.

/// `order` with each thing in `all` once. One that it lacks comes after the one that it follows in
/// `all`, which has the usual order. Anything else is left out.
pub fn complete<T: Copy + Eq>(order: impl IntoIterator<Item = T>, all: &[T]) -> Vec<T> {
    let mut complete = Vec::with_capacity(all.len());
    for thing in order {
        if all.contains(&thing) && !complete.contains(&thing) {
            complete.push(thing);
        }
    }
    let mut place = 0;
    for thing in all {
        let known = complete.iter().position(|known| known == thing);
        let index = known.unwrap_or_else(|| {
            complete.insert(place, *thing);
            place
        });
        place = index + 1;
    }
    complete
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_order_gets_what_it_lacks_after_what_comes_before_it() {
        let all = ['a', 'b', 'c', 'd'];
        let order = |order: &str| String::from_iter(complete(order.chars(), &all));
        assert_eq!(order(""), "abcd");
        assert_eq!(order("dcba"), "dcba");
        assert_eq!(order("db"), "adbc");
        assert_eq!(order("ca"), "cdab");
        assert_eq!(order("xbbxa"), "bcda", "each once, and nothing else");
    }
}
