// SPDX-License-Identifier: MPL-2.0

//! The `ngfxe.skin/5` manifest read off its JSON object by hand ([`package`]): each object's fields held to the
//! format's (one it does not name refused as a newer ngfxe's, the fields it has named), each value of its type, each
//! number of an outline rounded to hundredths. serde's derive would read the same at some 60 KB of the web core's
//! module; these readers walk the `serde_json::Value` the web protocol's JSON already links.

use serde_json::{Map, Value};

use super::{
    Box4, Cap, Colours, Credited, Cutout, DEFAULT_GLOW, Key, Kind, Light, Look, MAX_BAND, MAX_GLOW, MAX_SHADE_POINTS,
    Move, Original, Outline, Package, Picture, Rgb, Rights, Screen, Shade, Side, Source, View,
};
use crate::ring::{Ring, hundredths};

/// An object being read, and where it is (`looks[0].views[1]`) for the words.
struct T<'a> {
    at: String,
    t: &'a Map<String, Value>,
}

fn kind_of(v: &Value) -> &'static str {
    match v {
        Value::String(_) => "a string",
        Value::Number(n) if n.is_i64() || n.is_u64() => "an integer",
        Value::Number(_) => "a number with a fraction",
        Value::Bool(_) => "a boolean",
        Value::Null => "null",
        Value::Array(_) => "a list",
        Value::Object(_) => "an object",
    }
}

impl<'a> T<'a> {
    /// A field's place: `looks[0].title`, or `title` at the top.
    fn place(&self, key: &str) -> String {
        if self.at.is_empty() {
            key.to_owned()
        } else {
            format!("{}.{key}", self.at)
        }
    }

    fn wrong(&self, key: &str, want: &str, v: &Value) -> String {
        format!("`{}` is {}, not {want}", self.place(key), kind_of(v))
    }

    fn missing(&self, key: &str) -> String {
        format!("missing field `{}`", self.place(key))
    }

    /// The object at `key` of this one, for its own reading.
    fn sub(&self, key: &str, t: &'a Map<String, Value>) -> T<'a> {
        T { at: self.place(key), t }
    }

    /// The `i`th object of the list at `key`.
    fn item(&self, key: &str, i: usize, t: &'a Map<String, Value>) -> T<'a> {
        T {
            at: format!("{}[{i}]", self.place(key)),
            t,
        }
    }

    /// Refuses a field the format does not name here, as a newer ngfxe's.
    fn known(&self, keys: &[&str]) -> Result<(), String> {
        match self.t.keys().find(|k| !keys.contains(&k.as_str())) {
            Some(k) => {
                let fields = keys.iter().map(|k| format!("`{k}`")).collect::<Vec<_>>().join(", ");
                Err(if self.at.is_empty() {
                    format!("made by a newer ngfxe: the field `{k}` is unknown; a package's fields are {fields}")
                } else {
                    format!(
                        "made by a newer ngfxe: the field `{k}` is unknown in `{}`, whose fields are {fields}",
                        self.at
                    )
                })
            }
            None => Ok(()),
        }
    }

    fn string(&self, key: &str) -> Result<Option<String>, String> {
        match self.t.get(key) {
            None => Ok(None),
            Some(Value::String(s)) => Ok(Some(s.clone())),
            Some(v) => Err(self.wrong(key, "a string", v)),
        }
    }

    fn string_req(&self, key: &str) -> Result<String, String> {
        self.string(key)?.ok_or_else(|| self.missing(key))
    }

    /// A boolean, false where it is left out.
    fn boolean(&self, key: &str) -> Result<bool, String> {
        match self.t.get(key) {
            None => Ok(false),
            Some(Value::Bool(b)) => Ok(*b),
            Some(v) => Err(self.wrong(key, "true or false", v)),
        }
    }

    fn int<N: TryFrom<i64>>(&self, key: &str) -> Result<Option<N>, String> {
        match self.t.get(key) {
            None => Ok(None),
            Some(v @ Value::Number(n)) => {
                let i = n.as_i64().ok_or_else(|| self.wrong(key, "a whole number", v))?;
                N::try_from(i)
                    .map(Some)
                    .map_err(|_| format!("`{}` = {i} is out of range", self.place(key)))
            }
            Some(v) => Err(self.wrong(key, "a whole number", v)),
        }
    }

    /// A whole number from `lo` to `hi`, or `default` where it is left out.
    fn bounded(&self, key: &str, lo: u8, hi: u8, default: u8) -> Result<u8, String> {
        match self.int::<i64>(key)? {
            None => Ok(default),
            Some(n) => u8::try_from(n)
                .ok()
                .filter(|n| (lo..=hi).contains(n))
                .ok_or_else(|| format!("`{}` = {n} is out of range: {lo} to {hi}", self.place(key))),
        }
    }

    fn int_req<N: TryFrom<i64>>(&self, key: &str) -> Result<N, String> {
        self.int(key)?.ok_or_else(|| self.missing(key))
    }

    /// `N` whole numbers from 0 to 65535.
    fn ints<const N: usize>(&self, key: &str) -> Result<Option<[u16; N]>, String> {
        self.t.get(key).map(|v| self.ints_of(key, v)).transpose()
    }

    /// `N` whole numbers from 0 to 65535 of a value: the one at `key`, or one of its list.
    fn ints_of<const N: usize>(&self, key: &str, v: &Value) -> Result<[u16; N], String> {
        let want = format!("a list of {N} whole numbers");
        let Value::Array(a) = v else {
            return Err(self.wrong(key, &want, v));
        };
        if a.len() != N {
            return Err(format!("`{}` has {} numbers, not {N}", self.place(key), a.len()));
        }
        let mut out = [0u16; N];
        for (o, x) in out.iter_mut().zip(a) {
            *o = match x.as_i64() {
                Some(i) => u16::try_from(i).map_err(|_| format!("`{}`: {i} is not 0 to 65535", self.place(key)))?,
                None => return Err(self.wrong(key, &want, x)),
            };
        }
        Ok(out)
    }

    /// A side of a cutout's shade: 2 to [`MAX_SHADE_POINTS`] pairs, a distance and a cover in percent; none where it is
    /// left out.
    fn shade_side(&self, key: &str) -> Result<Vec<[u16; 2]>, String> {
        let a = match self.t.get(key) {
            None => return Ok(Vec::new()),
            Some(Value::Array(a)) => a,
            Some(v) => return Err(self.wrong(key, "a list of pairs", v)),
        };
        if !(2..=MAX_SHADE_POINTS).contains(&a.len()) {
            return Err(format!(
                "`{}` lists {} pair{}: 2 to {MAX_SHADE_POINTS}",
                self.place(key),
                a.len(),
                if a.len() == 1 { "" } else { "s" }
            ));
        }
        a.iter()
            .map(|v| {
                let pair = self.ints_of::<2>(key, v)?;
                if pair[1] > 100 {
                    return Err(format!(
                        "`{}`: a cover of {} is out of range: 0 to 100",
                        self.place(key),
                        pair[1]
                    ));
                }
                Ok(pair)
            })
            .collect()
    }

    fn rect_req(&self, key: &str) -> Result<Box4, String> {
        self.ints::<4>(key)?.ok_or_else(|| self.missing(key))
    }

    fn strings(&self, key: &str) -> Result<Vec<String>, String> {
        match self.t.get(key) {
            None => Ok(Vec::new()),
            Some(Value::Array(a)) => a
                .iter()
                .map(|x| match x {
                    Value::String(s) => Ok(s.clone()),
                    other => Err(self.wrong(key, "a list of strings", other)),
                })
                .collect(),
            Some(v) => Err(self.wrong(key, "a list of strings", v)),
        }
    }

    fn strings_req(&self, key: &str) -> Result<Vec<String>, String> {
        if !self.t.contains_key(key) {
            return Err(self.missing(key));
        }
        self.strings(key)
    }

    /// A string or a list of strings (a view's `pose`: one pose, or several); a list is not empty.
    fn one_or_more(&self, key: &str) -> Result<Vec<String>, String> {
        match self.t.get(key) {
            Some(Value::String(s)) => Ok(vec![s.clone()]),
            Some(Value::Array(a)) if a.is_empty() => Err(format!(
                "`{}` is an empty list: leave it out on a phone of one pose",
                self.place(key)
            )),
            Some(Value::Array(_)) | None => self.strings(key),
            Some(v) => Err(self.wrong(key, "a string or a list of strings", v)),
        }
    }

    fn object(&self, key: &str) -> Result<Option<&'a Map<String, Value>>, String> {
        match self.t.get(key) {
            None => Ok(None),
            Some(Value::Object(t)) => Ok(Some(t)),
            Some(v) => Err(self.wrong(key, "an object", v)),
        }
    }

    fn object_req(&self, key: &str) -> Result<&'a Map<String, Value>, String> {
        self.object(key)?.ok_or_else(|| self.missing(key))
    }

    /// The objects of the list at `key`, each with its place.
    fn objects(&self, key: &str) -> Result<Vec<T<'a>>, String> {
        match self.t.get(key) {
            None => Ok(Vec::new()),
            Some(Value::Array(a)) => a
                .iter()
                .enumerate()
                .map(|(i, x)| match x {
                    Value::Object(t) => Ok(self.item(key, i, t)),
                    other => Err(self.wrong(key, "a list of objects", other)),
                })
                .collect(),
            Some(v) => Err(self.wrong(key, "a list of objects", v)),
        }
    }

    fn colour(&self, key: &str) -> Result<Option<Rgb>, String> {
        let Some(s) = self.string(key)? else { return Ok(None) };
        s.strip_prefix('#')
            .and_then(ngfxe_digest::unhex::<3>)
            .map(|c| Some(Rgb(c)))
            .ok_or_else(|| format!("`{}`: `{s}` is not a colour `#rrggbb`", self.place(key)))
    }

    /// An outline ([`Ring::read`]), its words after its place.
    fn outline(&self, key: &str) -> Result<Option<Outline>, String> {
        self.t
            .get(key)
            .map(|v| Ring::read(v).map_err(|e| format!("{}: {e}", self.place(key))))
            .transpose()
    }

    fn outline_req(&self, key: &str) -> Result<Outline, String> {
        self.outline(key)?.ok_or_else(|| self.missing(key))
    }
}

// The fields each object of an `ngfxe.skin/5` manifest may have, as the reader holds each object to them, in the
// canonical text's order. Named once here so that the schema can be held to the reader's own lists.

/// The package's fields.
pub(crate) const PACKAGE_KEYS: [&str; 8] = [
    "schema",
    "id",
    "title",
    "version",
    "author",
    "description",
    "fits",
    "looks",
];
/// A picture look's fields.
pub(crate) const PICTURE_LOOK_KEYS: [&str; 6] = ["kind", "id", "title", "swatch", "wears", "views"];
/// A generic look's fields.
pub(crate) const GENERIC_LOOK_KEYS: [&str; 5] = ["kind", "id", "title", "swatch", "colours"];
/// A model look's fields.
pub(crate) const MODEL_LOOK_KEYS: [&str; 6] = ["kind", "id", "title", "swatch", "wears", "model"];
/// A view's fields.
pub(crate) const VIEW_KEYS: [&str; 10] = [
    "side", "pose", "picture", "frame", "scale", "screens", "keys", "caps", "lights", "moves",
];
/// A picture's fields.
pub(crate) const PICTURE_KEYS: [&str; 7] = ["file", "credit", "terms", "licence", "sources", "original", "cutout"];
/// The fields of a file with its rights: a model's, a light's `lit` picture's.
pub(crate) const CREDITED_KEYS: [&str; 5] = ["file", "credit", "terms", "licence", "sources"];
/// A source's fields.
pub(crate) const SOURCE_KEYS: [&str; 2] = ["url", "archive"];
/// An original's fields.
pub(crate) const ORIGINAL_KEYS: [&str; 3] = ["file", "sha256", "size"];
/// A cutout's fields.
pub(crate) const CUTOUT_KEYS: [&str; 6] = ["reduce", "ground", "tolerance", "band", "holes", "shade"];
/// A cutout's shade's fields.
pub(crate) const SHADE_KEYS: [&str; 4] = ["top", "right", "bottom", "left"];
/// A screen's fields.
pub(crate) const SCREEN_KEYS: [&str; 3] = ["display", "rect", "rotate"];
/// A key's fields.
pub(crate) const KEY_KEYS: [&str; 3] = ["key", "pinned", "outline"];
/// A cap's fields.
pub(crate) const CAP_KEYS: [&str; 4] = ["keys", "pinned", "outline", "hole"];
/// A light's fields.
pub(crate) const LIGHT_KEYS: [&str; 4] = ["light", "glow", "lit", "outline"];
/// A move's fields.
pub(crate) const MOVE_KEYS: [&str; 2] = ["to", "outline"];
/// The look kinds, their names.
pub(crate) const KINDS: [&str; 3] = ["picture", "generic", "model"];

/// A package from its `ngfxe.skin/5` JSON object.
///
/// # Errors
/// A field the format does not name, a field missing, a value of another type.
pub(crate) fn package(object: &Map<String, Value>) -> Result<Package, String> {
    let t = T {
        at: String::new(),
        t: object,
    };
    t.known(&PACKAGE_KEYS)?;
    let mut looks = Vec::new();
    if !t.t.contains_key("looks") {
        return Err(t.missing("looks"));
    }
    for l in t.objects("looks")? {
        looks.push(look(&l)?);
    }
    Ok(Package {
        id: t.string_req("id")?,
        title: t.string_req("title")?,
        version: t.int_req("version")?,
        author: t.string_req("author")?,
        description: t.string("description")?,
        fits: t.strings_req("fits")?,
        looks,
    })
}

#[inline(never)]
fn look(t: &T<'_>) -> Result<Look, String> {
    let kind = t.string_req("kind")?;
    let kind = match kind.as_str() {
        "picture" => {
            t.known(&PICTURE_LOOK_KEYS)?;
            if !t.t.contains_key("views") {
                return Err(t.missing("views"));
            }
            let mut views = Vec::new();
            for v in t.objects("views")? {
                views.push(view(&v)?);
            }
            Kind::Picture {
                wears: t.strings("wears")?,
                views,
            }
        }
        "generic" => {
            t.known(&GENERIC_LOOK_KEYS)?;
            Kind::Generic {
                colours: colours(&t.sub("colours", t.object_req("colours")?))?,
            }
        }
        "model" => {
            t.known(&MODEL_LOOK_KEYS)?;
            Kind::Model {
                wears: t.strings("wears")?,
                model: credited(&t.sub("model", t.object_req("model")?))?,
            }
        }
        other => {
            return Err(format!(
                "made by a newer ngfxe: the look kind `{other}` of `{}` is unknown; the kinds are {}",
                t.at,
                KINDS.iter().map(|k| format!("`{k}`")).collect::<Vec<_>>().join(", ")
            ));
        }
    };
    Ok(Look {
        id: t.string_req("id")?,
        title: t.string_req("title")?,
        swatch: t.colour("swatch")?,
        kind,
    })
}

#[inline(never)]
fn view(t: &T<'_>) -> Result<View, String> {
    t.known(&VIEW_KEYS)?;
    let side = t.string_req("side")?;
    let side = Side::of(&side).ok_or_else(|| {
        format!(
            "`{}` = \"{side}\" is not one of {}",
            t.place("side"),
            Side::ALL
                .iter()
                .map(|s| format!("\"{}\"", s.name()))
                .collect::<Vec<_>>()
                .join(", ")
        )
    })?;
    let scale = match t.t.get("scale") {
        None => None,
        Some(v) => {
            let x = v.as_f64().ok_or_else(|| t.wrong("scale", "a number", v))?;
            match hundredths(x).and_then(|n| u32::try_from(n).ok()) {
                Some(n) if n > 0 => Some(n),
                _ => {
                    return Err(format!(
                        "`{}` is {x}: picture pixels per millimetre, more than 0 in hundredths",
                        t.place("scale")
                    ));
                }
            }
        }
    };
    let mut v = View::new(
        side,
        picture(&t.sub("picture", t.object_req("picture")?))?,
        t.rect_req("frame")?,
    );
    v.poses = t.one_or_more("pose")?;
    v.scale = scale;
    for s in t.objects("screens")? {
        s.known(&SCREEN_KEYS)?;
        v.screens.push(Screen {
            display: s.string_req("display")?,
            rect: s.rect_req("rect")?,
            rotate: match s.int::<i64>("rotate")? {
                None => 0,
                Some(r @ (0 | 90 | 180 | 270)) => r as u16,
                Some(r) => {
                    return Err(format!(
                        "`{}` = {r}: a display is turned by 0, 90, 180 or 270 degrees",
                        s.place("rotate")
                    ));
                }
            },
        });
    }
    for k in t.objects("keys")? {
        k.known(&KEY_KEYS)?;
        v.keys.push(Key {
            key: k.string_req("key")?,
            pinned: k.boolean("pinned")?,
            outline: k.outline_req("outline")?,
        });
    }
    for c in t.objects("caps")? {
        c.known(&CAP_KEYS)?;
        v.caps.push(Cap {
            keys: c.strings_req("keys")?,
            pinned: c.boolean("pinned")?,
            outline: c.outline_req("outline")?,
            hole: c.outline("hole")?,
        });
    }
    for l in t.objects("lights")? {
        l.known(&LIGHT_KEYS)?;
        v.lights.push(Light {
            light: l.string_req("light")?,
            glow: l.bounded("glow", 0, MAX_GLOW, DEFAULT_GLOW)?,
            lit: match l.object("lit")? {
                None => None,
                Some(o) => {
                    let Credited { file, rights } = credited(&l.sub("lit", o))?;
                    Some(Picture {
                        file,
                        rights,
                        ..Picture::default()
                    })
                }
            },
            outline: l.outline_req("outline")?,
        });
    }
    for m in t.objects("moves")? {
        m.known(&MOVE_KEYS)?;
        v.moves.push(Move {
            to: m.string_req("to")?,
            outline: m.outline_req("outline")?,
        });
    }
    Ok(v)
}

/// A file with its rights and nothing else.
fn credited(t: &T<'_>) -> Result<Credited, String> {
    t.known(&CREDITED_KEYS)?;
    Ok(Credited {
        file: t.string_req("file")?,
        rights: rights(t)?,
    })
}

/// A file's rights: its credit, terms, licence and sources (the caller has held its fields).
fn rights(t: &T<'_>) -> Result<Rights, String> {
    let mut sources = Vec::new();
    for s in t.objects("sources")? {
        s.known(&SOURCE_KEYS)?;
        sources.push(Source {
            url: s.string_req("url")?,
            archive: s.string("archive")?,
        });
    }
    Ok(Rights {
        credit: t.string_req("credit")?,
        terms: t.string("terms")?,
        licence: t.string("licence")?,
        sources,
    })
}

#[inline(never)]
fn picture(t: &T<'_>) -> Result<Picture, String> {
    t.known(&PICTURE_KEYS)?;
    let original = match t.object("original")? {
        None => None,
        Some(o) => {
            let o = t.sub("original", o);
            o.known(&ORIGINAL_KEYS)?;
            Some(Original {
                file: o.string_req("file")?,
                sha256: o.string("sha256")?,
                size: o.ints::<2>("size")?,
            })
        }
    };
    let cutout = match t.object("cutout")? {
        None => None,
        Some(c) => {
            let c = t.sub("cutout", c);
            c.known(&CUTOUT_KEYS)?;
            let d = Cutout::default();
            let holes = match c.t.get("holes") {
                None => Vec::new(),
                Some(Value::Array(a)) => a
                    .iter()
                    .enumerate()
                    .map(|(i, h)| Ring::read(h).map_err(|e| format!("{}[{i}]: {e}", c.place("holes"))))
                    .collect::<Result<_, _>>()?,
                Some(v) => return Err(c.wrong("holes", "a list of outlines", v)),
            };
            let shade = match c.object("shade")? {
                None => Shade::default(),
                Some(s) => {
                    let s = c.sub("shade", s);
                    s.known(&SHADE_KEYS)?;
                    Shade {
                        top: s.shade_side("top")?,
                        right: s.shade_side("right")?,
                        bottom: s.shade_side("bottom")?,
                        left: s.shade_side("left")?,
                    }
                }
            };
            Some(Cutout {
                reduce: c.ints::<2>("reduce")?,
                ground: c.colour("ground")?.unwrap_or(d.ground),
                tolerance: c.int("tolerance")?.unwrap_or(d.tolerance),
                band: c.bounded("band", 1, MAX_BAND, d.band)?,
                holes,
                shade,
            })
        }
    };
    Ok(Picture {
        file: t.string_req("file")?,
        rights: rights(t)?,
        original,
        cutout,
    })
}

#[inline(never)]
fn colours(t: &T<'_>) -> Result<Colours, String> {
    t.known(Colours::NAMES)?;
    let mut c = Colours::default();
    for name in Colours::NAMES {
        if let Some(rgb) = t.colour(name)? {
            c.set(name, rgb);
        }
    }
    Ok(c)
}
