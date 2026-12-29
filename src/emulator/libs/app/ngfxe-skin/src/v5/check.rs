// SPDX-License-Identifier: MPL-2.0

//! The format's check (`docs/formats/skin.md`, The check): what is wrong with a package whatever the phone
//! that say what to fix ([`Report`]), each line pointing where it is about ([`Place`]: the look by its index in
//! `skin`, the view, a shape of the view by its kind and its index in its list, the field). [`Package::check`] holds the
//! manifest alone; a [`Folder`](super::Folder) holds its files besides, and gives the check the pictures' pixel sizes,
//! which a manifest never writes. Against a phone's face, [`Package::fit`] and [`Package::check_faces`].
//!
//! Outlines are measured as they are drawn: valid by the ring's own test ([`Ring::fault`], the one that decides), and
//! their bounds, shared pixels and containment taken on their chord rings ([`Ring::chords`]).

use std::collections::BTreeMap;

use super::{
    Box4, GENERIC, Key, Kind, Look, MAX_FILE_NAME, MAX_FITS, MAX_ID, MAX_LIST, MAX_LOOK_ID, MAX_LOOK_TITLE, MAX_LOOKS,
    MAX_SIDE_PIXELS, MAX_TITLE, MAX_VIEWS, MIN_KEY, Original, Package, Picture, README, Rights, Shade, Side, View,
    is_svg_name,
};
use crate::check::{Place, Report, ShapeKind};
use crate::geom::{self, Rect};
use crate::image::Format;
use crate::ring::{Ring, chords_contain};

/// How far a screen's proportions may be from its display's.
pub const ASPECT_TOLERANCE: f64 = 0.02;

/// How far a key of a cap may stray outside its cap's outline, or into its hole, in pixels.
pub const CAP_SLACK: f64 = 2.0;

/// The licences a picture that is not a press picture ships and exports under, by their SPDX identifiers: each allows
/// its redistribution.
pub const SHIP_LICENCES: [&str; 5] = ["CC-BY-4.0", "CC-BY-SA-4.0", "CC0-1.0", "CC-BY-3.0", "CC-BY-SA-3.0"];

/// The page of a licence of [`SHIP_LICENCES`], by its SPDX identifier: a Creative Commons licence asks for its link
/// beside the credit. None for any other.
#[must_use]
pub fn licence_page(licence: &str) -> Option<&'static str> {
    Some(match licence.trim() {
        "CC-BY-4.0" => "https://creativecommons.org/licenses/by/4.0/",
        "CC-BY-SA-4.0" => "https://creativecommons.org/licenses/by-sa/4.0/",
        "CC0-1.0" => "https://creativecommons.org/publicdomain/zero/1.0/",
        "CC-BY-3.0" => "https://creativecommons.org/licenses/by/3.0/",
        "CC-BY-SA-3.0" => "https://creativecommons.org/licenses/by-sa/3.0/",
        _ => return None,
    })
}

/// The longest type designator.
pub const MAX_DESIGNATOR: usize = 32;

/// Whether `id` is an id of at most `max` characters: lower-case ASCII letters and digits in hyphen-separated words.
#[must_use]
pub fn name_ok(id: &str, max: usize) -> bool {
    !id.is_empty()
        && id.len() <= max
        && id
            .split('-')
            .all(|w| !w.is_empty() && w.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit()))
}

/// Whether `d` is a type designator's form: upper-case ASCII letters and digits in hyphen-separated words, at most
/// [`MAX_DESIGNATOR`] characters (`RH-20`, `NHL-4JX`).
#[must_use]
pub fn designator_ok(d: &str) -> bool {
    !d.is_empty()
        && d.len() <= MAX_DESIGNATOR
        && d.split('-')
            .all(|w| !w.is_empty() && w.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit()))
}

/// Whether `name` is a package's file name: ASCII letters, digits, `.`, `_` and `-`, no leading dot, at most
/// [`MAX_FILE_NAME`] characters; never the manifest's nor the repository's note's.
#[must_use]
pub fn file_name_ok(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_FILE_NAME
        && !name.starts_with('.')
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
        && name != super::MANIFEST
        && name != README
}

/// The raster format a file's name says (`.webp`, `.png`, `.jpg` or `.jpeg`, and `.tif` or `.tiff`), in either case.
#[must_use]
pub fn format_of(file: &str) -> Option<Format> {
    let (_, ext) = file.rsplit_once('.')?;
    match ext.to_ascii_lowercase().as_str() {
        "webp" => Some(Format::Webp),
        "png" => Some(Format::Png),
        "jpg" | "jpeg" => Some(Format::Jpeg),
        "tif" | "tiff" => Some(Format::Tiff),
        _ => None,
    }
}

/// How far a box's proportions are from those of the area a display's cells fill (`[across, down]`:
/// [`crate::device::DeviceDisplay::area`]), as a fraction.
#[must_use]
pub fn aspect_off(rect: Box4, area: [u32; 2]) -> f64 {
    let photo = f64::from(rect[2]) / f64::from(rect[3].max(1));
    let screen = f64::from(area[0]) / f64::from(area[1].max(1));
    (photo / screen - 1.0).abs()
}

/// A title's form: one line of at most `max` characters, not empty.
fn title_ok(t: &str, max: usize) -> bool {
    !t.trim().is_empty() && t.chars().count() <= max && !t.contains('\n')
}

fn url_ok(u: &str) -> bool {
    u.starts_with("http://") || u.starts_with("https://")
}

/// An outline as it is drawn, measured once: its chord ring and its whole-pixel bounds.
pub(crate) struct Drawn {
    chords: Vec<[f64; 2]>,
    /// The smallest box of whole pixels holding its chord ring.
    pub(crate) bounds: Option<Rect>,
}

impl Drawn {
    pub(crate) fn of(o: &Ring) -> Drawn {
        let chords = o.chords();
        let bounds = whole_bounds(o.bounds());
        Drawn { chords, bounds }
    }

    /// Whether the centre of pixel `(x, y)` lies inside.
    fn covers(&self, x: u32, y: u32) -> bool {
        chords_contain(&self.chords, f64::from(x) + 0.5, f64::from(y) + 0.5)
    }

    /// Whether a point lies inside.
    fn contains(&self, p: [f64; 2]) -> bool {
        chords_contain(&self.chords, p[0], p[1])
    }

    /// How far a point is from the chord ring.
    fn distance(&self, p: [f64; 2]) -> f64 {
        geom::ring_distance(&self.chords, p)
    }

    /// The first pixel whose centre both cover, if any (over their bounds' common part).
    fn shared_pixel(&self, other: &Drawn) -> Option<(u32, u32)> {
        let (a, b) = (self.bounds?, other.bounds?);
        if !geom::rects_meet(a, b) {
            return None;
        }
        let (ar, ab) = geom::right_bottom(a);
        let (br, bb) = geom::right_bottom(b);
        let (x0, y0) = (u32::from(a[0].max(b[0])), u32::from(a[1].max(b[1])));
        for y in y0..ab.min(bb) {
            for x in x0..ar.min(br) {
                if self.covers(x, y) && other.covers(x, y) {
                    return Some((x, y));
                }
            }
        }
        None
    }

    /// Whether every chord point of `inner` lies inside this one, or within `slack` pixels of its edge.
    fn holds(&self, inner: &Drawn, slack: f64) -> bool {
        inner
            .chords
            .iter()
            .all(|p| self.contains(*p) || self.distance(*p) <= slack)
    }

    /// Whether no chord point of `other` lies inside this one but within `slack` pixels of its edge.
    fn keeps_out(&self, other: &Drawn, slack: f64) -> bool {
        other
            .chords
            .iter()
            .all(|p| !self.contains(*p) || self.distance(*p) <= slack)
    }
}

/// An extent `[left, top, right, bottom]` in pixels as the whole pixels round it, held within a picture's numbers.
fn whole_bounds(b: Option<[f64; 4]>) -> Option<Rect> {
    let [l, t, r, b] = b?;
    // a bound off the picture is held at its side: such an outline leaves it either way
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "clamped to u16")]
    let px = |v: f64| v.clamp(0.0, f64::from(u16::MAX)) as u16;
    let (l, t, r, b) = (px(l.floor()), px(t.floor()), px(r.ceil()), px(b.ceil()));
    Some([l, t, r - l, b - t])
}

/// What the check knows of the files beyond the manifest: the pixel size of each file it was given, by name (a
/// folder's pictures and the originals it holds; none for a manifest alone).
pub(crate) type Sizes = BTreeMap<String, [u16; 2]>;

impl Package {
    /// What is wrong with the manifest itself, whatever the phone: every rule of the format's check that
    /// the manifest alone can be held to. A [`Folder`](super::Folder)'s check holds its files besides.
    #[must_use]
    #[inline(never)]
    pub fn check(&self) -> Report {
        self.check_sized(&Sizes::new())
    }

    /// [`Package::check`], the pictures' pixel sizes known where `sizes` gives them.
    pub(crate) fn check_sized(&self, sizes: &Sizes) -> Report {
        let mut r = Report::default();
        self.check_head(&mut r);
        let mut ids: Vec<&str> = Vec::new();
        for (li, l) in self.looks.iter().enumerate() {
            let place = Place::skin(li);
            if ids.contains(&l.id.as_str()) {
                r.error_at(place.field("id"), format!("the look `{}` is listed twice", l.id));
            }
            ids.push(&l.id);
            check_look(&mut r, li, l, sizes);
        }
        self.check_files_named(&mut r);
        r
    }

    /// The package's own fields, its fits and its looks' number.
    fn check_head(&self, r: &mut Report) {
        if !name_ok(&self.id, MAX_ID) {
            r.error_at(
                Place::package("id"),
                format!(
                    "the id `{}` is not lower-case letters and digits in hyphen-separated words (at most {MAX_ID})",
                    self.id
                ),
            );
        }
        if self.id == GENERIC {
            r.error_at(
                Place::package("id"),
                format!("the id `{GENERIC}` is the built-in Generic skin's"),
            );
        }
        if !title_ok(&self.title, MAX_TITLE) {
            r.error_at(
                Place::package("title"),
                format!("the title is one line of at most {MAX_TITLE} characters, not empty"),
            );
        }
        if self.version == 0 {
            r.error_at(Place::package("version"), "`version` counts from 1");
        }
        if self.author.trim().is_empty() {
            r.error_at(Place::package("author"), "`author` is empty");
        }
        if self.description.as_deref().is_some_and(|d| d.trim().is_empty()) {
            r.error_at(
                Place::package("description"),
                "`description` is empty: leave it out, or say what the package is",
            );
        }
        let fits = Place::package("fits");
        if self.fits.is_empty() || self.fits.len() > MAX_FITS {
            r.error_at(
                fits,
                format!("`fits` lists {} phones: 1 to {MAX_FITS}", self.fits.len()),
            );
        }
        if self.fits_any() {
            if self.fits.len() > 1 {
                r.error_at(fits, "`fits` is [\"*\"] alone, or type designators");
            }
            if let Some(l) = self.looks.iter().find(|l| !l.is_generic()) {
                r.error_at(
                    fits,
                    format!(
                        "the look `{}` shows one phone: `fits` names its type designators, not \"*\"",
                        l.id
                    ),
                );
            }
        }
        for (i, d) in self.fits.iter().enumerate() {
            if d != "*" && !designator_ok(d) {
                r.error_at(
                    fits,
                    format!("`{d}` is not a type designator: upper-case letters and digits in hyphen-separated words"),
                );
            }
            if self.fits[..i].contains(d) {
                r.error_at(fits, format!("`fits` lists `{d}` twice"));
            }
        }
        if self.looks.is_empty() || self.looks.len() > MAX_LOOKS {
            r.error_at(
                Place::package("looks"),
                format!("the package holds {} looks: 1 to {MAX_LOOKS}", self.looks.len()),
            );
        }
    }

    /// Every file the manifest names, named once: a file has one role.
    fn check_files_named(&self, r: &mut Report) {
        // file, what it is, where it is named
        let mut named: Vec<(&str, String, Place)> = Vec::new();
        for (li, l) in self.looks.iter().enumerate() {
            match &l.kind {
                Kind::Picture { views, .. } => {
                    for (vi, v) in views.iter().enumerate() {
                        let at = Place::view(li, vi);
                        let whose = format!("look `{}`, view `{}`", l.id, v.name());
                        named.push((&v.picture.file, format!("the picture of {whose}"), at.field("picture")));
                        if let Some(o) = &v.picture.original {
                            named.push((&o.file, format!("the original of {whose}"), at.field("original")));
                        }
                        for (i, l) in v.lights.iter().enumerate() {
                            if let Some(lit) = &l.lit {
                                let what = format!("the light `{}` lit, of {whose}", l.light);
                                named.push((&lit.file, what, at.shape(ShapeKind::Light, i).field("lit")));
                            }
                        }
                    }
                }
                Kind::Model { model, .. } => {
                    named.push((
                        &model.file,
                        format!("the model of look `{}`", l.id),
                        Place::skin(li).field("model"),
                    ));
                }
                Kind::Generic { .. } => {}
            }
        }
        for (i, (file, what, place)) in named.iter().enumerate() {
            if let Some((_, first, _)) = named[..i].iter().find(|(f, ..)| f == file) {
                r.error_at(*place, format!("`{file}` is named twice: {first} and {what}"));
            }
        }
    }

    /// What keeps the package's pictures and models from shipping with the app: the licence rule, a press picture told
    /// by its rights ([`Rights::is_press`]: its terms given and no licence), which ships in a built-in package alone.
    /// Any other picture ships under one of [`SHIP_LICENCES`] with at least one source. `cargo xtask skins check`
    /// holds the built-in packages to it, beside [`Package::check`].
    #[must_use]
    pub fn check_to_ship(&self) -> Report {
        self.leaving(|_, rights| rights.is_press())
    }

    /// What keeps the pictures and models from leaving the app, a press picture told by `is_press` (its file, its
    /// rights): the licence rule of [`Package::check_to_ship`] and
    /// [`Folder::check_to_export`](super::Folder::check_to_export).
    #[must_use]
    pub fn leaving(&self, is_press: impl Fn(&str, &Rights) -> bool) -> Report {
        let mut r = Report::default();
        for (li, l) in self.looks.iter().enumerate() {
            match &l.kind {
                Kind::Picture { views, .. } => {
                    for (vi, v) in views.iter().enumerate() {
                        for pic in v.pictures() {
                            let at = format!("look `{}`, view `{}`: the picture `{}`", l.id, v.name(), pic.file);
                            let press = is_press(&pic.file, &pic.rights);
                            leaves(&mut r, &at, Place::view(li, vi), &pic.rights, press);
                        }
                    }
                }
                Kind::Model { model, .. } => {
                    let at = format!("look `{}`: the model `{}`", l.id, model.file);
                    let press = is_press(&model.file, &model.rights);
                    leaves(&mut r, &at, Place::skin(li).field("model"), &model.rights, press);
                }
                Kind::Generic { .. } => {}
            }
        }
        r
    }
}

/// A file's rights as it leaves the app: a press picture on its terms, any other under one of [`SHIP_LICENCES`] with
/// its sources.
fn leaves(r: &mut Report, at: &str, place: Place, rights: &Rights, press: bool) {
    match rights.licence.as_deref().map(str::trim) {
        None if press => {}
        None if rights.is_press() => r.error_at(
            place.field("licence"),
            format!(
                "{at} has terms and no licence: a press picture is exported only in a built-in skin; any other needs \
                 a licence that allows redistribution, one of {}",
                SHIP_LICENCES.join(", ")
            ),
        ),
        None => r.error_at(
            place.field("licence"),
            format!(
                "{at} has no licence: give it one that allows redistribution, one of {}",
                SHIP_LICENCES.join(", ")
            ),
        ),
        Some(l) if !SHIP_LICENCES.contains(&l) => r.error_at(
            place.field("licence"),
            format!(
                "{at} is under `{l}`, which is not one of the licences a picture is exported under: use one of {}",
                SHIP_LICENCES.join(", ")
            ),
        ),
        Some(l) => {
            if rights.sources.is_empty() {
                r.error_at(
                    place.field("sources"),
                    format!("{at} is under {l}: give at least one of its `sources`, where it was published"),
                );
            }
        }
    }
}

/// A file's rights in their own form: credited, its terms and licence not empty, its sources' addresses web ones.
fn check_rights(r: &mut Report, at: &str, place: Place, rights: &Rights) {
    if rights.credit.trim().is_empty() {
        r.error_at(
            place.field("credit"),
            format!("{at}: `credit` is empty: say whose it is, with its year"),
        );
    }
    if rights.terms.as_deref().is_some_and(|t| t.trim().is_empty()) {
        r.error_at(place.field("terms"), format!("{at}: `terms` is empty"));
    }
    if let Some(l) = &rights.licence
        && (l.trim().is_empty() || l.contains(char::is_whitespace))
    {
        r.error_at(
            place.field("licence"),
            format!("{at}: `licence` is an SPDX identifier (`CC-BY-4.0`), one word"),
        );
    }
    if rights.sources.len() > MAX_LIST {
        r.error_at(
            place.field("sources"),
            format!("{at}: {} sources: {MAX_LIST} at most", rights.sources.len()),
        );
    }
    for s in &rights.sources {
        if !url_ok(&s.url) || s.archive.as_deref().is_some_and(|a| !url_ok(a)) {
            r.error_at(
                place.field("sources"),
                format!("{at}: the source `{}`: its addresses are http:// or https://", s.url),
            );
        }
    }
}

/// A list's length within [`MAX_LIST`].
fn list_ok(r: &mut Report, at: &str, place: Place, what: &str, n: usize) {
    if n > MAX_LIST {
        r.error_at(place, format!("{at}{n} {what}: {MAX_LIST} at most"));
    }
}

/// The names a list gives, each not empty and given once.
fn names_ok(r: &mut Report, at: &str, place: Place, what: &str, names: &[String]) {
    for (i, n) in names.iter().enumerate() {
        if n.trim().is_empty() {
            r.error_at(place, format!("{at}{what} has an empty name"));
        } else if names[..i].contains(n) {
            r.error_at(place, format!("{at}{what} names `{n}` twice"));
        }
    }
}

fn check_look(r: &mut Report, li: usize, l: &Look, sizes: &Sizes) {
    let place = Place::skin(li);
    if !name_ok(&l.id, MAX_LOOK_ID) {
        r.error_at(
            place.field("id"),
            format!(
                "the look id `{}` is not lower-case letters and digits in hyphen-separated words (at most \
                 {MAX_LOOK_ID})",
                l.id
            ),
        );
    }
    if l.id == GENERIC {
        r.error_at(
            place.field("id"),
            format!("the look id `{GENERIC}` is the built-in Generic look's"),
        );
    }
    if !title_ok(&l.title, MAX_LOOK_TITLE) {
        r.error_at(
            place.field("title"),
            format!(
                "the look `{}`'s title is one line of at most {MAX_LOOK_TITLE} characters, not empty",
                l.id
            ),
        );
    }
    let at = format!("look `{}`: ", l.id);
    names_ok(r, &at, place.field("wears"), "`wears`", l.wears());
    list_ok(r, &at, place.field("wears"), "worn parts", l.wears().len());
    match &l.kind {
        Kind::Picture { views, .. } => check_views(r, li, l, views, sizes),
        Kind::Generic { .. } => {}
        Kind::Model { model, .. } => {
            let place = place.field("model");
            if !file_name_ok(&model.file) {
                r.error_at(
                    place,
                    format!("{at}the model `{}` is not a plain file name of the package", model.file),
                );
            } else if !model.file.to_ascii_lowercase().ends_with(".glb") {
                r.error_at(place, format!("{at}the model `{}` is a GLB file, `.glb`", model.file));
            }
            check_rights(r, &format!("look `{}`: the model", l.id), place, &model.rights);
        }
    }
}

/// A picture look's views: 1 to [`MAX_VIEWS`], a front among them, one per side and pose, every view or none naming
/// its pose, each with its scale where it names one; then each view.
fn check_views(r: &mut Report, li: usize, l: &Look, views: &[View], sizes: &Sizes) {
    let place = Place::skin(li).field("views");
    if views.is_empty() || views.len() > MAX_VIEWS {
        r.error_at(
            place,
            format!("the look `{}` has {} views: 1 to {MAX_VIEWS}", l.id, views.len()),
        );
    }
    if !views.is_empty() && !views.iter().any(|v| v.side == Side::Front) {
        r.error_at(
            place,
            format!("the look `{}` has no front view: a picture look has a `front`", l.id),
        );
    }
    let posed = views.iter().filter(|v| !v.poses.is_empty()).count();
    if posed > 0 && posed < views.len() {
        r.error_at(
            place,
            format!(
                "the look `{}`: some views name their pose and some do not: on a phone of several poses every view \
                 names its pose, on a phone of one none does",
                l.id
            ),
        );
    }
    for (vi, v) in views.iter().enumerate() {
        // one view per side and pose: two of one side whose poses meet (a view naming none is of every pose)
        if let Some(w) = views[..vi].iter().find(|w| {
            w.side == v.side
                && (w.poses.is_empty() || v.poses.is_empty() || w.poses.iter().any(|p| v.poses.contains(p)))
        }) {
            r.error_at(
                Place::view(li, vi).field("side"),
                format!(
                    "the look `{}` has two views of one side and pose: `{}` and `{}`",
                    l.id,
                    w.name(),
                    v.name()
                ),
            );
        }
        check_view(r, l, v, Place::view(li, vi), sizes);
    }
}

fn check_view(r: &mut Report, l: &Look, v: &View, p: Place, sizes: &Sizes) {
    let at = format!("look `{}`, view `{}`: ", l.id, v.name());
    names_ok(r, &at, p.field("pose"), "`pose`", &v.poses);
    if !v.poses.is_empty() && v.scale.is_none() {
        r.error_at(
            p.field("scale"),
            format!("{at}a view of a pose gives its `scale`, so that the phone's poses line up"),
        );
    }
    let size = check_picture(r, &at, p, &v.picture, sizes);
    let frame = v.frame;
    if frame[2] == 0 || frame[3] == 0 {
        r.error_at(
            p.shape(ShapeKind::Frame, 0),
            format!("{at}the frame {frame:?} is empty"),
        );
    }
    if let Some([w, h]) = size
        && !geom::rect_holds([0, 0, w, h], frame)
    {
        r.error_at(
            p.shape(ShapeKind::Frame, 0),
            format!("{at}the frame {frame:?} leaves the {w} x {h} picture"),
        );
    }
    let screens = check_screens(r, &at, p, v);
    let keys = check_keys(r, &at, p, v, &screens);
    check_caps(r, &at, p, v, &keys);
    check_lights(r, &at, p, v, size, sizes);
    check_moves(r, &at, p, v, &screens, &keys);
    let holes = v.picture.cutout.as_ref().map_or(&[][..], |c| &c.holes[..]);
    list_ok(r, &at, p.field("cutout"), "holes", holes.len());
    for (hi, hole) in holes.iter().enumerate() {
        let place = p.shape(ShapeKind::Hole, hi);
        let what = format!("the cutout's hole {hi}");
        if let Some(d) = valid(r, &format!("{at}{what}"), place, hole)
            && let (Some([w, h]), Some(b)) = (size, d.bounds)
            && !geom::rect_holds([0, 0, w, h], b)
        {
            r.error_at(place, format!("{at}{what} leaves the picture"));
        }
    }
    if let Some(c) = &v.picture.cutout {
        check_shade(r, &at, p.field("cutout"), &c.shade, v.screens.is_empty());
    }
}

/// A cutout's shade: on a view with a screen; each side's distances rising from 0 and its last cover 0.
fn check_shade(r: &mut Report, at: &str, place: Place, shade: &Shade, no_screen: bool) {
    if !shade.is_empty() && no_screen {
        r.error_at(
            place,
            format!("{at}the cutout's shade lies on a screen's glass: the view has no screen"),
        );
    }
    for (side, pairs) in shade.sides() {
        let (Some(first), Some(last)) = (pairs.first(), pairs.last()) else {
            continue;
        };
        let what = format!("{at}the cutout's shade from the {side}");
        if first[0] != 0 {
            r.error_at(place, format!("{what} begins at {}: its first distance is 0", first[0]));
        }
        if let Some(w) = pairs.windows(2).find(|w| w[0][0] >= w[1][0]) {
            r.error_at(
                place,
                format!("{what} gives {} after {}: its distances rise", w[1][0], w[0][0]),
            );
        }
        if last[1] != 0 {
            r.error_at(
                place,
                format!("{what} ends at a cover of {}: its last cover is 0", last[1]),
            );
        }
    }
}

/// An outline drawn and measured, or its fault said (`what` names it).
fn valid(r: &mut Report, what: &str, place: Place, o: &Ring) -> Option<Drawn> {
    match o.fault() {
        Some(e) => {
            r.error_at(place, format!("{what}: {e}"));
            None
        }
        None => Some(Drawn::of(o)),
    }
}

/// A view's picture: its file's name and kind; an SVG picture with no original and no cutout; its rights; its
/// original and cutout. Its pixel size where it is known.
fn check_picture(r: &mut Report, at: &str, p: Place, pic: &Picture, sizes: &Sizes) -> Option<[u16; 2]> {
    let place = p.field("picture");
    let svg = is_svg_name(&pic.file);
    check_picture_file(r, at, place, &pic.file);
    check_rights(r, &format!("{at}the picture"), place, &pic.rights);
    if svg && (pic.original.is_some() || pic.cutout.is_some()) {
        r.error_at(
            p.field(if pic.original.is_some() { "original" } else { "cutout" }),
            format!("{at}an SVG picture is drawn, not cut from a photo: it has no `original` and no `cutout`"),
        );
    }
    let size = sizes.get(&pic.file).copied();
    if let Some([w, h]) = size
        && (w == 0 || h == 0 || w > MAX_SIDE_PIXELS || h > MAX_SIDE_PIXELS)
    {
        r.error_at(
            place,
            format!("{at}the picture is {w} x {h} pixels: 1 to {MAX_SIDE_PIXELS} either way"),
        );
    }
    if let Some(o) = &pic.original {
        check_original(r, at, p, o, pic, size, sizes);
    } else if pic.cutout.is_some() && !svg {
        r.error_at(
            p.field("cutout"),
            format!("{at}`cutout` makes the picture from its original: give it, `original`"),
        );
    }
    size
}

/// A picture's file, by its name: a plain one, of a kind a page draws.
fn check_picture_file(r: &mut Report, at: &str, place: Place, file: &str) {
    if !file_name_ok(file) {
        r.error_at(
            place,
            format!("{at}the picture `{file}` is not a plain file name of the package"),
        );
    } else if !is_svg_name(file) && !matches!(format_of(file), Some(Format::Webp | Format::Png | Format::Jpeg)) {
        r.error_at(
            place,
            format!(
                "{at}the picture `{file}` is a WebP, PNG or JPEG picture or an SVG drawing: `.webp`, `.png`, `.jpg` \
                 or `.svg`"
            ),
        );
    }
}

/// A picture's original and the cutout made from it: of the picture's size, or `reduce`'s, reduced in its proportions.
fn check_original(
    r: &mut Report,
    at: &str,
    p: Place,
    o: &Original,
    pic: &Picture,
    size: Option<[u16; 2]>,
    sizes: &Sizes,
) {
    let (original, cutout) = (p.field("original"), p.field("cutout"));
    if !file_name_ok(&o.file) {
        r.error_at(
            original,
            format!("{at}the original `{}` is not a plain file name", o.file),
        );
    } else if format_of(&o.file).is_none() {
        r.error_at(
            original,
            format!(
                "{at}the original `{}` is a JPEG, PNG, WebP or TIFF picture: `.jpg`, `.png`, `.webp` or `.tif`",
                o.file
            ),
        );
    }
    if let Some(h) = &o.sha256
        && !ngfxe_digest::is_lower_hex(h, 64)
    {
        r.error_at(
            original,
            format!("{at}the original's `sha256` `{h}` is not 64 lower-case hex digits"),
        );
    }
    let osize = sizes.get(&o.file).copied().or(o.size);
    if let Some([w, h]) = osize
        && (w == 0 || h == 0 || w > MAX_SIDE_PIXELS || h > MAX_SIDE_PIXELS)
    {
        r.error_at(
            original,
            format!("{at}the original is {w} x {h} pixels: 1 to {MAX_SIDE_PIXELS} either way"),
        );
    }
    let reduce = pic.cutout.as_ref().and_then(|c| c.reduce);
    match (osize, reduce) {
        (Some(a), Some(n)) => {
            let (ow, oh, nw, nh) = (u32::from(a[0]), u32::from(a[1]), u32::from(n[0]), u32::from(n[1]));
            if nw == 0 || nh == 0 || nw > ow || nh > oh || (nw, nh) == (ow, oh) {
                r.error_at(
                    cutout,
                    format!(
                        "{at}`cutout.reduce` [{nw}, {nh}] does not reduce the {ow} x {oh} original (smaller either \
                         way, never larger)"
                    ),
                );
            } else if (nw * oh).abs_diff(nh * ow) >= ow.max(oh) {
                r.error_at(
                    cutout,
                    format!(
                        "{at}`cutout.reduce` [{nw}, {nh}] is not the {ow} x {oh} original's proportions (within a \
                         pixel)"
                    ),
                );
            }
        }
        (None, Some(_)) if !sizes.is_empty() => {
            r.error_at(cutout, format!("{at}`cutout.reduce` needs the original's `size`"));
        }
        _ => {}
    }
    if pic.cutout.is_some()
        && let (Some(want), Some(got)) = (reduce.or(osize), size)
        && want != got
    {
        r.error_at(
            original,
            format!(
                "{at}the cutout makes a {} x {} picture and the picture is {} x {}: a cutout keeps its pixels where \
                 the recipe left them, so every place holds for both",
                want[0], want[1], got[0], got[1]
            ),
        );
    }
}

/// A view's screens: none on an angle or a keyboard view; each display once, its box not empty and inside the frame.
/// Their boxes.
fn check_screens(r: &mut Report, at: &str, p: Place, v: &View) -> Vec<Box4> {
    list_ok(r, at, p.field("screens"), "screens", v.screens.len());
    if matches!(v.side, Side::Angle | Side::Keyboard) && !v.screens.is_empty() {
        r.error_at(
            p.field("screens"),
            format!("{at}a view of side `{}` shows no screen", v.side.name()),
        );
    }
    let mut displays: Vec<&str> = Vec::new();
    for (i, s) in v.screens.iter().enumerate() {
        let place = p.shape(ShapeKind::Screen, i);
        if s.display.trim().is_empty() {
            r.error_at(place, format!("{at}a screen names no display"));
        }
        if displays.contains(&s.display.as_str()) {
            r.error_at(place, format!("{at}the display `{}` is placed twice", s.display));
        }
        displays.push(&s.display);
        if s.rect[2] == 0 || s.rect[3] == 0 || !geom::rect_holds(v.frame, s.rect) {
            r.error_at(
                place,
                format!(
                    "{at}the display `{}` {:?} is not a box inside the frame {:?}",
                    s.display, s.rect, v.frame
                ),
            );
        }
    }
    v.screens.iter().map(|s| s.rect).collect()
}

/// An outline inside the frame: valid, inside the frame, and off each of `screens` (a key's and a move's are the view's
/// screens, a cap's none). Measured, where it is valid.
fn framed(r: &mut Report, at: &str, what: &str, place: Place, o: &Ring, v: &View, screens: &[Box4]) -> Option<Drawn> {
    let d = valid(r, &format!("{at}{what}"), place, o)?;
    if let Some(b) = d.bounds {
        if !geom::rect_holds(v.frame, b) {
            r.error_at(place, format!("{at}{what} leaves the frame"));
        }
        if screens.iter().any(|s| geom::rects_meet(b, *s)) {
            r.error_at(place, format!("{at}{what} reaches onto a screen"));
        }
    }
    Some(d)
}

/// A view's keys: each named once, valid, inside the frame, off the screens, [`MIN_KEY`] pixels either way at least;
/// no two sharing a pixel. Each valid one measured, by its index.
fn check_keys<'v>(r: &mut Report, at: &str, p: Place, v: &'v View, screens: &[Box4]) -> Vec<(usize, &'v Key, Drawn)> {
    list_ok(r, at, p.field("keys"), "keys", v.keys.len());
    let mut drawn: Vec<(usize, &Key, Drawn)> = Vec::new();
    for (i, k) in v.keys.iter().enumerate() {
        let place = p.shape(ShapeKind::Key, i);
        if k.key.trim().is_empty() {
            r.error_at(place, format!("{at}a key names no key of the face"));
            continue;
        }
        if v.keys[..i].iter().any(|o| o.key == k.key) {
            r.error_at(place, format!("{at}the key `{}` is placed twice", k.key));
            continue;
        }
        let what = format!("the key `{}`", k.key);
        let Some(d) = framed(r, at, &what, place, &k.outline, v, screens) else {
            continue;
        };
        if let Some(b) = d.bounds
            && (b[2] < MIN_KEY || b[3] < MIN_KEY)
        {
            r.error_at(
                place,
                format!(
                    "{at}{what} is {} x {} pixels: a key is {MIN_KEY} x {MIN_KEY} at least",
                    b[2], b[3]
                ),
            );
        }
        drawn.push((i, k, d));
    }
    for (n, (_, a, da)) in drawn.iter().enumerate() {
        for (ib, b, db) in &drawn[n + 1..] {
            if let Some((x, y)) = da.shared_pixel(db) {
                r.error_at(
                    p.shape(ShapeKind::Key, *ib),
                    format!("{at}the keys `{}` and `{}` share the pixel ({x}, {y})", a.key, b.key),
                );
            }
        }
    }
    drawn
}

/// A view's caps: each of 2 keys at least, each key placed in the view, in no other cap, and inside the cap within
/// [`CAP_SLACK`] and off its hole; the cap valid and inside the frame, its hole valid and inside it.
fn check_caps(r: &mut Report, at: &str, p: Place, v: &View, keys: &[(usize, &Key, Drawn)]) {
    list_ok(r, at, p.field("caps"), "caps", v.caps.len());
    let mut seen: Vec<&str> = Vec::new();
    for (ci, c) in v.caps.iter().enumerate() {
        let place = p.shape(ShapeKind::Cap, ci);
        let what = format!("the cap `{}`", c.keys.join("_"));
        if c.keys.len() < 2 {
            r.error_at(
                place,
                format!("{at}{what} carries {} key(s): a cap carries two at least", c.keys.len()),
            );
        }
        list_ok(r, at, place, "keys of a cap", c.keys.len());
        for k in &c.keys {
            if seen.contains(&k.as_str()) {
                r.error_at(place, format!("{at}the key `{k}` is in two caps"));
            }
            seen.push(k);
            if v.key(k).is_none() {
                r.error_at(
                    place,
                    format!("{at}{what} carries the key `{k}`, which the view does not place in `keys`"),
                );
            }
        }
        let Some(cap) = framed(r, at, &what, place, &c.outline, v, &[]) else {
            continue;
        };
        let hole = c.hole.as_ref().and_then(|h| {
            let d = valid(r, &format!("{at}{what}'s hole"), place.field("hole"), h)?;
            if !cap.holds(&d, 0.0) {
                r.error_at(place.field("hole"), format!("{at}{what}'s hole is not inside it"));
            }
            Some(d)
        });
        for (ki, k, d) in keys.iter().filter(|(_, k, _)| c.keys.contains(&k.key)) {
            let key = p.shape(ShapeKind::Key, *ki);
            if !cap.holds(d, CAP_SLACK) {
                r.error_at(key, format!("{at}the key `{}` reaches outside its cap", k.key));
            }
            if let Some(h) = &hole
                && !h.keeps_out(d, CAP_SLACK)
            {
                r.error_at(key, format!("{at}the key `{}` reaches into its cap's hole", k.key));
            }
        }
    }
}

/// A view's lights: each naming a light, valid, inside the picture; its `lit` picture a picture's file with its rights,
/// of the view's picture's size.
fn check_lights(r: &mut Report, at: &str, p: Place, v: &View, size: Option<[u16; 2]>, sizes: &Sizes) {
    list_ok(r, at, p.field("lights"), "lights", v.lights.len());
    for (i, l) in v.lights.iter().enumerate() {
        let place = p.shape(ShapeKind::Light, i);
        if l.light.trim().is_empty() {
            r.error_at(place, format!("{at}a light names no light of the face"));
            continue;
        }
        let what = format!("the light `{}`", l.light);
        if let Some(d) = valid(r, &format!("{at}{what}"), place, &l.outline)
            && let (Some([w, h]), Some(b)) = (size, d.bounds)
            && !geom::rect_holds([0, 0, w, h], b)
        {
            r.error_at(place, format!("{at}{what} leaves the picture"));
        }
        let Some(lit) = &l.lit else { continue };
        let place = place.field("lit");
        check_picture_file(r, at, place, &lit.file);
        check_rights(r, &format!("{at}{what}'s `lit`"), place, &lit.rights);
        if let (Some([w, h]), Some(got)) = (size, sizes.get(&lit.file))
            && *got != [w, h]
        {
            r.error_at(
                place,
                format!(
                    "{at}{what}'s `lit` is {} x {} pixels and the view's picture {w} x {h}: it lies over it, pixel \
                     for pixel",
                    got[0], got[1]
                ),
            );
        }
    }
}

/// A view's moves: each to a pose the view does not show, valid, inside the frame, off the screens and the keys.
fn check_moves(r: &mut Report, at: &str, p: Place, v: &View, screens: &[Box4], keys: &[(usize, &Key, Drawn)]) {
    list_ok(r, at, p.field("moves"), "moves", v.moves.len());
    for (i, m) in v.moves.iter().enumerate() {
        let place = p.shape(ShapeKind::Move, i);
        if m.to.trim().is_empty() {
            r.error_at(place, format!("{at}a move leads to no pose"));
            continue;
        }
        if v.poses.contains(&m.to) {
            r.error_at(place, format!("{at}a move leads to `{}`, a pose the view shows", m.to));
        }
        let what = format!("the move to `{}`", m.to);
        let Some(d) = framed(r, at, &what, place, &m.outline, v, screens) else {
            continue;
        };
        for (_, k, kd) in keys {
            if let Some((x, y)) = d.shared_pixel(kd) {
                r.error_at(
                    place,
                    format!("{at}{what} and the key `{}` share the pixel ({x}, {y})", k.key),
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_designators_and_files() {
        for good in ["grey-bar", "drawn", "a1", "my-phone-silver"] {
            assert!(name_ok(good, MAX_ID), "{good}");
        }
        for bad in ["", "-a", "a-", "a--b", "A", "a_b", "a.b", "a/b", &"x".repeat(65)] {
            assert!(!name_ok(bad, MAX_ID), "{bad}");
        }
        for good in ["XX-1", "XX-4JX", "XY-37", "XY-1"] {
            assert!(designator_ok(good), "{good}");
        }
        for bad in ["", "xx-1", "XX--1", "XX 1", "*", "-XX"] {
            assert!(!designator_ok(bad), "{bad}");
        }
        assert!(file_name_ok("blue-left-upper.png") && !file_name_ok("../a.png") && !file_name_ok(".hidden"));
        assert!(!file_name_ok("skin.json") && !file_name_ok("README.md"));
        assert_eq!(format_of("a.JPEG"), Some(Format::Jpeg));
        assert_eq!(format_of("a.tif"), Some(Format::Tiff));
        assert_eq!(format_of("a.svg"), None);
        assert!(aspect_off([0, 0, 200, 100], [84, 42]) < 1e-9);
    }
}
