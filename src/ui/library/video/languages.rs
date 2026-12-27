//! The names of languages that tracks have as a code.

/// The codes of a language in ISO 639, with two letters and with three, and its name.
const LANGUAGES: [(&[&str], &str); 46] = [
    (&["ar", "ara"], "Arabic"),
    (&["bg", "bul"], "Bulgarian"),
    (&["ca", "cat"], "Catalan"),
    (&["cs", "ces", "cze"], "Czech"),
    (&["cy", "cym", "wel"], "Welsh"),
    (&["da", "dan"], "Danish"),
    (&["de", "deu", "ger"], "German"),
    (&["el", "ell", "gre"], "Greek"),
    (&["en", "eng"], "English"),
    (&["es", "spa"], "Spanish"),
    (&["et", "est"], "Estonian"),
    (&["eu", "eus", "baq"], "Basque"),
    (&["fa", "fas", "per"], "Persian"),
    (&["fi", "fin"], "Finnish"),
    (&["fr", "fra", "fre"], "French"),
    (&["ga", "gle"], "Irish"),
    (&["gl", "glg"], "Galician"),
    (&["he", "heb"], "Hebrew"),
    (&["hi", "hin"], "Hindi"),
    (&["hr", "hrv"], "Croatian"),
    (&["hu", "hun"], "Hungarian"),
    (&["id", "ind"], "Indonesian"),
    (&["is", "isl", "ice"], "Icelandic"),
    (&["it", "ita"], "Italian"),
    (&["ja", "jpn"], "Japanese"),
    (&["ko", "kor"], "Korean"),
    (&["la", "lat"], "Latin"),
    (&["lt", "lit"], "Lithuanian"),
    (&["lv", "lav"], "Latvian"),
    (&["ms", "msa", "may"], "Malay"),
    (&["nb", "nob"], "Norwegian Bokmål"),
    (&["nl", "nld", "dut"], "Dutch"),
    (&["nn", "nno"], "Norwegian Nynorsk"),
    (&["no", "nor"], "Norwegian"),
    (&["pl", "pol"], "Polish"),
    (&["pt", "por"], "Portuguese"),
    (&["ro", "ron", "rum"], "Romanian"),
    (&["ru", "rus"], "Russian"),
    (&["sk", "slk", "slo"], "Slovak"),
    (&["sl", "slv"], "Slovenian"),
    (&["sr", "srp"], "Serbian"),
    (&["sv", "swe"], "Swedish"),
    (&["th", "tha"], "Thai"),
    (&["tr", "tur"], "Turkish"),
    (&["uk", "ukr"], "Ukrainian"),
    (&["zh", "zho", "chi"], "Chinese"),
];

/// The name of a language, with its code if that says more, such as `English (en-US)`. Another code
/// stays as it is.
pub(super) fn name(code: &str) -> String {
    let main = code.split('-').next().unwrap_or(code).to_lowercase();
    let mut languages = LANGUAGES.iter();
    let known = languages.find(|(codes, _)| codes.contains(&main.as_str()));
    match known {
        Some((_, name)) if main.len() == code.len() => (*name).to_owned(),
        Some((_, name)) => format!("{name} ({code})"),
        // It says that the language is not known.
        None if main == "und" => String::new(),
        None => code.to_owned(),
    }
}
