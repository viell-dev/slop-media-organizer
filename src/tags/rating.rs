//! Ratings. The app has them as up to 5 stars with up to three decimals, such as `3.5`. Files have
//! them on several scales, all of which have a 0. To the app, such a song is not rated.

use crate::tr_mark;

/// The most stars.
const FULL: f64 = 5.0;

/// No stars, which is no rating.
const NONE: &str = "0";

/// How a field counts the stars.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Scale {
    /// From 0 to 1, as the Free Media Player Specifications define their field.
    Fraction,
    /// From 0 to 100.
    Percent,
    /// Windows property system (System.Rating) as stored in `WM/SharedUserRating`.
    Windows,
    /// Up to 5 for stars, or more than that for percent. Programs do not agree on it.
    Any,
    /// The byte of an ID3 popularimeter, whatever play count follows it.
    Byte,
    /// The same byte as the number that it is, for another tag than the rating.
    Number,
}

impl Scale {
    /// The stars that a field has with this text, or `None` if it does not have a rating. Not all
    /// programs mean the lowest rating with 0, and the app cannot show it as one.
    pub(super) fn read(self, text: &str) -> Option<String> {
        if matches!(self, Self::Byte | Self::Number) {
            let byte = text.split_once(',').map_or(text, |(byte, _)| byte);
            return if self == Self::Number {
                Some(byte.to_owned())
            } else {
                stars_of_byte(byte.parse().ok()?).map(shown)
            };
        }
        if self == Self::Windows {
            return Some(
                match text.parse::<u8>().ok()? {
                    1..=12 => "1",
                    13..=37 => "2",
                    38..=62 => "3",
                    63..=87 => "4",
                    88..=99 => "5",
                    _ => return None,
                }
                .into(),
            );
        }
        let number = number(text)?;
        let stars = match self {
            Self::Fraction if number <= 1.0 => number * FULL,
            Self::Any if number <= FULL => number,
            Self::Percent | Self::Any if number <= 100.0 => number / 20.0,
            _ => return None,
        };
        Some(shown(stars)).filter(|stars| stars != NONE)
    }

    /// The text of a field for these stars, where it has `stored` now. It keeps the scale of that.
    /// Returns `None` if this is no rating.
    pub(super) fn write(self, stars: &str, stored: Option<&str>) -> Option<String> {
        let stars = rated(stars)?;
        let percent = || shown((stars * 20.0).round());
        Some(match self {
            Self::Fraction => decimal(stars / FULL, 4),
            Self::Percent => percent(),
            Self::Windows => match stars {
                x if x < 1.5 => "1",
                x if x < 2.5 => "25",
                x if x < 3.5 => "50",
                x if x < 4.5 => "75",
                _ => "99",
            }
            .to_owned(),
            // So few percent would be read as stars.
            Self::Any if (stars * 20.0).round() > FULL => {
                let before = stored.and_then(number);
                if before.is_some_and(|before| before > FULL) {
                    percent()
                } else {
                    shown(stars)
                }
            }
            Self::Any => shown(stars),
            Self::Byte | Self::Number => return None,
        })
    }
}

/// The stars of a rating, which are more than none.
fn rated(stars: &str) -> Option<f64> {
    number(stars).filter(|stars| *stars > 0.0 && *stars <= FULL)
}

/// Whether this is a rating of no stars on one of the scales that have a number for them.
pub(super) fn is_zero(text: &str) -> bool {
    number(text) == Some(0.0)
}

/// A number without a sign or an exponent.
fn number(text: &str) -> Option<f64> {
    let text = text.trim();
    let plain = text
        .bytes()
        .all(|byte| byte.is_ascii_digit() || byte == b'.');
    text.parse().ok().filter(|_| plain)
}

fn decimal(number: f64, places: usize) -> String {
    let text = format!("{number:.places$}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text.is_empty() { "0" } else { text }.to_owned()
}

fn shown(stars: f64) -> String {
    decimal(stars, 3)
}

/// The bytes that stand for half and whole stars in Windows, `MediaMonkey` and `MusicBee`. Half a star
/// is more than a whole one, as Windows had 1 for that already.
const BYTES: [(u8, f64); 10] = [
    (13, 0.5),
    (1, 1.0),
    (54, 1.5),
    (64, 2.0),
    (118, 2.5),
    (128, 3.0),
    (186, 3.5),
    (196, 4.0),
    (242, 4.5),
    (255, 5.0),
];

/// The same for programs that spread the stars evenly, such as `Traktor` and `Picard`.
const EVEN: [(u8, f64); 4] = [(51, 1.0), (102, 2.0), (153, 3.0), (204, 4.0)];

/// The stars that the byte of a popularimeter stands for. Any other byte gives whole stars by the
/// ranges that Windows has. 0 is no rating.
fn stars_of_byte(byte: u8) -> Option<f64> {
    let mut known = BYTES.iter().chain(&EVEN);
    if let Some((_, stars)) = known.find(|(known, _)| *known == byte) {
        return Some(*stars);
    }
    Some(match byte {
        0 => return None,
        1..32 => 1.0,
        32..96 => 2.0,
        96..160 => 3.0,
        160..224 => 4.0,
        224.. => 5.0,
    })
}

/// The stars of a rating on an unknown scale, or `None` if it is not a rating.
pub(crate) fn stars(text: &str) -> Option<String> {
    Scale::Any.read(text).or_else(|| Scale::Byte.read(text))
}

/// How many half stars a rating has, rounded down, so that only full marks are 10. `None` if this is
/// no rating.
#[must_use]
pub fn half_stars(rating: &str) -> Option<u8> {
    let stars = rated(rating)?;
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "it is from 0 to 10"
    )]
    Some((stars * 2.0) as u8)
}

/// The rating with this many half stars.
#[must_use]
pub fn of_half_stars(halves: u8) -> String {
    shown(f64::from(halves) / 2.0)
}

/// Why a value is no rating, if it is none.
pub(super) fn error(value: &str) -> Option<&'static str> {
    half_stars(value)
        .is_none()
        .then_some(tr_mark!("Enter a number of stars up to 5, such as 3.5"))
}

/// A rating as the user enters it in place of another one, which 0 takes away. What is no rating stays
/// as it is, so that the user can see and correct it.
#[expect(clippy::unnecessary_wraps, reason = "other tags refuse some texts")]
pub(crate) fn enter(_: &str, text: &str) -> Result<String, &'static str> {
    let stars = number(text).filter(|stars| *stars <= FULL);
    let mut entered = stars.map_or_else(|| text.to_owned(), shown);
    if entered == NONE {
        entered.clear();
    }
    Ok(entered)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stars_are_read_from_every_scale() {
        for (scale, text, stars) in [
            (Scale::Fraction, "0.7", Some("3.5")),
            (Scale::Fraction, "0.746", Some("3.73")),
            (Scale::Fraction, "0.998", Some("4.99")),
            (Scale::Fraction, "1.0", Some("5")),
            (Scale::Fraction, "0", None),
            (Scale::Fraction, "0.00001", None),
            (Scale::Fraction, " 0.1 ", Some("0.5")),
            (Scale::Fraction, "4", None),
            (Scale::Fraction, "-1", None),
            (Scale::Percent, "80", Some("4")),
            (Scale::Percent, "5", Some("0.25")),
            (Scale::Percent, "0", None),
            (Scale::Percent, "101", None),
            (Scale::Any, "4", Some("4")),
            (Scale::Any, "0.0", None),
            (Scale::Any, "0.5", Some("0.5")),
            (Scale::Any, "5", Some("5")),
            (Scale::Any, "10", Some("0.5")),
            (Scale::Any, "100", Some("5")),
            (Scale::Any, "255", None),
            (Scale::Any, "five", None),
            (Scale::Any, "1e1", None),
            (Scale::Any, "NaN", None),
            (Scale::Byte, "196, 5 plays", Some("4")),
            (Scale::Byte, "13", Some("0.5")),
            (Scale::Byte, "1", Some("1")),
            (Scale::Byte, "204", Some("4")),
            (Scale::Byte, "252", Some("5")),
            (Scale::Byte, "0, 5 plays", None),
            (Scale::Number, "196, 5 plays", Some("196")),
        ] {
            assert_eq!(scale.read(text).as_deref(), stars, "{scale:?} {text}");
        }
    }

    #[test]
    fn stars_are_written_on_the_scale_that_a_field_has() {
        for (scale, stars, stored, text) in [
            (Scale::Fraction, "3.5", None, Some("0.7")),
            (Scale::Fraction, "3.73", Some("0.5"), Some("0.746")),
            (Scale::Fraction, "5", None, Some("1")),
            (Scale::Fraction, "0", None, None),
            (Scale::Percent, "3.5", None, Some("70")),
            (Scale::Percent, "3.73", None, Some("75")),
            (Scale::Any, "3.5", None, Some("3.5")),
            (Scale::Any, "3.5", Some("4"), Some("3.5")),
            (Scale::Any, "3.5", Some("80"), Some("70")),
            (Scale::Any, "0.2", Some("80"), Some("0.2")),
            (Scale::Byte, "3.5", None, None),
            (Scale::Any, "6", None, None),
            (Scale::Fraction, "good", None, None),
        ] {
            assert_eq!(scale.write(stars, stored).as_deref(), text, "{stars}");
        }
        for thousandths in 1..=5000 {
            let stars = shown(f64::from(thousandths) / 1000.0);
            let text = Scale::Fraction.write(&stars, None).unwrap();
            assert_eq!(Scale::Fraction.read(&text), Some(stars));
        }
    }

    #[test]
    fn half_stars_are_rounded_down() {
        for (rating, halves) in [
            ("5", Some(10)),
            ("4.99", Some(9)),
            ("3.73", Some(7)),
            ("0.49", Some(0)),
            ("0", None),
            ("", None),
            ("5.1", None),
            ("Five", None),
        ] {
            assert_eq!(half_stars(rating), halves, "{rating}");
        }
        for halves in 1..=10 {
            assert_eq!(half_stars(&of_half_stars(halves)), Some(halves));
        }
        assert_eq!(enter("", "3.50").as_deref(), Ok("3.5"));
        assert_eq!(enter("", "7").as_deref(), Ok("7"));
        assert_eq!(enter("4", "").as_deref(), Ok(""));
        assert_eq!(enter("4", "0").as_deref(), Ok(""));
        assert_eq!(enter("4", "0.0").as_deref(), Ok(""));
    }
}
