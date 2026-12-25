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
//! - The Series 30 phones' packs (`RH-64`'s 07.02, `RM-4`'s 08.11) number the languages from `0x28` on in an order of
//!   their own: [`S30_PACK_LANGUAGES`] holds those numbers, and the names the main table lacks \[C:fw\]. Every other
//!   name of theirs has the main table's number.
//!
//! - The Symbian phones' packs (the 7610's, the 6600's) name no language: they number it, Symbian's `TLanguage`
//!   ([`SYMBIAN_LANGUAGES`]).
//!
//! The trial `tests/tests/package_variants.rs` reads every language pack of the registered builds' packages and of the
//! corpus, and fails on a name not here or an id other than its row's (in either numbering). The tools show a name the table lacks by its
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

/// The Series 30 packs' own numbers (`RH-64`'s 07.02, `RM-4`'s 08.11): from `0x28` on they number the languages in an
/// order of their own (Tagalog `0x28`, Hindi `0x29`, Ukrainian `0x2A` …), and they name 23 languages the main table
/// lacks. A name both tables hold has the main table's names. The own names of the languages the main table lacks are
/// the languages' own names in their own script \[D\], not read from the packs.
const S30: &str = "[C:fw] the Series 30 packs: RH-64's 07.02 (and RM-4's 08.11, the same numbers)";
/// The own name, for a language the main table lacks.
const S30_D: &str = "[C:fw] the Series 30 packs: RH-64's 07.02 (and RM-4's 08.11, the same numbers); the own name [D]: the language's \
                     own name in its script, not read from the pack";

/// The Series 30 packs' numbers where they differ from [`PACK_LANGUAGES`]'s, and the names it lacks, sorted by name.
#[rustfmt::skip]
pub const S30_PACK_LANGUAGES: &[PackLanguage] = &[
    PackLanguage { name: "AF00", id: 0x2B, tag: "af", english: "Afrikaans", own: "Afrikaans", src: S30 },
    PackLanguage { name: "AZ00", id: 0x40, tag: "az", english: "Azerbaijani", own: "Azərbaycanca", src: S30_D },
    PackLanguage { name: "BN00", id: 0x39, tag: "bn", english: "Bengali", own: "বাংলা", src: S30_D },
    PackLanguage { name: "FA00", id: 0x30, tag: "fa", english: "Persian", own: "فارسی", src: S30 },
    PackLanguage { name: "GU00", id: 0x38, tag: "gu", english: "Gujarati", own: "ગુજરાતી", src: S30_D },
    PackLanguage { name: "HA00", id: 0x43, tag: "ha", english: "Hausa", own: "Hausa", src: S30_D },
    PackLanguage { name: "HI00", id: 0x29, tag: "hi", english: "Hindi", own: "हिन्दी", src: S30 },
    PackLanguage { name: "HY00", id: 0x4A, tag: "hy", english: "Armenian", own: "Հայերեն", src: S30_D },
    PackLanguage { name: "IG00", id: 0x44, tag: "ig", english: "Igbo", own: "Igbo", src: S30_D },
    PackLanguage { name: "IS00", id: 0x32, tag: "is", english: "Icelandic", own: "Íslenska", src: S30 },
    PackLanguage { name: "KA00", id: 0x48, tag: "ka", english: "Georgian", own: "ქართული", src: S30_D },
    PackLanguage { name: "KK00", id: 0x42, tag: "kk", english: "Kazakh", own: "Қазақ тілі", src: S30_D },
    PackLanguage { name: "KN00", id: 0x3B, tag: "kn", english: "Kannada", own: "ಕನ್ನಡ", src: S30_D },
    PackLanguage { name: "KY00", id: 0x4F, tag: "ky", english: "Kyrgyz", own: "Кыргызча", src: S30_D },
    PackLanguage { name: "MK00", id: 0x34, tag: "mk", english: "Macedonian", own: "Македонски", src: S30_D },
    PackLanguage { name: "ML00", id: 0x3C, tag: "ml", english: "Malayalam", own: "മലയാളം", src: S30_D },
    PackLanguage { name: "MN00", id: 0x49, tag: "mn", english: "Mongolian", own: "Монгол", src: S30_D },
    PackLanguage { name: "MR00", id: 0x37, tag: "mr", english: "Marathi", own: "मराठी", src: S30_D },
    PackLanguage { name: "PA00", id: 0x3D, tag: "pa", english: "Punjabi", own: "ਪੰਜਾਬੀ", src: S30_D },
    PackLanguage { name: "SI00", id: 0x3E, tag: "si", english: "Sinhala", own: "සිංහල", src: S30_D },
    PackLanguage { name: "SQ00", id: 0x33, tag: "sq", english: "Albanian", own: "Shqip", src: S30_D },
    PackLanguage { name: "ST00", id: 0x2F, tag: "st", english: "Sesotho", own: "Sesotho", src: S30 },
    PackLanguage { name: "SW00", id: 0x2E, tag: "sw", english: "Swahili", own: "Kiswahili", src: S30 },
    PackLanguage { name: "TA00", id: 0x36, tag: "ta", english: "Tamil", own: "தமிழ்", src: S30_D },
    PackLanguage { name: "TE00", id: 0x3A, tag: "te", english: "Telugu", own: "తెలుగు", src: S30_D },
    PackLanguage { name: "TG00", id: 0x4D, tag: "tg", english: "Tajik", own: "Тоҷикӣ", src: S30_D },
    PackLanguage { name: "TK01", id: 0x4C, tag: "tk", english: "Turkmen", own: "Türkmençe", src: S30_D },
    PackLanguage { name: "TL00", id: 0x28, tag: "tl", english: "Tagalog", own: "Pilipino", src: S30 },
    PackLanguage { name: "UK00", id: 0x2A, tag: "uk", english: "Ukrainian", own: "Українська", src: S30 },
    PackLanguage { name: "UR00", id: 0x31, tag: "ur", english: "Urdu", own: "اردو", src: S30 },
    PackLanguage { name: "UZ00", id: 0x41, tag: "uz", english: "Uzbek", own: "Oʻzbekcha", src: S30_D },
    PackLanguage { name: "XH00", id: 0x2D, tag: "xh", english: "Xhosa", own: "Xhosa", src: S30 },
    PackLanguage { name: "YO00", id: 0x45, tag: "yo", english: "Yoruba", own: "Yorùbá", src: S30_D },
    PackLanguage { name: "ZU00", id: 0x2C, tag: "zu", english: "Zulu", own: "IsiZulu", src: S30 },
];

/// The Symbian packs' numbers: from the header, the names [D].
const SYMBIAN: &str =
    "[R: the S60 2.1 SDK's E32STD.H (1994-2003), TLanguage: the number and its language]; the tag and both names [D]";

/// The Symbian phones' packs (the 7610's, the 6600's) name no language: their resource files' suffixes number it
/// (`.r01`), Symbian's `TLanguage`. A row's name is that number as the suffix spells it. Every number of the header of
/// these phones' own SDK, but its test, other, none and reserved ones. A later phone's numbers (`157`) are not here.
#[rustfmt::skip]
pub const SYMBIAN_LANGUAGES: &[PackLanguage] = &[
    PackLanguage { name: "01", id: 1, tag: "en", english: "English", own: "English", src: SYMBIAN },
    PackLanguage { name: "02", id: 2, tag: "fr", english: "French", own: "Français", src: SYMBIAN },
    PackLanguage { name: "03", id: 3, tag: "de", english: "German", own: "Deutsch", src: SYMBIAN },
    PackLanguage { name: "04", id: 4, tag: "es", english: "Spanish", own: "Español", src: SYMBIAN },
    PackLanguage { name: "05", id: 5, tag: "it", english: "Italian", own: "Italiano", src: SYMBIAN },
    PackLanguage { name: "06", id: 6, tag: "sv", english: "Swedish", own: "Svenska", src: SYMBIAN },
    PackLanguage { name: "07", id: 7, tag: "da", english: "Danish", own: "Dansk", src: SYMBIAN },
    PackLanguage { name: "08", id: 8, tag: "no", english: "Norwegian", own: "Norsk", src: SYMBIAN },
    PackLanguage { name: "09", id: 9, tag: "fi", english: "Finnish", own: "Suomi", src: SYMBIAN },
    PackLanguage { name: "10", id: 10, tag: "en-US", english: "English (US)", own: "English", src: SYMBIAN },
    PackLanguage { name: "11", id: 11, tag: "fr-CH", english: "French (Switzerland)", own: "Français", src: SYMBIAN },
    PackLanguage { name: "12", id: 12, tag: "de-CH", english: "German (Switzerland)", own: "Deutsch", src: SYMBIAN },
    PackLanguage { name: "13", id: 13, tag: "pt", english: "Portuguese", own: "Português", src: SYMBIAN },
    PackLanguage { name: "14", id: 14, tag: "tr", english: "Turkish", own: "Türkçe", src: SYMBIAN },
    PackLanguage { name: "15", id: 15, tag: "is", english: "Icelandic", own: "Íslenska", src: SYMBIAN },
    PackLanguage { name: "16", id: 16, tag: "ru", english: "Russian", own: "Русский", src: SYMBIAN },
    PackLanguage { name: "17", id: 17, tag: "hu", english: "Hungarian", own: "Magyar", src: SYMBIAN },
    PackLanguage { name: "18", id: 18, tag: "nl", english: "Dutch", own: "Nederlands", src: SYMBIAN },
    PackLanguage { name: "19", id: 19, tag: "nl-BE", english: "Dutch (Belgium)", own: "Nederlands", src: SYMBIAN },
    PackLanguage { name: "20", id: 20, tag: "en-AU", english: "English (Australia)", own: "English", src: SYMBIAN },
    PackLanguage { name: "21", id: 21, tag: "fr-BE", english: "French (Belgium)", own: "Français", src: SYMBIAN },
    PackLanguage { name: "22", id: 22, tag: "de-AT", english: "German (Austria)", own: "Deutsch", src: SYMBIAN },
    PackLanguage { name: "23", id: 23, tag: "en-NZ", english: "English (New Zealand)", own: "English", src: SYMBIAN },
    PackLanguage { name: "24", id: 24, tag: "fr-001", english: "French (International)", own: "Français", src: SYMBIAN },
    PackLanguage { name: "25", id: 25, tag: "cs", english: "Czech", own: "Čeština", src: SYMBIAN },
    PackLanguage { name: "26", id: 26, tag: "sk", english: "Slovak", own: "Slovenčina", src: SYMBIAN },
    PackLanguage { name: "27", id: 27, tag: "pl", english: "Polish", own: "Polski", src: SYMBIAN },
    PackLanguage { name: "28", id: 28, tag: "sl", english: "Slovenian", own: "Slovenščina", src: SYMBIAN },
    PackLanguage { name: "29", id: 29, tag: "zh-Hant", english: "Chinese (Traditional)", own: "繁體中文", src: SYMBIAN },
    PackLanguage { name: "30", id: 30, tag: "zh-Hant-HK", english: "Chinese (Traditional, Hong Kong)", own: "繁體中文", src: SYMBIAN },
    PackLanguage { name: "31", id: 31, tag: "zh-Hans", english: "Chinese (Simplified)", own: "简体中文", src: SYMBIAN },
    PackLanguage { name: "32", id: 32, tag: "ja", english: "Japanese", own: "日本語", src: SYMBIAN },
    PackLanguage { name: "33", id: 33, tag: "th", english: "Thai", own: "ภาษาไทย", src: SYMBIAN },
    PackLanguage { name: "34", id: 34, tag: "af", english: "Afrikaans", own: "Afrikaans", src: SYMBIAN },
    PackLanguage { name: "35", id: 35, tag: "sq", english: "Albanian", own: "Shqip", src: SYMBIAN },
    PackLanguage { name: "36", id: 36, tag: "am", english: "Amharic", own: "አማርኛ", src: SYMBIAN },
    PackLanguage { name: "37", id: 37, tag: "ar", english: "Arabic", own: "العربية", src: SYMBIAN },
    PackLanguage { name: "38", id: 38, tag: "hy", english: "Armenian", own: "Հայերեն", src: SYMBIAN },
    PackLanguage { name: "39", id: 39, tag: "tl", english: "Tagalog", own: "Pilipino", src: SYMBIAN },
    PackLanguage { name: "40", id: 40, tag: "be", english: "Belarusian", own: "Беларуская", src: SYMBIAN },
    PackLanguage { name: "41", id: 41, tag: "bn", english: "Bengali", own: "বাংলা", src: SYMBIAN },
    PackLanguage { name: "42", id: 42, tag: "bg", english: "Bulgarian", own: "Български", src: SYMBIAN },
    PackLanguage { name: "43", id: 43, tag: "my", english: "Burmese", own: "မြန်မာ", src: SYMBIAN },
    PackLanguage { name: "44", id: 44, tag: "ca", english: "Catalan", own: "Català", src: SYMBIAN },
    PackLanguage { name: "45", id: 45, tag: "hr", english: "Croatian", own: "Hrvatski", src: SYMBIAN },
    PackLanguage { name: "46", id: 46, tag: "en-CA", english: "English (Canada)", own: "English", src: SYMBIAN },
    PackLanguage { name: "47", id: 47, tag: "en-001", english: "English (International)", own: "English", src: SYMBIAN },
    PackLanguage { name: "48", id: 48, tag: "en-ZA", english: "English (South Africa)", own: "English", src: SYMBIAN },
    PackLanguage { name: "49", id: 49, tag: "et", english: "Estonian", own: "Eesti", src: SYMBIAN },
    PackLanguage { name: "50", id: 50, tag: "fa", english: "Persian", own: "فارسی", src: SYMBIAN },
    PackLanguage { name: "51", id: 51, tag: "fr-CA", english: "French (Canada)", own: "Français", src: SYMBIAN },
    PackLanguage { name: "52", id: 52, tag: "gd", english: "Scottish Gaelic", own: "Gàidhlig", src: SYMBIAN },
    PackLanguage { name: "53", id: 53, tag: "ka", english: "Georgian", own: "ქართული", src: SYMBIAN },
    PackLanguage { name: "54", id: 54, tag: "el", english: "Greek", own: "Ελληνικά", src: SYMBIAN },
    PackLanguage { name: "55", id: 55, tag: "el-CY", english: "Greek (Cyprus)", own: "Ελληνικά", src: SYMBIAN },
    PackLanguage { name: "56", id: 56, tag: "gu", english: "Gujarati", own: "ગુજરાતી", src: SYMBIAN },
    PackLanguage { name: "57", id: 57, tag: "he", english: "Hebrew", own: "עברית", src: SYMBIAN },
    PackLanguage { name: "58", id: 58, tag: "hi", english: "Hindi", own: "हिन्दी", src: SYMBIAN },
    PackLanguage { name: "59", id: 59, tag: "id", english: "Indonesian", own: "Indonesia", src: SYMBIAN },
    PackLanguage { name: "60", id: 60, tag: "ga", english: "Irish", own: "Gaeilge", src: SYMBIAN },
    PackLanguage { name: "61", id: 61, tag: "it-CH", english: "Italian (Switzerland)", own: "Italiano", src: SYMBIAN },
    PackLanguage { name: "62", id: 62, tag: "kn", english: "Kannada", own: "ಕನ್ನಡ", src: SYMBIAN },
    PackLanguage { name: "63", id: 63, tag: "kk", english: "Kazakh", own: "Қазақ тілі", src: SYMBIAN },
    PackLanguage { name: "64", id: 64, tag: "km", english: "Khmer", own: "ខ្មែរ", src: SYMBIAN },
    PackLanguage { name: "65", id: 65, tag: "ko", english: "Korean", own: "한국어", src: SYMBIAN },
    PackLanguage { name: "66", id: 66, tag: "lo", english: "Lao", own: "ລາວ", src: SYMBIAN },
    PackLanguage { name: "67", id: 67, tag: "lv", english: "Latvian", own: "Latviešu", src: SYMBIAN },
    PackLanguage { name: "68", id: 68, tag: "lt", english: "Lithuanian", own: "Lietuvių", src: SYMBIAN },
    PackLanguage { name: "69", id: 69, tag: "mk", english: "Macedonian", own: "Македонски", src: SYMBIAN },
    PackLanguage { name: "70", id: 70, tag: "ms", english: "Malay", own: "Melayu", src: SYMBIAN },
    PackLanguage { name: "71", id: 71, tag: "ml", english: "Malayalam", own: "മലയാളം", src: SYMBIAN },
    PackLanguage { name: "72", id: 72, tag: "mr", english: "Marathi", own: "मराठी", src: SYMBIAN },
    PackLanguage { name: "73", id: 73, tag: "ro-MD", english: "Romanian (Moldova)", own: "Română", src: SYMBIAN },
    PackLanguage { name: "74", id: 74, tag: "mn", english: "Mongolian", own: "Монгол", src: SYMBIAN },
    PackLanguage { name: "75", id: 75, tag: "nn", english: "Norwegian (Nynorsk)", own: "Nynorsk", src: SYMBIAN },
    PackLanguage { name: "76", id: 76, tag: "pt-BR", english: "Portuguese (Brazil)", own: "Português", src: SYMBIAN },
    PackLanguage { name: "77", id: 77, tag: "pa", english: "Punjabi", own: "ਪੰਜਾਬੀ", src: SYMBIAN },
    PackLanguage { name: "78", id: 78, tag: "ro", english: "Romanian", own: "Română", src: SYMBIAN },
    PackLanguage { name: "79", id: 79, tag: "sr", english: "Serbian", own: "Srpski", src: SYMBIAN },
    PackLanguage { name: "80", id: 80, tag: "si", english: "Sinhala", own: "සිංහල", src: SYMBIAN },
    PackLanguage { name: "81", id: 81, tag: "so", english: "Somali", own: "Soomaali", src: SYMBIAN },
    PackLanguage { name: "82", id: 82, tag: "es-001", english: "Spanish (International)", own: "Español", src: SYMBIAN },
    PackLanguage { name: "83", id: 83, tag: "es-419", english: "Spanish (Latin America)", own: "Español", src: SYMBIAN },
    PackLanguage { name: "84", id: 84, tag: "sw", english: "Swahili", own: "Kiswahili", src: SYMBIAN },
    PackLanguage { name: "85", id: 85, tag: "sv-FI", english: "Swedish (Finland)", own: "Svenska", src: SYMBIAN },
    PackLanguage { name: "87", id: 87, tag: "ta", english: "Tamil", own: "தமிழ்", src: SYMBIAN },
    PackLanguage { name: "88", id: 88, tag: "te", english: "Telugu", own: "తెలుగు", src: SYMBIAN },
    PackLanguage { name: "89", id: 89, tag: "bo", english: "Tibetan", own: "བོད་ཡིག", src: SYMBIAN },
    PackLanguage { name: "90", id: 90, tag: "ti", english: "Tigrinya", own: "ትግርኛ", src: SYMBIAN },
    PackLanguage { name: "91", id: 91, tag: "tr-CY", english: "Turkish (Cyprus)", own: "Türkçe", src: SYMBIAN },
    PackLanguage { name: "92", id: 92, tag: "tk", english: "Turkmen", own: "Türkmençe", src: SYMBIAN },
    PackLanguage { name: "93", id: 93, tag: "uk", english: "Ukrainian", own: "Українська", src: SYMBIAN },
    PackLanguage { name: "94", id: 94, tag: "ur", english: "Urdu", own: "اردو", src: SYMBIAN },
    PackLanguage { name: "96", id: 96, tag: "vi", english: "Vietnamese", own: "Tiếng Việt", src: SYMBIAN },
    PackLanguage { name: "97", id: 97, tag: "cy", english: "Welsh", own: "Cymraeg", src: SYMBIAN },
    PackLanguage { name: "98", id: 98, tag: "zu", english: "Zulu", own: "IsiZulu", src: SYMBIAN },
];

/// The row of `name` in `rows`, sorted by name.
fn row_of(rows: &'static [PackLanguage], name: &str) -> Option<&'static PackLanguage> {
    rows.binary_search_by(|r| r.name.cmp(name))
        .ok()
        .and_then(|i| rows.get(i))
}

/// The row of `name` (exactly as the pack spells it): the main table's, else the Series 30 packs', else, a number, the
/// Symbian packs'.
#[must_use]
pub fn pack_language(name: &str) -> Option<&'static PackLanguage> {
    row_of(PACK_LANGUAGES, name)
        .or_else(|| row_of(S30_PACK_LANGUAGES, name))
        .or_else(|| row_of(SYMBIAN_LANGUAGES, name))
}

/// The row of `name` numbered `id`, in any numbering: the main table's, the Series 30 packs' or the Symbian packs'.
#[must_use]
pub fn pack_language_numbered(name: &str, id: u32) -> Option<&'static PackLanguage> {
    [PACK_LANGUAGES, S30_PACK_LANGUAGES, SYMBIAN_LANGUAGES]
        .into_iter()
        .filter_map(|rows| row_of(rows, name))
        .find(|r| r.id == id)
}
