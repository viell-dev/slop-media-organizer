//! The languages that files have as a code.

/// All languages with a code of two letters in ISO 639, with those of three letters, and their names.
/// If there are two with three letters, video files use the last one.
const LANGUAGES: [(&[&str], &str); 183] = [
    (&["aa", "aar"], "Afar"),
    (&["ab", "abk"], "Abkhazian"),
    (&["ae", "ave"], "Avestan"),
    (&["af", "afr"], "Afrikaans"),
    (&["ak", "aka"], "Akan"),
    (&["am", "amh"], "Amharic"),
    (&["an", "arg"], "Aragonese"),
    (&["ar", "ara"], "Arabic"),
    (&["as", "asm"], "Assamese"),
    (&["av", "ava"], "Avar"),
    (&["ay", "aym"], "Aymara"),
    (&["az", "aze"], "Azerbaijani"),
    (&["ba", "bak"], "Bashkir"),
    (&["be", "bel"], "Belarusian"),
    (&["bg", "bul"], "Bulgarian"),
    (&["bi", "bis"], "Bislama"),
    (&["bm", "bam"], "Bambara"),
    (&["bn", "ben"], "Bengali"),
    (&["bo", "bod", "tib"], "Tibetan"),
    (&["br", "bre"], "Breton"),
    (&["bs", "bos"], "Bosnian"),
    (&["ca", "cat"], "Catalan"),
    (&["ce", "che"], "Chechen"),
    (&["ch", "cha"], "Chamorro"),
    (&["co", "cos"], "Corsican"),
    (&["cr", "cre"], "Cree"),
    (&["cs", "ces", "cze"], "Czech"),
    (&["cu", "chu"], "Church Slavic"),
    (&["cv", "chv"], "Chuvash"),
    (&["cy", "cym", "wel"], "Welsh"),
    (&["da", "dan"], "Danish"),
    (&["de", "deu", "ger"], "German"),
    (&["dv", "div"], "Divehi"),
    (&["dz", "dzo"], "Dzongkha"),
    (&["ee", "ewe"], "Ewe"),
    (&["el", "ell", "gre"], "Greek"),
    (&["en", "eng"], "English"),
    (&["eo", "epo"], "Esperanto"),
    (&["es", "spa"], "Spanish"),
    (&["et", "est"], "Estonian"),
    (&["eu", "eus", "baq"], "Basque"),
    (&["fa", "fas", "per"], "Persian"),
    (&["ff", "ful"], "Fulah"),
    (&["fi", "fin"], "Finnish"),
    (&["fj", "fij"], "Fijian"),
    (&["fo", "fao"], "Faroese"),
    (&["fr", "fra", "fre"], "French"),
    (&["fy", "fry"], "Western Frisian"),
    (&["ga", "gle"], "Irish"),
    (&["gd", "gla"], "Scottish Gaelic"),
    (&["gl", "glg"], "Galician"),
    (&["gn", "grn"], "Guarani"),
    (&["gu", "guj"], "Gujarati"),
    (&["gv", "glv"], "Manx"),
    (&["ha", "hau"], "Hausa"),
    (&["he", "heb"], "Hebrew"),
    (&["hi", "hin"], "Hindi"),
    (&["ho", "hmo"], "Hiri Motu"),
    (&["hr", "hrv"], "Croatian"),
    (&["ht", "hat"], "Haitian Creole"),
    (&["hu", "hun"], "Hungarian"),
    (&["hy", "hye", "arm"], "Armenian"),
    (&["hz", "her"], "Herero"),
    (&["ia", "ina"], "Interlingua"),
    (&["id", "ind"], "Indonesian"),
    (&["ie", "ile"], "Interlingue"),
    (&["ig", "ibo"], "Igbo"),
    (&["ii", "iii"], "Sichuan Yi"),
    (&["ik", "ipk"], "Inupiaq"),
    (&["io", "ido"], "Ido"),
    (&["is", "isl", "ice"], "Icelandic"),
    (&["it", "ita"], "Italian"),
    (&["iu", "iku"], "Inuktitut"),
    (&["ja", "jpn"], "Japanese"),
    (&["jv", "jav"], "Javanese"),
    (&["ka", "kat", "geo"], "Georgian"),
    (&["kg", "kon"], "Kongo"),
    (&["ki", "kik"], "Kikuyu"),
    (&["kj", "kua"], "Kuanyama"),
    (&["kk", "kaz"], "Kazakh"),
    (&["kl", "kal"], "Greenlandic"),
    (&["km", "khm"], "Khmer"),
    (&["kn", "kan"], "Kannada"),
    (&["ko", "kor"], "Korean"),
    (&["kr", "kau"], "Kanuri"),
    (&["ks", "kas"], "Kashmiri"),
    (&["ku", "kur"], "Kurdish"),
    (&["kv", "kom"], "Komi"),
    (&["kw", "cor"], "Cornish"),
    (&["ky", "kir"], "Kyrgyz"),
    (&["la", "lat"], "Latin"),
    (&["lb", "ltz"], "Luxembourgish"),
    (&["lg", "lug"], "Ganda"),
    (&["li", "lim"], "Limburgish"),
    (&["ln", "lin"], "Lingala"),
    (&["lo", "lao"], "Lao"),
    (&["lt", "lit"], "Lithuanian"),
    (&["lu", "lub"], "Luba-Katanga"),
    (&["lv", "lav"], "Latvian"),
    (&["mg", "mlg"], "Malagasy"),
    (&["mh", "mah"], "Marshallese"),
    (&["mi", "mri", "mao"], "Maori"),
    (&["mk", "mkd", "mac"], "Macedonian"),
    (&["ml", "mal"], "Malayalam"),
    (&["mn", "mon"], "Mongolian"),
    (&["mr", "mar"], "Marathi"),
    (&["ms", "msa", "may"], "Malay"),
    (&["mt", "mlt"], "Maltese"),
    (&["my", "mya", "bur"], "Burmese"),
    (&["na", "nau"], "Nauru"),
    (&["nb", "nob"], "Norwegian Bokmål"),
    (&["nd", "nde"], "North Ndebele"),
    (&["ne", "nep"], "Nepali"),
    (&["ng", "ndo"], "Ndonga"),
    (&["nl", "nld", "dut"], "Dutch"),
    (&["nn", "nno"], "Norwegian Nynorsk"),
    (&["no", "nor"], "Norwegian"),
    (&["nr", "nbl"], "South Ndebele"),
    (&["nv", "nav"], "Navajo"),
    (&["ny", "nya"], "Chichewa"),
    (&["oc", "oci"], "Occitan"),
    (&["oj", "oji"], "Ojibwe"),
    (&["om", "orm"], "Oromo"),
    (&["or", "ori"], "Odia"),
    (&["os", "oss"], "Ossetian"),
    (&["pa", "pan"], "Punjabi"),
    (&["pi", "pli"], "Pali"),
    (&["pl", "pol"], "Polish"),
    (&["ps", "pus"], "Pashto"),
    (&["pt", "por"], "Portuguese"),
    (&["qu", "que"], "Quechua"),
    (&["rm", "roh"], "Romansh"),
    (&["rn", "run"], "Rundi"),
    (&["ro", "ron", "rum"], "Romanian"),
    (&["ru", "rus"], "Russian"),
    (&["rw", "kin"], "Kinyarwanda"),
    (&["sa", "san"], "Sanskrit"),
    (&["sc", "srd"], "Sardinian"),
    (&["sd", "snd"], "Sindhi"),
    (&["se", "sme"], "Northern Sami"),
    (&["sg", "sag"], "Sango"),
    (&["si", "sin"], "Sinhala"),
    (&["sk", "slk", "slo"], "Slovak"),
    (&["sl", "slv"], "Slovenian"),
    (&["sm", "smo"], "Samoan"),
    (&["sn", "sna"], "Shona"),
    (&["so", "som"], "Somali"),
    (&["sq", "sqi", "alb"], "Albanian"),
    (&["sr", "srp"], "Serbian"),
    (&["ss", "ssw"], "Swati"),
    (&["st", "sot"], "Southern Sotho"),
    (&["su", "sun"], "Sundanese"),
    (&["sv", "swe"], "Swedish"),
    (&["sw", "swa"], "Swahili"),
    (&["ta", "tam"], "Tamil"),
    (&["te", "tel"], "Telugu"),
    (&["tg", "tgk"], "Tajik"),
    (&["th", "tha"], "Thai"),
    (&["ti", "tir"], "Tigrinya"),
    (&["tk", "tuk"], "Turkmen"),
    (&["tl", "tgl"], "Tagalog"),
    (&["tn", "tsn"], "Tswana"),
    (&["to", "ton"], "Tongan"),
    (&["tr", "tur"], "Turkish"),
    (&["ts", "tso"], "Tsonga"),
    (&["tt", "tat"], "Tatar"),
    (&["tw", "twi"], "Twi"),
    (&["ty", "tah"], "Tahitian"),
    (&["ug", "uig"], "Uyghur"),
    (&["uk", "ukr"], "Ukrainian"),
    (&["ur", "urd"], "Urdu"),
    (&["uz", "uzb"], "Uzbek"),
    (&["ve", "ven"], "Venda"),
    (&["vi", "vie"], "Vietnamese"),
    (&["vo", "vol"], "Volapük"),
    (&["wa", "wln"], "Walloon"),
    (&["wo", "wol"], "Wolof"),
    (&["xh", "xho"], "Xhosa"),
    (&["yi", "yid"], "Yiddish"),
    (&["yo", "yor"], "Yoruba"),
    (&["za", "zha"], "Zhuang"),
    (&["zh", "zho", "chi"], "Chinese"),
    (&["zu", "zul"], "Zulu"),
];

/// The name of a language, with its code if that says more, such as `English (en-US)`. Another code
/// stays as it is.
#[must_use]
pub fn name(code: &str) -> String {
    let main = main(code);
    match known(&main) {
        Some((_, name)) if main.len() == code.len() => (*name).to_owned(),
        Some((_, name)) => format!("{name} ({code})"),
        // It says that the language is not known.
        None if main == "und" => String::new(),
        None => code.to_owned(),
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
