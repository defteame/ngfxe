// SPDX-License-Identifier: MPL-2.0

//! The languages of the language packs: a pack's `TEXT` chunk holds one sub-entry per language, named in four
//! characters and numbered with Nokia's language id (the prior work's id table). Names come in two spellings, four
//! letters (`UKRA`, `RUSS`: the 6220's 04.08 packs and the 6610i's) and two letters and two digits (`UK00`: the 6220's
//! 06.34, the 3220's); this table gives each name its language's tag (BCP 47), English name and own name.
//!
//! - One row per name, in either spelling, sorted by name. The id is the one the packs number the name with: one id
//!   per name in every pack measured, and one id for a language's two spellings (`UK00` and `UKRA` are both `0x29`)
//!   \[C:fw\].
//! - Editions of a language are rows of their own, told apart by id and pack: the second spelling's `10` is the
//!   Americas' edition (`EN10`, `PT10`, `ES10`, `FR10`: the four-letter `AMEN`, `BRPO`, `AMSP`, `CANF`, ids
//!   `0x23`–`0x26`); `ZH00` is simplified Chinese (`CHNS`, `0x16`) and `ZH10` traditional (`CHNT`, `0x17`); the Hong
//!   Kong pack's traditional edition (`ZH20`, `CHNH`) and the China pack's simplified one (`ZH03`, `CHIN`; its strings
//!   plain UTF-16) are editions of those; `EN04` and `ENGO` are a customer's English (pack O).
//! - The own name is the pack's first string for the language \[C:fw\]; the English name and the tag are \[D\], from
//!   the id (the prior work's id table), the own name and the pack (an edition's region).
//!
//! The trial `tests/tests/package_variants.rs` reads every language pack of the registered builds' packages and of the
//! corpus, and fails on a name not here or an id other than its row's. The tools show a name the table lacks by its
//! pack name alone.
//!
//! Not in the table \[C:run\] (a walk of the whole DCT-4 library, 2,337 packages, made before the rows `EN20` and
//! `ZH40` were added): 222 names and ids, 119 names more than the table then held: the later languages (ids from
//! `0x33`: Amharic to Yoruba), further editions (`EN03` … `EN20`, `ES1C`), a bilingual edition's pair of names (`ENFR`,
//! `DEHR`, `NLFR`: the first language's id) and `SPA_`. The later languages' ids are a product's own (`TA00` is `0x3B`
//! in some products and `0x3C` in others, where `0x3C` is `TE00` elsewhere), so the name is the key and the id its
//! check.

/// One name a language pack gives a language.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PackLanguage {
    /// The name, as the pack spells it (`UK00`, `UKRA`).
    pub name: &'static str,
    /// Nokia's language number: the `TEXT` sub-entry's id.
    pub id: u32,
    /// The language's tag (BCP 47).
    pub tag: &'static str,
    /// Its name in English.
    pub english: &'static str,
    /// Its own name.
    pub own: &'static str,
    /// Where it was read.
    pub src: &'static str,
}

/// The name a row's evidence is given (the measured packs).
const FW: &str =
    "[C:fw] the packs of the registered builds and the corpus; prior:work (its table of Nokia's language ids)";

/// Every name a language pack gives a language, sorted by name.
#[rustfmt::skip]
pub const PACK_LANGUAGES: &[PackLanguage] = &[
    PackLanguage { name: "AF00", id: 0x2D, tag: "af", english: "Afrikaans", own: "Afrikaans", src: FW },
    PackLanguage { name: "AMEN", id: 0x23, tag: "en-US", english: "English (US)", own: "English", src: FW },
    PackLanguage { name: "AMSP", id: 0x24, tag: "es-419", english: "Spanish (Latin America)", own: "Español", src: FW },
    PackLanguage { name: "AR00", id: 0x10, tag: "ar", english: "Arabic", own: "العربية", src: FW },
    PackLanguage { name: "ARAB", id: 0x10, tag: "ar", english: "Arabic", own: "العربية", src: FW },
    PackLanguage { name: "BG00", id: 0x13, tag: "bg", english: "Bulgarian", own: "Български", src: FW },
    PackLanguage { name: "BRPO", id: 0x25, tag: "pt-BR", english: "Portuguese (Brazil)", own: "Português", src: FW },
    PackLanguage { name: "BULG", id: 0x13, tag: "bg", english: "Bulgarian", own: "Български", src: FW },
    PackLanguage { name: "CANF", id: 0x26, tag: "fr-CA", english: "French (Canada)", own: "Français", src: FW },
    PackLanguage { name: "CHIN", id: 0x16, tag: "zh-Hans-CN", english: "Chinese (Simplified, China)", own: "简体中文", src: "[C:fw] the China pack's (R) simplified edition, its strings plain UTF-16; prior:work (its table of Nokia's language ids)" },
    PackLanguage { name: "CHNH", id: 0x17, tag: "zh-Hant-HK", english: "Chinese (Traditional, Hong Kong)", own: "繁體中文", src: "[C:fw] the Hong Kong pack's (Q) traditional edition; prior:work (its table of Nokia's language ids)" },
    PackLanguage { name: "CHNS", id: 0x16, tag: "zh-Hans", english: "Chinese (Simplified)", own: "简体中文", src: FW },
    PackLanguage { name: "CHNT", id: 0x17, tag: "zh-Hant", english: "Chinese (Traditional)", own: "繁體中文", src: FW },
    PackLanguage { name: "CROA", id: 0x14, tag: "hr", english: "Croatian", own: "Hrvatski", src: FW },
    PackLanguage { name: "CS00", id: 0x15, tag: "cs", english: "Czech", own: "Čeština", src: FW },
    PackLanguage { name: "CZEC", id: 0x15, tag: "cs", english: "Czech", own: "Čeština", src: FW },
    PackLanguage { name: "DA00", id: 0x08, tag: "da", english: "Danish", own: "Dansk", src: FW },
    PackLanguage { name: "DANI", id: 0x08, tag: "da", english: "Danish", own: "Dansk", src: FW },
    PackLanguage { name: "DE00", id: 0x02, tag: "de", english: "German", own: "Deutsch", src: FW },
    PackLanguage { name: "DUTC", id: 0x07, tag: "nl", english: "Dutch", own: "Nederlands", src: FW },
    PackLanguage { name: "EL00", id: 0x0B, tag: "el", english: "Greek", own: "Ελληνικά", src: FW },
    PackLanguage { name: "EN00", id: 0x01, tag: "en", english: "English", own: "English", src: FW },
    PackLanguage { name: "EN04", id: 0x01, tag: "en", english: "English", own: "English", src: "[C:fw] a customer's edition of English (pack O); prior:work (its table of Nokia's language ids)" },
    PackLanguage { name: "EN05", id: 0x01, tag: "en", english: "English", own: "English", src: "[C:fw] an edition of English (the 3220's pack R2); what sets it apart not read [U]; prior:work (its table of Nokia's language ids)" },
    PackLanguage { name: "EN10", id: 0x23, tag: "en-US", english: "English (US)", own: "English", src: FW },
    PackLanguage { name: "EN1F", id: 0x23, tag: "en-US", english: "English (US)", own: "English", src: "[C:fw] an edition of US English (the 3220's pack I2); what sets it apart not read [U]; prior:work (its table of Nokia's language ids)" },
    PackLanguage { name: "EN20", id: 0x01, tag: "en", english: "English", own: "English", src: "[C:fw] an edition of English (the 3100's 06.31 pack R2, the China pack: its product codes' variant `APAC-R STROKE`, content package `cmcc`); what sets it apart not read [U]; the own name inferred [D] from the id, as the 3220's R2 edition (`EN05`); prior:work (its table of Nokia's language ids)" },
    PackLanguage { name: "ENGL", id: 0x01, tag: "en", english: "English", own: "English", src: FW },
    PackLanguage { name: "ENGO", id: 0x01, tag: "en", english: "English", own: "English", src: "[C:fw] a customer's edition of English (pack O); prior:work (its table of Nokia's language ids)" },
    PackLanguage { name: "ES00", id: 0x05, tag: "es", english: "Spanish", own: "Español", src: FW },
    PackLanguage { name: "ES10", id: 0x24, tag: "es-419", english: "Spanish (Latin America)", own: "Español", src: FW },
    PackLanguage { name: "ESTO", id: 0x18, tag: "et", english: "Estonian", own: "Eesti", src: FW },
    PackLanguage { name: "ET00", id: 0x18, tag: "et", english: "Estonian", own: "Eesti", src: FW },
    PackLanguage { name: "FA00", id: 0x28, tag: "fa", english: "Persian", own: "فارسی", src: FW },
    PackLanguage { name: "FARS", id: 0x28, tag: "fa", english: "Persian", own: "فارسی", src: FW },
    PackLanguage { name: "FI00", id: 0x0A, tag: "fi", english: "Finnish", own: "Suomi", src: FW },
    PackLanguage { name: "FINN", id: 0x0A, tag: "fi", english: "Finnish", own: "Suomi", src: FW },
    PackLanguage { name: "FR00", id: 0x03, tag: "fr", english: "French", own: "Français", src: FW },
    PackLanguage { name: "FR10", id: 0x26, tag: "fr-CA", english: "French (Canada)", own: "Français", src: FW },
    PackLanguage { name: "FREN", id: 0x03, tag: "fr", english: "French", own: "Français", src: FW },
    PackLanguage { name: "GERM", id: 0x02, tag: "de", english: "German", own: "Deutsch", src: FW },
    PackLanguage { name: "GREE", id: 0x0B, tag: "el", english: "Greek", own: "Ελληνικά", src: FW },
    PackLanguage { name: "HE00", id: 0x19, tag: "he", english: "Hebrew", own: "עברית", src: FW },
    PackLanguage { name: "HEBR", id: 0x19, tag: "he", english: "Hebrew", own: "עברית", src: FW },
    PackLanguage { name: "HI00", id: 0x2B, tag: "hi", english: "Hindi", own: "हिन्दी", src: FW },
    PackLanguage { name: "HIND", id: 0x2B, tag: "hi", english: "Hindi", own: "हिन्दी", src: FW },
    PackLanguage { name: "HR00", id: 0x14, tag: "hr", english: "Croatian", own: "Hrvatski", src: FW },
    PackLanguage { name: "HU00", id: 0x0C, tag: "hu", english: "Hungarian", own: "Magyar", src: FW },
    PackLanguage { name: "HUNG", id: 0x0C, tag: "hu", english: "Hungarian", own: "Magyar", src: FW },
    PackLanguage { name: "ICEL", id: 0x2A, tag: "is", english: "Icelandic", own: "Íslenska", src: FW },
    PackLanguage { name: "IN00", id: 0x11, tag: "id", english: "Indonesian", own: "Indonesia", src: "[C:fw] Indonesian's former ISO code (in); prior:work (its table of Nokia's language ids)" },
    PackLanguage { name: "INDO", id: 0x11, tag: "id", english: "Indonesian", own: "Indonesia", src: FW },
    PackLanguage { name: "IS00", id: 0x2A, tag: "is", english: "Icelandic", own: "Íslenska", src: FW },
    PackLanguage { name: "IT00", id: 0x04, tag: "it", english: "Italian", own: "Italiano", src: FW },
    PackLanguage { name: "ITAL", id: 0x04, tag: "it", english: "Italian", own: "Italiano", src: FW },
    PackLanguage { name: "IW00", id: 0x19, tag: "he", english: "Hebrew", own: "עברית", src: "[C:fw] Hebrew's former ISO code (iw); prior:work (its table of Nokia's language ids)" },
    PackLanguage { name: "LATV", id: 0x1A, tag: "lv", english: "Latvian", own: "Latviešu", src: FW },
    PackLanguage { name: "LITH", id: 0x1B, tag: "lt", english: "Lithuanian", own: "Lietuvių", src: FW },
    PackLanguage { name: "LT00", id: 0x1B, tag: "lt", english: "Lithuanian", own: "Lietuvių", src: FW },
    PackLanguage { name: "LV00", id: 0x1A, tag: "lv", english: "Latvian", own: "Latviešu", src: FW },
    PackLanguage { name: "MALA", id: 0x12, tag: "ms", english: "Malay", own: "Melayu", src: FW },
    PackLanguage { name: "MS00", id: 0x12, tag: "ms", english: "Malay", own: "Melayu", src: FW },
    PackLanguage { name: "NL00", id: 0x07, tag: "nl", english: "Dutch", own: "Nederlands", src: FW },
    PackLanguage { name: "NO00", id: 0x0E, tag: "no", english: "Norwegian", own: "Norsk", src: FW },
    PackLanguage { name: "NORW", id: 0x0E, tag: "no", english: "Norwegian", own: "Norsk", src: FW },
    PackLanguage { name: "PL00", id: 0x1C, tag: "pl", english: "Polish", own: "Polski", src: FW },
    PackLanguage { name: "POLI", id: 0x1C, tag: "pl", english: "Polish", own: "Polski", src: FW },
    PackLanguage { name: "PORT", id: 0x06, tag: "pt", english: "Portuguese", own: "Português", src: FW },
    PackLanguage { name: "PT00", id: 0x06, tag: "pt", english: "Portuguese", own: "Português", src: FW },
    PackLanguage { name: "PT10", id: 0x25, tag: "pt-BR", english: "Portuguese (Brazil)", own: "Português", src: FW },
    PackLanguage { name: "RO00", id: 0x1D, tag: "ro", english: "Romanian", own: "Română", src: FW },
    PackLanguage { name: "ROMA", id: 0x1D, tag: "ro", english: "Romanian", own: "Română", src: FW },
    PackLanguage { name: "RU00", id: 0x0F, tag: "ru", english: "Russian", own: "Русский", src: FW },
    PackLanguage { name: "RUSS", id: 0x0F, tag: "ru", english: "Russian", own: "Русский", src: FW },
    PackLanguage { name: "SERB", id: 0x1E, tag: "sr-Latn", english: "Serbian", own: "Srpski", src: FW },
    PackLanguage { name: "SK00", id: 0x1F, tag: "sk", english: "Slovak", own: "Slovenčina", src: FW },
    PackLanguage { name: "SL00", id: 0x20, tag: "sl", english: "Slovenian", own: "Slovenščina", src: FW },
    PackLanguage { name: "SLVA", id: 0x1F, tag: "sk", english: "Slovak", own: "Slovenčina", src: FW },
    PackLanguage { name: "SLVE", id: 0x20, tag: "sl", english: "Slovenian", own: "Slovenščina", src: FW },
    PackLanguage { name: "SPAN", id: 0x05, tag: "es", english: "Spanish", own: "Español", src: FW },
    PackLanguage { name: "SR00", id: 0x1E, tag: "sr-Latn", english: "Serbian", own: "Srpski", src: FW },
    PackLanguage { name: "ST00", id: 0x2E, tag: "st", english: "Sesotho", own: "Sesotho", src: FW },
    PackLanguage { name: "SV00", id: 0x09, tag: "sv", english: "Swedish", own: "Svenska", src: FW },
    PackLanguage { name: "SW00", id: 0x2F, tag: "sw", english: "Swahili", own: "Kiswahili", src: FW },
    PackLanguage { name: "SWED", id: 0x09, tag: "sv", english: "Swedish", own: "Svenska", src: FW },
    PackLanguage { name: "TAGA", id: 0x2C, tag: "tl", english: "Tagalog", own: "Pilipino", src: FW },
    PackLanguage { name: "TH00", id: 0x21, tag: "th", english: "Thai", own: "ภาษาไทย", src: FW },
    PackLanguage { name: "THAI", id: 0x21, tag: "th", english: "Thai", own: "ภาษาไทย", src: FW },
    PackLanguage { name: "TL00", id: 0x2C, tag: "tl", english: "Tagalog", own: "Pilipino", src: FW },
    PackLanguage { name: "TR00", id: 0x0D, tag: "tr", english: "Turkish", own: "Türkçe", src: FW },
    PackLanguage { name: "TURK", id: 0x0D, tag: "tr", english: "Turkish", own: "Türkçe", src: FW },
    PackLanguage { name: "UK00", id: 0x29, tag: "uk", english: "Ukrainian", own: "Українська", src: FW },
    PackLanguage { name: "UKRA", id: 0x29, tag: "uk", english: "Ukrainian", own: "Українська", src: FW },
    PackLanguage { name: "UR00", id: 0x32, tag: "ur", english: "Urdu", own: "اردو", src: FW },
    PackLanguage { name: "UR01", id: 0x32, tag: "ur", english: "Urdu", own: "اردو", src: "[C:fw] an edition of Urdu (the corpus's RH-30 pack); what sets it apart not read [U]; prior:work (its table of Nokia's language ids)" },
    PackLanguage { name: "VI00", id: 0x22, tag: "vi", english: "Vietnamese", own: "Tiếng Việt", src: FW },
    PackLanguage { name: "VIET", id: 0x22, tag: "vi", english: "Vietnamese", own: "Tiếng Việt", src: FW },
    PackLanguage { name: "XH00", id: 0x30, tag: "xh", english: "Xhosa", own: "Xhosa", src: FW },
    PackLanguage { name: "ZH00", id: 0x16, tag: "zh-Hans", english: "Chinese (Simplified)", own: "简体中文", src: FW },
    PackLanguage { name: "ZH03", id: 0x16, tag: "zh-Hans-CN", english: "Chinese (Simplified, China)", own: "简体中文", src: "[C:fw] the China pack's (R) simplified edition, its strings plain UTF-16; prior:work (its table of Nokia's language ids)" },
    PackLanguage { name: "ZH05", id: 0x16, tag: "zh-Hans-CN", english: "Chinese (Simplified, China)", own: "简体中文", src: "[C:fw] the second China pack's (R2) simplified edition; prior:work (its table of Nokia's language ids)" },
    PackLanguage { name: "ZH10", id: 0x17, tag: "zh-Hant", english: "Chinese (Traditional)", own: "繁體中文", src: FW },
    PackLanguage { name: "ZH20", id: 0x17, tag: "zh-Hant-HK", english: "Chinese (Traditional, Hong Kong)", own: "繁體中文", src: "[C:fw] the Hong Kong pack's (Q) traditional edition; prior:work (its table of Nokia's language ids)" },
    PackLanguage { name: "ZH40", id: 0x16, tag: "zh-Hans-CN", english: "Chinese (Simplified, China)", own: "简体中文", src: "[C:fw] the 3100's 06.31 second China pack's (R2: its product codes' variant `APAC-R STROKE`, content package `cmcc`) Chinese edition; the script (simplified) and the own name inferred [D] from the id (`0x16`, simplified Chinese's: `ZH00`, `ZH03`), as the 3220's R2 edition (`ZH05`); prior:work (its table of Nokia's language ids)" },
    PackLanguage { name: "ZU00", id: 0x31, tag: "zu", english: "Zulu", own: "IsiZulu", src: FW },
];

/// The row of `name` (exactly as the pack spells it).
#[must_use]
pub fn pack_language(name: &str) -> Option<&'static PackLanguage> {
    PACK_LANGUAGES
        .binary_search_by(|r| r.name.cmp(name))
        .ok()
        .and_then(|i| PACK_LANGUAGES.get(i))
}
