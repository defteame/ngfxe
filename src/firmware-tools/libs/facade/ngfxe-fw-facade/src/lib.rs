// SPDX-License-Identifier: MPL-2.0

//! The firmware-tools facade: the default registry, the operations on packages, flash files, PM and dies, and the
//! dispatcher.
//!
//! `std`, host-free, and no format's parser: each operation composes the format and domain crates, so a surface
//! (`ngfxe-fw`, the emulator's factory, the studio) calls one function and no format crate depends on another. It
//! reads one thing itself: the plain text the census takes from a package ([`census`]: version files, model names).
//!
//! - [`Session`]: a newtype over [`ngfxe_fw_vfs::Session`] (`Deref` exposes it) with [`registry::default_registry`];
//! - [`registry::default_registry`]: the format crates in a fixed family order; a node no family recognises is
//!   `Unknown`;
//! - [`package`]: a data package's members, found by name through its transport containers, and its variants;
//! - [`census`]: one package walked to its images, each identified, decrypted in memory where a profile serves it and
//!   probed (`ngfxe-fw-census`'s records): the library census's unit of work;
//! - [`phoenix`]: a Phoenix flash file parsed with its bytes;
//! - [`decrypt`]: a Phoenix file's CPU space decrypted and verified (a DCT-4 or TIKU MCU image, a WD2 core's ISA
//!   window): the decrypt chain as one operation;
//! - [`window`]: a PPM or UCP container flattened into the window image `ngfxe run --ppm` lays;
//! - [`pm`]: a `.pm` imported into the flat PMM of an MCU image; the virgin PMM;
//! - [`fm`]: a die's files, and a die held against a UCP's content list;
//! - [`die`]: the laid die, the static die, and a finished die inspected;
//! - [`nor`]: a phone's NOR as read off the chip, its MCU in the stored form, and the flash image made from it;
//! - [`identify`]: what `ngfxe-fw identify` says of a node, one record for every surface;
//! - [`set`]: the files a person gives for a phone, each identified by its content;
//! - [`wd2`]: a WD2 core and its variant laid as Phoenix flashes them, a variant's extension ROM, and where a WD2
//!   core's ROM lies in its flash space (the rule the registry's Symbian formats list it by);
//! - `phone` (feature `studio`): a phone's whole flash image, its stores as views, its files, records and structure, with
//!   what it still holds of deleted files;
//! - `rpc` (feature `studio`): the request dispatcher, where the core's types become the protocol's.
//!
//! The feature `studio` is the firmware studio's alone: the emulator's factory builds phones with this crate, and no app
//! reads a deleted file.
//!
//! Host services are `ngfxe-fw-host`'s (layer `fw-host`, above this crate). The vocabulary (`Error`, `NodeId`,
//! `OpCtx`, `Limits`, …) is `ngfxe-fw-core`'s and is not re-exported.

#![deny(
    clippy::indexing_slicing,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::arithmetic_side_effects
)]
#![cfg_attr(
    target_arch = "wasm32",
    expect(
        clippy::arc_with_non_send_sync,
        reason = "one pointer type on both targets; browser handles are !Send"
    )
)]

use std::ops::Deref;
use std::sync::Arc;

use ngfxe_fw_core::Error;
pub use ngfxe_fw_vfs::{
    Config, ExtractLayout, ExtractOpts, ExtractSink, HostServices, SafePath, SpillExtent, SpillStore,
};

/// A session with the default registry.
#[derive(Debug)]
pub struct Session(ngfxe_fw_vfs::Session);

impl Session {
    /// A session over `host` with [`registry::default_registry`].
    ///
    /// # Errors
    /// As [`registry::default_registry`] and [`ngfxe_fw_vfs::Session::new`].
    pub fn new(cfg: Config, host: HostServices) -> Result<Session, Error> {
        let registry = Arc::new(registry::default_registry()?);
        Ok(Session(ngfxe_fw_vfs::Session::new(cfg, host, registry)?))
    }
}

impl Deref for Session {
    type Target = ngfxe_fw_vfs::Session;

    fn deref(&self) -> &ngfxe_fw_vfs::Session {
        &self.0
    }
}

/// The registry the facade assembles.
pub mod registry {
    use ngfxe_fw_core::Error;
    use ngfxe_fw_vfs::Registry;

    /// The default registry: every enabled family's handlers in a fixed family order (a new format adds its line here).
    /// The Symbian formats read a WD2 core's flash space by its boot memory map ([`crate::wd2::rom_layout`]).
    ///
    /// # Errors
    /// [`Error::InvalidArg`] if two families register one id (a build defect).
    pub fn default_registry() -> Result<Registry, Error> {
        let families = Registry::builder()
            .with(ngfxe_fmt_installer::formats())
            .with_sets(ngfxe_fmt_installer::set_formats())
            .with(ngfxe_fmt_archive::formats())
            .with(ngfxe_fmt_dp::formats())
            .with(ngfxe_fmt_phoenix::formats())
            .with(ngfxe_fmt_ppm::formats())
            .with(ngfxe_fmt_pm::formats())
            .with(ngfxe_fmt_symbian::formats_with(crate::wd2::rom_layout))
            .with(crate::nor::formats());
        #[cfg(feature = "studio")]
        let families = families.with(crate::phone::formats());
        families.build()
    }
}

pub mod census;
mod convert;
pub mod decrypt;
pub mod die;
pub mod fm;
pub mod identify;
pub mod nor;
pub mod package;
pub mod phoenix;
#[cfg(feature = "studio")]
pub mod phone;
pub mod pm;
#[cfg(feature = "studio")]
pub mod rpc;
pub mod set;
pub mod wd2;
pub mod window;

#[cfg(test)]
mod tests {
    use ngfxe_bytes::Memory;
    use ngfxe_fw_core::ctx::DefaultCtx;
    use ngfxe_fw_core::{Error, Outcome};

    use super::{Config, HostServices, Session, decrypt, package, window};

    /// The files beside a member: its folder's, inside an archive, directories left out (a package with no
    /// installation set, its files unpacked).
    #[test]
    fn the_files_beside_a_member_are_its_folder_s() {
        use ngfxe_testkit::synth::zip;
        let entry = |name: &str| zip::Entry {
            name: name.to_owned(),
            data: name.as_bytes().to_vec(),
            method: zip::Method::Stored,
        };
        let archive = zip::build(
            &[
                entry("readme.txt"),
                entry("Products/AB-12/ab1201.000"),
                entry("Products/AB-12/ab_12.ini"),
                entry("Products/AB-12/sub/other.ini"),
                entry("Products/AB-12/0510000.ini"),
            ],
            &[],
        );
        let s = Session::new(Config::default(), HostServices::default()).unwrap();
        let d = DefaultCtx::default();
        let ctx = d.ctx();
        let n = s.open_source(Memory::source(archive), "unpacked.zip", &ctx).unwrap();
        let mut names: Vec<String> = package::beside(&s, n, "AB1201.000", &ctx)
            .unwrap()
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        names.sort();
        assert_eq!(names, ["0510000.ini", "ab1201.000", "ab_12.ini"]);
        let top: Vec<String> = package::beside(&s, n, "readme.txt", &ctx)
            .unwrap()
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        assert_eq!(top, ["readme.txt"], "the archive's top: its one file, not the folder");
        assert_eq!(
            package::top_level(&s, n, &ctx).unwrap(),
            Vec::new(),
            "no installation set"
        );
    }

    /// The formats a walk descends, as each declares: the installers, the archives and the `.dpc` (the families'
    /// transports), and no payload.
    #[test]
    fn the_formats_that_carry_files_are_the_installers_the_archives_and_the_dpc() {
        let s = Session::new(Config::default(), HostServices::default()).unwrap();
        let ids = s.registry().format_ids();
        assert!(ids.len() > 40, "{ids:?}");
        for id in ids {
            let carries = [ngfxe_fmt_installer::ids::FAMILY, ngfxe_fmt_archive::ids::FAMILY].contains(&id.family())
                || id == ngfxe_fmt_dp::ids::DPC;
            assert_eq!(package::transport(&s, id), Some(carries), "{id}");
        }
        // a set format's id is no plain format's: the walks judge its view by the node
        assert_eq!(package::transport(&s, ngfxe_fmt_installer::ids::ISC), None);
    }

    #[test]
    fn the_operations_refuse_what_they_cannot_serve() {
        let s = Session::new(Config::default(), HostServices::default()).unwrap();
        let d = DefaultCtx::default();
        let ctx = d.ctx();
        let n = s.open_source(Memory::source(b"MZ...".to_vec()), "x.exe", &ctx).unwrap();
        assert!(matches!(s.outcome(n, &ctx).unwrap(), Outcome::Unknown { .. }));
        // not a Phoenix container: the parser refuses it, nothing is decrypted
        assert!(decrypt::decrypt(&s, n, &decrypt::DecryptOpts::default(), ctx.limits).is_err());
        assert!(matches!(
            decrypt::decrypt(
                &s,
                ngfxe_fw_core::NodeId(999),
                &decrypt::DecryptOpts::default(),
                ctx.limits
            ),
            Err(Error::InvalidArg { .. })
        ));
        assert!(matches!(
            package::find(&s, n, "nothing.bin", &ctx),
            Err(Error::NotFound)
        ));
        assert_eq!(package::top_level(&s, n, &ctx).unwrap(), Vec::new());
        assert_eq!(package::beside(&s, n, "nothing.bin", &ctx).unwrap(), Vec::new());
        // a window passes through; anything else must flatten to one
        let w = window::window(b"PPM\0rest".to_vec(), ctx.limits).unwrap();
        assert_eq!((w.base, w.records), (None, 0));
        assert!(window::window(b"MZ...".to_vec(), ctx.limits).is_err());
        // a TIKU language pack is its container's, never a bare window
        assert!(window::tiku_window(b"\0MPPrest".to_vec(), ctx.limits).is_err());
    }
}
