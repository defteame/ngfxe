// SPDX-License-Identifier: MPL-2.0

//! The DSP implementation as firmware data, per DSP slot path (`ngfxe_catalogue::dsp`): the reference boards' one slot,
//! every build's default (its own DSP code), what the six tested builds were recorded on, the stand-in; and **the
//! seam's other implementors, without a new phone**: the 6230's two slots (`tiku.cdsp`, `tiku.adsp`; registered only
//! under feature `tiku`), the 9500 sketch's `cmt.dsp` and `ape.dsp` resolving by path and by bare agent id where
//! unique, a default per slot, the offer, a slot a build declares `Null` accepted though no core crate runs its DSP's
//! kind, and the rules every product's DSP data keeps.

#![cfg(feature = "upp")] // the registered boards and the core crates the offer names are the upp bundle's

use ngfxe_catalogue::dsp::{self, Slot};
use ngfxe_catalogue::modelled::Union;
use ngfxe_catalogue::{CATALOGUE, Catalogue, FirmwareIdentity, RefusalKind, modelled_with};
use ngfxe_desc::{
    Board, Build, BuildIdentity, BuildKind, BuildStatus, Capabilities, CodeId, DspBody, DspDefaults, DspFacts,
    DspFlash, DspImpl, DspInterface, DspKind, DspProgramHome, DspRole, DspRom, Ev, Fact, Family, FamilyStatus,
    FirmwarePairing, Hwa, ImageIdentity, ImageRole, ImageVersion, Node, Product, SiliconRev, SlotPath,
};
use ngfxe_products_sketches::products::{nhm5, nse1};
use ngfxe_products_tiku::products::rh12;
use ngfxe_products_upp::products::rh20::RH20_0901;
use ngfxe_products_upp_omap1::products::ra2;

#[path = "support/phone.rs"]
mod phone;

/// The `upp` family and the sketches side by side.
static WITH_SKETCHES: Catalogue = Catalogue {
    families: &[&ngfxe_products_upp::FAMILY, &ngfxe_products_sketches::FAMILY],
};

/// What this build's families model: what the offer is asked against.
fn caps() -> Union<'static> {
    CATALOGUE.capabilities()
}

fn leak<T>(v: T) -> &'static T {
    Box::leak(Box::new(v))
}

fn paths(slots: &[Slot]) -> Vec<&str> {
    slots.iter().map(|s| s.path.as_str()).collect()
}

/// A stand-in that knows every program.
fn knows_all(_: &Slot, _: &CodeId) -> bool {
    true
}

// --- the registered boards and builds: a rule over every one, the six tested builds pinned ---------------------------

/// A build's board: its pins', else its pairing's first (a build being brought up has no pins); `None` where its
/// product has no board (a skeleton `cargo xtask new-product` wrote).
fn board_of(product: &Product, build: &Build) -> Option<&'static Board> {
    build
        .pins
        .map(|p| p.board)
        .or_else(|| product.pairing_of(build).and_then(|f| f.boards.first().copied()))
}

/// Every board of a catalogue whose node is a UPP8M has the one slot `upp.dsp`, a Lead3 behind the MDI running one
/// constant window of the NOR; the boards seen, by id.
fn upp_boards_have_the_one_slot(catalogue: &Catalogue) -> Vec<&'static str> {
    let mut seen = Vec::new();
    for b in catalogue.boards() {
        let s = dsp::slots(b);
        if b.step_node.id == "tiku" {
            // the TIKU node's two cores: the cellular DSP and the application DSP
            assert_eq!(paths(&s), ["tiku.cdsp", "tiku.adsp"], "{}", b.id);
            continue;
        }
        if b.step_node.id == "wd2" {
            assert_eq!(paths(&s), ["wd2.dsp"], "{}", b.id);
            assert_eq!(s[0].dsp.role.value(), Some(DspRole::Cellular));
            assert_eq!(s[0].dsp.interface.value(), Some(DspInterface::Mdi));
            assert_eq!(dsp::find(b, &s, "wd2.dsp").map(|x| x.path.as_str()), Ok("wd2.dsp"));
            assert_eq!(dsp::find(b, &s, "dsp").map(|x| x.path.as_str()), Ok("wd2.dsp"));
            continue;
        }
        if b.nodes.len() > 1 {
            // a two-node phone: the modem's and the application engine's
            assert_eq!(paths(&s), ["cmt.dsp", "ape.dsp"], "{}", b.id);
            continue;
        }
        assert_eq!(paths(&s), ["upp.dsp"], "{}", b.id);
        let d = s[0].dsp;
        assert_eq!(d.id, "dsp");
        assert_eq!(d.kind.value(), Some(DspKind::Lead3));
        assert_eq!(d.role.value(), Some(DspRole::Cellular));
        assert_eq!(d.interface.value(), Some(DspInterface::Mdi));
        assert!(
            matches!(
                d.lead3_megacell().and_then(|m| m.flash.value()),
                Some(DspFlash::Window(w)) if w.mcu == 0x0100_0000
            ),
            "{}: a UPP8M's DSP runs one constant window of the NOR",
            b.id
        );
        // by its path, and by its bare agent id: unique on the board
        assert_eq!(dsp::find(b, &s, "upp.dsp").map(|x| x.path.as_str()), Ok("upp.dsp"));
        assert_eq!(dsp::find(b, &s, "dsp").map(|x| x.path.as_str()), Ok("upp.dsp"));
        seen.push(b.id);
    }
    seen
}

#[test]
fn every_registered_board_has_the_one_slot_upp_dsp() {
    let seen = upp_boards_have_the_one_slot(&CATALOGUE);
    // the four reference boards among them, whatever else is registered (add-a-phone case 3: no count pinned)
    let reference: Vec<&str> = CATALOGUE.reference().boards().map(|b| b.id).collect();
    assert_eq!(reference, ["rh20-0901", "rh20-0910", "rh20-0913", "rm37"]);
    assert!(reference.iter().all(|id| seen.contains(id)), "{seen:?}");
}

/// The first 16 digits of each tested build's DSP program identity (the library census's), read when the products
/// crate compiles. The stand-in is measured on these six programs alone, so only their builds may be recorded on it or
/// default to it.
const PROGRAMS: [(&str, &str, u32); 6] = [
    ("rh20-0408", "c15c726b62790972", 589_564),
    ("rh20-0634", "517612079484c6be", 589_564),
    ("rm37-0310", "442fbe0994023db9", 524_028),
    ("rm37-0410", "cd967d7dc0fdbb55", 524_028),
    ("rm37-0420", "1d9196237e2e27a9", 524_028),
    ("rm37-0440", "89a74a2eef9e83d9", 524_028),
];

/// Whether `code` is a program the stand-in is measured on ([`PROGRAMS`]).
fn admitted(code: &CodeId) -> bool {
    let hex = format!("{code}");
    PROGRAMS.iter().any(|(_, c, _)| hex.starts_with(c))
}

/// **The DSP rule over every build of a catalogue** (add-a-phone case 2): a build runs its override, else its pairing's
/// rule; a build defaults to the stand-in, or was recorded on it, only where the stand-in is measured on its program;
/// an unverified build has no record, so its recorded runs take its default; every pairing's rule is the DSP's own
/// code, so a build no product lists (a person's own package of the product) and an image nothing pairs run it; no slot
/// is declared `Null`. A product without a board is passed over. Returns the builds judged.
fn builds_keep_the_dsp_rule(catalogue: &Catalogue) -> Vec<&'static str> {
    let mut judged = Vec::new();
    for (product, build) in catalogue.builds() {
        let pairing = product.pairing_of(build);
        let Some(board) = board_of(product, build) else {
            continue;
        };
        let d = dsp::defaults(board, Some(build), pairing);
        assert_eq!(
            d.len(),
            dsp::slots(board).len(),
            "{}: a default for each slot",
            build.id
        );
        for (slot, default) in d.iter().map(|(s, i)| (s, *i)) {
            let recorded = dsp::recorded_of(slot, Some(build), pairing);
            for (what, i) in [("defaults to", default), ("was recorded on", recorded)] {
                if i == DspImpl::Hle {
                    let code = dsp::program_of(slot, Some(build));
                    assert!(
                        code.as_ref().is_some_and(admitted),
                        "{}: {what} the stand-in, and its program {code:?} is none it is measured on",
                        build.id
                    );
                }
            }
            if build.recorded_dsp().is_none() {
                assert_eq!(recorded, default, "{}: not verified, no record: its default", build.id);
            }
            if build.dsp.is_none() {
                assert_eq!(default, DspImpl::Lle, "{}: no override, the pairing's rule", build.id);
            }
            // a build no product lists (a person's own package of the same product) runs under the pairing's rule
            assert_eq!(dsp::default_of(slot, None, pairing), DspImpl::Lle, "{}", build.id);
            // and an image nothing pairs (no identity, --board), unverified too
            assert_eq!(dsp::default_of(slot, None, None), DspImpl::Lle, "{}", build.id);
        }
        assert!(dsp::declared_null(board, Some(build), pairing).is_empty());
        judged.push(build.id);
    }
    judged
}

/// Every registered build starts on its own DSP code: the six tested builds too, whose goldens and dies were recorded
/// on the stand-in, which their recorded runs name (`--dsp hle`); every later build was recorded on its own DSP code
/// and its runs name nothing.
#[test]
fn every_build_defaults_to_the_dsp_s_own_code_and_the_six_were_recorded_on_the_stand_in() {
    let judged = builds_keep_the_dsp_rule(&CATALOGUE);
    let of_record: Vec<&str> = CATALOGUE.reference().builds().map(|(_, b)| b.id).collect();
    for (product, build) in CATALOGUE.builds() {
        let Some(board) = board_of(product, build) else {
            continue;
        };
        let pairing = product.pairing_of(build);
        assert!(
            build.dsp.is_none(),
            "{}: no build overrides the pairing's rule",
            build.id
        );
        let d = dsp::defaults(board, Some(build), pairing);
        assert!(
            d.iter().all(|(_, i)| *i == DspImpl::Lle),
            "{}: its own DSP code by default",
            build.id
        );
        if matches!(build.status, BuildStatus::Verified { .. }) && !of_record.contains(&build.id) {
            assert_eq!(
                build.recorded_dsp(),
                Some(DspDefaults::All(DspImpl::Lle)),
                "{}: a later build, recorded on its own DSP code",
                build.id
            );
            assert_eq!(dsp::recorded_request(board, Some(build), pairing), None, "{}", build.id);
        }
    }
    // the six tested builds: recorded on the stand-in, which their recorded runs name
    let mut six = Vec::new();
    for (product, build) in CATALOGUE.reference().builds() {
        let board = build.pins.expect("a build of record has pins").board;
        let pairing = product.pairing_of(build);
        let d = dsp::defaults(board, Some(build), pairing);
        assert_eq!(
            (d[0].0.path.as_str(), d[0].1),
            ("upp.dsp", DspImpl::Lle),
            "{}: its own DSP code by default",
            build.id
        );
        assert_eq!(
            build.recorded_dsp(),
            Some(DspDefaults::All(DspImpl::Hle)),
            "{}",
            build.id
        );
        assert_eq!(
            dsp::recorded_of(&d[0].0, Some(build), pairing),
            DspImpl::Hle,
            "{}",
            build.id
        );
        assert_eq!(
            dsp::recorded_request(board, Some(build), pairing).as_deref(),
            Some("hle"),
            "{}",
            build.id
        );
        assert_eq!(
            dsp::recorded_request_of(build.id).as_deref(),
            Some("hle"),
            "{}",
            build.id
        );
        // a die of the build names it too: the one laid without a product file, a variant's
        assert_eq!(
            dsp::recorded_request_of(&format!("{}-bare", build.id)).as_deref(),
            Some("hle")
        );
        six.push(build.id);
    }
    assert_eq!(
        six,
        [
            "rh20-0408",
            "rh20-0634",
            "rm37-0310",
            "rm37-0410",
            "rm37-0420",
            "rm37-0440"
        ]
    );
    assert!(six.iter().all(|id| judged.contains(id)));
}

/// Every build of a catalogue carries its DSP programs where its image holds them: each program in a slot of its
/// board, the UPP8M's from the byte after the boot ROM's branch, with an identity and a length.
fn builds_carry_their_programs(catalogue: &Catalogue) {
    for (product, build) in catalogue.builds() {
        let Some(board) = board_of(product, build) else {
            continue;
        };
        let slots = paths(&dsp::slots(board))
            .into_iter()
            .map(str::to_owned)
            .collect::<Vec<_>>();
        for p in build.dsp_programs {
            assert!(
                slots.iter().any(|s| *s == p.slot.0),
                "{}: {:?} is no slot of {}",
                build.id,
                p.slot,
                board.id
            );
            let place = p.place.value().expect("a place");
            if p.slot.0.starts_with("upp.") {
                assert_eq!(place.flash, 0x104, "{}: the byte after the boot ROM's branch", build.id);
            }
            assert!(place.bytes.is_some(), "{}: a length", build.id);
            assert!(p.code.value().is_some(), "{}: an identity", build.id);
        }
    }
}

#[test]
fn every_reference_build_carries_its_dsp_program_s_place_and_identity() {
    builds_carry_their_programs(&CATALOGUE);
    let got: Vec<(&str, String, u32)> = CATALOGUE
        .reference()
        .builds()
        .map(|(_, b)| {
            assert_eq!(b.dsp_programs.len(), 1, "{}: one DSP, one program", b.id);
            let p = &b.dsp_programs[0];
            assert_eq!(p.slot, SlotPath("upp.dsp"), "{}", b.id);
            let place = p.place.value().expect("a place");
            let code = p.code.value().expect("an identity");
            (b.id, format!("{code}")[..16].to_owned(), place.bytes.expect("a length"))
        })
        .collect();
    let want: Vec<(&str, String, u32)> = PROGRAMS.iter().map(|(b, c, n)| (*b, (*c).to_owned(), *n)).collect();
    assert_eq!(got, want);
}

/// The offer over every build of a catalogue: the DSP's own code first, the stand-in beside it only for a program it
/// knows, none for an image no registered build names. It reads no medium: a UPP8M's Lead3 runs a program its build
/// carries, so nothing the person supplies beside the image (even a medium under a DSP ROM's key) changes it.
fn the_offer_holds(catalogue: &Catalogue) {
    for (product, build) in catalogue.builds() {
        let pairing = product.pairing_of(build);
        let Some(board) = board_of(product, build) else {
            continue;
        };
        let s = dsp::slots(board);
        // TIKU and WD2 run only their own DSP code. A UPP offers the stand-in after its own code.
        let both: &[DspImpl] = if matches!(board.step_node.id, "tiku" | "wd2") {
            &[DspImpl::Lle]
        } else {
            &[DspImpl::Lle, DspImpl::Hle]
        };
        assert_eq!(
            dsp::offered(caps(), &s[0], Some(build), pairing, &knows_all, &[]),
            both,
            "{}",
            build.id
        );
        // one that does not, or a build without a stand-in: the DSP's own code alone
        assert_eq!(
            dsp::offered(caps(), &s[0], Some(build), pairing, &dsp::no_hle, &[]),
            [DspImpl::Lle],
            "{}",
            build.id
        );
        // an image no registered build names has no recorded program: no stand-in is offered, whatever it knows
        assert_eq!(
            dsp::offered(caps(), &s[0], None, pairing, &knows_all, &[]),
            [DspImpl::Lle],
            "{}",
            build.id
        );
        assert_eq!(dsp::program_of(&s[0], None), None);
        for s in dsp::slots(board) {
            assert_eq!(dsp::rom_medium(&s), None, "{}: {}", build.id, s.path);
            for knows in [&knows_all as dsp::HleKnows<'_>, &dsp::no_hle] {
                let alone = dsp::offered(caps(), &s, Some(build), pairing, knows, &[]);
                let with = dsp::offered(caps(), &s, Some(build), pairing, knows, &["upp.nor", "upp.dsp.rom"]);
                assert_eq!(alone, with, "{}: {}", build.id, s.path);
                assert_eq!(alone.first(), Some(&DspImpl::Lle), "{}: {}", build.id, s.path);
            }
        }
    }
}

#[test]
fn the_offer_is_the_dsp_s_own_code_and_the_stand_in_for_a_program_it_knows() {
    the_offer_holds(&CATALOGUE);
}

/// Add-a-phone cases 2 and 3: a phone added (its build **verified**, its DSP default its pairing's rule `Lle` with no
/// override, its program not one the stand-in is measured on) keeps every rule above with no test edited. Its boards
/// have the one slot; its build is judged by the DSP rule and offered only the DSP's own code by a stand-in that admits
/// the six tested programs; the six keep their pins.
#[test]
fn a_phone_added_keeps_the_dsp_rules() {
    let catalogue = &phone::WITH_A_PHONE;
    let seen = upp_boards_have_the_one_slot(catalogue);
    assert!(phone::PRODUCT.boards.iter().all(|b| seen.contains(&b.id)));
    let judged = builds_keep_the_dsp_rule(catalogue);
    assert!(judged.contains(&"xx4jx-v0541"));
    builds_carry_their_programs(catalogue);
    the_offer_holds(catalogue);
    // verified, and the DSP's own code by default: no override, its pairing's rule
    let b = &phone::V0541;
    assert!(matches!(b.status, BuildStatus::Verified { .. }) && b.dsp.is_none());
    let pairing = phone::PRODUCT.pairing_of(b);
    let d = dsp::defaults(&phone::XX4JX_1040, Some(b), pairing);
    assert_eq!(d[0].1, DspImpl::Lle);
    // the stand-in does not know its program: only the DSP's own code is offered
    let knows_the_six = |_: &Slot, c: &CodeId| admitted(c);
    assert!(!admitted(&dsp::program_of(&d[0].0, Some(b)).expect("its program")));
    assert_eq!(
        dsp::offered(caps(), &d[0].0, Some(b), pairing, &knows_the_six, &[]),
        [DspImpl::Lle]
    );
    // and the six tested builds keep theirs beside it
    assert_eq!(
        catalogue.reference().builds().map(|(_, b)| b.id).collect::<Vec<_>>(),
        CATALOGUE.reference().builds().map(|(_, b)| b.id).collect::<Vec<_>>()
    );
}

/// A die whose DSP's program is a ROM on it (DCT-3's shape), on RH-20's board with the one DSP kind a core crate runs,
/// so only the ROM decides; `program` and `rom` as given.
fn a_board_whose_dsp_program_is_a_rom(program: Fact<DspProgramHome>, rom: Fact<DspRom>) -> &'static Board {
    let silicon = RH20_0901.nodes[0].silicon;
    let dsps: &'static [DspFacts] = leak([DspFacts {
        program,
        rom,
        ..silicon.dsps[0]
    }]);
    let die: &'static SiliconRev = leak(SiliconRev {
        id: "syn-upp8m-rom",
        dsps,
        ..*silicon
    });
    let node: &'static Node = leak(Node {
        silicon: die,
        ..*RH20_0901.nodes[0]
    });
    leak(Board {
        id: "syn-rom",
        title: "a synthetic board whose DSP's program is a ROM on its die",
        nodes: leak([node]),
        step_node: node,
        ui_node: node,
        ..RH20_0901
    })
}

#[test]
fn a_slot_whose_program_is_a_rom_offers_its_own_code_only_with_that_rom_among_the_media() {
    let rom6 = || {
        Fact::c(
            DspRom::Program {
                words: Some(80 * 1024),
                generation: "rom6",
            },
            "ngfxe:synthetic",
        )
    };
    let uploaded = || Fact::c(DspProgramHome::UploadedBesideRom, "ngfxe:synthetic");
    for (what, board) in [
        (
            "the ROM is the program, uploaded beside",
            a_board_whose_dsp_program_is_a_rom(uploaded(), rom6()),
        ),
        (
            "the ROM is the program",
            a_board_whose_dsp_program_is_a_rom(Fact::Unknown("not read"), rom6()),
        ),
        (
            "the program is uploaded beside a ROM not read",
            a_board_whose_dsp_program_is_a_rom(uploaded(), Fact::Unknown("not read")),
        ),
    ] {
        let s = dsp::slots(board);
        assert_eq!(dsp::rom_medium(&s[0]).as_deref(), Some("upp.dsp.rom"), "{what}");
        let offered = |media: &[&str]| dsp::offered(caps(), &s[0], None, None, &knows_all, media);
        // the person supplied the image alone, or other media, or a ROM under another slot's or another name's key
        for media in [
            &[][..],
            &["upp.nor"],
            &["mad.dsp.rom"],
            &["upp.dsp.maskrom"],
            &["upp.dsp"],
        ] {
            assert!(offered(media).is_empty(), "{what}: {media:?}");
        }
        // their own ROM, read from their handset
        assert_eq!(offered(&["upp.nor", "upp.dsp.rom"]), [DspImpl::Lle], "{what}");
    }
    // a die's ROM that is a boot ROM, or none, asks for no medium
    for rom in [
        Fact::c(DspRom::Boot { bytes: 0x8000 }, "ngfxe:synthetic"),
        Fact::c(DspRom::None, "ngfxe:synthetic"),
    ] {
        let board = a_board_whose_dsp_program_is_a_rom(Fact::c(DspProgramHome::McuImage, "ngfxe:synthetic"), rom);
        let s = dsp::slots(board);
        assert_eq!(dsp::rom_medium(&s[0]), None);
        assert_eq!(dsp::offered(caps(), &s[0], None, None, &knows_all, &[]), [DspImpl::Lle]);
    }
}

#[test]
fn the_rules_hold_for_the_catalogue_and_for_the_sketches() {
    assert_eq!(dsp::check(&CATALOGUE), Ok(()));
    assert_eq!(dsp::check(&WITH_SKETCHES), Ok(()));
    assert!(
        dsp::null_slots(&CATALOGUE).is_empty(),
        "no registered build holds a DSP in reset"
    );
    assert!(dsp::null_slots(&WITH_SKETCHES).is_empty());
}

// --- the DCT-3 sketches: a DSP beside its mask ROM -----------------------------------

/// The MAD's DSP is one slot, `mad.dsp`, whose program the MCU uploads beside the die's mask ROM: the ROM is a medium
/// the person supplies (`mad.dsp.rom`, each sketch's media slot of that name), and this build offers the slot nothing
/// (no core crate runs the C54x and there is no stand-in at its mailbox), ROM supplied or not.
#[test]
fn the_dct3_sketches_dsp_lives_beside_its_mask_rom() {
    for (b, media) in [
        (&nhm5::NHM5, &nhm5::MEDIA[..]),
        (&nse1::NSE1_UP8R, &nse1::MEDIA_UP8R[..]),
        (&nse1::NSE1_UP8P, &nse1::MEDIA_UP8P[..]),
    ] {
        let s = dsp::slots(b);
        assert_eq!(paths(&s), ["mad.dsp"], "{}", b.id);
        assert_eq!(s[0].dsp.kind.value(), Some(DspKind::C54x));
        assert_eq!(s[0].dsp.role.value(), Some(DspRole::Cellular));
        assert_eq!(s[0].dsp.program.value(), Some(DspProgramHome::UploadedBesideRom));
        // the ROM's medium, by the slot's path: one of the board's media slots, the person's
        let rom = dsp::rom_medium(&s[0]);
        assert_eq!(rom.as_deref(), Some("mad.dsp.rom"), "{}", b.id);
        assert!(
            media
                .iter()
                .any(|m| format!("{}.{}", m.node.id, m.name) == "mad.dsp.rom"),
            "{}",
            b.id
        );
        // nothing runs it in this build: the DSP's own code needs a C54x core and the ROM, the stand-in a model
        for supplied in [&[][..], &["mad.dsp.rom"][..]] {
            assert!(
                dsp::offered(caps(), &s[0], None, None, &knows_all, supplied).is_empty(),
                "{}",
                b.id
            );
        }
        assert_eq!(dsp::default_of(&s[0], None, None), DspImpl::Lle, "{}", b.id);
    }
}

// --- the 6230: one node, two DSPs -----------------------------------------------------------------------------------

#[test]
fn the_6230_s_two_slots_resolve() {
    let b = &rh12::RH12_0660;
    let s = dsp::slots(b);
    assert_eq!(paths(&s), ["tiku.cdsp", "tiku.adsp"], "the C-DSP, then the A-DSP");
    let roles: Vec<Option<DspRole>> = s.iter().map(|x| x.dsp.role.value()).collect();
    assert_eq!(roles, [Some(DspRole::Cellular), Some(DspRole::Application)]);
    for x in &s {
        // both have the MDI's shape (Nokia's "MADI" names the A-DSP's driver; the MADI proper is the UART to an
        // external DSP)
        assert_eq!(x.dsp.interface.value(), Some(DspInterface::Mdi), "{}", x.path);
        assert_eq!(
            x.dsp.accelerators.value(),
            Some(&[Hwa::Dct, Hwa::MotionEstimation][..]),
            "{}: on both DSPs",
            x.path
        );
        // its flash is a region a register selects, not a window of the die
        assert!(
            matches!(
                x.dsp.lead3_megacell().and_then(|m| m.flash.value()),
                Some(DspFlash::Selected(f)) if f.register == "SCR" && f.unit_bytes == 0x20_0000
            ),
            "{}",
            x.path
        );
    }
    // by path, and by the bare agent id: each unique on the board
    for (name, path) in [
        ("tiku.cdsp", "tiku.cdsp"),
        ("tiku.adsp", "tiku.adsp"),
        ("cdsp", "tiku.cdsp"),
        ("adsp", "tiku.adsp"),
    ] {
        assert_eq!(dsp::find(b, &s, name).map(|x| x.path.as_str()), Ok(path), "{name}");
    }
    assert_eq!(
        dsp::find(b, &s, "dsp").map(|x| x.path.clone()),
        Err(String::from(
            "board rh12-0660 has no DSP slot 'dsp': its DSP slots are tiku.cdsp, tiku.adsp"
        ))
    );
    // with no override both run the DSPs' own code, a Lead3 of the phase 2+ kind the product chooses, which a core
    // crate runs; the offer is that and never a stand-in (a TIKU node has none: one composition per family)
    let build = &rh12::V0550;
    for (x, d) in dsp::defaults(b, Some(build), None) {
        assert_eq!(d, DspImpl::Lle, "{}", x.path);
        assert_eq!(
            dsp::offered(caps(), &x, Some(build), None, &knows_all, &[]),
            [DspImpl::Lle],
            "{}",
            x.path
        );
    }
}

#[test]
fn a_tiku_build_carries_each_dsp_program_s_place() {
    let build = &rh12::V0550;
    let got: Vec<(&str, u32, Option<u32>)> = build
        .dsp_programs
        .iter()
        .map(|p| {
            let place = p.place.value().expect("a place");
            (p.slot.0, place.flash, place.bytes)
        })
        .collect();
    // the A-DSP's at the region's base, the C-DSP's 640 KB above
    assert_eq!(
        got,
        [
            ("tiku.adsp", 0x0080_0000, Some(0x000A_0000)),
            ("tiku.cdsp", 0x008A_0000, Some(0x0006_0000)),
        ]
    );
    let s = dsp::slots(&rh12::RH12_0660);
    for x in &s {
        assert!(dsp::program_of(x, Some(build)).is_some(), "{}", x.path);
    }
}

// --- the 9500 sketch: two nodes, a DSP on each ---------------------------------------------------------------------

#[test]
fn the_9500_s_cmt_dsp_and_ape_dsp_resolve() {
    let b = &ra2::RA2_R1;
    let s = dsp::slots(b);
    assert_eq!(paths(&s), ["cmt.dsp", "ape.dsp"]);
    let kinds: Vec<Option<DspKind>> = s.iter().map(|x| x.dsp.kind.value()).collect();
    assert_eq!(kinds, [Some(DspKind::Lead3), Some(DspKind::Lead3Ph3)]);
    let roles: Vec<Option<DspRole>> = s.iter().map(|x| x.dsp.role.value()).collect();
    assert_eq!(roles, [Some(DspRole::Cellular), Some(DspRole::Application)]);
    assert_eq!(dsp::find(b, &s, "cmt.dsp").map(|x| x.node.id), Ok("cmt"));
    assert_eq!(dsp::find(b, &s, "ape.dsp").map(|x| x.node.id), Ok("ape"));
    // a bare agent id only where it is unique on the board
    assert_eq!(
        dsp::find(b, &s, "dsp").map(|x| x.path.clone()),
        Err(String::from(
            "board ra2-r1 has 2 DSP slots named 'dsp' (cmt.dsp, ape.dsp): say which by its path"
        ))
    );
    assert_eq!(
        dsp::find(b, &s, "upp.dsp").map(|x| x.path.clone()),
        Err(String::from(
            "board ra2-r1 has no DSP slot 'upp.dsp': its DSP slots are cmt.dsp, ape.dsp"
        ))
    );
    // with no override both default to the DSPs' own code; a core crate runs the modem's Lead3 (phase 2+), and the
    // application engine's (phase 3) where its family is built in
    let d = dsp::defaults(b, None, None);
    assert_eq!(
        d.iter().map(|(x, i)| (x.path.as_str(), *i)).collect::<Vec<_>>(),
        [("cmt.dsp", DspImpl::Lle), ("ape.dsp", DspImpl::Lle)]
    );
    assert_eq!(dsp::offered(caps(), &s[0], None, None, &knows_all, &[]), [DspImpl::Lle]);
    assert_eq!(dsp::offered(caps(), &s[1], None, None, &knows_all, &[]), ENGINE);
}

/// What the application engine's DSP is offered of itself: its own code, where its family is built in.
const ENGINE: &[DspImpl] = if cfg!(feature = "upp-omap1") {
    &[DspImpl::Lle]
} else {
    &[]
};

/// A build of the 9500 that holds the application engine's DSP in reset: the ARM drives the audio path with no DSP
/// program running.
fn a_9500_build_with_the_ape_s_dsp_null() -> &'static Build {
    leak(Build {
        id: "ra2-v0000",
        kind: BuildKind::Engineering,
        title: "a test's build of the 9500",
        identity: BuildIdentity::Images(leak([ImageVersion::mcu("RA-2", 0, 0)])),
        variants: &[],
        content: None,
        pins: None,
        landmarks: None,
        dsp: Some(DspDefaults::PerSlot(&[(SlotPath("ape.dsp"), DspImpl::Null)])),
        dsp_programs: &[],
        accessory_ids: None,
        status: BuildStatus::Bringup {
            die: None,
            bare_die: None,
            media: &[],
        },
        ev: Ev::c("ngfxe:synthetic"),
    })
}

/// A record per slot (a two-slot board's verified build recorded with the modem on the stand-in, the other on its own
/// code) is named slot by slot where it is not the default, and as one value where every slot's record differs alike;
/// a build with no record (not verified) names nothing.
#[test]
fn a_record_per_slot_is_named_where_it_is_not_the_default() {
    let b = &ra2::RA2_R1;
    let rule = leak(FirmwarePairing {
        images: &[ImageIdentity {
            role: ImageRole::Mcu,
            designator: "RA-2",
        }],
        boards: leak([b]),
        package: None,
        landmarks: None,
        landmarks_path: None,
        absent: &[],
        dsp: DspDefaults::All(DspImpl::Lle),
        ev: Ev::c("ngfxe:synthetic"),
    });
    let verified = |dsp: DspDefaults| -> &'static Build {
        leak(Build {
            status: BuildStatus::Verified {
                die: "0000000000000000000000000000000000000000000000000000000000000000",
                shard: "tests/golden/scenarios/none.json",
                bare_die: None,
                dsp,
            },
            dsp: None,
            ..*a_9500_build_with_the_ape_s_dsp_null()
        })
    };
    let one = verified(DspDefaults::PerSlot(&[(SlotPath("cmt.dsp"), DspImpl::Hle)]));
    assert_eq!(
        dsp::recorded_request(b, Some(one), Some(rule)).as_deref(),
        Some("cmt.dsp=hle")
    );
    let s = dsp::slots(b);
    assert_eq!(dsp::recorded_of(&s[0], Some(one), Some(rule)), DspImpl::Hle);
    assert_eq!(
        dsp::recorded_of(&s[1], Some(one), Some(rule)),
        DspImpl::Lle,
        "a slot the record does not name"
    );
    let both = verified(DspDefaults::All(DspImpl::Null));
    assert_eq!(
        dsp::recorded_request(b, Some(both), Some(rule)).as_deref(),
        Some("null")
    );
    let own = verified(DspDefaults::All(DspImpl::Lle));
    assert_eq!(
        dsp::recorded_request(b, Some(own), Some(rule)),
        None,
        "its default is its record"
    );
    // not verified: no record
    let bringup = a_9500_build_with_the_ape_s_dsp_null();
    assert_eq!(bringup.recorded_dsp(), None);
    assert_eq!(dsp::recorded_request(b, Some(bringup), Some(rule)), None);
    assert_eq!(dsp::recorded_request(b, None, None), None);
}

/// A pairing that declares a node absent runs the board without it: the node's DSP slots are none of the machine's, no
/// crate has to cover it, and it still counts among the machine's nodes.
#[test]
fn a_node_declared_absent_has_no_slot_and_needs_no_crate() {
    let b = &ra2::RA2_R1;
    let whole = leak(FirmwarePairing {
        images: &[ImageIdentity {
            role: ImageRole::Mcu,
            designator: "RA-2",
        }],
        boards: leak([b]),
        package: None,
        landmarks: None,
        landmarks_path: None,
        absent: &[],
        dsp: DspDefaults::All(DspImpl::Lle),
        ev: Ev::c("ngfxe:synthetic"),
    });
    let modem = leak(FirmwarePairing {
        absent: &["ape"],
        ..*whole
    });
    let paths = |p| -> Vec<String> { dsp::slots_run(b, p).into_iter().map(|s| s.path).collect() };
    assert_eq!(paths(None), ["cmt.dsp", "ape.dsp"]);
    assert_eq!(paths(Some(whole)), ["cmt.dsp", "ape.dsp"]);
    assert_eq!(paths(Some(modem)), ["cmt.dsp"]);
    let d = dsp::defaults(b, None, Some(modem));
    assert_eq!(
        d.iter().map(|(x, i)| (x.path.as_str(), *i)).collect::<Vec<_>>(),
        [("cmt.dsp", DspImpl::Lle)]
    );
    assert!(dsp::declared_without(b, None, Some(whole)).is_empty());
    let without = dsp::declared_without(b, None, Some(modem));
    assert_eq!(without, ["ape"]);

    // judged against the UPP line's crates, on machines of one node and of two
    let of = |max_nodes| {
        let mut family = ngfxe_products_upp::FAMILY;
        family.capabilities.max_nodes = max_nodes;
        Catalogue {
            families: leak([leak(family)]),
        }
    };
    let why = of(2).modelled_with(b, &[]).unwrap_err();
    assert!(why.contains("its node 'ape' is OMAP1 silicon"), "{why}");
    assert_eq!(of(2).modelled_with(b, &without), Ok(()));
    let why = of(1).modelled_with(b, &without).unwrap_err();
    assert!(
        why.contains("it has 2 nodes (cmt, ape), and this build runs at most one"),
        "{why}"
    );
}

/// The nodes the known-limitations row `node-absent` covers: no registered pairing declares one.
#[test]
fn no_registered_pairing_declares_a_node_absent() {
    let absent = dsp::absent_nodes(&CATALOGUE);
    assert!(absent.is_empty(), "{absent:?}");
}

#[test]
fn a_default_per_slot_overrides_the_rule_for_its_slot_alone() {
    let b = &ra2::RA2_R1;
    let build = a_9500_build_with_the_ape_s_dsp_null();
    let rule = leak(FirmwarePairing {
        images: &[ImageIdentity {
            role: ImageRole::Mcu,
            designator: "RA-2",
        }],
        boards: leak([b]),
        package: None,
        landmarks: None,
        landmarks_path: None,
        absent: &[],
        dsp: DspDefaults::All(DspImpl::Lle),
        ev: Ev::c("ngfxe:synthetic"),
    });
    let d = dsp::defaults(b, Some(build), Some(rule));
    assert_eq!(
        d.iter().map(|(x, i)| (x.path.as_str(), *i)).collect::<Vec<_>>(),
        [("cmt.dsp", DspImpl::Lle), ("ape.dsp", DspImpl::Null)],
        "a slot the override does not list runs the pairing's rule"
    );
    assert_eq!(dsp::declared_null(b, Some(build), Some(rule)), ["ape.dsp"]);
    // the modem is offered its own code; the slot held in reset is offered `Null` too, because it is declared
    assert_eq!(
        dsp::offered(caps(), &d[0].0, Some(build), Some(rule), &knows_all, &[]),
        [DspImpl::Lle]
    );
    assert_eq!(
        dsp::offered(caps(), &d[1].0, Some(build), Some(rule), &knows_all, &[]),
        [ENGINE, &[DspImpl::Null]].concat()
    );
    // the pairing's own rule may be per slot too
    let per_slot = FirmwarePairing {
        dsp: DspDefaults::PerSlot(&[(SlotPath("cmt.dsp"), DspImpl::Hle)]),
        ..*rule
    };
    let d = dsp::defaults(b, None, Some(&per_slot));
    assert_eq!(
        d.iter().map(|(x, i)| (x.path.as_str(), *i)).collect::<Vec<_>>(),
        [("cmt.dsp", DspImpl::Hle), ("ape.dsp", DspImpl::Lle)]
    );
}

// --- a choice per slot (`--dsp cmt.dsp=lle,ape.dsp=null`) ---------------------------------------------------------------

/// A request's pairs.
fn named(v: &[(&str, DspImpl)]) -> Vec<(String, DspImpl)> {
    v.iter().map(|(n, i)| (String::from(*n), *i)).collect()
}

#[test]
fn a_request_names_slots_by_path_or_by_a_unique_agent_id() {
    // the 9500: two slots, each by its path, in any order; a slot not named is left to its default
    let b = &ra2::RA2_R1;
    let s = dsp::slots(b);
    assert_eq!(
        dsp::assign(b, &s, &named(&[("ape.dsp", DspImpl::Null), ("cmt.dsp", DspImpl::Lle)])),
        Ok(vec![Some(DspImpl::Lle), Some(DspImpl::Null)])
    );
    assert_eq!(
        dsp::assign(b, &s, &named(&[("ape.dsp", DspImpl::Null)])),
        Ok(vec![None, Some(DspImpl::Null)])
    );
    assert_eq!(dsp::assign(b, &s, &named(&[])), Ok(vec![None, None]));
    // a bare `dsp` names two slots there
    assert_eq!(
        dsp::assign(b, &s, &named(&[("dsp", DspImpl::Lle)])),
        Err(String::from(
            "board ra2-r1 has 2 DSP slots named 'dsp' (cmt.dsp, ape.dsp): say which by its path"
        ))
    );
    // TIKU: the bare agent ids are unique, and a slot given twice (by its id and by its path) is refused
    let b = &rh12::RH12_0660;
    let s = dsp::slots(b);
    assert_eq!(
        dsp::assign(b, &s, &named(&[("adsp", DspImpl::Hle), ("cdsp", DspImpl::Lle)])),
        Ok(vec![Some(DspImpl::Lle), Some(DspImpl::Hle)])
    );
    assert_eq!(
        dsp::assign(b, &s, &named(&[("adsp", DspImpl::Hle), ("tiku.adsp", DspImpl::Lle)])),
        Err(String::from("slot tiku.adsp is given twice ('tiku.adsp' names it too)"))
    );
    assert_eq!(
        dsp::assign(b, &s, &named(&[("upp.dsp", DspImpl::Lle)])),
        Err(String::from(
            "board rh12-0660 has no DSP slot 'upp.dsp': its DSP slots are tiku.cdsp, tiku.adsp"
        ))
    );
    // a registered board: its one slot, by either name
    let b = &RH20_0901;
    let s = dsp::slots(b);
    for name in ["upp.dsp", "dsp"] {
        assert_eq!(
            dsp::assign(b, &s, &named(&[(name, DspImpl::Lle)])),
            Ok(vec![Some(DspImpl::Lle)]),
            "{name}"
        );
    }
}

// --- a declared `Null` slot is accepted ------------------------------------------------------------------------------

/// RH-20's HWID 0901 board with a DSP no core crate runs (the UPP8M's megacell carrying a phase-3 Lead3) in a product
/// of its own, with one build that declares the slot `Null` and one that does not.
fn a_product_whose_dsp_no_core_crate_runs() -> (&'static Board, Catalogue) {
    let silicon = RH20_0901.nodes[0].silicon;
    let ph3: &'static [DspFacts] = leak([DspFacts {
        kind: Fact::c(DspKind::Lead3Ph3, "ngfxe:synthetic"),
        ..silicon.dsps[0]
    }]);
    let die: &'static SiliconRev = leak(SiliconRev {
        id: "syn-upp8m-ph3",
        dsps: ph3,
        ..*silicon
    });
    let node: &'static Node = leak(Node {
        silicon: die,
        ..*RH20_0901.nodes[0]
    });
    let board: &'static Board = leak(Board {
        id: "syn-ph3",
        title: "a synthetic board whose DSP no core crate runs",
        nodes: leak([node]),
        step_node: node,
        ui_node: node,
        ..RH20_0901
    });
    let version = |minor| BuildIdentity::Images(leak([ImageVersion::mcu("XX-9", 1, minor)]));
    let null: &'static Build = leak(Build {
        id: "xx9-v0100",
        identity: version(0),
        dsp: Some(DspDefaults::PerSlot(&[(SlotPath("upp.dsp"), DspImpl::Null)])),
        ..*a_9500_build_with_the_ape_s_dsp_null()
    });
    let lle: &'static Build = leak(Build {
        id: "xx9-v0101",
        identity: version(1),
        dsp: None,
        ..*null
    });
    let product: &'static Product = leak(Product {
        designator: "XX-9",
        names: &["a test's phone"],
        boards: leak([board]),
        pairings: leak([FirmwarePairing {
            images: &[ImageIdentity {
                role: ImageRole::Mcu,
                designator: "XX-9",
            }],
            boards: leak([board]),
            package: None,
            landmarks: None,
            landmarks_path: None,
            absent: &[],
            dsp: DspDefaults::All(DspImpl::Lle),
            ev: Ev::c("ngfxe:synthetic"),
        }]),
        builds: leak([null, lle]),
        ..rh12::PRODUCT
    });
    // the family has a revision row for the synthetic die, so the board is judged for its DSP
    let family: &'static Family = leak(Family {
        name: "a test's",
        products: leak([product]),
        status: FamilyStatus::Bringup,
        machine_digests: &[],
        capabilities: Capabilities {
            silicon: leak(["syn-upp8m-ph3"]),
            ..ngfxe_products_upp::CAPABILITIES
        },
    });
    (
        board,
        Catalogue {
            families: leak([family]),
        },
    )
}

#[test]
fn a_slot_a_build_declares_null_is_accepted_though_no_core_crate_runs_its_dsp() {
    let (board, catalogue) = a_product_whose_dsp_no_core_crate_runs();
    // the catalogue needs a core crate, and says so
    let refusal = "board syn-ph3 (a synthetic board whose DSP no core crate runs) cannot run in this build: silicon \
                   syn-upp8m-ph3 carries a LEAD3 phase 3 DSP, and no core crate runs it";
    assert_eq!(catalogue.modelled(board), Err(String::from(refusal)));
    // except for a slot declared `Null`: its core is held in reset
    assert_eq!(catalogue.modelled_with(board, &[String::from("upp.dsp")]), Ok(()));
    assert_eq!(
        catalogue.modelled_with(board, &[String::from("upp.cdsp")]),
        Err(String::from(refusal)),
        "another slot's declaration does not excuse this one"
    );
    // the build's own catalogue is not the test's: there the die has no revision row, and it is refused for its die
    assert_eq!(
        modelled_with(board, &[String::from("upp.dsp")]),
        Err(String::from(
            "board syn-ph3 (a synthetic board whose DSP no core crate runs) cannot run in this build: its node 'upp' \
             is UPP silicon, and its die syn-upp8m-ph3 has no block revision in this build"
        ))
    );
    // through the resolver: the build that declares it resolves, its default and its offer `Null`
    let id = |version| FirmwareIdentity {
        product: Some("XX-9"),
        version: Some(version),
        product_type: None,
        key: None,
    };
    let r = catalogue
        .resolve(&id("1.00"), None)
        .expect("the declared build resolves");
    assert_eq!((r.board.id, r.build.map(|b| b.id)), ("syn-ph3", Some("xx9-v0100")));
    let d = dsp::defaults(r.board, r.build, r.pairing);
    assert_eq!((d[0].0.path.as_str(), d[0].1), ("upp.dsp", DspImpl::Null));
    assert_eq!(
        dsp::offered(catalogue.capabilities(), &d[0].0, r.build, r.pairing, &dsp::no_hle, &[]),
        [DspImpl::Null]
    );
    // the build that does not is refused in the catalogue's words, as is a build no product lists
    for version in ["1.01", "1.02"] {
        let e = catalogue.resolve(&id(version), None).expect_err(version);
        assert_eq!(
            (e.kind, e.why.as_str()),
            (RefusalKind::Unmodelled, refusal),
            "{version}"
        );
    }
    // and `null_slots` lists the declared slot, which the known-limitations row `dsp-null` must name
    assert_eq!(dsp::check(&catalogue), Ok(()));
    assert_eq!(dsp::null_slots(&catalogue), [("xx9-v0100", String::from("upp.dsp"))]);
}

/// A die whose DSP's megacell is not read is refused for it, a slot declared `Null` too: that DSP's core is held in
/// reset, but its megacell's memories and peripherals are live, and no crate can build an unread megacell.
#[test]
fn a_dsp_whose_megacell_is_not_read_is_refused_null_or_not() {
    let silicon = RH20_0901.nodes[0].silicon;
    let dsps: &'static [DspFacts] = leak([DspFacts {
        body: DspBody::Unread(Ev::u("ngfxe:synthetic: nothing of it read")),
        ..silicon.dsps[0]
    }]);
    let die: &'static SiliconRev = leak(SiliconRev {
        id: "syn-upp8m-unread",
        dsps,
        ..*silicon
    });
    let node: &'static Node = leak(Node {
        silicon: die,
        ..*RH20_0901.nodes[0]
    });
    let board: &'static Board = leak(Board {
        id: "syn-unread",
        title: "a synthetic board whose DSP's megacell is not read",
        nodes: leak([node]),
        step_node: node,
        ui_node: node,
        ..RH20_0901
    });
    let refusal = "board syn-unread (a synthetic board whose DSP's megacell is not read) cannot run in this build: \
                   silicon syn-upp8m-unread carries a DSP 'dsp', and its megacell is not read, so no crate can \
                   build it";
    // a catalogue whose family has a revision row for the die, so that the die is judged for its DSP
    let catalogue = Catalogue {
        families: leak([leak(Family {
            name: "a test's",
            products: &[],
            status: FamilyStatus::Bringup,
            machine_digests: &[],
            capabilities: Capabilities {
                silicon: leak(["syn-upp8m-unread"]),
                ..ngfxe_products_upp::CAPABILITIES
            },
        })]),
    };
    assert_eq!(catalogue.modelled(board), Err(String::from(refusal)));
    assert_eq!(
        catalogue.modelled_with(board, &[String::from("upp.dsp")]),
        Err(String::from(refusal))
    );
}

// --- the rules ---------------------------------------------------------------------------------------------------------

/// An edit of a pairing and a build.
type Edit = fn(&mut FirmwarePairing, &mut Build);

/// A catalogue of one product: RH-20's with `edit` applied to its first pairing and its first build.
fn rh20_with(edit: impl Fn(&mut FirmwarePairing, &mut Build)) -> Catalogue {
    let rh20 = CATALOGUE.products().find(|p| p.designator == "RH-20").expect("RH-20");
    let mut pairing = rh20.pairings[0];
    let mut build = *rh20.builds[0];
    edit(&mut pairing, &mut build);
    let product: &'static Product = leak(Product {
        pairings: leak([pairing]),
        builds: leak([leak(build)]),
        ..*rh20
    });
    let family: &'static Family = leak(Family {
        name: "a test's",
        products: leak([product]),
        status: FamilyStatus::Supported,
        machine_digests: &[],
        capabilities: ngfxe_products_upp::CAPABILITIES,
    });
    Catalogue {
        families: leak([family]),
    }
}

#[test]
fn the_rules_refuse_what_no_board_or_no_default_can_mean() {
    assert_eq!(dsp::check(&rh20_with(|_, _| {})), Ok(()));
    let cases: [(Edit, &str); 6] = [
        (
            |p, _| p.dsp = DspDefaults::All(DspImpl::Shadow),
            "product RH-20's pairing rule: every slot is Shadow, an instrument a session is told to run, never a \
             default",
        ),
        (
            |_, b| b.dsp = Some(DspDefaults::All(DspImpl::Replay)),
            "build rh20-0408's DSP override: every slot is Replay, an instrument a session is told to run, never a \
             default",
        ),
        (
            |_, b| b.dsp = Some(DspDefaults::PerSlot(&[(SlotPath("upp.adsp"), DspImpl::Hle)])),
            "build rh20-0408's DSP override: 'upp.adsp' is no DSP slot of board rh20-0901 (its slots: upp.dsp)",
        ),
        (
            |p, _| p.dsp = DspDefaults::PerSlot(&[(SlotPath("dsp"), DspImpl::Lle)]),
            "product RH-20's pairing rule: 'dsp' is no DSP slot of board rh20-0901 (its slots: upp.dsp)",
        ),
        (
            |_, b| {
                b.dsp = Some(DspDefaults::PerSlot(&[
                    (SlotPath("upp.dsp"), DspImpl::Hle),
                    (SlotPath("upp.dsp"), DspImpl::Lle),
                ]));
            },
            "build rh20-0408's DSP override: slot 'upp.dsp' is named twice",
        ),
        (
            |_, b| {
                let p = b.dsp_programs[0];
                b.dsp_programs = leak([p, p]);
            },
            "build rh20-0408: two DSP programs are given for slot 'upp.dsp'",
        ),
    ];
    for (edit, why) in cases {
        assert_eq!(dsp::check(&rh20_with(edit)), Err(String::from(why)));
    }
    // a program for a slot the board has not
    let r = rh20_with(|_, b| {
        let mut p = b.dsp_programs[0];
        p.slot = SlotPath("tiku.cdsp");
        b.dsp_programs = leak([p]);
    });
    assert_eq!(
        dsp::check(&r),
        Err(String::from(
            "build rh20-0408: its DSP program's slot 'tiku.cdsp' is no DSP slot of board rh20-0901"
        ))
    );
}

#[test]
fn a_slot_path_is_its_node_then_its_agent() {
    for (path, node, agent) in [
        ("upp.dsp", "upp", "dsp"),
        ("tiku.adsp", "tiku", "adsp"),
        ("cmt.dsp", "cmt", "dsp"),
        ("dsp", "", "dsp"),
    ] {
        assert_eq!((SlotPath(path).node(), SlotPath(path).agent()), (node, agent), "{path}");
    }
}
