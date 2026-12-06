// SPDX-License-Identifier: MPL-2.0

//! Character references: the 252 named entities of HTML 4.01 (§5.3; its Latin-1, symbol and Greek, and special sets)
//! and `&apos;`; `&#N;` and `&#xN;`, with HTML's repairs (the C1 range as Windows-1252, an invalid code point as
//! U+FFFD). A named reference may lack its semicolon (`&amp` and `&copy` are common) \[S: HTML5's full table has 2,231
//! names; these are the ones pages for people use\].

use crate::charset::CP1252_C1;

/// The Latin-1 entities, U+00A0 to U+00FF in order (HTML 4.01's `HTMLlat1`).
const LATIN1: [&str; 96] = [
    "nbsp", "iexcl", "cent", "pound", "curren", "yen", "brvbar", "sect", "uml", "copy", "ordf", "laquo", "not", "shy",
    "reg", "macr", "deg", "plusmn", "sup2", "sup3", "acute", "micro", "para", "middot", "cedil", "sup1", "ordm",
    "raquo", "frac14", "frac12", "frac34", "iquest", "Agrave", "Aacute", "Acirc", "Atilde", "Auml", "Aring", "AElig",
    "Ccedil", "Egrave", "Eacute", "Ecirc", "Euml", "Igrave", "Iacute", "Icirc", "Iuml", "ETH", "Ntilde", "Ograve",
    "Oacute", "Ocirc", "Otilde", "Ouml", "times", "Oslash", "Ugrave", "Uacute", "Ucirc", "Uuml", "Yacute", "THORN",
    "szlig", "agrave", "aacute", "acirc", "atilde", "auml", "aring", "aelig", "ccedil", "egrave", "eacute", "ecirc",
    "euml", "igrave", "iacute", "icirc", "iuml", "eth", "ntilde", "ograve", "oacute", "ocirc", "otilde", "ouml",
    "divide", "oslash", "ugrave", "uacute", "ucirc", "uuml", "yacute", "thorn", "yuml",
];

/// The Greek capitals, U+0391 to U+03A9 (U+03A2 unassigned).
const GREEK_UPPER: [&str; 25] = [
    "Alpha", "Beta", "Gamma", "Delta", "Epsilon", "Zeta", "Eta", "Theta", "Iota", "Kappa", "Lambda", "Mu", "Nu", "Xi",
    "Omicron", "Pi", "Rho", "", "Sigma", "Tau", "Upsilon", "Phi", "Chi", "Psi", "Omega",
];

/// The Greek small letters, U+03B1 to U+03C9.
const GREEK_LOWER: [&str; 25] = [
    "alpha", "beta", "gamma", "delta", "epsilon", "zeta", "eta", "theta", "iota", "kappa", "lambda", "mu", "nu", "xi",
    "omicron", "pi", "rho", "sigmaf", "sigma", "tau", "upsilon", "phi", "chi", "psi", "omega",
];

/// The rest: HTML 4.01's `HTMLspecial` and `HTMLsymbol` but Greek, and `apos`.
const OTHERS: &[(&str, u32)] = &[
    ("quot", 34),
    ("amp", 38),
    ("apos", 39),
    ("lt", 60),
    ("gt", 62),
    ("OElig", 338),
    ("oelig", 339),
    ("Scaron", 352),
    ("scaron", 353),
    ("Yuml", 376),
    ("fnof", 402),
    ("circ", 710),
    ("tilde", 732),
    ("thetasym", 977),
    ("upsih", 978),
    ("piv", 982),
    ("ensp", 8194),
    ("emsp", 8195),
    ("thinsp", 8201),
    ("zwnj", 8204),
    ("zwj", 8205),
    ("lrm", 8206),
    ("rlm", 8207),
    ("ndash", 8211),
    ("mdash", 8212),
    ("lsquo", 8216),
    ("rsquo", 8217),
    ("sbquo", 8218),
    ("ldquo", 8220),
    ("rdquo", 8221),
    ("bdquo", 8222),
    ("dagger", 8224),
    ("Dagger", 8225),
    ("bull", 8226),
    ("hellip", 8230),
    ("permil", 8240),
    ("prime", 8242),
    ("Prime", 8243),
    ("lsaquo", 8249),
    ("rsaquo", 8250),
    ("oline", 8254),
    ("frasl", 8260),
    ("euro", 8364),
    ("image", 8465),
    ("weierp", 8472),
    ("real", 8476),
    ("trade", 8482),
    ("alefsym", 8501),
    ("larr", 8592),
    ("uarr", 8593),
    ("rarr", 8594),
    ("darr", 8595),
    ("harr", 8596),
    ("crarr", 8629),
    ("lArr", 8656),
    ("uArr", 8657),
    ("rArr", 8658),
    ("dArr", 8659),
    ("hArr", 8660),
    ("forall", 8704),
    ("part", 8706),
    ("exist", 8707),
    ("empty", 8709),
    ("nabla", 8711),
    ("isin", 8712),
    ("notin", 8713),
    ("ni", 8715),
    ("prod", 8719),
    ("sum", 8721),
    ("minus", 8722),
    ("lowast", 8727),
    ("radic", 8730),
    ("prop", 8733),
    ("infin", 8734),
    ("ang", 8736),
    ("and", 8743),
    ("or", 8744),
    ("cap", 8745),
    ("cup", 8746),
    ("int", 8747),
    ("there4", 8756),
    ("sim", 8764),
    ("cong", 8773),
    ("asymp", 8776),
    ("ne", 8800),
    ("equiv", 8801),
    ("le", 8804),
    ("ge", 8805),
    ("sub", 8834),
    ("sup", 8835),
    ("nsub", 8836),
    ("sube", 8838),
    ("supe", 8839),
    ("oplus", 8853),
    ("otimes", 8855),
    ("perp", 8869),
    ("sdot", 8901),
    ("lceil", 8968),
    ("rceil", 8969),
    ("lfloor", 8970),
    ("rfloor", 8971),
    ("lang", 9001),
    ("rang", 9002),
    ("loz", 9674),
    ("spades", 9824),
    ("clubs", 9827),
    ("hearts", 9829),
    ("diams", 9830),
];

/// The character of the entity `name` (case-sensitive).
#[must_use]
pub fn named(name: &str) -> Option<char> {
    if let Some(i) = LATIN1.iter().position(|&n| n == name) {
        return char::from_u32(0xA0 + i as u32);
    }
    if let Some(i) = GREEK_UPPER.iter().position(|&n| n == name && !n.is_empty()) {
        return char::from_u32(0x391 + i as u32);
    }
    if let Some(i) = GREEK_LOWER.iter().position(|&n| n == name) {
        return char::from_u32(0x3B1 + i as u32);
    }
    OTHERS
        .iter()
        .find(|&&(n, _)| n == name)
        .and_then(|&(_, c)| char::from_u32(c))
}

/// A numeric reference's character (HTML's repairs: C1 as Windows-1252, NUL, surrogates and past U+10FFFF as U+FFFD).
#[must_use]
pub fn numeric(n: u32) -> char {
    match n {
        0x80..=0x9F => char::from_u32(u32::from(CP1252_C1[(n - 0x80) as usize])).unwrap_or('\u{FFFD}'),
        0 => '\u{FFFD}',
        n => char::from_u32(n).unwrap_or('\u{FFFD}'),
    }
}

/// `s` with its character references decoded (`in_attr`: a named reference without `;` followed by `=` or an
/// alphanumeric is left as it is, HTML's rule for attribute values).
#[must_use]
pub fn decode(s: &str, in_attr: bool) -> alloc::string::String {
    if !s.contains('&') {
        return alloc::string::String::from(s);
    }
    let mut o = alloc::string::String::with_capacity(s.len());
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] != b'&' {
            let next = s[i..].find('&').map_or(s.len(), |k| i + k);
            o.push_str(&s[i..next]);
            i = next;
            continue;
        }
        // numeric
        if b.get(i + 1) == Some(&b'#') {
            let hex = matches!(b.get(i + 2), Some(b'x' | b'X'));
            let start = i + if hex { 3 } else { 2 };
            let mut j = start;
            while j < b.len()
                && (if hex {
                    b[j].is_ascii_hexdigit()
                } else {
                    b[j].is_ascii_digit()
                })
                && j - start < 8
            {
                j += 1;
            }
            if j > start {
                let n = u32::from_str_radix(&s[start..j], if hex { 16 } else { 10 }).unwrap_or(0xFFFD);
                o.push(numeric(n));
                i = j + usize::from(b.get(j) == Some(&b';'));
                continue;
            }
            o.push('&');
            i += 1;
            continue;
        }
        // named: the longest name that matches
        let mut j = i + 1;
        while j < b.len() && b[j].is_ascii_alphanumeric() && j - i <= 10 {
            j += 1;
        }
        let with_semi = b.get(j) == Some(&b';');
        let mut done = false;
        for end in (i + 2..=j).rev() {
            let name = &s[i + 1..end];
            if let Some(c) = named(name) {
                let semi = end == j && with_semi;
                if !semi && in_attr && b.get(end).is_some_and(|&x| x == b'=' || x.is_ascii_alphanumeric()) {
                    break;
                }
                if !semi && end < j && !in_attr {
                    // `&notit` is `¬it` in text (HTML's legacy prefix match), for Latin-1 names and `amp`, `lt`, `gt`
                    // and `quot` only
                    if LATIN1.contains(&name) || matches!(name, "amp" | "lt" | "gt" | "quot") {
                        o.push(c);
                        i = end;
                        done = true;
                    }
                    break;
                }
                o.push(c);
                i = end + usize::from(semi);
                done = true;
                break;
            }
        }
        if !done {
            o.push('&');
            i += 1;
        }
    }
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn references_decode() {
        assert_eq!(decode("a &amp; b &lt;c&gt; &quot;d&quot;", false), "a & b <c> \"d\"");
        assert_eq!(
            decode("&copy;2026 &eacute;t&eacute; &euro;5 &hellip;", false),
            "©2026 été €5 …"
        );
        assert_eq!(decode("&#65;&#x42;&#x1F600;&#150;", false), "AB😀–");
        assert_eq!(decode("&amp &copy &nosuch; & alone", false), "& © &nosuch; & alone");
        assert_eq!(
            decode("?a=1&copy=2", true),
            "?a=1&copy=2",
            "an attribute keeps what looks like a query"
        );
        assert_eq!(decode("&Omega;&omega;&sigmaf;", false), "Ωως");
        assert_eq!(named("nbsp"), Some('\u{A0}'));
        assert_eq!(named("yuml"), Some('ÿ'));
    }
}
