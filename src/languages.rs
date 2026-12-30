//! The languages that files have as a code.

use crate::{tr_in, tr_mark_in, translation};

/// All languages with a code of two letters in ISO 639, with those of three letters, and their names.
/// If there are two with three letters, video files use the last one.
const LANGUAGES: [(&[&str], &str); 183] = [
    (&["aa", "aar"], tr_mark_in!("language", "Afar")),
    (&["ab", "abk"], tr_mark_in!("language", "Abkhazian")),
    (&["ae", "ave"], tr_mark_in!("language", "Avestan")),
    (&["af", "afr"], tr_mark_in!("language", "Afrikaans")),
    (&["ak", "aka"], tr_mark_in!("language", "Akan")),
    (&["am", "amh"], tr_mark_in!("language", "Amharic")),
    (&["an", "arg"], tr_mark_in!("language", "Aragonese")),
    (&["ar", "ara"], tr_mark_in!("language", "Arabic")),
    (&["as", "asm"], tr_mark_in!("language", "Assamese")),
    (&["av", "ava"], tr_mark_in!("language", "Avar")),
    (&["ay", "aym"], tr_mark_in!("language", "Aymara")),
    (&["az", "aze"], tr_mark_in!("language", "Azerbaijani")),
    (&["ba", "bak"], tr_mark_in!("language", "Bashkir")),
    (&["be", "bel"], tr_mark_in!("language", "Belarusian")),
    (&["bg", "bul"], tr_mark_in!("language", "Bulgarian")),
    (&["bi", "bis"], tr_mark_in!("language", "Bislama")),
    (&["bm", "bam"], tr_mark_in!("language", "Bambara")),
    (&["bn", "ben"], tr_mark_in!("language", "Bengali")),
    (&["bo", "bod", "tib"], tr_mark_in!("language", "Tibetan")),
    (&["br", "bre"], tr_mark_in!("language", "Breton")),
    (&["bs", "bos"], tr_mark_in!("language", "Bosnian")),
    (&["ca", "cat"], tr_mark_in!("language", "Catalan")),
    (&["ce", "che"], tr_mark_in!("language", "Chechen")),
    (&["ch", "cha"], tr_mark_in!("language", "Chamorro")),
    (&["co", "cos"], tr_mark_in!("language", "Corsican")),
    (&["cr", "cre"], tr_mark_in!("language", "Cree")),
    (&["cs", "ces", "cze"], tr_mark_in!("language", "Czech")),
    (&["cu", "chu"], tr_mark_in!("language", "Church Slavic")),
    (&["cv", "chv"], tr_mark_in!("language", "Chuvash")),
    (&["cy", "cym", "wel"], tr_mark_in!("language", "Welsh")),
    (&["da", "dan"], tr_mark_in!("language", "Danish")),
    (&["de", "deu", "ger"], tr_mark_in!("language", "German")),
    (&["dv", "div"], tr_mark_in!("language", "Divehi")),
    (&["dz", "dzo"], tr_mark_in!("language", "Dzongkha")),
    (&["ee", "ewe"], tr_mark_in!("language", "Ewe")),
    (&["el", "ell", "gre"], tr_mark_in!("language", "Greek")),
    (&["en", "eng"], tr_mark_in!("language", "English")),
    (&["eo", "epo"], tr_mark_in!("language", "Esperanto")),
    (&["es", "spa"], tr_mark_in!("language", "Spanish")),
    (&["et", "est"], tr_mark_in!("language", "Estonian")),
    (&["eu", "eus", "baq"], tr_mark_in!("language", "Basque")),
    (&["fa", "fas", "per"], tr_mark_in!("language", "Persian")),
    (&["ff", "ful"], tr_mark_in!("language", "Fulah")),
    (&["fi", "fin"], tr_mark_in!("language", "Finnish")),
    (&["fj", "fij"], tr_mark_in!("language", "Fijian")),
    (&["fo", "fao"], tr_mark_in!("language", "Faroese")),
    (&["fr", "fra", "fre"], tr_mark_in!("language", "French")),
    (&["fy", "fry"], tr_mark_in!("language", "Western Frisian")),
    (&["ga", "gle"], tr_mark_in!("language", "Irish")),
    (&["gd", "gla"], tr_mark_in!("language", "Scottish Gaelic")),
    (&["gl", "glg"], tr_mark_in!("language", "Galician")),
    (&["gn", "grn"], tr_mark_in!("language", "Guarani")),
    (&["gu", "guj"], tr_mark_in!("language", "Gujarati")),
    (&["gv", "glv"], tr_mark_in!("language", "Manx")),
    (&["ha", "hau"], tr_mark_in!("language", "Hausa")),
    (&["he", "heb"], tr_mark_in!("language", "Hebrew")),
    (&["hi", "hin"], tr_mark_in!("language", "Hindi")),
    (&["ho", "hmo"], tr_mark_in!("language", "Hiri Motu")),
    (&["hr", "hrv"], tr_mark_in!("language", "Croatian")),
    (&["ht", "hat"], tr_mark_in!("language", "Haitian Creole")),
    (&["hu", "hun"], tr_mark_in!("language", "Hungarian")),
    (&["hy", "hye", "arm"], tr_mark_in!("language", "Armenian")),
    (&["hz", "her"], tr_mark_in!("language", "Herero")),
    (&["ia", "ina"], tr_mark_in!("language", "Interlingua")),
    (&["id", "ind"], tr_mark_in!("language", "Indonesian")),
    (&["ie", "ile"], tr_mark_in!("language", "Interlingue")),
    (&["ig", "ibo"], tr_mark_in!("language", "Igbo")),
    (&["ii", "iii"], tr_mark_in!("language", "Sichuan Yi")),
    (&["ik", "ipk"], tr_mark_in!("language", "Inupiaq")),
    (&["io", "ido"], tr_mark_in!("language", "Ido")),
    (&["is", "isl", "ice"], tr_mark_in!("language", "Icelandic")),
    (&["it", "ita"], tr_mark_in!("language", "Italian")),
    (&["iu", "iku"], tr_mark_in!("language", "Inuktitut")),
    (&["ja", "jpn"], tr_mark_in!("language", "Japanese")),
    (&["jv", "jav"], tr_mark_in!("language", "Javanese")),
    (&["ka", "kat", "geo"], tr_mark_in!("language", "Georgian")),
    (&["kg", "kon"], tr_mark_in!("language", "Kongo")),
    (&["ki", "kik"], tr_mark_in!("language", "Kikuyu")),
    (&["kj", "kua"], tr_mark_in!("language", "Kuanyama")),
    (&["kk", "kaz"], tr_mark_in!("language", "Kazakh")),
    (&["kl", "kal"], tr_mark_in!("language", "Greenlandic")),
    (&["km", "khm"], tr_mark_in!("language", "Khmer")),
    (&["kn", "kan"], tr_mark_in!("language", "Kannada")),
    (&["ko", "kor"], tr_mark_in!("language", "Korean")),
    (&["kr", "kau"], tr_mark_in!("language", "Kanuri")),
    (&["ks", "kas"], tr_mark_in!("language", "Kashmiri")),
    (&["ku", "kur"], tr_mark_in!("language", "Kurdish")),
    (&["kv", "kom"], tr_mark_in!("language", "Komi")),
    (&["kw", "cor"], tr_mark_in!("language", "Cornish")),
    (&["ky", "kir"], tr_mark_in!("language", "Kyrgyz")),
    (&["la", "lat"], tr_mark_in!("language", "Latin")),
    (&["lb", "ltz"], tr_mark_in!("language", "Luxembourgish")),
    (&["lg", "lug"], tr_mark_in!("language", "Ganda")),
    (&["li", "lim"], tr_mark_in!("language", "Limburgish")),
    (&["ln", "lin"], tr_mark_in!("language", "Lingala")),
    (&["lo", "lao"], tr_mark_in!("language", "Lao")),
    (&["lt", "lit"], tr_mark_in!("language", "Lithuanian")),
    (&["lu", "lub"], tr_mark_in!("language", "Luba-Katanga")),
    (&["lv", "lav"], tr_mark_in!("language", "Latvian")),
    (&["mg", "mlg"], tr_mark_in!("language", "Malagasy")),
    (&["mh", "mah"], tr_mark_in!("language", "Marshallese")),
    (&["mi", "mri", "mao"], tr_mark_in!("language", "Maori")),
    (&["mk", "mkd", "mac"], tr_mark_in!("language", "Macedonian")),
    (&["ml", "mal"], tr_mark_in!("language", "Malayalam")),
    (&["mn", "mon"], tr_mark_in!("language", "Mongolian")),
    (&["mr", "mar"], tr_mark_in!("language", "Marathi")),
    (&["ms", "msa", "may"], tr_mark_in!("language", "Malay")),
    (&["mt", "mlt"], tr_mark_in!("language", "Maltese")),
    (&["my", "mya", "bur"], tr_mark_in!("language", "Burmese")),
    (&["na", "nau"], tr_mark_in!("language", "Nauru")),
    (&["nb", "nob"], tr_mark_in!("language", "Norwegian Bokmål")),
    (&["nd", "nde"], tr_mark_in!("language", "North Ndebele")),
    (&["ne", "nep"], tr_mark_in!("language", "Nepali")),
    (&["ng", "ndo"], tr_mark_in!("language", "Ndonga")),
    (&["nl", "nld", "dut"], tr_mark_in!("language", "Dutch")),
    (&["nn", "nno"], tr_mark_in!("language", "Norwegian Nynorsk")),
    (&["no", "nor"], tr_mark_in!("language", "Norwegian")),
    (&["nr", "nbl"], tr_mark_in!("language", "South Ndebele")),
    (&["nv", "nav"], tr_mark_in!("language", "Navajo")),
    (&["ny", "nya"], tr_mark_in!("language", "Chichewa")),
    (&["oc", "oci"], tr_mark_in!("language", "Occitan")),
    (&["oj", "oji"], tr_mark_in!("language", "Ojibwe")),
    (&["om", "orm"], tr_mark_in!("language", "Oromo")),
    (&["or", "ori"], tr_mark_in!("language", "Odia")),
    (&["os", "oss"], tr_mark_in!("language", "Ossetian")),
    (&["pa", "pan"], tr_mark_in!("language", "Punjabi")),
    (&["pi", "pli"], tr_mark_in!("language", "Pali")),
    (&["pl", "pol"], tr_mark_in!("language", "Polish")),
    (&["ps", "pus"], tr_mark_in!("language", "Pashto")),
    (&["pt", "por"], tr_mark_in!("language", "Portuguese")),
    (&["qu", "que"], tr_mark_in!("language", "Quechua")),
    (&["rm", "roh"], tr_mark_in!("language", "Romansh")),
    (&["rn", "run"], tr_mark_in!("language", "Rundi")),
    (&["ro", "ron", "rum"], tr_mark_in!("language", "Romanian")),
    (&["ru", "rus"], tr_mark_in!("language", "Russian")),
    (&["rw", "kin"], tr_mark_in!("language", "Kinyarwanda")),
    (&["sa", "san"], tr_mark_in!("language", "Sanskrit")),
    (&["sc", "srd"], tr_mark_in!("language", "Sardinian")),
    (&["sd", "snd"], tr_mark_in!("language", "Sindhi")),
    (&["se", "sme"], tr_mark_in!("language", "Northern Sami")),
    (&["sg", "sag"], tr_mark_in!("language", "Sango")),
    (&["si", "sin"], tr_mark_in!("language", "Sinhala")),
    (&["sk", "slk", "slo"], tr_mark_in!("language", "Slovak")),
    (&["sl", "slv"], tr_mark_in!("language", "Slovenian")),
    (&["sm", "smo"], tr_mark_in!("language", "Samoan")),
    (&["sn", "sna"], tr_mark_in!("language", "Shona")),
    (&["so", "som"], tr_mark_in!("language", "Somali")),
    (&["sq", "sqi", "alb"], tr_mark_in!("language", "Albanian")),
    (&["sr", "srp"], tr_mark_in!("language", "Serbian")),
    (&["ss", "ssw"], tr_mark_in!("language", "Swati")),
    (&["st", "sot"], tr_mark_in!("language", "Southern Sotho")),
    (&["su", "sun"], tr_mark_in!("language", "Sundanese")),
    (&["sv", "swe"], tr_mark_in!("language", "Swedish")),
    (&["sw", "swa"], tr_mark_in!("language", "Swahili")),
    (&["ta", "tam"], tr_mark_in!("language", "Tamil")),
    (&["te", "tel"], tr_mark_in!("language", "Telugu")),
    (&["tg", "tgk"], tr_mark_in!("language", "Tajik")),
    (&["th", "tha"], tr_mark_in!("language", "Thai")),
    (&["ti", "tir"], tr_mark_in!("language", "Tigrinya")),
    (&["tk", "tuk"], tr_mark_in!("language", "Turkmen")),
    (&["tl", "tgl"], tr_mark_in!("language", "Tagalog")),
    (&["tn", "tsn"], tr_mark_in!("language", "Tswana")),
    (&["to", "ton"], tr_mark_in!("language", "Tongan")),
    (&["tr", "tur"], tr_mark_in!("language", "Turkish")),
    (&["ts", "tso"], tr_mark_in!("language", "Tsonga")),
    (&["tt", "tat"], tr_mark_in!("language", "Tatar")),
    (&["tw", "twi"], tr_mark_in!("language", "Twi")),
    (&["ty", "tah"], tr_mark_in!("language", "Tahitian")),
    (&["ug", "uig"], tr_mark_in!("language", "Uyghur")),
    (&["uk", "ukr"], tr_mark_in!("language", "Ukrainian")),
    (&["ur", "urd"], tr_mark_in!("language", "Urdu")),
    (&["uz", "uzb"], tr_mark_in!("language", "Uzbek")),
    (&["ve", "ven"], tr_mark_in!("language", "Venda")),
    (&["vi", "vie"], tr_mark_in!("language", "Vietnamese")),
    (&["vo", "vol"], tr_mark_in!("language", "Volapük")),
    (&["wa", "wln"], tr_mark_in!("language", "Walloon")),
    (&["wo", "wol"], tr_mark_in!("language", "Wolof")),
    (&["xh", "xho"], tr_mark_in!("language", "Xhosa")),
    (&["yi", "yid"], tr_mark_in!("language", "Yiddish")),
    (&["yo", "yor"], tr_mark_in!("language", "Yoruba")),
    (&["za", "zha"], tr_mark_in!("language", "Zhuang")),
    (&["zh", "zho", "chi"], tr_mark_in!("language", "Chinese")),
    (&["zu", "zul"], tr_mark_in!("language", "Zulu")),
];

/// The English name without the region. Use the original code or [`long`] for files,
/// and [`display_name`] to show the language.
#[must_use]
pub fn english_name(code: &str) -> Option<&'static str> {
    known(&main(code)).map(|(_, name)| *name)
}

/// The label of a language, keeping a more specific code such as `en-US`. For comparisons
/// use the code or [`english_name`]. An unknown code stays as it is.
#[must_use]
pub fn display_name(code: &str) -> String {
    let Some(english) = english_name(code) else {
        return if main(code) == "und" {
            String::new()
        } else {
            code.to_owned()
        };
    };
    let name = translation::find_in("language", english);
    if code.contains('-') {
        tr_in!(
            "language with region",
            // Translators: A language with its full code, for example “English (en-US)”.
            "{name} ({code})",
            name,
            code
        )
    } else {
        name.to_owned()
    }
}

/// The code with three letters that video files have for a language, without its region.
#[must_use]
pub fn long(code: &str) -> Option<&'static str> {
    known(&main(code))?.0.last().copied()
}

/// A code without its region.
fn main(code: &str) -> String {
    code.split('-').next().unwrap_or(code).to_lowercase()
}

fn known(main: &str) -> Option<&'static (&'static [&'static str], &'static str)> {
    let mut languages = LANGUAGES.iter();
    languages.find(|(codes, _)| codes.contains(&main))
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn a_language_has_one_long_code() {
        let codes = LANGUAGES.iter().flat_map(|(codes, _)| *codes);
        let mut known = HashSet::new();
        assert_eq!(codes.filter(|code| !known.insert(**code)).count(), 0);
        for (code, expected) in [
            ("de", Some("ger")),
            ("DEU", Some("ger")),
            ("ger", Some("ger")),
            ("fr-CA", Some("fre")),
            ("ta", Some("tam")),
            ("gsw", None),
            ("und", None),
        ] {
            assert_eq!(long(code), expected, "{code}");
        }
    }
}
