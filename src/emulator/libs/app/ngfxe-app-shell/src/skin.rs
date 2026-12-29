// SPDX-License-Identifier: MPL-2.0

//! A board's looks for its [`ngfxe_app_proto::face::Face`] (`docs/architecture/apps.md#phone-skins`; `ngfxe.skin/5`):
//! the built-in packages compiled in (the build script's [`BUILTIN`], each checked when built) and the ones a host
//! imported, each look fitted to the board as a device (`ngfxe_skin::v5`'s fit: the phone named in its `fits`, its
//! screens, its keys, caps, lights and moves by the face's names, its poses) and turned into the face's plain data,
//! each placed key by its index in the face's key list and each outline as the skin crate draws it. The order is the
//! face's ([`ngfxe_app_proto::face::Face::skins`]): the board's default picture look first (`Catalogue::default_skin`),
//! the other built-in picture looks, the imported picture looks, the built-in Generic phone ([`generic`]), the built-in
//! generic looks, the imported ones. A look the app cannot draw (a 3D model) is never offered; the library names it.
//!
//! What a page loads is computed, never written ([`Listed`]): a package as a host lists it is its manifest and, for
//! each picture a page loads, the file's SHA-256, bytes and pixel size, computed when the host read it (a built-in
//! package's when it was built). A served picture is held to them ([`served`]).
//!
//! Reserved ids: no imported package may take a built-in package's id or `generic` ([`reserved`]). An imported package
//! whose id a built-in one takes is kept but not shown; [`hidden`] says so and how to get it back. An imported package
//! that does not read or check is listed as unusable, with why ([`Installed`]).

use ngfxe_catalogue::face::{BoardFace, KeyFunction};
use ngfxe_skin::Device;
use ngfxe_skin::ring::{Point, Ring};
use ngfxe_skin::v5::{self, Colours, Folder, Kind, Look, Package, Side, View};

use ngfxe_app_proto::face::{
    Face, FaceDisplay, FaceGlass, Skin, SkinCap, SkinColour, SkinFormat, SkinKey, SkinKind, SkinLight, SkinMove,
    SkinOutline, SkinPicture, SkinScreen, SkinSide, SkinView,
};

/// A built-in skin package: its id, its manifest's canonical text, and each picture a page loads as its file was when
/// built (its pictures are served beside the page).
#[derive(Debug)]
pub struct Builtin {
    /// The package's id.
    pub id: &'static str,
    /// Its `skin.json`, in its canonical text.
    pub manifest: &'static str,
    /// Each picture a page loads of it.
    pub pictures: &'static [Shipped],
}

/// A picture a page loads of a built-in package, as its file was when the package was built.
#[derive(Debug)]
pub struct Shipped {
    /// Its file in the package.
    pub file: &'static str,
    /// Its SHA-256, lower-case hex.
    pub sha256: &'static str,
    /// Its size in bytes.
    pub bytes: u64,
    /// Its pixel size, across and down (an SVG drawing's: its `viewBox`).
    pub size: [u16; 2],
}

include!(concat!(env!("OUT_DIR"), "/skins.rs"));

/// A picture a page loads of a package, as its file is: computed from it, never written in the manifest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PictureFile {
    /// Its file in the package.
    pub file: String,
    /// Its SHA-256, lower-case hex.
    pub sha256: String,
    /// Its size in bytes.
    pub bytes: u64,
    /// Its pixel size, across and down (an SVG drawing's: its `viewBox`).
    pub size: [u16; 2],
}

/// A package as a host lists it: its manifest, and each picture a page loads of it as its file is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    /// Its manifest.
    pub package: Package,
    /// Each picture a page loads of it, in the manifest's order, each once.
    pub pictures: Vec<PictureFile>,
}

impl Listed {
    /// A package's folder as a host lists it, each picture a page loads computed from its file. A picture the folder
    /// lacks, or whose size does not read, is left out (the folder's check refuses such a package).
    #[must_use]
    pub fn of(folder: &Folder) -> Listed {
        let sizes = folder.sizes();
        let mut pictures: Vec<PictureFile> = Vec::new();
        for (_, _, p) in folder.package.pictures() {
            if pictures.iter().any(|x| x.file == p.file) {
                continue;
            }
            let (Some(bytes), Some(size)) = (folder.file(&p.file), sizes.get(&p.file)) else {
                continue;
            };
            pictures.push(PictureFile {
                file: p.file.clone(),
                sha256: ngfxe_digest::sha256_hex(bytes).to_string(),
                bytes: bytes.len() as u64,
                size: *size,
            });
        }
        Listed {
            package: folder.package.clone(),
            pictures,
        }
    }

    /// Its id.
    #[must_use]
    pub fn id(&self) -> &str {
        &self.package.id
    }

    /// The picture a page loads by the name `file`, if it is one.
    #[must_use]
    pub fn picture(&self, file: &str) -> Option<&PictureFile> {
        self.pictures.iter().find(|p| p.file == file)
    }
}

/// An imported package a host cannot use: its folder's name and why (it does not read, or does not check). The library
/// lists it rather than leaving it out silently.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unusable {
    /// Its folder's name.
    pub id: String,
    /// Why the app cannot use it, the first problem.
    pub why: String,
}

/// A package's folder as a host reads it: its name, and its files, each name relative to the folder.
pub type FolderFiles = (String, Vec<(String, Vec<u8>)>);

/// The imported packages as a host lists them, read and checked when its storage opened and after each change: those it
/// uses, in id order, and those it cannot.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Installed {
    /// The packages that read and check.
    pub packages: Vec<Listed>,
    /// The packages that do not, with why.
    pub unusable: Vec<Unusable>,
}

impl Installed {
    /// The imported packages of `folders`, each its folder's name and files (names relative to the folder, `skin.json`
    /// among them), in id order ([`installed`]).
    #[must_use]
    pub fn of(folders: Vec<FolderFiles>) -> Installed {
        let mut out = Installed::default();
        for (folder, files) in folders {
            match installed(&folder, files) {
                Ok(l) => out.packages.push(l),
                Err(why) => out.unusable.push(Unusable { id: folder, why }),
            }
        }
        out
    }

    /// Whether an installed package has the id `id`, usable or not.
    #[must_use]
    pub fn has(&self, id: &str) -> bool {
        self.packages.iter().any(|l| l.id() == id) || self.unusable.iter().any(|u| u.id == id)
    }

    /// The ids of every installed package, usable or not: what a new id of the person's may not take unasked.
    #[must_use]
    pub fn ids(&self) -> Vec<&str> {
        let mut v: Vec<&str> = self.packages.iter().map(Listed::id).collect();
        v.extend(self.unusable.iter().map(|u| u.id.as_str()));
        v
    }
}

/// Whether `id` is one no installed package may take: a built-in package's, or the built-in Generic skin's.
#[must_use]
pub fn reserved(id: &str) -> bool {
    id == v5::GENERIC || BUILTIN.iter().any(|b| b.id == id)
}

/// The imported packages a built-in one hides (its id is now a built-in package's): a notice each, with the way to show
/// it again.
#[must_use]
pub fn hidden(installed: &Installed) -> Vec<String> {
    installed
        .ids()
        .into_iter()
        .filter(|id| reserved(id))
        .map(|id| {
            format!(
                "Your skin {id} is hidden: a built-in skin uses that id. To show it, give it a new id (`ngfxe skin \
                 unpack`, then change \"id\" and the folder's name) and import it again"
            )
        })
        .collect()
}

/// The imported package in the folder `folder` with files `files` (names relative to the folder, `skin.json` among
/// them), as a host lists it: when it reads, checks (the format's check, its files with it) and its id is its folder's
/// name.
///
/// # Errors
/// Why the app cannot use it: the reader's (made for an older or a newer ngfxe), the check's first error, or an id that
/// is not its folder's name.
pub fn installed(folder: &str, files: Vec<(String, Vec<u8>)>) -> Result<Listed, String> {
    let (f, _) = Folder::from_files(files)?;
    if f.package.id != folder {
        return Err(format!(
            "its id `{}` is not its folder's name, `{folder}`",
            f.package.id
        ));
    }
    let r = f.check();
    if !r.is_ok() {
        return Err(r.why());
    }
    Ok(Listed::of(&f))
}

/// Whether a host imports the package `f`, by both hosts' rules: it checks, and its id is one an imported package may
/// take ([`reserved`]).
///
/// # Errors
/// Why not: the check's, or the id's.
pub fn admit(f: &Folder) -> Result<(), String> {
    let id = &f.package.id;
    let r = f.check();
    if !r.is_ok() {
        return Err(format!("invalid skin: {}", r.why()));
    }
    if reserved(id) {
        return Err(format!("`{id}` is a built-in skin's id: give yours another"));
    }
    Ok(())
}

/// Whether `id` may name an imported package a host deletes: an id a package may have, never a path.
///
/// # Errors
/// Why not.
pub fn removable(id: &str) -> Result<(), String> {
    if v5::name_ok(id, v5::MAX_ID) {
        Ok(())
    } else {
        Err(format!("{id} is no skin's id"))
    }
}

/// The picture `file` of the imported package `id` a page asks a host for: what the host then reads from the package's
/// folder and checks ([`served`]).
///
/// # Errors
/// No such package imported, or no such picture of it.
pub fn served_picture<'l>(installed: &'l [Listed], id: &str, file: &str) -> Result<&'l PictureFile, String> {
    let l = installed
        .iter()
        .find(|l| l.id() == id)
        .ok_or_else(|| format!("no imported skin {id}"))?;
    l.picture(file)
        .ok_or_else(|| format!("{file} is not the skin {id}'s picture"))
}

/// Whether the bytes a host read for the picture `p` of the imported package `id` are that picture: its size and
/// SHA-256 as when the host listed the package.
///
/// # Errors
/// Why not.
pub fn served(id: &str, p: &PictureFile, bytes: &[u8]) -> Result<(), String> {
    let sha = ngfxe_digest::sha256_hex(bytes).to_string();
    if p.bytes != bytes.len() as u64 || p.sha256 != sha {
        return Err(format!("{} is not the picture the skin {id} was listed with", p.file));
    }
    Ok(())
}

/// A built-in package as a host lists it: its manifest compiled in and its pictures as they were built.
fn listed_builtin(b: &Builtin) -> Option<Listed> {
    Some(Listed {
        package: Package::parse(b.manifest).ok()?,
        pictures: b
            .pictures
            .iter()
            .map(|p| PictureFile {
                file: p.file.to_owned(),
                sha256: p.sha256.to_owned(),
                bytes: p.bytes,
                size: p.size,
            })
            .collect(),
    })
}

/// The built-in packages, in their ids' order (each read and checked when built).
#[must_use]
pub fn builtin() -> Vec<Listed> {
    BUILTIN.iter().filter_map(listed_builtin).collect()
}

/// The built-in package `id`, if there is one.
#[must_use]
pub fn builtin_one(id: &str) -> Option<Listed> {
    BUILTIN.iter().find(|b| b.id == id).and_then(listed_builtin)
}

/// The built-in Generic skin: the phone drawn from its face, offered to every phone, with no package. Its colours are
/// the frontend's tokens. It lists no views: the Generic presenter draws from the face, the same on every frontend.
#[must_use]
pub fn generic() -> Skin {
    Skin {
        package: String::new(),
        id: v5::GENERIC.to_owned(),
        kind: SkinKind::Generic,
        package_title: "a drawn phone".to_owned(),
        ..Skin::default()
    }
}

/// A board's face as the skins see it ([`Device::face`]): its keys with their functions in the skins' words
/// ([`KeyFunction::word`]), its screen as the display `main`, its other displays, its lights and their groups, its
/// fitted accessories' drawn lights and the parts it can wear, its poses. (`xtask`'s `skins check` reads a face by the
/// same calls without linking this crate, whose build script refuses a bad built-in package; otherwise a broken package
/// would stop the build of the check that reports it.)
#[must_use]
pub fn device_of(f: &BoardFace) -> Device {
    let device = Device::face(
        f.id,
        f.product,
        f.keys
            .iter()
            .zip(&f.functions)
            .map(|(k, fs)| (*k, fs.iter().copied().map(KeyFunction::word).collect())),
        f.lcd,
        // the board's lights and their groups: the display's and the keypad's on a board of today
        f.lights.iter().map(|l| (l.id, l.group)),
        // and the lights its fitted accessories show that the machine never drives, each its part's
        f.drawn_lights.iter().map(|l| (l.id, l.group, l.part)),
        // the parts it can wear: the accessories its functional cover's contacts take
        f.parts(),
    )
    .with_displays(f.displays.iter().skip(1).map(|d| (d.id, d.size)))
    .with_poses(f.poses.iter().map(|p| (p.id, &p.displays[..], &p.keys[..])));
    // a monochrome module's cells are taller than wide; a colour panel's pixels are square
    match f.glass {
        Some(glass) => device.with_cell(glass.pitch_um),
        None => device,
    }
}

/// The face's displays of a device: each its id and visible size, the main one first, which `glass` is of. Whether a
/// person touches one is the board's to say, not a device's.
#[must_use]
pub fn displays_of(device: &Device, glass: Option<FaceGlass>) -> Vec<FaceDisplay> {
    device
        .displays
        .iter()
        .enumerate()
        .map(|(i, d)| FaceDisplay {
            id: d.id.clone(),
            w: d.size[0],
            h: d.size[1],
            touch: false,
            commands: None,
            glass: glass.filter(|_| i == 0),
        })
        .collect()
}

/// A number of the face's chord rings, kept to a thousandth of a pixel (the path data's own places).
fn milli(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

/// An outline as the face carries it ([`SkinOutline`]): the path data the crate draws, and its chord ring.
#[must_use]
pub fn outline(o: &Ring) -> SkinOutline {
    SkinOutline {
        d: o.d(),
        chords: o.chords().into_iter().map(|p| [milli(p[0]), milli(p[1])]).collect(),
    }
}

fn side(s: Side) -> SkinSide {
    match s {
        Side::Front => SkinSide::Front,
        Side::Back => SkinSide::Back,
        Side::Left => SkinSide::Left,
        Side::Right => SkinSide::Right,
        Side::Top => SkinSide::Top,
        Side::Bottom => SkinSide::Bottom,
        Side::Angle => SkinSide::Angle,
        Side::Keyboard => SkinSide::Keyboard,
    }
}

/// A picture's format as a page loads it, by its file's name; `None` for a file no page loads as a picture.
fn format(file: &str) -> Option<SkinFormat> {
    if v5::is_svg_name(file) {
        return Some(SkinFormat::Svg);
    }
    match v5::format_of(file)? {
        ngfxe_skin::Format::Jpeg => Some(SkinFormat::Jpeg),
        ngfxe_skin::Format::Png => Some(SkinFormat::Png),
        ngfxe_skin::Format::Webp => Some(SkinFormat::Webp),
        ngfxe_skin::Format::Tiff => None,
    }
}

/// A view's button word: its side's (`Front`), with its poses where it names any (`Front, open`).
fn title_of(v: &View) -> String {
    if v.poses.is_empty() {
        v.side.title().to_owned()
    } else {
        format!("{}, {}", v.side.title(), v.poses.join(" and "))
    }
}

/// A view as the face carries it, each placement by its index in the device's lists (a placement of a name the device
/// lacks is dropped; the fit refuses such a look); `None` for a picture the listing lacks (the check refuses one).
fn view_of(l: &Listed, v: &View, device: &Device) -> Option<SkinView> {
    let p = l.picture(&v.picture.file)?;
    let pose = |id: &str| device.poses.iter().position(|x| x.id == id);
    let key = |name: &str| device.keys.iter().position(|d| d.name == name);
    Some(SkinView {
        id: v.name(),
        side: side(v.side),
        poses: v.poses.iter().filter_map(|x| pose(x)).collect(),
        title: title_of(v),
        credit: v.picture.rights.credit.clone(),
        file: p.file.clone(),
        sha256: p.sha256.clone(),
        bytes: p.bytes,
        format: format(&p.file)?,
        size: p.size,
        frame: v.frame,
        // picture pixels per millimetre, written in hundredths
        scale: v.scale.map(|s| f64::from(s) / 100.0),
        screens: v
            .screens
            .iter()
            .filter_map(|x| {
                Some(SkinScreen {
                    display: device.displays.iter().position(|d| d.id == x.display)?,
                    rect: x.rect,
                    rotate: x.rotate,
                })
            })
            .collect(),
        keys: v
            .keys
            .iter()
            .filter_map(|k| {
                Some(SkinKey {
                    key: key(&k.key)?,
                    outline: outline(&k.outline),
                })
            })
            .collect(),
        moves: v
            .moves
            .iter()
            .filter_map(|x| {
                Some(SkinMove {
                    to: pose(&x.to)?,
                    outline: outline(&x.outline),
                })
            })
            .collect(),
        // the device's lights: each of a light or a group the device has
        lights: v
            .lights
            .iter()
            .filter(|x| device.lights.iter().any(|d| d.id == x.light))
            .map(|x| SkinLight {
                light: x.light.clone(),
                outline: outline(&x.outline),
                glow: x.glow,
                lit: x.lit.as_ref().and_then(|p| {
                    let p = l.picture(&p.file)?;
                    Some(SkinPicture {
                        file: p.file.clone(),
                        sha256: p.sha256.clone(),
                        format: format(&p.file)?,
                    })
                }),
            })
            .collect(),
        // the caps of several keys: each whose keys the device has, all placed in the view
        caps: v
            .caps
            .iter()
            .filter_map(|c| {
                let keys = c
                    .keys
                    .iter()
                    .map(|n| key(n).filter(|_| v.key(n).is_some()))
                    .collect::<Option<Vec<usize>>>()?;
                Some(SkinCap {
                    keys,
                    outline: outline(&c.outline),
                    hole: c.hole.as_ref().map(outline),
                })
            })
            .collect(),
        shade: shaded(v),
    })
}

/// The windows over which a view's picture lays the frame's shade, as its cutout lays it (`ngfxe_skin::cutout`): each
/// screen's box and the holes its middle lies in; none where the cutout gives no shade.
fn shaded(v: &View) -> Vec<SkinOutline> {
    let Some(cut) = v.picture.cutout.as_ref().filter(|c| !c.shade.is_empty()) else {
        return Vec::new();
    };
    let mut holes = vec![false; cut.holes.len()];
    let mut boxes = Vec::new();
    for s in &v.screens {
        let [x, y, w, h] = s.rect.map(i32::from);
        let (mx, my) = (f64::from(2 * x + w) / 2.0, f64::from(2 * y + h) / 2.0);
        for (i, hole) in cut.holes.iter().enumerate() {
            holes[i] |= hole.contains(mx, my);
        }
        let corners = [[x, y], [x + w, y], [x + w, y + h], [x, y + h]];
        boxes.push(outline(&Ring::new(
            corners.map(|p| Point::Corner(p.map(|c| 100 * c))).to_vec(),
        )));
    }
    let round = cut.holes.iter().zip(holes).filter(|(_, round)| *round);
    boxes.into_iter().chain(round.map(|(hole, _)| outline(hole))).collect()
}

/// A look of a package as the face carries it: its package and id, kind, names, and its views (each placement by index
/// in the device's lists) or colours; `None` for a look the app cannot draw (a 3D model), or a picture look with a view
/// whose picture the listing lacks (the check refuses one).
#[must_use]
pub fn skin_of(l: &Listed, look: &Look, device: &Device, installed: bool) -> Option<Skin> {
    let mut w = Skin {
        package: l.package.id.clone(),
        id: look.id.clone(),
        installed,
        title: look.title.clone(),
        package_title: l.package.title.clone(),
        swatch: look.swatch.map(|c| c.0),
        ..Skin::default()
    };
    match &look.kind {
        Kind::Generic { colours } => {
            w.kind = SkinKind::Generic;
            w.colours = Colours::given(colours)
                .into_iter()
                .map(|(name, c)| SkinColour {
                    name: name.to_owned(),
                    rgb: c.0,
                })
                .collect();
        }
        Kind::Picture { views, .. } => {
            w.kind = SkinKind::Picture;
            w.views = views.iter().map(|v| view_of(l, v, device)).collect::<Option<_>>()?;
        }
        Kind::Model { .. } => return None,
    }
    Some(w)
}

/// Whether a look is of the kind the face lists in its turn: a picture look, or a generic one.
fn of_kind(look: &Look, picture: bool) -> bool {
    match look.kind {
        Kind::Picture { .. } => picture,
        Kind::Generic { .. } => !picture,
        Kind::Model { .. } => false,
    }
}

/// Every look of `built_in` and `installed` offered for `device`, in the face's order, always
/// including the built-in Generic phone; each list in its own order (built-in ids in the build script's order; imported
/// ones as their host lists them, by id) and each package's looks in theirs. An imported package with an id no imported
/// package may take is left out ([`hidden`] reports it).
#[must_use]
pub fn fitting(device: &Device, built_in: &[Listed], installed: &[Listed]) -> Vec<Skin> {
    let default = ngfxe_catalogue::CATALOGUE.default_skin(&device.id);
    let installed: Vec<&Listed> = installed.iter().filter(|l| !reserved(l.id())).collect();
    let offered = |l: &Listed, picture: bool, mine: bool| -> Vec<Skin> {
        l.package
            .fit(device)
            .iter()
            .zip(&l.package.looks)
            .filter(|(f, look)| f.offered && of_kind(look, picture))
            .filter_map(|(_, look)| skin_of(l, look, device, mine))
            .collect()
    };
    let is_default = |l: &Listed| default.is_some_and(|d| d == l.id() || d.split('/').next() == Some(l.id()));
    let mut out: Vec<Skin> = Vec::new();
    for picture in [true, false] {
        if !picture {
            out.push(generic());
        }
        // the board's default first, the rest in their order (no sort: its code would weigh in the web module)
        let (first, rest): (Vec<&Listed>, Vec<&Listed>) = built_in.iter().partition(|l| picture && is_default(l));
        for l in first.into_iter().chain(rest) {
            let mut skins = offered(l, picture, false);
            // the product's default look first within its package, when the default names one (`rh-37/blue`)
            if let Some(i) = default.and_then(|d| skins.iter().position(|s| s.reference() == d)) {
                skins[..=i].rotate_right(1);
            }
            out.extend(skins);
        }
        for l in &installed {
            out.extend(offered(l, picture, true));
        }
    }
    out
}

/// A face's skins listed again with the packages a host installed (the built-in ones and those, fitted to its board).
#[inline(never)]
pub fn with_installed(face: &mut Face, board_id: &str, installed: &[Listed]) {
    if let Ok(f) = crate::face::catalogue_face(board_id) {
        face.skins = fitting(&device_of(&f), &builtin(), installed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::face::{catalogue_face, face_of};
    use ngfxe_catalogue::card::board_card;

    fn device(board: &str) -> Device {
        device_of(&catalogue_face(board).unwrap())
    }

    /// A skin's front view in the pose of index `pose` (0: also a phone of one pose): its first of side `front` there.
    fn front(s: &Skin, pose: usize) -> Option<&SkinView> {
        s.views
            .iter()
            .find(|v| v.side == SkinSide::Front && (v.poses.is_empty() || v.poses.contains(&pose)))
    }

    /// Where a view draws the display of index `display`.
    fn screen(v: &SkinView, display: usize) -> Option<&SkinScreen> {
        v.screens.iter().find(|s| s.display == display)
    }

    /// Every registered board shows its product's default picture look first and the Generic phone among its looks; a
    /// board whose product names no default skin (a phone without a skin package yet) shows the Generic phone first.
    #[test]
    fn every_registered_board_has_its_default_photo_first_and_the_generic_phone() {
        let built_in = builtin();
        assert_eq!(built_in.len(), BUILTIN.len(), "every built-in manifest reads");
        assert!(
            built_in.iter().all(|l| l.package.looks.iter().all(|s| !s.is_generic())),
            "the Generic phone is built in, no package's"
        );
        for b in ngfxe_catalogue::CATALOGUE.boards() {
            let skins = fitting(&device(b.id), &built_in, &[]);
            let Some(default) = ngfxe_catalogue::CATALOGUE.default_skin(b.id) else {
                assert_eq!(skins.first(), Some(&generic()), "{}: the Generic phone first", b.id);
                continue;
            };
            assert_eq!(skins.first().map(Skin::reference).as_deref(), Some(default), "{}", b.id);
            assert_eq!(skins[0].kind, SkinKind::Picture);
            // the built-in Generic skin, after the photos
            let generic_at = skins.iter().position(|s| *s == generic()).expect("the Generic phone");
            assert!(
                skins[..generic_at].iter().all(|s| s.kind == SkinKind::Picture),
                "{}",
                b.id
            );
            assert_eq!(skins[generic_at].reference(), "generic");
            let package = default.split('/').next().unwrap();
            let l = built_in.iter().find(|l| l.id() == package).unwrap();
            let face = face_of(&board_card(b.id).unwrap(), None, "synthetic");
            assert_eq!(face.skins, skins, "{}: the face lists them", b.id);
            // its card has a small copy of the look's front view, and shows the phone in its first pose
            assert_eq!(
                front(&skins[0], 0).map(|v| v.id.clone()),
                l.package.looks[0].front().map(|v| v.name().to_string()),
                "{}: the picture of its first pose stands for the phone",
                b.id
            );
            for pose in 0..face.poses.len().max(1) {
                let front = front(&skins[0], pose).expect("a front view in each pose");
                let outlined = l.package.looks[0]
                    .views()
                    .iter()
                    .find(|v| v.name() == front.id)
                    .expect("the package's view");
                assert_eq!(
                    front.keys.len(),
                    outlined.keys.len(),
                    "{}: every outline's key on the board",
                    b.id
                );
                assert!(!front.credit.is_empty(), "{}: the photo credited", b.id);
                // the main display, or the ones the pose shows
                let shown = face.poses.get(pose).map_or(&[0][..], |p| &p.displays[..]);
                for &display in shown {
                    assert_eq!(
                        screen(front, display).map(|s| s.rotate),
                        Some(0),
                        "{}: display {display} placed",
                        b.id
                    );
                }
                if let Some(p) = face.poses.get(pose) {
                    assert!(
                        front.keys.iter().all(|k| p.keys.contains(&k.key)),
                        "{}: a key out of reach",
                        b.id
                    );
                }
            }
            // a phone of one pose has one display, the screen
            if face.poses.is_empty() {
                assert_eq!(
                    face.displays,
                    [FaceDisplay {
                        id: "main".into(),
                        w: face.lcd_w,
                        h: face.lcd_h,
                        touch: false,
                        commands: None,
                        glass: face.displays[0].glass,
                    }],
                    "{}: one display, the screen",
                    b.id
                );
            }
        }
    }

    /// A phone with no skin package (its product names no default skin, and no built-in package names its board) shows
    /// the Generic phone first: a reference board's face on a board of its own.
    #[test]
    fn a_phone_without_a_skin_of_its_own_shows_the_generic_phone() {
        let of_record = ngfxe_catalogue::CATALOGUE.reference().boards().last().unwrap();
        let face = catalogue_face(of_record.id).unwrap();
        let added = BoardFace {
            id: "xx4jx-1040",
            product: "XX-4JX",
            ..face.clone()
        };
        assert_eq!(ngfxe_catalogue::CATALOGUE.default_skin(added.id), None);
        let skins = fitting(&device_of(&added), &builtin(), &[]);
        assert_eq!(skins.first(), Some(&generic()), "{skins:?}");
        assert!(
            skins.iter().all(|s| s.kind != SkinKind::Picture),
            "no photo names its board"
        );
    }

    /// The built-in looks as the four reference boards' faces carry them, pinned by their SHA-256 (the JSON the web
    /// page receives, boards in fixed order, so a phone added moves no pin). An edit of a built-in package moves this
    /// hash, and its commit says what moved. The 7250i's package is on no reference board and moves no pin.
    #[test]
    fn the_built_in_skins_are_pinned() {
        let mut all = Vec::new();
        for b in ngfxe_catalogue::CATALOGUE.reference().boards() {
            all.push(fitting(&device(b.id), &builtin(), &[]));
        }
        let json = serde_json::to_string(&all).unwrap();
        assert_eq!(
            ngfxe_digest::sha256_hex(json.as_bytes()).to_string(),
            PINNED,
            "the built-in skins moved"
        );
    }

    /// [`the_built_in_skins_are_pinned`]'s hash.
    const PINNED: &str = "52437fa46e4ed46f2520d21288eeb11b8108f786be9d8e9fe5a4ba570e41ae48";

    /// The face the windows show is the catalogue's (the one face `ngfxe skin check` and `xtask skins check` fit a
    /// package to): the screen of the catalogue's face of the board, its keypad's keys in order and their kinds (the
    /// plugs: the charger, a headset, a USB cable, the SIM out). That the card is the machine's, and the plugs the ones the
    /// session's scripts press, is tested elsewhere (`tests/tests/app_shell_card.rs`: the shell links no machine).
    #[test]
    fn the_catalogues_board_face_is_the_nodes() {
        for b in ngfxe_catalogue::CATALOGUE.boards() {
            let facts = board_card(b.id).unwrap();
            let f = ngfxe_catalogue::face::board_face(&ngfxe_catalogue::CATALOGUE, b).expect("a face");
            assert_eq!(
                f.product,
                ngfxe_catalogue::CATALOGUE.product_of(b.id).map_or("", |p| p.designator),
                "{}",
                b.id
            );
            let face = face_of(&facts, None, "");
            let names: Vec<&str> = face.names.iter().map(String::as_str).collect();
            assert_eq!(names, f.keys, "{}", b.id);
            assert_eq!([face.lcd_w, face.lcd_h], f.lcd, "{}", b.id);
            let window: Vec<bool> = face
                .kinds
                .iter()
                .map(|k| *k == ngfxe_app_model::input::KeyKind::Plug)
                .collect();
            assert_eq!(window, f.plugs, "{}", b.id);
            // what each key is for, as the protocol carries it: the phone's power button, headset button and plugs find
            // the keys the board gives those functions (on these boards, the keys so named, but the 1600's power button,
            // its End key). Every board has its power button, and each board supplies the accessory keys it wires.
            use ngfxe_app_proto::face::KeyFunction;
            assert_eq!(face.functions.len(), face.names.len(), "{}", b.id);
            let pad = ngfxe_catalogue::face::keypad(b).expect("a keypad");
            let power = pad
                .keys
                .iter()
                .find(|k| k.functions.contains(&ngfxe_catalogue::face::KeyFunction::Power))
                .map_or("power", |k| k.name);
            let mut functions = 0;
            for (function, name) in [
                (KeyFunction::Power, power),
                (KeyFunction::Hook, "hook"),
                (KeyFunction::Charger, "charger"),
                (KeyFunction::Headset, "headset"),
                (KeyFunction::UsbCable, "usb"),
                (KeyFunction::SimOut, "simout"),
            ] {
                assert_eq!(face.key_with(function), face.key(name), "{}: {name}", b.id);
                let given = pad.keys.iter().any(|k| k.name == name && !k.functions.is_empty());
                assert_eq!(face.key_with(function).is_some(), given, "{}: {name}", b.id);
                functions += usize::from(given);
            }
            assert!(face.key_with(KeyFunction::Power).is_some(), "{}", b.id);
            assert_eq!(
                face.functions.iter().filter(|f| !f.is_empty()).count(),
                functions,
                "{}",
                b.id
            );
            // the keymat's keys, the board's keypad as the catalogue lists it (every key with no function): 22 on the
            // boards with the 22-key matrix, the 3220's 21 (without the volume keys, with `select`)
            let keymat = pad.keys.iter().filter(|k| k.functions.is_empty()).count();
            assert_eq!(face.key_count(), keymat, "{}", b.id);
            // the skins' device: the same keys, each function in the manifest's words
            let d = device_of(&f);
            assert_eq!(d.keys.len(), face.names.len(), "{}", b.id);
            let power = d.keys.iter().position(|k| k.functions == ["power"]);
            assert_eq!(power, face.key_with(KeyFunction::Power), "{}", b.id);
            let sim = d.keys.iter().position(|k| k.functions == ["sim_out"]);
            assert_eq!(sim, face.key_with(KeyFunction::SimOut), "{}", b.id);
            // the lights the accessories a phone of the board can be made with show and the machine never drives, and
            // the parts they make it wear (the 3220's Fun Shell): the face carries the catalogue's; the device can wear
            // each part and has each light as its part's
            let drawn: Vec<&str> = face.drawn_lights.iter().map(|l| l.id.as_str()).collect();
            let catalogue: Vec<&str> = f.drawn_lights.iter().map(|l| l.id).collect();
            assert_eq!(drawn, catalogue, "{}", b.id);
            let parts: Vec<&str> = d.parts.iter().map(|p| p.id.as_str()).collect();
            assert_eq!(parts, f.parts().collect::<Vec<_>>(), "{}", b.id);
            for l in &f.drawn_lights {
                assert!(
                    d.lights
                        .iter()
                        .any(|x| x.id == l.id && x.part.as_deref() == Some(l.part)),
                    "{}: {}",
                    b.id,
                    l.id
                );
            }
        }
    }

    /// A package of one generic look fitting `fits`, as its manifest's text.
    fn drawn(id: &str, fits: &str) -> String {
        format!(
            "{{\"schema\": \"ngfxe.skin/5\", \"id\": \"{id}\", \"title\": \"t\", \"version\": 1, \"author\": \
             \"a\", \"fits\": [{fits}], \"looks\": [{{\"kind\": \"generic\", \"id\": \"plain\", \"title\": \
             \"Plain\", \"colours\": {{\"key\": \"#010203\"}}}}]}}"
        )
    }

    /// The files of a package of a manifest alone, as a host reads its folder.
    fn files(text: &str) -> Vec<(String, Vec<u8>)> {
        vec![(v5::MANIFEST.to_owned(), text.as_bytes().to_vec())]
    }

    fn listed(text: &str) -> Listed {
        let (f, _) = Folder::from_files(files(text)).unwrap();
        Listed::of(&f)
    }

    #[test]
    fn installed_packages_join_after_the_built_in_ones_when_they_fit() {
        let board = ngfxe_catalogue::CATALOGUE.boards().next().unwrap().id;
        let mine = listed(&drawn("my-drawn", "\"*\""));
        let other = listed(&drawn("other-phone", "\"XX-99\""));
        let clash = listed(&drawn(BUILTIN[0].id, "\"*\""));
        let installed = Installed {
            packages: vec![other, mine, clash],
            unusable: Vec::new(),
        };
        let skins = fitting(&device(board), &builtin(), &installed.packages);
        let ids: Vec<(&str, bool)> = skins.iter().map(|s| (s.package.as_str(), s.installed)).collect();
        assert_eq!(ids.last(), Some(&("my-drawn", true)), "{ids:?}");
        assert!(
            !ids.contains(&("other-phone", true)),
            "a package for another phone is not offered"
        );
        assert!(
            !ids.contains(&(BUILTIN[0].id, true)),
            "a built-in package's id is reserved"
        );
        assert_eq!(
            skins.iter().filter(|s| **s == generic()).count(),
            1,
            "the Generic phone is the built-in one"
        );
        assert_eq!(
            skins
                .last()
                .and_then(|s| s.colours.iter().find(|c| c.name == "key"))
                .map(|c| c.rgb),
            Some([1, 2, 3])
        );
        // the hidden ones are said, with the way out
        let said = hidden(&installed);
        assert_eq!(said.len(), 1, "{said:?}");
        assert!(
            said[0].contains(&format!("{} is hidden", BUILTIN[0].id)) && said[0].contains("ngfxe skin unpack"),
            "{said:?}"
        );
        assert!(reserved("generic") && !reserved("my-drawn"));
    }

    /// A look the app cannot draw, a 3D model, is never offered; the package's other looks are.
    #[test]
    fn a_model_look_is_skipped_and_the_others_offered() {
        let board = ngfxe_catalogue::CATALOGUE.boards().next().unwrap().id;
        let text = drawn("my-two", "\"*\"").replace(
            "\"looks\": [",
            "\"looks\": [{\"kind\": \"model\", \"id\": \"solid\", \"title\": \"Solid\", \"model\": \
             {\"file\": \"phone.glb\", \"credit\": \"a\", \"licence\": \"CC0-1.0\", \"sources\": [{\"url\": \
             \"https://example.org/phone.glb\"}]}}, ",
        );
        let p = Package::parse(&text).unwrap();
        let l = Listed {
            package: p,
            pictures: Vec::new(),
        };
        let skins = fitting(&device(board), &[], &[l]);
        let mine: Vec<&str> = skins.iter().filter(|s| s.installed).map(|s| s.id.as_str()).collect();
        assert_eq!(mine, ["plain"]);
    }

    /// The ids `rh-20-front` and `rm-37-front` belong to no built-in package: no saved choice names a skin by them, and
    /// an imported package may take one.
    #[test]
    fn the_ids_before_the_release_are_no_ones() {
        let before = [
            "rh-20-front", // not-a-model-name: a skin package's id before the release
            "rm-37-front", // not-a-model-name: a skin package's id before the release
            "drawn",
        ];
        for id in before {
            assert!(!reserved(id), "{id}");
        }
        assert!(reserved(v5::GENERIC) && BUILTIN.iter().all(|b| reserved(b.id)));
    }

    #[test]
    fn an_installed_package_is_listed_admitted_removed_and_served_by_both_hosts_rules() {
        // listed only from the folder its id names, and only when it reads and checks
        assert_eq!(
            installed("my-drawn", files(&drawn("my-drawn", "\"*\""))).map(|l| l.package.id),
            Ok("my-drawn".to_owned())
        );
        assert!(
            installed("another", files(&drawn("my-drawn", "\"*\"")))
                .unwrap_err()
                .contains("is not its folder's name")
        );
        assert!(installed("my-drawn", files("{")).is_err());
        // a package of the format before is listed as one the app cannot use, with why
        let older = Installed::of(vec![(
            "old".to_owned(),
            files("{\"schema\": \"ngfxe.skin/4\", \"id\": \"old\"}"),
        )]);
        assert_eq!(older.packages.len(), 0);
        assert_eq!(older.unusable.len(), 1);
        assert!(
            older.unusable[0].why.contains("made for an older ngfxe"),
            "{:?}",
            older.unusable
        );
        assert!(older.has("old") && older.ids() == ["old"]);
        // admitted unless it is invalid or takes a reserved id
        let folder = |t: String| Folder::from_files(files(&t)).unwrap().0;
        assert_eq!(admit(&folder(drawn("my-drawn", "\"*\""))), Ok(()));
        assert_eq!(
            admit(&folder(drawn(BUILTIN[0].id, "\"*\""))),
            Err(format!(
                "`{}` is a built-in skin's id: give yours another",
                BUILTIN[0].id
            ))
        );
        assert!(
            admit(&folder(
                drawn("my-drawn", "\"*\"").replace("\"version\": 1", "\"version\": 0")
            ))
            .unwrap_err()
            .starts_with("invalid skin: ")
        );
        assert_eq!(removable("my-drawn"), Ok(()));
        assert_eq!(removable("../x"), Err("../x is no skin's id".to_owned()));
        // a picture is served only of a package installed, and only one of its pictures
        let l = listed(&drawn("my-drawn", "\"*\""));
        assert_eq!(
            served_picture(&[], "my-drawn", "a.png"),
            Err("no imported skin my-drawn".to_owned())
        );
        assert_eq!(
            served_picture(std::slice::from_ref(&l), "my-drawn", "a.png"),
            Err("a.png is not the skin my-drawn's picture".to_owned())
        );
        let p = PictureFile {
            file: "a.png".to_owned(),
            sha256: ngfxe_digest::sha256_hex(b"abc").to_string(),
            bytes: 3,
            size: [1, 1],
        };
        assert_eq!(served("my-drawn", &p, b"abc"), Ok(()));
        assert_eq!(
            served("my-drawn", &p, b"xyz"),
            Err("a.png is not the picture the skin my-drawn was listed with".to_owned())
        );
    }

    /// What a page loads of a package is computed from its files: each picture's SHA-256, bytes and pixel size.
    #[test]
    fn a_listed_packages_pictures_are_computed_from_their_files() {
        for l in builtin() {
            assert!(!l.pictures.is_empty(), "{}", l.id());
            for p in &l.pictures {
                assert_eq!(p.sha256.len(), 64, "{}: {}", l.id(), p.file);
                assert!(p.bytes > 0 && p.size[0] > 0 && p.size[1] > 0, "{}: {}", l.id(), p.file);
            }
            for (_, _, pic) in l.package.pictures() {
                assert!(l.picture(&pic.file).is_some(), "{}: {}", l.id(), pic.file);
            }
        }
    }
}
