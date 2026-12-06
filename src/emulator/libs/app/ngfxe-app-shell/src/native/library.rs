// SPDX-License-Identifier: MPL-2.0

//! The library's images, kept phones and panels over the native file system: the recent images, each die cache's
//! current dies and the kept phones, identified ([`scan`]); the keys their panels and options are listed by
//! ([`Found::keys`]: a die in two places listed once, then the kept phones whose image is not listed); and a key's
//! machine panel ([`Found::panel`]), its rows in fixed order. The listing rule and the panel's rows are both hosts'
//! ([`crate::library`]); this is what the desktop's folders say.

use std::path::Path;

use crate::cards::{RowKey, phone_key};
use crate::library::PanelFacts;
use crate::native::folders::{self, PhoneDir, Roots};
use crate::native::images::{self, PhoneImage};
use ngfxe_app_model::folder::ImageStamp;
use ngfxe_app_model::recent::path_same;
use ngfxe_app_proto::library::Panel;

/// A kept phone as the scan found it: its folder, its record, its die identified.
pub type KeptPhone = (PhoneDir, Option<ImageStamp>, PhoneImage);

/// Everything identified: the recent images, then each cache's current dies; the kept phones.
#[derive(Clone, Debug, Default)]
pub struct Found {
    /// The recent images, then each cache's current dies (a die two places hold, once: the first place's).
    pub images: Vec<PhoneImage>,
    /// The kept phones that have a die.
    pub phones: Vec<KeptPhone>,
}

/// Identifies everything (slow: every image is read; run it off the window's thread): the recent images, the caches'
/// dies, the kept phones' dies.
#[must_use]
pub fn scan(roots: &Roots, recent: &[String]) -> Found {
    let mut images: Vec<PhoneImage> = Vec::new();
    for p in recent {
        images.push(images::identify(Path::new(p)));
    }
    for c in &roots.caches {
        for img in images::scan_cache(c) {
            if !images.iter().any(|i| i.path == img.path) {
                images.push(img);
            }
        }
    }
    let mut phones = Vec::new();
    for (dir, stamp) in folders::kept_phones(roots) {
        if !dir.has_die() {
            continue;
        }
        let mut img = images::identify(&dir.die());
        img.name = dir.slug();
        phones.push((dir, stamp, img));
    }
    Found { images, phones }
}

impl Found {
    /// A row's image: a kept phone's die (`phone:<slug>`), or an image by its path.
    #[must_use]
    pub fn image(&self, key: &str, windows: bool) -> Option<PhoneImage> {
        if let RowKey::Phone(slug) = RowKey::parse(key) {
            return self
                .phones
                .iter()
                .find(|(d, _, _)| d.slug() == slug)
                .map(|(_, _, i)| i.clone());
        }
        self.images
            .iter()
            .find(|i| path_same(&i.path.display().to_string(), key, windows))
            .cloned()
    }

    /// The keys the library's panels and options are listed by beside the phone folders' own: each image by its path (a
    /// die in two places is one phone, listed once, from the first place found: the recent list, then the cache), then
    /// each kept phone whose image is not listed (imported, or its image rebuilt since), by folder. Both hosts' rule
    /// ([`crate::library::listed`], [`crate::library::unlisted`]).
    #[must_use]
    pub fn keys(&self) -> Vec<String> {
        let mut out: Vec<String> = crate::library::listed(&self.images)
            .into_iter()
            .map(|img| img.path.display().to_string())
            .collect();
        out.extend(
            crate::library::unlisted(&self.images, &self.phones, |(dir, _, _)| dir.slug())
                .into_iter()
                .map(|(dir, _, _)| phone_key(&dir.slug())),
        );
        out
    }

    /// A row's machine panel (its rows are both hosts', [`crate::library::panel`], from what is read here), with the
    /// `installed` skins that fit its board in its face; the default for an unlisted key.
    #[must_use]
    pub fn panel(&self, roots: &Roots, key: &str, windows: bool, installed: &[crate::skin::Listed]) -> Panel {
        let Some(img) = self.image(key, windows) else {
            return Panel::default();
        };
        let dir = dir_of(roots, key, &img);
        let kept = img.ok && dir.has_die();
        let own = RowKey::parse(key).is_phone();
        // a kept phone's own row says where its die came from; a folder that records nothing says so
        let stamp = (img.ok && own).then(|| dir.stamp().unwrap_or_default());
        // an image's row: a kept phone made from this path's older content — the image was rebuilt since
        let note = (img.ok && !own && !kept)
            .then(|| {
                let key_path = img.path.display().to_string();
                self.phones
                    .iter()
                    .find(|(d, st, _)| {
                        st.as_ref().is_some_and(|st| {
                            path_same(&st.source, &key_path, windows) && st.sha256 != img.sha256_hex()
                        }) && d.has_die()
                    })
                    .map(|(d, _, _)| {
                        format!(
                            "This image was rebuilt since the phone {} was kept from it: that phone (the older build's \
                             die) is listed as a kept phone; this one starts new.",
                            d.slug()
                        )
                    })
            })
            .flatten();
        crate::library::panel(&PanelFacts {
            img: &img,
            kept,
            place: &dir.path.display().to_string(),
            source: stamp.as_ref(),
            has_folder: img.ok && dir.path.is_dir(),
            installed,
            note,
        })
    }
}

/// A row's phone folder: a kept phone's own, else its image's slug's.
#[must_use]
pub fn dir_of(roots: &Roots, key: &str, img: &PhoneImage) -> PhoneDir {
    match RowKey::parse(key) {
        RowKey::Phone(slug) => PhoneDir::of(roots, slug),
        _ => PhoneDir::of(roots, &img.slug()),
    }
}
