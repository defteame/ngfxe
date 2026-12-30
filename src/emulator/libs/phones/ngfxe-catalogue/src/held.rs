// SPDX-License-Identifier: MPL-2.0

//! The models a build may leave out: those of the families whose products crates are behind a feature, `tiku`, `wd2` or
//! `upp-omap1`, named for a build without them (the browser app's module of the UPP phones is one), so that an image of
//! one says what it is and that it is not in this version, never that it is no flash image. A build with the family
//! knows its models from [`crate::CATALOGUE`] and runs them, and the apps offer them (`docs/architecture/apps.md`) once
//! the family is in their build. Held to the families' own products by the crate's tests (`tests/held.rs`).
//!
//! Beside them, the models of a supported family the apps hold back ([`HELD_FROM_APPS`]): a phone being brought up that
//! has not yet been verified at real time in a browser, at idle, in its menus and in a call, with its internet working.
//! Every build has it: the command line and the gate run it, but the support table leaves it out
//! (`crate::support::table_of`), so Home and the quick guide never offer it, and an image of it is named with the same
//! words.
//!
//! Of the families, those with no phone in a release yet are listed apart ([`UNRELEASED`]).
//!
//! Last, the versions of a modelled phone, registered by no build, that are known not to start here ([`NOT_STARTING`]):
//! the factory makes no image of one and says why.

/// A model a build may leave out: its type designator, its marketing name and its family.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HeldBack {
    /// Its type designator (`RH-12`).
    pub product: &'static str,
    /// Its marketing name (`Nokia 6230`).
    pub model: &'static str,
    /// Its family's name (`tiku`), by which an image of it is told where its identity is not read
    /// ([`held_back_of_family`]).
    pub family: &'static str,
    /// The length of its flash image: its board's NOR dies end to end. It tells the model of an image from its family's
    /// others where the identity is not read.
    pub image_bytes: u64,
}

/// The models of every family in bring-up, in the catalogue's order.
pub static HELD_BACK: &[HeldBack] = &[
    HeldBack {
        product: "RH-12",
        model: "Nokia 6230",
        family: "tiku",
        image_bytes: 16 << 20,
    },
    HeldBack {
        product: "NHL-10",
        model: "Nokia 6600",
        family: "wd2",
        image_bytes: 32 << 20,
    },
    HeldBack {
        product: "RH-51",
        model: "Nokia 7610",
        family: "wd2",
        image_bytes: 40 << 20,
    },
    HeldBack {
        product: "RA-2",
        model: "Nokia 9500 Communicator",
        family: "upp-omap1",
        image_bytes: 4 << 20,
    },
    HeldBack {
        product: "RM-12",
        model: "Nokia 7710",
        family: "upp-omap1",
        image_bytes: 4 << 20,
    },
];

/// The families of [`HELD_BACK`] with no phone in a release yet, by name (none today): the apps offer their models only
/// where the flag `models.next` is on (`docs/reference/flags.md`), as it is on a development site, and no text for
/// people counts them.
/// The commit that releases a family's first phone takes the family off, and gives it the flag of the released ones.
pub static UNRELEASED: &[&str] = &[];

/// The models of a supported family the apps hold back until they are verified at real time, in the catalogue's
/// order. The commit that records a model's verified real-time figures takes it off.
pub static HELD_FROM_APPS: &[HeldBack] = &[];

/// The model of type designator `product` where it is one a build may leave out ([`HELD_BACK`]) or one the apps hold
/// back ([`HELD_FROM_APPS`]).
#[must_use]
pub fn held_back(product: &str) -> Option<HeldBack> {
    HELD_BACK
        .iter()
        .chain(HELD_FROM_APPS)
        .find(|h| h.product == product)
        .copied()
}

/// The model of the family `family` a build may leave out ([`HELD_BACK`]) whose flash image is `bytes` long: what an
/// image of that family is named by where a build without the family cannot read its identity (a WD2 die's is in its
/// ROM drive). `None` where no model's image is as long, or the images of two are.
#[must_use]
pub fn held_back_of_family(family: &str, bytes: u64) -> Option<HeldBack> {
    let mut models = HELD_BACK
        .iter()
        .filter(|h| h.family == family && h.image_bytes == bytes);
    models.next().filter(|_| models.next().is_none()).copied()
}

/// A version no build registers that is known not to start here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NotStarting {
    /// The id its build would have ([`crate::ids::build_id`]).
    pub build: &'static str,
    /// What a person reads in place of its build: that it does not start, and what to use instead.
    pub words: &'static str,
}

/// The versions known not to start here. A row goes once its phone starts.
pub static NOT_STARTING: &[NotStarting] = &[NotStarting {
    build: "nhm7-v0404",
    // its start-up asks the radio chip for its identity, which the chip's model does not give
    words: "Version 04.04 doesn't start in ngfxe yet. Use 06.20 or 06.04.",
}];

/// What a person reads in place of the build `build` where its version is known not to start here ([`NOT_STARTING`]).
#[must_use]
pub fn not_starting(build: &str) -> Option<&'static str> {
    NOT_STARTING.iter().find(|n| n.build == build).map(|n| n.words)
}

/// Whether the apps hold back the model of type designator `product` ([`HELD_FROM_APPS`]).
#[must_use]
pub fn held_from_apps(product: &str) -> bool {
    HELD_FROM_APPS.iter().any(|h| h.product == product)
}
