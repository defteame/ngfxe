// SPDX-License-Identifier: MPL-2.0

//! `machine_digest` (`docs/formats/hash-folds.md#the-machine-digest`): every registered board's digest is pinned beside
//! its product (its folder's `machine-digests.tsv`, which its family carries), so a descriptor value that reaches the
//! machine moves its board's row deliberately and visibly; it is folded into the configuration id only outside the
//! reference set (`Catalogue::reference`); and the three negative controls of its encoding, on every registered board:
//! an absent added field moves no digest, a changed title, reference designator or fact's evidence moves none, and a
//! changed value moves it.
//!
//! A moved row: rerun with `NGFXE_RECORD_DIGESTS=1` to print each board's encoding as text (one entry a line) and its
//! row, compare the text with the base's to check that the move is the one intended, then `cargo xtask new-product
//! <designator> --pin --repin` moves the row; commit it with its reason. A new board's row: `--pin` alone.

#![cfg(feature = "upp")] // the boards pinned are the upp family's
// the table printed on request (NGFXE_RECORD_DIGESTS), for a deliberate move
#![allow(clippy::disallowed_methods, clippy::disallowed_macros, clippy::print_stderr)]

use ngfxe_catalogue::{
    CATALOGUE, Catalogue, FirmwareIdentity, is_reference, machine_config_id, machine_digest, pinned_digest,
};
use ngfxe_desc::companion::uem::{RadioRef, SoundOutput, UemSetup, VolumeRef};
use ngfxe_desc::digest::{DigestRecord, DigestWriter, FORMAT, Sink, encode};
use ngfxe_desc::media::MediaSlot;
use ngfxe_desc::soc::tiku::TikuRevFacts;
use ngfxe_desc::soc::upp::UppRevFacts;
use ngfxe_desc::soc::wd2::Wd2RevFacts;
use ngfxe_desc::{
    Board, Companion, CompanionPart, CompanionSetup, Ev, Fact, FactValue, Family, Fitment, Link, MemPackage, Node,
    Part, PartRef, SiliconRev, SocFacts, Tag,
};
use ngfxe_digest::fnv::fnv1a64_of;

#[path = "support/phone.rs"]
mod phone;

/// The rule over a catalogue: every board's digest pinned once by its family, and every pinned row a board of its
/// family's (no row left behind).
fn pins_hold(catalogue: &Catalogue) -> Vec<String> {
    let mut failures = Vec::new();
    for f in catalogue.families {
        let rows: Vec<&str> = f
            .machine_digests
            .iter()
            .flat_map(|p| p.table.lines())
            .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
            .collect();
        let boards: Vec<&str> = f.products.iter().flat_map(|p| p.boards.iter().map(|b| b.id)).collect();
        for row in &rows {
            match row.split_once('\t') {
                Some((id, hex)) if boards.contains(&id) && hex.len() == 16 => {}
                _ => failures.push(format!("{}: `{row}` pins no board of the family's", f.name)),
            }
        }
        for p in f.products {
            for b in p.boards {
                let n = rows.iter().filter(|r| r.split('\t').next() == Some(b.id)).count();
                match (n, catalogue.pinned_digest(b.id)) {
                    (1, Some(pin)) if pin == machine_digest(b) => {}
                    (1, Some(pin)) => failures.push(format!(
                        "{}: pinned {pin:016x}, and its digest is {:016x}: a value that reaches the machine moved \
                         (see this test's docs)",
                        b.id,
                        machine_digest(b)
                    )),
                    (0, _) => failures.push(format!(
                        "{}: no pin — `cargo xtask new-product {} --pin` records it",
                        b.id, p.designator
                    )),
                    (n, _) => failures.push(format!("{}: pinned {n} times", b.id)),
                }
            }
        }
    }
    failures
}

#[test]
fn every_registered_board_s_digest_is_pinned() {
    if ngfxe_testkit::trial::flag("NGFXE_RECORD_DIGESTS") {
        for b in CATALOGUE.boards() {
            eprintln!("{} {}", b.id, readable(&encoded(b)));
            eprintln!("{}\t{:016x}", b.id, machine_digest(b));
        }
    }
    let failures = pins_hold(&CATALOGUE);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    // the pin the configuration id and the die-cache key read is the digest
    for b in CATALOGUE.boards() {
        assert_eq!(pinned_digest(b.id), Some(machine_digest(b)), "{}", b.id);
    }
}

/// Add-a-phone case 5: a phone added pins its boards in its own family, as `new-product --pin` records them, and the
/// rule holds over it with no other product's row touched; an alternate recorded on a board (case 15: the power chip's,
/// a bulletin) and a minimum (case 14) move no machine: the three boards are the 6610i's machine.
#[test]
fn a_phone_added_pins_its_boards_beside_it() {
    let failures = pins_hold(&phone::WITH_A_PHONE);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    let rm37 = machine_digest(&ngfxe_products_upp::products::rm37::RM37);
    for b in phone::PRODUCT.boards {
        assert_eq!(machine_digest(b), rm37, "{}", b.id);
        assert_eq!(phone::WITH_A_PHONE.pinned_digest(b.id), Some(rm37), "{}", b.id);
        // the build's own catalogue is the global one: a test's phone is pinned only in its catalogue
        assert_eq!(pinned_digest(b.id), None, "{}", b.id);
        // so its configuration id reads its pin there: a machine resolved against that catalogue carries it, and the
        // global form says it is unpinned
        let id = phone::WITH_A_PHONE.machine_config_id(b);
        assert!(id.ends_with(&format!("#{rm37:016x}")), "{id}");
        let r = phone::WITH_A_PHONE
            .resolve(&FirmwareIdentity::default(), Some(b.id))
            .expect("--board resolves a phone added");
        assert_eq!(r.machine_config_id(), id, "{}", b.id);
        assert_eq!(r.machine_config_hash(), fnv1a64_of(id.as_bytes()), "{}", b.id);
        assert!(machine_config_id(b).ends_with("#unpinned"), "{}", b.id);
    }
    // a row left behind, and a board with no row, are findings
    static STALE: Family = Family {
        machine_digests: &[ngfxe_desc::DigestPins::recorded(
            "xx4jx-1040\t45596a3f696bf4a3\nxx4jx-9999\t0000000000000000\n",
        )],
        ..phone::FAMILY
    };
    static STALE_CATALOGUE: Catalogue = Catalogue {
        families: &[&ngfxe_products_upp::FAMILY, &STALE],
    };
    let stale = &STALE_CATALOGUE;
    let words = pins_hold(stale).join("\n");
    assert!(
        words.contains("`xx4jx-9999\t0000000000000000` pins no board"),
        "{words}"
    );
    assert!(
        words.contains("xx4jx-1455: no pin — `cargo xtask new-product XX-4JX --pin` records it"),
        "{words}"
    );
}

#[test]
fn the_reference_boards_carry_no_digest_in_their_configuration_id() {
    for b in CATALOGUE.boards() {
        let id = machine_config_id(b);
        assert_eq!(id.contains('#'), !is_reference(b.id), "{id}");
        // a machine resolved against the enabled families reads the same pin
        let r = CATALOGUE.resolve_board(b.id).expect("--board");
        assert_eq!(r.machine_config_id(), id, "{}", b.id);
    }
}

/// The bytes an encoding writes.
struct Bytes(Vec<u8>);

impl Sink for Bytes {
    fn write(&mut self, bytes: &[u8]) {
        self.0.extend_from_slice(bytes);
    }
}

fn encoded<T: DigestRecord + ?Sized>(value: &T) -> Vec<u8> {
    let mut out = Bytes(Vec::new());
    encode(value, &mut out);
    out.0
}

/// An encoding as text, one entry a line (`docs/formats/hash-folds.md#the-machine-digest`'s grammar read back): what a
/// moved row's commit compares, old against new.
fn readable(bytes: &[u8]) -> String {
    fn take<'a>(b: &mut &'a [u8], n: usize) -> &'a [u8] {
        let (head, tail) = b.split_at(n.min(b.len()));
        *b = tail;
        head
    }
    fn word<const N: usize>(b: &mut &[u8]) -> [u8; N] {
        take(b, N).try_into().unwrap_or([0; N])
    }
    fn key(b: &mut &[u8]) -> String {
        match take(b, 1) {
            [0] => format!("[{}]", u32::from_le_bytes(word(b))),
            [n] => String::from_utf8_lossy(take(b, usize::from(*n))).into_owned(),
            _ => String::from("?"),
        }
    }
    let mut b = bytes.strip_prefix(FORMAT.as_slice()).unwrap_or(bytes);
    let mut out = String::from_utf8_lossy(FORMAT).into_owned();
    let mut depth = 1usize;
    while let Some((&tag, rest)) = b.split_first() {
        b = rest;
        if tag == 0x02 {
            depth = depth.saturating_sub(1);
        }
        let line = match tag {
            0x01 => format!("{} {{", key(&mut b)),
            0x02 => String::from("}"),
            0x03 => format!("({})", key(&mut b)),
            0x04 => {
                let k = key(&mut b);
                format!("{k} = {:#x}", u64::from_le_bytes(word(&mut b)))
            }
            0x05 => format!("{} = {}", key(&mut b), take(&mut b, 1) == [1]),
            0x06 => {
                let k = key(&mut b);
                let n = u32::from_le_bytes(word(&mut b));
                format!("{k} = {:?}", String::from_utf8_lossy(take(&mut b, n as usize)))
            }
            _ => String::from("? (not the md1 grammar)"),
        };
        out.push_str(&format!("\n{}{line}", "  ".repeat(depth)));
        if tag == 0x01 {
            depth += 1;
        }
    }
    out
}

/// The digest is FNV-1a-64 over the encoding, which begins with its format.
#[test]
fn the_digest_hashes_the_encoding() {
    for b in CATALOGUE.boards() {
        let bytes = encoded(b);
        assert!(bytes.starts_with(FORMAT), "{}", b.id);
        assert_eq!(fnv1a64_of(&bytes), machine_digest(b), "{}", b.id);
    }
}

/// A descriptor grown as the growth rule allows: its entries, with fields every existing board leaves absent around
/// them: an unknown fact, `None`, an empty list (`media`), a record of absent values.
struct Grown<'a, T: ?Sized>(&'a T);

impl<T: DigestRecord + ?Sized> DigestRecord for Grown<'_, T> {
    fn entries(&self, w: &mut DigestWriter<'_>) {
        w.field("future-fact", &Fact::<u32>::Unknown("not read yet"));
        self.0.entries(w);
        let none: &[&MediaSlot] = &[];
        w.field("media", none);
        w.field("option", &None::<u16>);
        w.record("body".into(), |w| {
            w.field("unknown", &Fact::<bool>::Unknown("no source says"));
            w.field("none", &None::<&str>);
            w.field("empty", &Fact::<&[u8]>::c(&[], "ngfxe:none"));
        });
    }
}

/// Negative control (1): an absent added field moves no digest, on the board, a node, a die or a part.
#[test]
fn an_added_field_that_is_absent_moves_no_digest() {
    for b in CATALOGUE.boards() {
        assert_eq!(encoded(&Grown(b)), encoded(b), "{}", b.id);
        for n in b.nodes {
            assert_eq!(encoded(&Grown(*n)), encoded(*n), "{}.{}", b.id, n.id);
            assert_eq!(encoded(&Grown(n.silicon)), encoded(n.silicon), "{}", n.silicon.id);
            for p in n.parts {
                assert_eq!(encoded(&Grown(*p)), encoded(*p), "{}.{}", b.id, n.id);
            }
        }
    }
}

fn leak<T>(v: T) -> &'static T {
    Box::leak(Box::new(v))
}

fn leak_all<T>(v: Vec<T>) -> &'static [T] {
    Box::leak(v.into_boxed_slice())
}

/// Another tag and another citation for the same evidence.
fn redoc_ev(ev: &Ev) -> Ev {
    let tag = if ev.tag == Tag::C { Tag::D } else { Tag::C };
    Ev::new(tag, "ngfxe:elsewhere (a negative control)")
}

/// The same value documented otherwise: another tag and citation, a contest settled on its chosen value, an unknown
/// fact with another reason.
fn redoc<T: FactValue>(f: Fact<T>) -> Fact<T> {
    match f {
        Fact::Known(v, ev) => Fact::Known(v, redoc_ev(&ev)),
        Fact::Candidates { .. } => f
            .value()
            .map_or(f, |v| Fact::d(v, "ngfxe:settled (a negative control)")),
        Fact::Unknown(_) => Fact::Unknown("another reason, worded otherwise"),
    }
}

fn redoc_upp(f: &UppRevFacts) -> UppRevFacts {
    UppRevFacts {
        asic_id: redoc(f.asic_id),
        pdram: redoc(f.pdram),
        dsp_window: redoc(f.dsp_window),
        flash_cs0: redoc(f.flash_cs0),
        flash_raw_alias: redoc(f.flash_raw_alias),
        entry: redoc(f.entry),
        genio_pins: redoc(f.genio_pins),
        genio_float_level: redoc(f.genio_float_level),
        testif_lines: redoc(f.testif_lines),
        boot_rom_thumb_return: f.boot_rom_thumb_return.map(redoc),
        boot_rom_status: f.boot_rom_status.map(redoc),
        timer_start_on_reload: f.timer_start_on_reload.map(redoc),
        codec_enabled_at_reset: f.codec_enabled_at_reset.map(redoc),
        api_ram_bytes: f.api_ram_bytes.map(redoc),
        dsp_fast_return: f.dsp_fast_return.map(redoc),
        mcu_sound: f.mcu_sound.map(redoc),
    }
}

fn redoc_silicon(s: &SiliconRev) -> &'static SiliconRev {
    leak(SiliconRev {
        title: "another title, for people",
        marking: redoc(s.marking),
        nokia_code: redoc(s.nokia_code),
        process: redoc(s.process),
        package: redoc(s.package),
        facts: match &s.facts {
            SocFacts::Upp(f) => SocFacts::Upp(redoc_upp(f)),
            other => *other,
        },
        ..*s
    })
}

fn redoc_part(p: &Part) -> &'static Part {
    let fit = match p.fit {
        Fitment::One(PartRef::Mem(m)) => Fitment::One(PartRef::Mem(leak(MemPackage {
            nokia_code: redoc(m.nokia_code),
            desc: Fact::s("the parts list's words, reworded", "ngfxe:elsewhere"),
            vendor_die: redoc(m.vendor_die),
            ..*m
        }))),
        other => other,
    };
    leak(Part {
        refdes: Fact::Unknown("no parts list read (a negative control)"),
        fit,
        ev: redoc_ev(&p.ev),
        ..*p
    })
}

fn redoc_link(l: &Link) -> Link {
    Link {
        ev: redoc_ev(&l.ev),
        ..*l
    }
}

fn redoc_companion(c: &Companion) -> Companion {
    Companion {
        part: leak(CompanionPart {
            title: "another companion title",
            nokia_code: redoc(c.part.nokia_code),
            model: redoc(c.part.model),
            ..*c.part
        }),
        ..*c
    }
}

/// The board documented otherwise: every title, reference designator and evidence tag and citation changed, its
/// bulletins, HWIDs, legality and poses gone, the same values throughout.
fn redocumented(b: &Board) -> Board {
    let node = |n: &Node| -> &'static Node {
        leak(Node {
            silicon: redoc_silicon(n.silicon),
            companions: leak_all(n.companions.iter().map(redoc_companion).collect()),
            parts: leak_all(n.parts.iter().map(|p| redoc_part(p)).collect()),
            links: leak_all(n.links.iter().map(redoc_link).collect()),
            ..*n
        })
    };
    let nodes: Vec<&'static Node> = b.nodes.iter().map(|n| node(n)).collect();
    let find = |old: &Node| {
        nodes
            .iter()
            .copied()
            .find(|n| n.id == old.id)
            .expect("the node is the board's")
    };
    Board {
        title: "another board title",
        hwid: Fact::Unknown("no bulletin read (a negative control)"),
        step_node: find(b.step_node),
        ui_node: find(b.ui_node),
        battery: b.battery.map(|p| {
            leak(ngfxe_desc::BatteryPack {
                capacity_mah: redoc(p.capacity_mah),
                r_int_mohm: redoc(p.r_int_mohm),
                ..*p
            })
        }),
        draw_ma: redoc(b.draw_ma),
        bands: redoc(b.bands),
        clocks: leak(ngfxe_desc::ClockGraph {
            master_hz: redoc(b.clocks.master_hz),
            ..*b.clocks
        }),
        legality: &[],
        bulletins: &[],
        poses: &[],
        nodes: leak_all(nodes.clone()),
        ..*b
    }
}

/// Negative control (2): a title, a reference designator, the parts list's words or a fact's evidence (its tag, its
/// citation, an unknown's reason, a contest settled on the value chosen) changed moves no digest.
#[test]
fn a_title_a_designator_or_evidence_changed_moves_no_digest() {
    for b in CATALOGUE.boards() {
        let r = redocumented(b);
        assert_eq!(machine_digest(&r), machine_digest(b), "{}", b.id);
    }
}

/// A node's lights are outputs the machine never reads back (`ngfxe_desc::light`): every registered board with another
/// list on each of its nodes (none, or one of its own) keeps its digest, so its pin holds and nothing that folds the pin
/// moves (its configuration id, its snapshots' identity, its dies' cache key: `ngfxe_emu_factory`'s stamp takes
/// `pinned_digest`).
#[test]
fn a_node_s_lights_move_no_digest() {
    use ngfxe_desc::light::{Edge, LightKind, LightPin, LightPlace, LightSource};
    static OTHER: [ngfxe_desc::Light; 1] = [ngfxe_desc::Light {
        id: "side.test",
        kind: LightKind::Signal,
        group: "side",
        leds: 1,
        rgb: Some([255, 0, 0]),
        place: LightPlace {
            edge: Edge::Left,
            from: 10,
            to: 20,
        },
        signals: true,
        source: LightSource::Pin(LightPin::genio(9)),
        ev: Ev::s("ngfxe:test (a negative control)"),
    }];
    for b in CATALOGUE.boards() {
        for lights in [&[][..], &OTHER[..]] {
            let nodes: Vec<&'static Node> = b.nodes.iter().map(|n| leak(Node { lights, ..**n })).collect();
            let pick = |of: &Node| {
                let i = b
                    .nodes
                    .iter()
                    .position(|n| core::ptr::eq(*n, of))
                    .expect("a node of the board's");
                nodes[i]
            };
            let c = Board {
                step_node: pick(b.step_node),
                ui_node: pick(b.ui_node),
                nodes: leak_all(nodes.clone()),
                ..*b
            };
            assert_eq!(
                machine_digest(&c),
                machine_digest(b),
                "{}: {} light(s)",
                b.id,
                lights.len()
            );
            assert_eq!(machine_config_id(&c), machine_config_id(b), "{}", b.id);
        }
    }
}

/// A buzzer is how a phone's pulses sound to a person (`ngfxe_desc::BuzzerPart`): every registered board keeps its
/// digest without one and with one, so describing a board's buzzer makes none of its dies or snapshots out of date.
#[test]
fn a_board_s_buzzer_moves_no_digest() {
    let with = |c: &Companion, buzzer| match c.setup {
        CompanionSetup::Uem(s) => Companion {
            setup: CompanionSetup::Uem(leak(UemSetup { buzzer, ..*s })),
            ..*c
        },
        CompanionSetup::Unrecorded(_) => *c,
    };
    for b in CATALOGUE.boards() {
        for buzzer in [None, Some(&ngfxe_parts::audio::BUZZER_5140211)] {
            let n = b.step_node;
            let node: &'static Node = leak(Node {
                companions: leak_all(n.companions.iter().map(|c| with(c, buzzer)).collect()),
                ..*n
            });
            let same = |of: &'static Node| if core::ptr::eq(of, n) { node } else { of };
            let c = Board {
                step_node: node,
                ui_node: same(b.ui_node),
                nodes: leak_all(b.nodes.iter().map(|&of| same(of)).collect()),
                ..*b
            };
            assert_eq!(machine_digest(&c), machine_digest(b), "{}: {}", b.id, buzzer.is_some());
            assert_eq!(machine_config_id(&c), machine_config_id(b), "{}", b.id);
        }
    }
}

/// A board's volume references, its radio's and its earpiece's level are how loud its sounds play
/// (`ngfxe_desc::companion::uem::{VolumeRef, RadioRef}`, `UemSetup::earpiece_below_db`): every registered board keeps its digest
/// without them and with others, so recording them makes none of its dies or snapshots out of date.
#[test]
fn a_board_s_volume_references_move_no_digest() {
    static OTHERS: [VolumeRef; 1] = [VolumeRef {
        name: "key tones",
        output: SoundOutput::Ear,
        mic: Fact::c(false, "ngfxe:test"),
        code: Fact::c(3, "ngfxe:test"),
    }];
    static RADIO: [RadioRef; 1] = [RadioRef {
        name: "the radio on the loudspeaker",
        output: SoundOutput::Hf,
        input: Some(Fact::c(3, "ngfxe:test")),
        code: Fact::c(5, "ngfxe:test"),
        below_db: Fact::s(8, "ngfxe:test"),
    }];
    let with = |c: &Companion, volume: &'static [VolumeRef]| match c.setup {
        CompanionSetup::Uem(s) => Companion {
            setup: CompanionSetup::Uem(leak(UemSetup {
                volume,
                radio: if volume.is_empty() { &[] } else { &RADIO },
                earpiece_below_db: volume.first().map(|_| Fact::s(4, "ngfxe:test")),
                ..*s
            })),
            ..*c
        },
        CompanionSetup::Unrecorded(_) => *c,
    };
    for b in CATALOGUE.boards() {
        for volume in [&[][..], &OTHERS[..]] {
            let n = b.step_node;
            let node: &'static Node = leak(Node {
                companions: leak_all(n.companions.iter().map(|c| with(c, volume)).collect()),
                ..*n
            });
            let same = |of: &'static Node| if core::ptr::eq(of, n) { node } else { of };
            let c = Board {
                step_node: node,
                ui_node: same(b.ui_node),
                nodes: leak_all(b.nodes.iter().map(|&of| same(of)).collect()),
                ..*b
            };
            assert_eq!(machine_digest(&c), machine_digest(b), "{}: {}", b.id, volume.len());
            assert_eq!(machine_config_id(&c), machine_config_id(b), "{}", b.id);
        }
    }
}

/// No UPP board records its own microphone's gain or its earpiece's level, so on every one the microphone's gain counts
/// from the UEM's own reference, whichever input the phone selects, and the earpiece plays as loud as the other
/// outputs.
#[test]
fn the_upp_boards_keep_the_uem_s_microphone_reference() {
    let upp = CATALOGUE
        .boards()
        .filter(|b| matches!(b.step_node.silicon.facts, SocFacts::Upp(_)));
    let mut seen = 0;
    for b in upp {
        for c in b.step_node.companions {
            if let CompanionSetup::Uem(s) = c.setup {
                assert!(s.mic_gain.is_none() && s.earpiece_below_db.is_none(), "{}", b.id);
                seen += 1;
            }
        }
    }
    assert!(seen > 0, "a UPP board with a power chip");
}

/// Negative control (3): a value changed moves the digest, each to a digest of its own.
#[test]
fn a_value_changed_moves_the_digest() {
    for b in CATALOGUE.boards() {
        let n = b.step_node;
        let s = n.silicon;
        // the die's id and a fact to forget, each in its line's own facts
        let (id_moved, forgotten) = match &s.facts {
            SocFacts::Upp(f) => {
                let asic = f.asic_id.value().expect("known");
                (
                    SocFacts::Upp(UppRevFacts {
                        asic_id: Fact::c(asic ^ 1, "ngfxe:test"),
                        ..*f
                    }),
                    SocFacts::Upp(UppRevFacts {
                        flash_cs0: Fact::Unknown("forgotten"),
                        ..*f
                    }),
                )
            }
            SocFacts::Tiku(f) => {
                let asic = f.asic_id.value().expect("known");
                (
                    SocFacts::Tiku(TikuRevFacts {
                        asic_id: Fact::c(asic ^ 1, "ngfxe:test"),
                        ..*f
                    }),
                    SocFacts::Tiku(TikuRevFacts {
                        pdram_bytes: Fact::Unknown("forgotten"),
                        ..*f
                    }),
                )
            }
            // the WD2 die's id is not read: a value where none was moves it as a changed one does
            SocFacts::Wd2(f) => (
                SocFacts::Wd2(Wd2RevFacts {
                    asic_id: Fact::c(0x0082, "ngfxe:test"),
                    ..*f
                }),
                SocFacts::Wd2(Wd2RevFacts {
                    core_mv: Fact::Unknown("forgotten"),
                    ..*f
                }),
            ),
            _ => panic!("{}: a die of a line that builds", b.id),
        };
        // the step node changed, the board's others kept
        let with_node = |changed: Node| {
            let changed: &'static Node = leak(changed);
            let kept = |x: &'static Node| if std::ptr::eq(x, n) { changed } else { x };
            Board {
                nodes: leak_all(b.nodes.iter().map(|x| kept(x)).collect()),
                step_node: changed,
                ui_node: kept(b.ui_node),
                ..*b
            }
        };
        let seen_parts: Vec<&Part> = n.parts.iter().filter(|p| !p.unseen()).copied().collect();
        let with_silicon = |s: SiliconRev| with_node(Node { silicon: leak(s), ..*n });
        let changed = [
            (
                "the draw",
                Board {
                    draw_ma: Fact::c(b.draw_ma.value().unwrap_or(0) + 1, "ngfxe:test"),
                    ..*b
                },
            ),
            ("no battery", Board { battery: None, ..*b }),
            ("the node's id", with_node(Node { id: "another", ..*n })),
            (
                "a part dropped",
                with_node(Node {
                    parts: leak_all(seen_parts.split_last().map_or(vec![], |(_, rest)| rest.to_vec())),
                    ..*n
                }),
            ),
            (
                "the die's marking",
                with_silicon(SiliconRev {
                    marking: Fact::c("ANOTHER MARKING", "ngfxe:test"),
                    ..*s
                }),
            ),
            ("the ASIC id", with_silicon(SiliconRev { facts: id_moved, ..*s })),
            (
                "a value become unknown",
                with_silicon(SiliconRev { facts: forgotten, ..*s }),
            ),
        ];
        let mut seen = vec![machine_digest(b)];
        // a part the machine reads nothing of (`Part::unseen`) moves none
        let without = with_node(Node {
            parts: leak_all(seen_parts.clone()),
            ..*n
        });
        assert_eq!(machine_digest(&without), seen[0], "{}: a part nothing is read of", b.id);
        for (what, c) in &changed {
            let d = machine_digest(c);
            assert!(
                !seen.contains(&d),
                "{}: {what} did not move the digest to one of its own",
                b.id
            );
            seen.push(d);
        }
    }
}
