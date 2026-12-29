// SPDX-License-Identifier: MPL-2.0

//! The family's flat caps index (`ngfxe_desc::content`): every registered build's [`ContentCaps`], made from the builds
//! at compile time. Each product's caps are in `src/products/<slug>/content.rs`, as its runs measured them. The
//! network reads a build's form of the operator's settings from them (the session's `handset`); the PC side
//! (`ngfxe-content`) plans installs with them.

use ngfxe_desc::content::ContentCaps;

/// The `k`-th registered build's caps, in the catalogue's order (each product's builds in turn); `None` past the last.
const fn caps_at(k: usize) -> Option<&'static ContentCaps> {
    let mut seen = 0;
    let mut i = 0;
    while i < crate::PRODUCTS.len() {
        let builds = crate::PRODUCTS[i].builds;
        let mut j = 0;
        while j < builds.len() {
            if let Some(c) = builds[j].content {
                if seen == k {
                    return Some(c);
                }
                seen += 1;
            }
            j += 1;
        }
        i += 1;
    }
    None
}

/// How many registered builds of this family carry content caps.
const fn caps_count() -> usize {
    let mut n = 0;
    while caps_at(n).is_some() {
        n += 1;
    }
    n
}

/// Builds the flat caps index at compile time.
const fn caps_index() -> [&'static ContentCaps; caps_count()] {
    let Some(first) = caps_at(0) else {
        panic!("no build of the family carries content caps")
    };
    let mut out = [first; caps_count()];
    let mut k = 1;
    while let Some(c) = caps_at(k) {
        out[k] = c;
        k += 1;
    }
    out
}

/// The index's rows.
static INDEX: [&ContentCaps; caps_count()] = caps_index();

/// Every registered build's caps, in the catalogue's order. The index holds no product, so its reader (the PC module)
/// links none of the catalogue.
pub static CAPS: &[&ContentCaps] = &INDEX;
