use super::*;

#[test]
fn natural_order_compares_numbers_by_value_and_ignores_case() {
    let mut values = vec![
        "track 10",
        "Track 9",
        "track 09",
        "",
        "10",
        "9",
        "a",
        "B",
        "b",
        "Ä",
        "z",
        "x2y",
        "x10y",
        "x2",
        "007",
        "7",
        "1000 kbit/s",
        "850 kbit/s",
    ];
    values.sort_by(|a, b| compare(a, b));
    assert_eq!(
        values,
        [
            "",
            "007",
            "7",
            "9",
            "10",
            "850 kbit/s",
            "1000 kbit/s",
            "a",
            "B",
            "b",
            "Track 9",
            "track 09",
            "track 10",
            "x2",
            "x2y",
            "x10y",
            "z",
            "Ä",
        ]
    );
}
