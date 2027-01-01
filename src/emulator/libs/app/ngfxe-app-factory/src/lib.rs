// SPDX-License-Identifier: MPL-2.0

//! The factory's answers in the app's protocol for both hosts: a file identified, the variants offered, the factory's
//! table.
//!
//! A person's file (`ngfxe_emu_factory::personal::identify`) becomes a [`FirmwareFile`], the variants a build of the
//! given files offers (`personal::offers`) [`VariantOffer`]s, and the factory's table ([`support`]) the protocol's
//! `Support`. The desktop's core and the browser's factory module (`ngfxe-web-factory`) both call these functions, so a
//! page reads one mapping, checked by the compiler field for field, whichever host made it. The protocol and the
//! factory never reach each other; this app library reaches both.

pub mod support;

use ngfxe_app_proto::support::{
    FileKind, FirmwareFile, FlashMember, MemberKind, OfferKind, OfferLanguage, OfferRow, VariantOffer,
};
use ngfxe_emu_factory::personal;

/// A file given for a build, identified: where the host has it (`path`), its name, its size, and what the factory made
/// of it ([`personal::identify`], or [`personal::identify_files`] for a whole folder): its role, builds, members and
/// kind, and the rows of versions no build registers among its builds ([`personal::unlisted_rows`]).
#[must_use]
pub fn firmware_file(path: String, name: String, size: u64, x: personal::Identified) -> FirmwareFile {
    // the versions no build registers among its builds, each its card's row, as the table is sent
    let unlisted = personal::unlisted_rows(&name, &x)
        .into_iter()
        .map(support::model)
        .collect();
    FirmwareFile {
        path,
        name,
        size,
        what: x.what,
        role: x.role.map(support::role),
        builds: x.builds,
        members: x.members.into_iter().map(member).collect(),
        without_variant: x.without_variant,
        without_software: x.without_software.into_iter().map(|(b, _)| b).collect(),
        loader_of: x.loader_of,
        modem_of: x.modem_of,
        kind: Some(kind(x.kind)),
        unlisted,
    }
}

/// A file's kind, as the protocol spells it.
#[must_use]
pub const fn kind(k: personal::FileKind) -> FileKind {
    use personal::FileKind as K;
    match k {
        K::Installer => FileKind::Installer,
        K::Archive => FileKind::Archive,
        K::ProductFile => FileKind::ProductFile,
        K::FlashFile => FileKind::FlashFile,
        K::Pack => FileKind::Pack,
        K::UpdatePackage => FileKind::UpdatePackage,
        K::FlashImage => FileKind::FlashImage,
        K::Unknown => FileKind::Unknown,
    }
}

/// A member of a package's files given loose, as the protocol spells it.
#[must_use]
pub fn member(m: personal::SetMember) -> FlashMember {
    use personal::MemberKind as K;
    FlashMember {
        kind: match m.kind {
            K::MainImage => MemberKind::MainImage,
            K::EngineCore => MemberKind::EngineCore,
            K::LanguagePack => MemberKind::LanguagePack,
            K::ContentPack => MemberKind::ContentPack,
            K::ContentImage => MemberKind::ContentImage,
            K::Nai => MemberKind::Nai,
            K::ProductType => MemberKind::ProductType,
            K::ProductCode => MemberKind::ProductCode,
            K::PackageFile => MemberKind::PackageFile,
        },
        name: m.name,
        builds: m.builds,
        pack: m.pack,
        reference: m.reference,
    }
}

/// A variant the factory offers ([`personal::offers`]), as the protocol spells it.
#[must_use]
pub fn offer(o: personal::Offer) -> VariantOffer {
    VariantOffer {
        group: o.group().map(str::to_owned),
        codes: o.rows.iter().map(|r| r.code.clone()).collect(),
        groups: o
            .rows
            .into_iter()
            .map(|r| OfferRow {
                code: r.code,
                group: r.group,
            })
            .collect(),
        slug: o.slug,
        code: o.code,
        letter: o.letter,
        languages: o
            .languages
            .into_iter()
            .map(|l| OfferLanguage {
                name: l.name,
                tag: l.tag,
                english: l.english,
                own: l.own,
            })
            .collect(),
        reference: o.reference,
        die: o.die,
        complete: o.complete,
        lacks: o.lacks,
        kind: match o.kind {
            personal::OfferKind::Standard => OfferKind::Standard,
            personal::OfferKind::Country => OfferKind::Country,
            personal::OfferKind::Operator => OfferKind::Operator,
        },
    }
}
