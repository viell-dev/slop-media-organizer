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
        ("A + B", "|A| + |B|"),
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
        ("A+B", ""),
        // These are more often within a name, or between two names of the same artist.
        ("A battles B", ""),
        ("A aka B", ""),
        ("A a.k.a. B", ""),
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
        ("␟A␟ FEATURING ␟B␟ + ␟C␟", "␟A␟ feat. ␟B␟ and ␟C␟"),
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
    let known = names.lines().count() + WITH_SEPARATORS.len();
    assert_eq!(known, WELL_KNOWN.len(), "each once");
    assert!(WITH_SEPARATORS.iter().all(|name| name.contains('/')));
    let splitter = Splitter::new(&rules);
    for name in names.lines() {
        assert_eq!(name.trim(), name);
        assert_eq!(splitter.split(name), None, "{name}");
        let needed = splitter.joiners.iter().any(
            |Known {
                 characters: joiner, ..
             }| {
                let name: Vec<_> = folded(name).chars().collect();
                find(&name, joiner).next().is_some()
            },
        );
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

/// A draft from parts with bars between them, starting with the text before the first name.
fn draft(parts: &str) -> Draft {
    let parts: Vec<_> = parts.split('|').map(str::to_owned).collect();
    Draft::new(&parts)
}

/// The texts before the names and the names, with a bar between the parts.
fn rows(draft: &Draft) -> String {
    let rows = draft.rows().iter();
    let rows: Vec<_> = rows.flat_map(|row| [row.before(), row.name()]).collect();
    rows.join("|")
}

#[test]
fn a_draft_becomes_a_split() {
    for (parts, rows_, stored) in [
        ("|A| & |B|", "|A| & |B", "␟A␟ & ␟B␟"),
        ("|A| (feat. |B|)", "|A| (feat. |B|)|", "␟A␟ (feat. ␟B␟)"),
        ("“|A|”", "“|A|”|", "“␟A␟”"),
        // A single name is no split, unless there is text around it.
        ("|A & B|", "|A & B", "A & B"),
    ] {
        let draft = draft(parts);
        assert_eq!(rows(&draft), rows_, "{parts}");
        assert_eq!(draft.finished().as_deref(), Some(stored), "{parts}");
        assert_eq!(draft.text(), parts.replace('|', ""), "{parts}");
    }
}

#[test]
fn a_draft_says_what_is_missing() {
    for (parts, missing) in [
        ("||", Missing::Name(0)),
        // The values of a tag do not say what is between them.
        ("|A||B||C|", Missing::Joiner(1)),
        ("|A| & |B||C|", Missing::Joiner(2)),
        ("|A| & || & |C|", Missing::Name(1)),
        ("|A| ␟ |B|", Missing::Mark(1)),
        ("|A␟|", Missing::Mark(0)),
    ] {
        let draft = draft(parts);
        assert_eq!(draft.missing(), Some(missing), "{parts}");
        assert_eq!(draft.finished(), None, "{parts}");
    }
    let mut draft = draft("|A||B|");
    draft.set_before(1, " & ");
    assert_eq!(draft.finished().as_deref(), Some("␟A␟ & ␟B␟"));
}

#[test]
fn the_rows_of_a_draft_change() {
    let start = draft("(|A| & |B| feat. |C|)");
    let change = |change: &dyn Fn(&mut Draft)| {
        let mut draft = start.clone();
        change(&mut draft);
        rows(&draft)
    };
    assert_eq!(change(&|_| ()), "(|A| & |B| feat. |C|)|");
    // The texts before the names stay where they are.
    assert_eq!(change(&|draft| draft.swap(0, 2)), "(|C| & |B| feat. |A|)|");
    assert_eq!(change(&|draft| draft.swap(1, 0)), "(|B| & |A| feat. |C|)|");
    assert_eq!(change(&|draft| draft.remove(0)), "(|B| feat. |C|)|");
    assert_eq!(change(&|draft| draft.remove(1)), "(|A| feat. |C|)|");
    assert_eq!(change(&|draft| draft.remove(3)), "(|A| & |B| feat. |C");
    assert_eq!(change(&|draft| draft.join(1)), "(|A & B| feat. |C|)|");
    assert_eq!(change(&|draft| draft.join(0)), change(&|_| ()));
    let added = "(|A| & |B| feat. |C|||)|";
    for after in [2, 3] {
        let mut draft = start.clone();
        assert_eq!(draft.add(after), 3);
        assert_eq!(rows(&draft), added, "before the text at the end");
    }
    assert!(start.can_swap(0, 1));
    for (one, other) in [(0, 0), (2, 3), (2, 4)] {
        assert!(!start.can_swap(one, other), "{one} {other}");
    }
    let mut single = draft("|A|");
    single.remove(0);
    assert_eq!(rows(&single), "|A");
}

#[test]
fn a_draft_remembers_the_joiners_it_replaces() {
    let rules = Rules::default();
    let splitter = Splitter::new(&rules);
    let mut draft = draft(" ft. |A| ft. |B| + |C| ft. ");
    draft.replace_joiners(Some(&splitter));
    let replaced = " ft. |A| feat. |B| and |C| ft. |";
    assert_eq!(rows(&draft), replaced, "only between names");
    draft.replace_joiners(Some(&splitter));
    assert_eq!(rows(&draft), replaced);
    draft.swap(0, 1);
    draft.set_before(1, " featuring ");
    draft.replace_joiners(None);
    assert_eq!(
        rows(&draft),
        " ft. |B| featuring |A| + |C| ft. |",
        "what the user has typed stays"
    );
    // A name has the text of the tag.
    draft.replace_joiners(Some(&splitter));
    draft.join(2);
    assert_eq!(rows(&draft), " ft. |B| feat. |A + C| ft. |");
}
