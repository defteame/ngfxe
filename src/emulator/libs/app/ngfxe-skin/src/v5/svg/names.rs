// SPDX-License-Identifier: MPL-2.0

//! The names of a drawing's shapes (`docs/formats/skin.md#outlines-from-svg`): a kind and the
//! face's name, joined by `-` ([`Item`]).
//!
//! | name | the shape is |
//! |---|---|
//! | `key-<key>` | that key's outline |
//! | `cap-<key>_<key>…` | the cap of those keys, in that order |
//! | `caphole-<key>_<key>…` | that cap's `hole` |
//! | `screen-<display>` | that screen's box |
//! | `light-<light>` | a placement of that light (several shapes of one light: several placements, in order) |
//! | `move-<pose>` | the move that leads to that pose |
//! | `hole-<n>` | the n-th hole the cutout cuts, from 1 |
//!
//! An XML id cannot hold `*` or `#`, so those keys are written `star` and `hash` ([`spell`]). A face's name of any other
//! character than letters, digits, `.` and `-` cannot be written in a shape's name. A name of no kind names nothing,
//! and a name is never guessed.

/// The kinds a shape's name starts with.
pub(crate) const KINDS: [&str; 7] = ["key", "cap", "caphole", "screen", "light", "move", "hole"];

/// What a shape's name names.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Item {
    /// A key's outline, by the face's name.
    Key(String),
    /// The cap of these keys, in this order.
    Cap(Vec<String>),
    /// The hole of the cap of these keys.
    CapHole(Vec<String>),
    /// A display's screen, by the face's id.
    Screen(String),
    /// A placement of a light, by the face's id.
    Light(String),
    /// The move to a pose, by the face's id.
    Move(String),
    /// The cutout's n-th hole, from 1.
    Hole(usize),
}

/// A face's name as a shape's name writes it: `*` as `star`, `#` as `hash`; `None` for a name holding another character
/// than ASCII letters, digits, `.` and `-`.
pub(crate) fn spell(face: &str) -> Option<String> {
    match face {
        "*" => Some("star".to_owned()),
        "#" => Some("hash".to_owned()),
        "" => None,
        f if f.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-') => Some(f.to_owned()),
        _ => None,
    }
}

/// A part of a shape's name read back as the face's name.
fn face_name(part: &str) -> String {
    match part {
        "star" => "*".to_owned(),
        "hash" => "#".to_owned(),
        p => p.to_owned(),
    }
}

/// A cap's keys from `up_right_down_left`.
fn keys(rest: &str) -> Result<Vec<String>, String> {
    let keys: Vec<String> = rest.split('_').map(face_name).collect();
    if keys.iter().any(String::is_empty) {
        return Err("a cap's keys are joined by single `_`s (`cap-up_down`)".to_owned());
    }
    if keys.len() < 2 {
        return Err("a cap carries 2 keys or more (`cap-up_down`)".to_owned());
    }
    if let Some(k) = keys
        .iter()
        .enumerate()
        .find(|(i, k)| keys[..*i].contains(k))
        .map(|(_, k)| k)
    {
        return Err(format!("it names the key {k} twice"));
    }
    Ok(keys)
}

/// A shape's name read: `None` for a name of no kind (the shape is left alone); `Err` for a name of a kind that names
/// nothing, in words that follow the name.
pub(crate) fn parse(name: &str) -> Option<Result<Item, String>> {
    let (kind, rest) = name.split_once('-')?;
    if !KINDS.contains(&kind) {
        return None;
    }
    if rest.is_empty() {
        return Some(Err(format!("a name of its kind gives what it is (`{kind}-…`)")));
    }
    Some(match kind {
        "key" => Ok(Item::Key(face_name(rest))),
        "cap" => keys(rest).map(Item::Cap),
        "caphole" => keys(rest).map(Item::CapHole),
        "screen" => Ok(Item::Screen(rest.to_owned())),
        "light" => Ok(Item::Light(rest.to_owned())),
        "move" => Ok(Item::Move(rest.to_owned())),
        _ => match rest.parse::<usize>() {
            Ok(n) if n >= 1 && !rest.starts_with('0') && rest.bytes().all(|b| b.is_ascii_digit()) => Ok(Item::Hole(n)),
            _ => Err("a hole is named by its number from 1 (`hole-1`)".to_owned()),
        },
    })
}

/// "a, b and c".
fn list(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [init @ .., last] => format!("{} and {last}", init.join(", ")),
    }
}

impl Item {
    /// Its shape's name (`key-star`, `cap-up_right_down_left`); `None` where a face's name in it cannot be written
    /// ([`spell`]).
    pub(crate) fn name(&self) -> Option<String> {
        let joined = |ks: &[String]| {
            ks.iter()
                .map(|k| spell(k))
                .collect::<Option<Vec<_>>>()
                .map(|v| v.join("_"))
        };
        Some(match self {
            Item::Key(k) => format!("key-{}", spell(k)?),
            Item::Cap(ks) => format!("cap-{}", joined(ks)?),
            Item::CapHole(ks) => format!("caphole-{}", joined(ks)?),
            Item::Screen(d) => format!("screen-{}", spell(d)?),
            Item::Light(l) => format!("light-{}", spell(l)?),
            Item::Move(p) => format!("move-{}", spell(p)?),
            Item::Hole(n) => format!("hole-{n}"),
        })
    }

    /// Its name in a message: `key 5`, `the cap of up, right, down and left`.
    pub(crate) fn words(&self) -> String {
        match self {
            Item::Key(k) => format!("key {k}"),
            Item::Cap(ks) => format!("the cap of {}", list(ks)),
            Item::CapHole(ks) => format!("the hole in the cap of {}", list(ks)),
            Item::Screen(d) => format!("screen {d}"),
            Item::Light(l) => format!("light {l}"),
            Item::Move(p) => format!("the move to {p}"),
            Item::Hole(n) => format!("cutout hole {n}"),
        }
    }

    /// The face's names it holds that a shape's name cannot write.
    pub(crate) fn unwritable(&self) -> Vec<&str> {
        let all: Vec<&str> = match self {
            Item::Key(k) | Item::Screen(k) | Item::Light(k) | Item::Move(k) => vec![k.as_str()],
            Item::Cap(ks) | Item::CapHole(ks) => ks.iter().map(String::as_str).collect(),
            Item::Hole(_) => Vec::new(),
        };
        all.into_iter().filter(|n| spell(n).is_none()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_read_as_a_kind_and_the_face_s_name() {
        let p = |n: &str| parse(n);
        assert_eq!(p("key-5"), Some(Ok(Item::Key("5".into()))));
        assert_eq!(p("key-star"), Some(Ok(Item::Key("*".into()))));
        assert_eq!(p("key-hash"), Some(Ok(Item::Key("#".into()))));
        assert_eq!(p("key-vol-up"), Some(Ok(Item::Key("vol-up".into()))));
        assert_eq!(
            p("cap-up_right_down_left"),
            Some(Ok(Item::Cap(vec![
                "up".into(),
                "right".into(),
                "down".into(),
                "left".into()
            ])))
        );
        assert_eq!(
            p("caphole-up_down"),
            Some(Ok(Item::CapHole(vec!["up".into(), "down".into()])))
        );
        assert_eq!(p("screen-main"), Some(Ok(Item::Screen("main".into()))));
        assert_eq!(
            p("light-grip.upper-left"),
            Some(Ok(Item::Light("grip.upper-left".into())))
        );
        assert_eq!(p("move-open"), Some(Ok(Item::Move("open".into()))));
        assert_eq!(p("hole-12"), Some(Ok(Item::Hole(12))));
        // no kind: left alone
        for n in ["path12", "Key-5", "keys-5", "layer1", "key5", ""] {
            assert_eq!(p(n), None, "{n}");
        }
        // a kind that names nothing
        assert_eq!(
            p("key-"),
            Some(Err("a name of its kind gives what it is (`key-…`)".into()))
        );
        assert_eq!(
            p("cap-up"),
            Some(Err("a cap carries 2 keys or more (`cap-up_down`)".into()))
        );
        assert_eq!(
            p("cap-up__down"),
            Some(Err("a cap's keys are joined by single `_`s (`cap-up_down`)".into()))
        );
        assert_eq!(p("cap-up_up"), Some(Err("it names the key up twice".into())));
        for n in ["hole-0", "hole-01", "hole-x", "hole-+1"] {
            assert_eq!(
                p(n),
                Some(Err("a hole is named by its number from 1 (`hole-1`)".into())),
                "{n}"
            );
        }
    }

    #[test]
    fn items_are_written_back_as_their_names() {
        for n in [
            "key-star",
            "key-5",
            "cap-up_right_down_left",
            "caphole-up_down",
            "screen-main",
            "light-torch",
            "move-open",
            "hole-3",
        ] {
            assert_eq!(parse(n).unwrap().unwrap().name().as_deref(), Some(n));
        }
        assert_eq!(Item::Key("vol_up".into()).name(), None);
        assert_eq!(Item::Cap(vec!["a b".into(), "c".into()]).unwritable(), ["a b"]);
        assert_eq!(
            Item::Cap(vec!["up".into(), "right".into(), "down".into()]).words(),
            "the cap of up, right and down"
        );
        assert_eq!(Item::Hole(2).words(), "cutout hole 2");
    }
}
