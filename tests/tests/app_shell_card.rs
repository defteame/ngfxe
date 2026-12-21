// SPDX-License-Identifier: MPL-2.0

//! The shell identifies an image with no machine: `ngfxe-app-shell` links neither the assembly nor a node crate (a
//! board's card is the catalogue's, read from the descriptors' roles by `ngfxe_catalogue::card`; an image's identity is
//! the tools track's). These tests hold it to what the machine says of itself, which this package may reach. The images
//! are synthetic (a header's end pointer, an entry branch, an identity block): no firmware.

use ngfxe_app_shell::face;
use ngfxe_app_shell::image::{ResolveError, image_machine};
use ngfxe_catalogue::card::{BoardCard, board_card};
use ngfxe_catalogue::{CATALOGUE, FirmwareIdentity};
use ngfxe_emu_session::open::dct4::{self, Spec};
use ngfxe_node_upp::board::board_facts;

/// The card the node's facts make.
fn card_of_facts(f: &ngfxe_node_upp::board::BoardFacts) -> BoardCard {
    BoardCard {
        board_id: f.board_id,
        board_title: f.board_title,
        silicon_id: f.silicon_id,
        silicon_title: f.silicon_title,
        companion_id: f.companion_id,
        companion_title: f.companion_title,
        flash_base: f.flash_base,
        flash_bytes: f.flash_bytes,
        camera: f.camera.is_some(),
        ir: f.ir.is_some(),
        battery: f.battery.is_some(),
        cover: f.cover.is_some(),
        cover_shell: CATALOGUE
            .board(f.board_id)
            .and_then(|b| {
                b.connectors
                    .iter()
                    .find(|c| c.kind == ngfxe_desc::ConnectorKind::FunctionalCover)
            })
            .and_then(|c| c.options.first())
            .map_or("", |a| a.id),
        pop_port: f.pop_port.is_some(),
        panels: f.panels.clone(),
    }
}

/// Every registered board's card, and its face's screen, are the facts its node builds its machine from
/// (`ngfxe_node_upp::board::board_facts`).
#[test]
fn every_registered_boards_card_is_the_facts_its_node_builds_from() {
    let mut n = 0;
    for b in CATALOGUE.boards() {
        let r = ngfxe_catalogue::resolve(&FirmwareIdentity::default(), Some(b.id)).unwrap();
        let facts = board_facts(r.board, r.node, r.silicon, r.companion).unwrap_or_else(|e| panic!("{}: {e}", b.id));
        assert_eq!(board_card(b.id).unwrap(), card_of_facts(&facts), "{}", b.id);
        // the screen is the face's: the view the node builds its display from
        let face = ngfxe_catalogue::face::board_face(&CATALOGUE, b).unwrap();
        let view = facts.lcd.expect("a display").view;
        assert_eq!(face.lcd, [view.cols, view.rows], "{}", b.id);
        n += 1;
    }
    assert!(n >= 2, "the catalogue's boards");
}

/// The keys a face names as plugs are the ones the session's scripts press as plugs.
#[test]
fn a_faces_plugs_are_the_ones_the_sessions_scripts_press_as_plugs() {
    for b in CATALOGUE.boards() {
        let card = board_card(b.id).unwrap();
        let f = face::face_of(&card, None, "");
        let pad = ngfxe_catalogue::face::keypad(b).expect("a keypad");
        let session: Vec<bool> = pad
            .keys
            .iter()
            .map(|k| ngfxe_emu_session::spec::key_kind(k) == ngfxe_emu_session::spec::KeyKind::Plug)
            .collect();
        let window: Vec<bool> = f
            .kinds
            .iter()
            .map(|k| *k == ngfxe_app_model::input::KeyKind::Plug)
            .collect();
        assert_eq!(window, session, "{}: the window's plugs are the scripts'", b.id);
    }
}

/// A synthetic MCU image (`premade::mcu_image`): the header's end pointer, the entry branch (an always-condition B,
/// unless `entry` gives another word), the identity blocks.
fn image(idents: &[&str], size: u32, entry: Option<u32>) -> Vec<u8> {
    let mut img = ngfxe_tests::premade::mcu_image(size, idents);
    if let Some(word) = entry {
        img[0x100..0x104].copy_from_slice(&word.to_be_bytes());
    }
    img
}

/// The identity block of a registered product's build, as its image spells it: the product's designator and a version
/// its pairing takes.
fn idents() -> Vec<String> {
    CATALOGUE
        .products()
        .map(|p| format!("V t0.01\n23-09-26\n{}\n(test)", p.designator))
        .collect()
}

/// A phone's own files are offered where its model keeps any, whatever a computer sends it: a build that takes cards
/// alone has none to read.
#[test]
fn a_phones_files_are_offered_where_its_model_keeps_any() {
    let (mut keep, mut cards_alone) = (0, 0);
    for p in CATALOGUE.products() {
        for b in p.builds.iter().filter(|b| b.content.is_some()) {
            let Some(v) = b.mcu_version() else { continue };
            let id = format!(
                "V {}\n23-09-26\n{}\n(test)",
                ngfxe_catalogue::support::version_text(v),
                p.designator
            );
            // an image of another family's form is read by its own rule
            let Ok(m) = image_machine("mcu.bin", &image(&[&id], 0x4000, None)) else {
                continue;
            };
            assert!(!m.send_ways.is_empty(), "{}: its content facts", b.id);
            assert_eq!(m.files, p.abilities.files.value() == Some(true), "{}", b.id);
            *(if m.files { &mut keep } else { &mut cards_alone }) += 1;
        }
    }
    assert!(
        keep >= 6 && cards_alone >= 1,
        "{keep} keep files, {cards_alone} take cards alone"
    );
}

/// What the image's opener resolves — the session's first step — of the same bytes; a refusal by its words.
fn by_the_opener(name: &str, bytes: &[u8]) -> Result<(BoardCard, Option<String>, String, u64), String> {
    let r = dct4::resolve(&Spec::flash(name, bytes), None).map_err(|e| e.to_string())?;
    Ok((
        r.card.clone(),
        r.ident
            .as_ref()
            .ok()
            .map(|i| format!("{} {} {}", i.product, i.version, i.date)),
        r.resolved.machine_config_id(),
        r.resolved.machine_config_hash(),
    ))
}

/// The shell's refusal of `name` as the session words it.
fn words(name: &str, e: &ResolveError) -> String {
    match e {
        ResolveError::TwoProducts => {
            format!("{name} carries identity blocks for two different products; name the machine with --board")
        }
        ResolveError::Catalogue(refusal) => format!("{name}: {}", refusal.why),
        ResolveError::Other(why) => why.clone(),
    }
}

/// The shell resolves an image exactly as its opener does first (`ngfxe_emu_session::open::dct4::resolve`, what
/// `Session::open` runs): the board, the identity, the machine configuration and its hash, and the entry as
/// `--entry-only` decodes it; each refusal comes in the same order with the same words.
#[test]
fn the_shell_resolves_an_image_as_the_assembly_does() {
    let mut cases: Vec<(String, Vec<u8>)> = Vec::new();
    for (i, id) in idents().iter().enumerate() {
        cases.push((format!("mcu-{i}.bin"), image(&[id], 0x4000, None)));
        // an entry word that is no branch: resolved all the same, its entry not decoded
        cases.push((format!("no-entry-{i}.bin"), image(&[id], 0x4000, Some(0x1234_5678))));
    }
    let all = idents();
    assert!(all.len() >= 2, "two products to disagree");
    cases.push((
        String::from("two-products.bin"),
        image(&[&all[0], &all[1]], 0x4000, None),
    ));
    cases.push((String::from("no-identity.bin"), image(&[], 0x4000, None)));
    cases.push((
        String::from("nobody's.bin"),
        image(&["V 1.00\n01-01-05\nXX-99\n(test)"], 0x4000, None),
    ));
    cases.push((String::from("blank.nor"), vec![0xFF; 0x1000]));
    cases.push((String::from("empty.bin"), Vec::new()));
    let mut resolved = 0;
    let mut refused = 0;
    for (name, bytes) in &cases {
        let shell = image_machine(name, bytes);
        let machine = by_the_opener(name, bytes);
        match (&shell, &machine) {
            (Ok(s), Ok((card, ident, config_id, config_hash))) => {
                assert_eq!(&s.card, card, "{name}");
                let said = s
                    .ident
                    .as_ref()
                    .map(|i| format!("{} {} {}", i.product, i.version, i.date));
                assert_eq!(&said, ident, "{name}");
                assert_eq!((&s.config_id, s.config_hash), (config_id, *config_hash), "{name}");
                // its entry as `--entry-only` decodes it
                let e = dct4::entry_only(name, &Ok(bytes.clone()), true);
                assert_eq!(s.entry, e.entry, "{name}");
                resolved += 1;
            }
            (Err(s), Err(m)) => {
                assert_eq!(&words(name, s), m, "{name}: the same refusal in the same words");
                refused += 1;
            }
            _ => panic!("{name}: the shell says {shell:?}, the opener {machine:?}"),
        }
    }
    assert!(resolved >= 4 && refused >= 5, "{resolved} resolved, {refused} refused");
}
