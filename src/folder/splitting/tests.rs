use super::*;

/// How the default rules split a text, with bars around the names.
fn split(text: &str) -> String {
    let split = Splitter::new(&Rules::default()).split(text);
    split.unwrap_or_default().replace('␟', "|")
}

#[test]
fn texts_are_split_at_the_joiners() {
    for (text, expected) in [
        ("Nora Vale feat. Tom Reed", "|Nora Vale| feat. |Tom Reed|"),
        ("Nora Vale FEAT. Tom Reed", "|Nora Vale| FEAT. |Tom Reed|"),
        ("A, B & C", "|A|, |B| & |C|"),
        // Of two joiners that fit, the longer one counts.
        ("A, B, and C", "|A|, |B|, and |C|"),
        ("A + B+C", "|A| + |B|+|C|"),
        ("A duet with B", "|A| duet with |B|"),
        // A name is on both sides of each, and there are no empty ones.
        ("A & & B", "|A| & |& B|"),
        (" & A", ""),
        ("A & ", ""),
        ("A &  ", ""),
        ("", ""),
        ("Nora Vale", ""),
        // The spaces are a part of the joiner.
        ("Anderson", ""),
        ("A&B", ""),
        ("A  &  B", "|A | & | B|"),
        // Letters that are longer in lower case keep their place.
        ("İİ & İA and İ", "|İİ| & |İA| and |İ|"),
        ("A␟ & B", ""),
    ] {
        assert_eq!(split(text), expected, "{text}");
        let parts = expected.replace('|', "");
        assert!(expected.is_empty() || parts == text, "{text}");
    }
}

#[test]
fn some_names_stay_whole() {
    for (text, expected) in [
        ("Earth, Wind & Fire", ""),
        ("earth, wind & FIRE", ""),
        (
            "Earth, Wind & Fire & The Emotions",
            "|Earth, Wind & Fire| & |The Emotions|",
        ),
        (
            "Ramsey Lewis with Earth, Wind & Fire",
            "|Ramsey Lewis| with |Earth, Wind & Fire|",
        ),
        // The name is not in a longer word.
        ("Earth, Wind & Firebird", "|Earth|, |Wind| & |Firebird|"),
        ("Booker T. & The M.G.’s", ""),
    ] {
        assert_eq!(split(text), expected, "{text}");
    }
    let mut rules = Rules::default();
    rules.whole.remove("Earth, wind & fire");
    let splitter = Splitter::new(&rules);
    assert!(splitter.split("Earth, Wind & Fire").is_some());
}

#[test]
fn sort_orders_are_split_where_the_names_are() {
    let rules = Rules::default();
    let splitter = Splitter::new(&rules);
    for (names, sort, expected) in [
        (
            "␟Nora Vale␟ feat. ␟Tom Reed␟",
            "Vale, Nora feat. Reed, Tom",
            "|Vale, Nora| feat. |Reed, Tom|",
        ),
        // The artist is a single name.
        (
            "␟Nick Cave & the Bad Seeds␟",
            "Cave, Nick & the Bad Seeds",
            "",
        ),
        (
            "␟Nick Cave & the Bad Seeds␟ with ␟Kim␟",
            "Cave, Nick & the Bad Seeds with Kim",
            "|Cave, Nick & the Bad Seeds| with |Kim|",
        ),
        // A joiner that has been replaced is the same.
        ("␟A␟ feat. ␟B␟", "A ft. B", "|A| ft. |B|"),
        ("␟A␟ ft. ␟B␟", "A feat. B", "|A| feat. |B|"),
        // Commas are within a sort order.
        ("␟A␟, ␟B␟", "A, B", ""),
        // One that only this text has.
        ("␟A␟ y ␟B␟", "A Y B & C", "|A| Y |B & C|"),
    ] {
        let found = splitter.split_sort_order(sort, Split::new(names).unwrap());
        let found = found.unwrap_or_default().replace('␟', "|");
        assert_eq!(found, expected, "{sort}");
    }
}

#[test]
fn joiners_are_replaced_between_names() {
    let rules = Rules::default();
    let splitter = Splitter::new(&rules);
    for (stored, expected) in [
        ("␟A␟ ft. ␟B␟ & ␟C␟", "␟A␟ feat. ␟B␟ & ␟C␟"),
        ("␟A␟ FEATURING ␟B␟+␟C␟", "␟A␟ feat. ␟B␟ and ␟C␟"),
        // The text around all of them is no joiner.
        (" ft ␟A␟ ft ␟B␟ ft ", " ft ␟A␟ feat. ␟B␟ ft "),
        ("␟A␟", "␟A␟"),
    ] {
        let split = Split::new(stored).unwrap();
        assert_eq!(splitter.replace(split), expected);
    }
    let joiners: Vec<_> = between(Split::new("a ␟A␟ b ␟B␟ c ␟C␟ d").unwrap()).collect();
    assert_eq!(joiners, [" b ", " c "]);
}

#[test]
fn the_rules_to_start_with_are_sound() {
    let rules = Rules::default();
    let mut texts = BTreeSet::new();
    for rule in &rules.joiners {
        assert!(texts.insert(folded(&rule.text)), "twice: {}", rule.text);
        let replaced = rules
            .joiners
            .iter()
            .find(|other| other.is_like(&rule.replacement));
        let kept = replaced.is_none_or(|other| other.replacement.is_empty());
        assert!(kept, "{} is replaced twice", rule.text);
        assert_eq!(rule.in_sort_orders, rule.text != ", ");
    }
    assert!(!rules.replace, "it changes what is printed");

    let names = include_str!("whole-names.txt");
    assert_eq!(names.lines().count(), WELL_KNOWN.len(), "each once");
    let splitter = Splitter::new(&rules);
    for name in names.lines() {
        assert_eq!(name.trim(), name);
        assert_eq!(splitter.split(name), None, "{name}");
        let needed = splitter.joiners.iter().any(|(joiner, _)| {
            let name: Vec<_> = folded(name).chars().collect();
            find(&name, joiner).next().is_some()
        });
        assert!(needed, "{name} has no joiner");
    }
}

#[test]
fn names_that_stay_whole_are_added_and_removed() {
    let mut names = WholeNames::default();
    let known = names.all().len();
    assert!(names.contains("simon & garfunkel "));
    names.insert("Simon & Garfunkel");
    names.insert(" ");
    assert_eq!(names, WholeNames::default(), "nothing new");

    names.insert(" Reed & Vale ");
    names.insert("reed & vale");
    assert!(names.contains("REED & VALE"));
    assert_eq!(names.added().collect::<Vec<_>>(), ["Reed & Vale"]);
    names.remove("Simon & Garfunkel");
    names.remove("Nobody & Nothing");
    assert!(!names.contains("Simon & Garfunkel"));
    assert_eq!(names.removed().collect::<Vec<_>>(), ["Simon & Garfunkel"]);
    assert_eq!(names.all().len(), known);
    assert!(names.all().contains(&"Reed & Vale"));

    let changes = [names.added().collect::<Vec<_>>(), names.removed().collect()];
    assert_eq!(WholeNames::new(&changes[0], &changes[1]), names);
    names.insert("Simon & Garfunkel");
    names.remove("Reed & Vale");
    assert_eq!(names, WholeNames::default());
}
