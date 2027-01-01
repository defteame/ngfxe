// SPDX-License-Identifier: MPL-2.0

//! Every descriptor field that is a hardware fact is a `Fact<T>`, and every fact carries its evidence.
//!
//! The walker below visits every descriptor the catalogue reaches and destructures each struct **exhaustively** (no
//! `..`): a field added to a descriptor type fails to compile here until it is classified as a label, a reference the
//! walker follows, or a fact it checks. A hardware value typed bare could not be passed to [`Walker::fact`], which
//! takes `&Fact<T>`. `cargo xtask check-facts` is the same rule as a lint over the type definitions (its precise
//! statement is in `src/emulator/libs/phones/ngfxe-desc/README.md`); this is its runtime twin over the data.
//!
//! Checked for every fact: a known value cites its source (a source of the product catalog's `sources.yaml` by its
//! id, the catalog itself, or ngfxe's own code: `Cite::names_source`); a contest has at least two candidates, each
//! with its own cited evidence, and a chosen index in range; an unknown says why. The later families' sketches (never
//! registered) are walked by the same rules, their media slots included.
//!
//! And every reference stays on its board: its step and UI nodes, its keys' and connectors' wires, a board link's
//! ends (pins of its nodes), a clock from a node, a media slot's node, the parts it holds (fitted on that node) and the
//! slot a region is a window of (of the same node); no two of its nodes share an id. The sketches' per-board counts
//! (facts, unknown, contested) are pinned.
//!
//! And the machine digest's data side: the walker gathers what documents a value (every title, the parts lists' own
//! words, every reference designator, citation and unknown fact's reason), and no board's encoding
//! (`ngfxe_desc::digest`), registered or sketched, nor any sketch's media slot, holds one of them.

#![cfg(feature = "upp")] // the pinned entries are the upp family's

use std::collections::{BTreeMap, BTreeSet};

use ngfxe_catalogue::CATALOGUE;
use ngfxe_desc::companion::ccont::CcontFacts;
use ngfxe_desc::companion::retu::RetuFacts;
use ngfxe_desc::companion::tahvo::TahvoFacts;
use ngfxe_desc::companion::uem::{
    AdcReading, ChargerLevels, HeadsetLevels, MicGain, RadioRef, SoundOutput, UemFacts, UemSetup, UemThermometer,
    VolumeRef,
};
use ngfxe_desc::light::node_lights;
use ngfxe_desc::media::{MediaKind, MediaSlot};
use ngfxe_desc::soc::mad::{MadPoint, MadRevFacts};
use ngfxe_desc::soc::omap1::{Omap1Point, Omap1RevFacts};
use ngfxe_desc::soc::rap::{RapPoint, RapRevFacts};
use ngfxe_desc::soc::tiku::{TikuPoint, TikuRevFacts};
use ngfxe_desc::soc::upp::{UppPoint, UppRevFacts};
use ngfxe_desc::soc::wd2::{Wd2Point, Wd2RevFacts};
use ngfxe_desc::{
    Abilities, Accessory, Alias, Attach, BatteryPack, Board, Build, BuildPins, CameraHwaPart, CameraModulePart,
    ChargerPart, Clock, ClockGraph, ClockSource, CodecPart, Companion, CompanionFacts, CompanionPart, CompanionSetup,
    CompassPart, Component, Connector, ConnectorPoint, CoreFacts, CoreIds, DspBody, DspFacts, DspProgram, EepromPart,
    Endpoint, Ev, Fact, FactValue, Family, FirmwarePairing, Fitment, FmPart, GlassDetail, GlassLook, ImageIdentity,
    ImageRole, IrPart, Key, KeyMark, KeyPlace, KeySeat, KeySigns, KeyTitle, Keypad, Lead3MegacellFacts, Legality, Link,
    LinkKind, MemPackage, NandPart, NavKey, Node, NorDie, NorGeometry, NorTiming, OmapSubsystemFacts, PackageRule,
    PanelPart, Part, PartRef, PenPace, Pose, PowerKey, Product, RamDie, RfPart, Role, SiliconRev, SocFacts, Stroke,
    Tag, Typing, Variant,
};
use ngfxe_desc::{
    AmplifierPart, BluetoothPart, BuzzerPart, CurrentGaugePart, HallSwitchPart, KeyControllerPart, MmcInterfacePart,
    ResistorPart, TouchControllerPart, UsbControllerPart, UsbSupplyPart, UsbTransceiverPart, WlanPart,
};

#[derive(Default)]
struct Walker {
    failures: Vec<String>,
    /// What documents a value: titles, the parts lists' words, reference designators, citations, unknown reasons.
    prose: Vec<&'static str>,
    /// The text values of facts (a die's marking, a sensor's name …): a text that documents one value may be another
    /// one's value (a sketch die's title is its marking).
    texts: Vec<&'static str>,
    tags: BTreeMap<Tag, usize>,
    /// Every fact the walk reaches (a part fitted at four positions counts four times).
    facts: usize,
    unknown: usize,
    contested: usize,
}

impl Walker {
    fn ev(&mut self, what: &str, ev: &Ev) {
        *self.tags.entry(ev.tag).or_default() += 1;
        self.prose.push(ev.src());
        if !ev.cite().names_source() {
            self.failures.push(format!(
                "{what}: evidence without a namespaced citation: {:?}",
                ev.src()
            ));
        }
    }

    fn fact<T: FactValue>(&mut self, what: &str, f: &Fact<T>) {
        self.facts += 1;
        for (v, _) in f.candidates() {
            if let Some(text) = (&v as &dyn std::any::Any).downcast_ref::<&'static str>() {
                self.texts.push(text);
            }
        }
        match f {
            Fact::Known(_, ev) => self.ev(what, ev),
            Fact::Candidates { values, chosen } => {
                self.contested += 1;
                if values.len() < 2 {
                    self.failures
                        .push(format!("{what}: a contest needs two candidates or more"));
                }
                if *chosen >= values.len() {
                    self.failures
                        .push(format!("{what}: chosen candidate {chosen} out of range"));
                }
                for (_, ev) in *values {
                    self.ev(what, ev);
                }
            }
            Fact::Unknown(why) => {
                self.unknown += 1;
                self.prose.push(*why);
                if why.trim().is_empty() {
                    self.failures.push(format!("{what}: unknown without a reason"));
                }
            }
        }
    }

    fn family(&mut self, f: &Family) {
        let Family {
            name,
            products,
            status: _,
            capabilities,
            // the pins: held to every registered board's digest by `machine_digest.rs`
            machine_digests: _,
        } = f;
        assert!(!name.is_empty());
        self.ev("a family's capabilities", &capabilities.ev);
        for p in *products {
            self.product(p);
        }
    }

    fn product(&mut self, p: &Product) {
        let Product {
            designator,
            names: _,
            label,
            parent,
            aliases,
            boards,
            pairings,
            builds,
            variants,
            reference_variant,
            default_skin: _,
            radio,
            abilities,
            legality,
        } = p;
        self.fact(&format!("{designator}.label"), label);
        if let Some(q) = parent {
            self.product(q);
        }
        for a in *aliases {
            let Alias { designator: d, ev } = a;
            assert!(!d.is_empty());
            self.ev(designator, ev);
        }
        for b in *boards {
            self.board(b);
        }
        for f in *pairings {
            let FirmwarePairing {
                images,
                boards,
                package,
                landmarks: _,
                landmarks_path: _,
                absent,
                dsp: _,
                ev,
            } = f;
            for i in *images {
                let ImageIdentity { role: _, designator: d } = i;
                assert!(!d.is_empty());
            }
            // a node its builds run without is on each of its boards, and is never the step node
            for (b, id) in boards.iter().flat_map(|b| absent.iter().map(move |id| (b, *id))) {
                assert!(b.node(id).is_some(), "{designator}: board {} has no node '{id}'", b.id);
                assert_ne!(b.step_node.id, id, "{designator}: board {}'s step node", b.id);
            }
            if let Some(r) = package {
                let PackageRule {
                    form: _,
                    variant: _,
                    sw_type: _,
                    pm_sources,
                    made,
                    settings,
                    first_start,
                    loader,
                    procedure: _,
                    content_id,
                    ev,
                } = r;
                if let Some(id) = content_id {
                    self.fact(&format!("{designator}.package.content_id"), id);
                    assert_eq!(
                        id.value().map(|v| v.matches('?').count()),
                        Some(1),
                        "{designator}: one place for the letters"
                    );
                }
                self.fact(&format!("{designator}.package.pm_sources"), pm_sources);
                self.fact(&format!("{designator}.package.made"), made);
                if let Some(s) = settings {
                    self.fact(&format!("{designator}.package.settings"), s);
                }
                if let Some(k) = first_start {
                    self.fact(&format!("{designator}.package.first_start"), k);
                    assert!(
                        k.value().is_some_and(|f| !f.keys.is_empty()),
                        "{designator}: a first start with no key"
                    );
                }
                if let Some(l) = loader {
                    self.fact(&format!("{designator}.package.loader"), l);
                    let l = l.value().expect("a loader is stated or left out");
                    assert!(!l.packages.is_empty() && !l.members.is_empty() && !l.of.is_empty());
                    for d in l.packages.iter().map(|p| p.digest).chain([l.digest]) {
                        assert!(d.size > 0 && d.sha256.len() == 64, "{designator}: the loader's digests");
                    }
                }
                self.ev(&format!("{designator}.package"), ev);
            }
            self.ev(designator, ev);
        }
        // a build runs under one pairing of its product, the one whose MCU image carries its designator
        // (`Product::pairing_of`): no two of a product's pairings carry one
        for (k, f) in pairings.iter().enumerate() {
            let d = f.designator(ImageRole::Mcu);
            assert!(
                d.is_none() || pairings[..k].iter().all(|g| g.designator(ImageRole::Mcu) != d),
                "{designator}: two pairings whose MCU image carries {d:?}"
            );
        }
        for b in *builds {
            self.build(b);
        }
        for v in variants.iter().chain(reference_variant) {
            self.variant(designator, v);
        }
        self.fact(&format!("{designator}.radio"), radio);
        let Abilities {
            multimedia,
            java,
            browser,
            html,
            pages_end_browser,
            pages_slow,
            cache_menu,
            long_start_s,
            files,
            lists,
            contacts_in,
            card_menu,
            card_apps_numbered,
            broadcast_menu,
            broadcast_topic_first,
            mail,
            stream,
            special_texts,
            port_wait_s,
            first_settings_s,
            download_slots,
            sync,
            flash_texts,
            upload_menu,
        } = abilities;
        self.fact(&format!("{designator}.abilities.multimedia"), multimedia);
        self.fact(&format!("{designator}.abilities.java"), java);
        self.fact(&format!("{designator}.abilities.browser"), browser);
        self.fact(&format!("{designator}.abilities.html"), html);
        self.fact(&format!("{designator}.abilities.pages_end_browser"), pages_end_browser);
        self.fact(&format!("{designator}.abilities.pages_slow"), pages_slow);
        self.fact(&format!("{designator}.abilities.cache_menu"), cache_menu);
        self.fact(&format!("{designator}.abilities.long_start_s"), long_start_s);
        self.fact(&format!("{designator}.abilities.files"), files);
        self.fact(&format!("{designator}.abilities.lists"), lists);
        self.fact(&format!("{designator}.abilities.contacts_in"), contacts_in);
        self.fact(&format!("{designator}.abilities.card_menu"), card_menu);
        self.fact(
            &format!("{designator}.abilities.card_apps_numbered"),
            card_apps_numbered,
        );
        self.fact(&format!("{designator}.abilities.broadcast_menu"), broadcast_menu);
        self.fact(
            &format!("{designator}.abilities.broadcast_topic_first"),
            broadcast_topic_first,
        );
        self.fact(&format!("{designator}.abilities.mail"), mail);
        self.fact(&format!("{designator}.abilities.stream"), stream);
        self.fact(&format!("{designator}.abilities.special_texts"), special_texts);
        self.fact(&format!("{designator}.abilities.port_wait_s"), port_wait_s);
        self.fact(&format!("{designator}.abilities.first_settings_s"), first_settings_s);
        self.fact(&format!("{designator}.abilities.download_slots"), download_slots);
        self.fact(&format!("{designator}.abilities.sync"), sync);
        self.fact(&format!("{designator}.abilities.flash_texts"), flash_texts);
        self.fact(&format!("{designator}.abilities.upload_menu"), upload_menu);
        for l in *legality {
            self.legality(designator, l);
        }
    }

    fn build(&mut self, b: &Build) {
        let Build {
            id,
            kind: _,
            title: _,
            identity: _,
            variants,
            content: _, // the content caps' facts: ngfxe-products-upp's tests/content.rs
            pins,
            landmarks: _,
            dsp: _,
            dsp_programs,
            accessory_ids,
            status: _,
            ev,
        } = b;
        for v in *variants {
            self.variant(id, v);
        }
        if let Some(t) = accessory_ids {
            self.ev(&format!("{id}.accessory_ids"), &t.ev);
        }
        for p in *dsp_programs {
            let DspProgram {
                slot,
                place,
                code,
                mailbox,
                ev,
            } = p;
            self.fact(&format!("{id}.{}.place", slot.0), place);
            self.fact(&format!("{id}.{}.code", slot.0), code);
            self.fact(&format!("{id}.{}.mailbox", slot.0), mailbox);
            self.ev(&format!("{id}.{}", slot.0), ev);
        }
        if let Some(p) = pins {
            let BuildPins {
                package: _,
                variant_package: _,
                container: _,
                members: _,
                pack_digests: _,
                product_file: _,
                mcu: _,
                board,
                settings,
                ev,
            } = p;
            self.fact(&format!("{id}.pins.settings"), settings);
            self.board(board);
            self.ev(&format!("{id}.pins"), ev);
        }
        self.ev(id, ev);
    }

    fn variant(&mut self, what: &str, v: &Variant) {
        let Variant {
            code,
            group,
            operator: _,
            packs,
            version: _,
            ev,
        } = v;
        self.fact(&format!("{what}.variant.code"), code);
        self.fact(&format!("{what}.variant.group"), group);
        for (_, f) in *packs {
            self.fact(&format!("{what}.variant.pack"), f);
        }
        self.ev(&format!("{what}.variant"), ev);
    }

    fn legality(&mut self, what: &str, l: &Legality) {
        match l {
            Legality::MinSw {
                image: _,
                part,
                version: _,
                spelled: _,
                ev,
            } => {
                if let Some(p) = part {
                    self.part_ref(what, p);
                }
                self.ev(what, ev);
            }
            Legality::Pairing { a, b, ev } => {
                self.component(what, a);
                self.component(what, b);
                self.ev(what, ev);
            }
            Legality::Strap { strap, die, ev } => {
                self.part_ref(what, strap);
                self.silicon(die);
                self.ev(what, ev);
            }
            Legality::HwidRange { image: _, range: _, ev } => self.ev(what, ev),
            Legality::SoftwareUnsupportedDie { image: _, die, ev } => {
                self.silicon(die);
                self.ev(what, ev);
            }
        }
    }

    fn component(&mut self, what: &str, c: &Component) {
        match c {
            Component::Silicon(s) => self.silicon(s),
            Component::Companion(c) => self.companion_part(c),
            Component::Part(p) => self.part_ref(what, p),
        }
    }

    fn board(&mut self, b: &Board) {
        let Board {
            id,
            title,
            hwid,
            nodes,
            links,
            clocks,
            bands,
            step_node,
            ui_node,
            keys,
            battery,
            draw_ma,
            legality,
            bulletins,
            connectors,
            poses,
        } = b;
        self.prose.push(*title);
        self.fact(&format!("{id}.hwid"), hwid);
        self.fact(&format!("{id}.bands"), bands);
        if let Some(b) = battery {
            let BatteryPack {
                name: _,
                capacity_mah,
                r_int_mohm,
            } = b;
            self.fact(&format!("{id}.battery.capacity_mah"), capacity_mah);
            self.fact(&format!("{id}.battery.r_int_mohm"), r_int_mohm);
        }
        self.fact(&format!("{id}.draw_ma"), draw_ma);
        for n in [step_node, ui_node] {
            assert!(
                nodes.iter().any(|m| core::ptr::eq(*m, *n)),
                "{id}: its step and UI nodes are its own"
            );
        }
        for (i, n) in nodes.iter().enumerate() {
            assert!(
                !nodes[..i].iter().any(|m| m.id == n.id),
                "{id}: node id '{}' twice",
                n.id
            );
            self.node(id, n);
        }
        let Keypad {
            keys,
            titles,
            marks,
            places,
            nav,
            typing,
            start_hold_ms,
            off_hold_ms,
            power,
            telephone_start,
            photo_within_ms,
            second,
            strokes,
        } = keys;
        // a board without a key set has no power key to hold
        if !keys.is_empty() {
            self.fact(&format!("{id}.keys.start_hold_ms"), start_hold_ms);
            self.fact(&format!("{id}.keys.off_hold_ms"), off_hold_ms);
            self.fact(&format!("{id}.keys.power"), power);
            self.fact(&format!("{id}.keys.second"), second);
            self.fact(&format!("{id}.keys.nav"), nav);
        }
        // the press that switches a telephone on: of a phone whose power key switches that alone, and of every such one
        if let Some(hold) = telephone_start {
            self.fact(&format!("{id}.keys.telephone_start"), hold);
        }
        if let Some(within) = photo_within_ms {
            self.fact(&format!("{id}.keys.photo_within_ms"), within);
        }
        assert_eq!(
            telephone_start.is_some(),
            power.value() == Some(PowerKey::Telephone),
            "{id}: the press that switches its telephone on"
        );
        // a navigation key for four directions: the set has the four
        if nav.value() != Some(NavKey::Apart) {
            for name in ["up", "down", "left", "right"] {
                assert!(
                    keys.iter().any(|k| k.name == name),
                    "{id}: a navigation key for four directions without '{name}'"
                );
            }
        }
        // a guide's words for a key: a key of the set, once, in words, with the guide and its page
        for (i, t) in titles.iter().enumerate() {
            let KeyTitle { name, title, ev } = t;
            self.prose.push(*title);
            self.ev(&format!("{id}.keys.titles.{name}"), ev);
            assert!(
                keys.iter().any(|k| k.name == *name),
                "{id}: a title for key '{name}', which the set has not"
            );
            assert!(
                !titles[..i].iter().any(|u| u.name == *name),
                "{id}: key '{name}' titled twice"
            );
            assert!(!title.trim().is_empty(), "{id}: key '{name}' titled with no words");
        }
        // a sign of the phone's own on a key: a key of the set, once, with the picture that shows it
        for (i, m) in marks.iter().enumerate() {
            let KeyMark { name, mark: _, ev } = m;
            self.ev(&format!("{id}.keys.marks.{name}"), ev);
            assert!(
                keys.iter().any(|k| k.name == *name),
                "{id}: a sign for key '{name}', which the set has not"
            );
            assert!(
                !marks[..i].iter().any(|u| u.name == *name),
                "{id}: key '{name}' with two signs"
            );
        }
        // a key's place on the phone: a key of the set, once, on no other key's place, with the picture that shows it;
        // a keyboard's key has a size
        for (i, s) in places.iter().enumerate() {
            let KeySeat { name, place, ev } = s;
            self.ev(&format!("{id}.keys.places.{name}"), ev);
            assert!(
                keys.iter().any(|k| k.name == *name),
                "{id}: a place for key '{name}', which the set has not"
            );
            for u in &places[..i] {
                assert!(u.name != *name, "{id}: key '{name}' placed twice");
                assert!(
                    !u.place.meets(*place),
                    "{id}: keys '{}' and '{name}' in one place",
                    u.name
                );
            }
            if let KeyPlace::Keyboard { width, rows, .. } = place {
                assert!(*width > 0 && *rows > 0, "{id}: key '{name}' of no size");
            }
        }
        // what it does with several keys: on keys of the set, each once, under a name that no key has
        for (i, s) in strokes.iter().enumerate() {
            let Stroke {
                name,
                held,
                key,
                times,
                lead_ms,
                ev,
            } = s;
            self.ev(&format!("{id}.keys.strokes.{name}"), ev);
            assert!(*times > 0, "{id}: '{name}' presses nothing");
            for k in held.iter().chain([key]) {
                assert!(
                    keys.iter().any(|x| x.name == *k),
                    "{id}: '{name}' is made with key '{k}', which the set has not"
                );
            }
            assert!(!held.contains(key), "{id}: '{name}' presses a key that it holds");
            assert!(*lead_ms == 0 || !held.is_empty(), "{id}: '{name}' waits for no key");
            assert!(
                !keys.iter().any(|k| k.name == *name) && !strokes[..i].iter().any(|t| t.name == *name),
                "{id}: two of the name '{name}'"
            );
        }
        // a keyboard's signs: on keys of the set, each key once, each sign on one key, in one way
        if let Some(Typing {
            shift,
            third,
            third_apart_ms,
            ctrl,
            programs,
            keys: typing,
            ev,
        }) = typing
        {
            self.ev(&format!("{id}.keys.typing"), ev);
            self.fact(&format!("{id}.keys.typing.third_apart_ms"), third_apart_ms);
            assert!(!shift.is_empty(), "{id}: a keyboard without a Shift key");
            let names = shift.iter().chain([third]).chain(ctrl).chain(*programs).copied();
            let mut seen = BTreeSet::new();
            for name in names.chain(typing.iter().map(|k| k.name)) {
                assert!(
                    keys.iter().any(|k| k.name == name),
                    "{id}: a keyboard's key '{name}', which the set has not"
                );
                assert!(seen.insert(name), "{id}: key '{name}' twice among the keyboard's keys");
            }
            let mut signs = BTreeSet::new();
            for k in *typing {
                let KeySigns {
                    name,
                    alone,
                    shift,
                    third,
                    both,
                } = k;
                for sign in [*alone]
                    .into_iter()
                    .chain(*shift)
                    .chain(third.chars())
                    .chain(both.chars())
                {
                    assert!(!sign.is_control(), "{id}: key '{name}' types no sign");
                    assert!(
                        signs.insert(sign),
                        "{id}: the sign '{sign}' twice, again on key '{name}'"
                    );
                }
            }
        }
        for key in *keys {
            let Key {
                name,
                functions: _,
                wires,
                ev,
            } = key;
            self.ev(&format!("{id}.keys"), ev);
            for (node, _) in *wires {
                assert!(
                    nodes.iter().any(|n| n.id == *node),
                    "{id}: key '{name}' is wired to node '{node}', which the board has not"
                );
            }
        }
        for l in *links {
            // a board link joins pins of the board's own nodes
            for e in [l.a, l.b] {
                let on_board = |n: &Node| nodes.iter().any(|m| core::ptr::eq(*m, n));
                assert!(
                    matches!(e, Endpoint::Node(n, pin) if !pin.is_empty() && on_board(n)),
                    "{id}: a board link's end is not a pin of its nodes"
                );
            }
            self.link(id, l);
        }
        self.clocks(id, clocks, nodes);
        for l in *legality {
            self.legality(id, l);
        }
        for ev in *bulletins {
            self.ev(&format!("{id}.bulletins"), ev);
        }
        for c in *connectors {
            self.connector(id, c, nodes);
        }
        self.poses(id, poses, keys, ui_node, nodes);
    }

    /// The phone's positions: each with an id, a name and evidence, on a switch of the board's own, none told twice; the
    /// displays each shows are the UI node's, the keys reached in it the set's, and none a plug, those unanswered in it
    /// the set's too. The light behind its displays is one of the board's, lit at some level. Every display is seen in
    /// one of them. A single position has no switch to tell of it, several have one each.
    fn poses(&mut self, board: &str, poses: &[Pose], keys: &[Key], ui: &Node, nodes: &[&Node]) {
        let displays = ui.roles().filter(|(_, r)| matches!(r, Role::Display { .. })).count();
        for (i, p) in poses.iter().enumerate() {
            let Pose {
                id,
                title,
                at,
                hold: _,
                displays: shown,
                light,
                commands,
                keys: reached,
                unanswered,
                ev,
            } = p;
            let what = format!("{board}.poses.{id}");
            self.prose.push(*title);
            self.ev(&what, ev);
            assert!(!id.is_empty() && !title.trim().is_empty(), "{what}: no id or no name");
            assert_eq!(at.is_some(), poses.len() > 1, "{what}: a switch for each of several");
            assert!(
                at.is_none_or(|at| nodes.iter().any(|n| n.id == at.node)),
                "{what}: its switch is on no node of the board"
            );
            for q in &poses[..i] {
                assert!(q.id != *id && q.at != *at, "{what}: told twice");
            }
            assert!(
                shown.iter().all(|d| usize::from(*d) < displays),
                "{what}: a display the UI node has not"
            );
            self.fact(&format!("{what}.light"), light);
            if let Some(commands) = commands {
                self.fact(&format!("{what}.commands"), commands);
            }
            for (l, _) in light.candidates() {
                let mut lights = nodes.iter().copied().flat_map(node_lights);
                assert!(
                    (1..=100).contains(&l.usual) && lights.any(|x| x.kind == l.of),
                    "{what}: {l:?} is no light of the board, or never lit"
                );
            }
            for (k, name) in reached.iter().enumerate() {
                let key = keys.iter().find(|key| key.name == *name);
                assert!(
                    key.is_some_and(|key| !key.is_plug()),
                    "{what}: '{name}' is no key of the set"
                );
                assert!(!reached[..k].contains(name), "{what}: key '{name}' twice");
            }
            for (k, name) in unanswered.iter().enumerate() {
                assert!(
                    keys.iter().any(|key| key.name == *name) && !unanswered[..k].contains(name),
                    "{what}: '{name}' is no key of the set, or twice"
                );
            }
        }
        let seen = |d: usize| poses.iter().any(|p| p.displays.iter().any(|s| usize::from(*s) == d));
        assert!(
            poses.is_empty() || (0..displays).all(seen),
            "{board}: a display seen in no position"
        );
    }

    /// A connector: its evidence and each line's and accessory's; its id, line names and accessory titles document it.
    fn connector(&mut self, board: &str, c: &Connector, nodes: &[&Node]) {
        let Connector {
            id,
            kind: _,
            points,
            options,
            default: _,
            ev,
        } = c;
        let what = format!("{board}.connectors.{id}");
        self.ev(&what, ev);
        for p in *points {
            let ConnectorPoint { line, node, at: _, ev } = p;
            self.prose.push(*line);
            self.ev(&format!("{what}.{line}"), ev);
            assert!(
                nodes.iter().any(|n| n.id == *node),
                "{what}: its line {line} reaches node '{node}', which the board has not"
            );
        }
        for a in *options {
            let Accessory {
                id: _,
                title,
                kind: _,
                drawn_lights,
                ev,
            } = a;
            self.prose.push(*title);
            self.ev(&format!("{what}.options"), ev);
            for l in *drawn_lights {
                self.ev(&format!("{what}.options.{}", l.id), &l.ev);
            }
        }
    }

    fn node(&mut self, board: &str, n: &Node) {
        let Node {
            id,
            silicon,
            companions,
            parts,
            links,
            lights,
        } = n;
        let what = format!("{board}.{id}");
        self.silicon(silicon);
        for c in *companions {
            let Companion { part, setup } = c;
            self.companion_part(part);
            match setup {
                CompanionSetup::Uem(s) => self.uem_setup(&what, s),
                CompanionSetup::Unrecorded(ev) => self.ev(&format!("{what}.setup"), ev),
            }
        }
        for p in *parts {
            self.part(&what, p);
        }
        for l in *links {
            self.link(&what, l);
        }
        for l in *lights {
            self.ev(&format!("{what}.lights.{}", l.id), &l.ev);
        }
    }

    fn silicon(&mut self, s: &SiliconRev) {
        let SiliconRev {
            id,
            title,
            soc: _,
            marking,
            nokia_code,
            process,
            package,
            cores,
            dsps,
            facts,
        } = s;
        self.prose.push(*title);
        self.fact(&format!("{id}.marking"), marking);
        self.fact(&format!("{id}.nokia_code"), nokia_code);
        self.fact(&format!("{id}.process"), process);
        self.fact(&format!("{id}.package"), package);
        for c in *cores {
            self.core(id, c);
        }
        for d in *dsps {
            self.dsp(id, d);
        }
        match facts {
            SocFacts::Upp(u) => {
                let UppRevFacts {
                    asic_id,
                    pdram,
                    dsp_window,
                    flash_cs0,
                    flash_raw_alias,
                    entry,
                    genio_pins,
                    genio_float_level,
                    testif_lines,
                    boot_rom_thumb_return,
                    boot_rom_status,
                    timer_start_on_reload,
                    codec_enabled_at_reset,
                    api_ram_bytes,
                    dsp_fast_return,
                    mcu_sound,
                } = u;
                self.fact(&format!("{id}.asic_id"), asic_id);
                self.fact(&format!("{id}.pdram"), pdram);
                self.fact(&format!("{id}.dsp_window"), dsp_window);
                self.fact(&format!("{id}.flash_cs0"), flash_cs0);
                self.fact(&format!("{id}.flash_raw_alias"), flash_raw_alias);
                self.fact(&format!("{id}.entry"), entry);
                self.fact(&format!("{id}.genio_pins"), genio_pins);
                self.fact(&format!("{id}.genio_float_level"), genio_float_level);
                self.fact(&format!("{id}.testif_lines"), testif_lines);
                if let Some(return_mode) = boot_rom_thumb_return {
                    self.fact(&format!("{id}.boot_rom_thumb_return"), return_mode);
                }
                if let Some(status) = boot_rom_status {
                    self.fact(&format!("{id}.boot_rom_status"), status);
                }
                if let Some(start) = timer_start_on_reload {
                    self.fact(&format!("{id}.timer_start_on_reload"), start);
                }
                if let Some(enabled) = codec_enabled_at_reset {
                    self.fact(&format!("{id}.codec_enabled_at_reset"), enabled);
                }
                if let Some(bytes) = api_ram_bytes {
                    self.fact(&format!("{id}.api_ram_bytes"), bytes);
                }
                if let Some(fast) = dsp_fast_return {
                    self.fact(&format!("{id}.dsp_fast_return"), fast);
                }
                if let Some(sound) = mcu_sound {
                    self.fact(&format!("{id}.mcu_sound"), sound);
                }
            }
            SocFacts::Wd2(f) => {
                let Wd2RevFacts {
                    asic_id,
                    core_mv,
                    testif_lines,
                    genio_float_level,
                } = f;
                self.fact(&format!("{id}.asic_id"), asic_id);
                self.fact(&format!("{id}.core_mv"), core_mv);
                self.fact(&format!("{id}.testif_lines"), testif_lines);
                self.fact(&format!("{id}.genio_float_level"), genio_float_level);
            }
            SocFacts::Tiku(f) => {
                let TikuRevFacts {
                    pdram_bytes,
                    boot_rom_bytes,
                    dsp_dpram_bytes,
                    asic_id,
                    ctsi_mcu_banks,
                    ctsi_adsp_bank,
                    testif_lines,
                    genio_float_level,
                } = f;
                self.fact(&format!("{id}.pdram_bytes"), pdram_bytes);
                self.fact(&format!("{id}.boot_rom_bytes"), boot_rom_bytes);
                self.fact(&format!("{id}.dsp_dpram_bytes"), dsp_dpram_bytes);
                self.fact(&format!("{id}.asic_id"), asic_id);
                self.fact(&format!("{id}.ctsi_mcu_banks"), ctsi_mcu_banks);
                self.fact(&format!("{id}.ctsi_adsp_bank"), ctsi_adsp_bank);
                self.fact(&format!("{id}.testif_lines"), testif_lines);
                self.fact(&format!("{id}.genio_float_level"), genio_float_level);
            }
            SocFacts::Omap1(f) => {
                let Omap1RevFacts { boot_rom_bytes } = f;
                self.fact(&format!("{id}.boot_rom_bytes"), boot_rom_bytes);
            }
            SocFacts::Mad(f) => {
                let MadRevFacts {
                    blocks,
                    ext_bytes,
                    irq_lines,
                } = f;
                self.fact(&format!("{id}.blocks"), blocks);
                self.fact(&format!("{id}.ext_bytes"), ext_bytes);
                self.fact(&format!("{id}.irq_lines"), irq_lines);
            }
            SocFacts::Rap(f) => {
                let RapRevFacts {
                    line: _,
                    secure_modules,
                } = f;
                self.fact(&format!("{id}.secure_modules"), secure_modules);
            }
        }
    }

    fn core(&mut self, what: &str, c: &CoreFacts) {
        let CoreFacts { kind, endian, ids } = c;
        self.fact(&format!("{what}.core.kind"), kind);
        self.fact(&format!("{what}.core.endian"), endian);
        match ids {
            CoreIds::None => {}
            CoreIds::Cp15 { midr, ctr } => {
                self.fact(&format!("{what}.core.midr"), midr);
                self.fact(&format!("{what}.core.ctr"), ctr);
            }
        }
    }

    fn dsp(&mut self, what: &str, d: &DspFacts) {
        let DspFacts {
            id: _,
            kind,
            revision,
            role,
            interface,
            accelerators,
            program,
            rom,
            pll,
            body,
        } = d;
        self.fact(&format!("{what}.dsp.kind"), kind);
        self.fact(&format!("{what}.dsp.revision"), revision);
        self.fact(&format!("{what}.dsp.role"), role);
        self.fact(&format!("{what}.dsp.interface"), interface);
        self.fact(&format!("{what}.dsp.accelerators"), accelerators);
        self.fact(&format!("{what}.dsp.program"), program);
        self.fact(&format!("{what}.dsp.rom"), rom);
        self.fact(&format!("{what}.dsp.pll"), pll);
        match body {
            DspBody::Lead3Megacell(m) => {
                let Lead3MegacellFacts {
                    internal_ram,
                    local_map,
                    banks,
                    bank_moves,
                    api_ram,
                    rhea,
                    flash,
                } = m;
                self.fact(&format!("{what}.dsp.internal_ram"), internal_ram);
                self.fact(&format!("{what}.dsp.local_map"), local_map);
                self.fact(&format!("{what}.dsp.banks"), banks);
                self.fact(&format!("{what}.dsp.bank_moves"), bank_moves);
                self.fact(&format!("{what}.dsp.api_ram"), api_ram);
                self.fact(&format!("{what}.dsp.rhea"), rhea);
                self.fact(&format!("{what}.dsp.flash"), flash);
            }
            DspBody::OmapSubsystem(m) => {
                let OmapSubsystemFacts {
                    daram_bytes,
                    saram_bytes,
                    port,
                } = m;
                self.fact(&format!("{what}.dsp.daram_bytes"), daram_bytes);
                self.fact(&format!("{what}.dsp.saram_bytes"), saram_bytes);
                self.fact(&format!("{what}.dsp.port"), port);
            }
            DspBody::Unread(ev) => self.ev(&format!("{what}.dsp.body"), ev),
        }
    }

    fn companion_part(&mut self, c: &CompanionPart) {
        let CompanionPart {
            id,
            title,
            nokia_code,
            model,
            facts,
        } = c;
        self.prose.push(*title);
        self.fact(&format!("{id}.nokia_code"), nokia_code);
        self.fact(&format!("{id}.model"), model);
        match facts {
            CompanionFacts::Uem(u) => {
                let UemFacts {
                    cbus_device,
                    adc_channels,
                    adc_bits,
                    loops,
                } = u;
                self.fact(&format!("{id}.cbus_device"), cbus_device);
                self.fact(&format!("{id}.adc_channels"), adc_channels);
                self.fact(&format!("{id}.adc_bits"), adc_bits);
                self.fact(&format!("{id}.loops"), loops);
            }
            CompanionFacts::Ccont(f) => {
                let CcontFacts { adc_bits, watchdog_s } = f;
                self.fact(&format!("{id}.adc_bits"), adc_bits);
                self.fact(&format!("{id}.watchdog_s"), watchdog_s);
            }
            CompanionFacts::Retu(RetuFacts {
                cbus_device,
                cbus_data_bits,
            })
            | CompanionFacts::Tahvo(TahvoFacts {
                cbus_device,
                cbus_data_bits,
            }) => {
                self.fact(&format!("{id}.cbus_device"), cbus_device);
                self.fact(&format!("{id}.cbus_data_bits"), cbus_data_bits);
            }
        }
    }

    fn uem_setup(&mut self, what: &str, s: &UemSetup) {
        let UemSetup {
            adc,
            charger,
            headset,
            backup,
            lights,
            thermometer,
            buzzer,
            fm_input,
            scale,
            mic_gain,
            earpiece_below_db,
            volume,
            radio,
        } = s;
        for a in *adc {
            let AdcReading {
                channel: _,
                value: _,
                ev,
            } = a;
            self.ev(&format!("{what}.adc"), ev);
        }
        let ChargerLevels {
            vchar_in,
            vchar_out,
            ichar_on,
            ichar_off,
        } = charger;
        for (n, f) in [
            ("vchar_in", vchar_in),
            ("vchar_out", vchar_out),
            ("ichar_on", ichar_on),
            ("ichar_off", ichar_off),
        ] {
            self.fact(&format!("{what}.charger.{n}"), f);
        }
        let HeadsetLevels {
            detect_in,
            detect_out,
            hook_open,
            hook_up,
            hook_down,
        } = headset;
        for (n, f) in [
            ("detect_in", detect_in),
            ("detect_out", detect_out),
            ("hook_open", hook_open),
            ("hook_up", hook_up),
            ("hook_down", hook_down),
        ] {
            self.fact(&format!("{what}.headset.{n}"), f);
        }
        self.fact(&format!("{what}.backup"), backup);
        self.fact(&format!("{what}.lights"), lights);
        if let Some(f) = fm_input {
            self.fact(&format!("{what}.fm_input"), f);
        }
        if let Some(f) = scale {
            self.fact(&format!("{what}.scale"), f);
        }
        if let Some(MicGain { call, clip }) = mic_gain {
            self.fact(&format!("{what}.mic_gain.call"), call);
            if let Some(f) = clip {
                self.fact(&format!("{what}.mic_gain.clip"), f);
            }
        }
        if let Some(f) = earpiece_below_db {
            self.fact(&format!("{what}.earpiece_below_db"), f);
        }
        if let Some(t) = thermometer {
            let UemThermometer {
                supply_channel,
                sense_channel,
                supply_reading,
                r_top_ohm,
                r25_ohm,
                beta_k,
            } = t;
            self.fact(&format!("{what}.thermometer.supply_channel"), supply_channel);
            self.fact(&format!("{what}.thermometer.sense_channel"), sense_channel);
            self.fact(&format!("{what}.thermometer.supply_reading"), supply_reading);
            self.fact(&format!("{what}.thermometer.r_top_ohm"), r_top_ohm);
            self.fact(&format!("{what}.thermometer.r25_ohm"), r25_ohm);
            self.fact(&format!("{what}.thermometer.beta_k"), beta_k);
        }
        if let Some(b) = buzzer {
            let BuzzerPart {
                name: _,
                nokia_code,
                soft,
                bright,
                level,
            } = b;
            self.fact(&format!("{what}.buzzer.nokia_code"), nokia_code);
            self.fact(&format!("{what}.buzzer.level"), level);
            for (n, f) in [("soft", soft), ("bright", bright)] {
                self.fact(&format!("{what}.buzzer.{n}"), f);
                let points = f.value().expect("a buzzer's response");
                assert!(
                    points.windows(2).all(|p| p[0].hz < p[1].hz) && points.iter().any(|p| p.down_db == 0),
                    "{what}.buzzer.{n}: its points rise in Hz, and one is the loudest"
                );
            }
        }
        for (i, r) in volume.iter().enumerate() {
            let VolumeRef {
                name,
                output,
                mic,
                code,
            } = r;
            assert!(!name.is_empty(), "{what}.volume[{i}]: names its sound");
            self.fact(&format!("{what}.volume.{name}.mic"), mic);
            self.fact(&format!("{what}.volume.{name}"), code);
            let max = if *output == SoundOutput::Pa { 23 } else { 25 };
            assert!(
                code.value().is_some_and(|c| c <= max),
                "{what}.volume.{name}: a code of its amplifier's table"
            );
            assert!(
                volume[..i]
                    .iter()
                    .all(|o| (o.output, o.mic.value()) != (*output, mic.value())),
                "{what}.volume.{name}: one reference for each way out"
            );
        }
        for (i, r) in radio.iter().enumerate() {
            let RadioRef {
                name,
                output,
                input,
                code,
                below_db,
            } = r;
            assert!(!name.is_empty(), "{what}.radio[{i}]: names its way out");
            if let Some(f) = input {
                self.fact(&format!("{what}.radio.{name}.input"), f);
            }
            self.fact(&format!("{what}.radio.{name}"), code);
            self.fact(&format!("{what}.radio.{name}.below_db"), below_db);
            assert!(
                below_db.value().is_some_and(|d| d % 2 == 0),
                "{what}.radio.{name}: an even number of dB"
            );
            assert!(
                radio[..i]
                    .iter()
                    .all(|o| (o.output, o.input.is_some()) != (*output, input.is_some())),
                "{what}.radio.{name}: one reference for each way out"
            );
        }
    }

    fn part(&mut self, what: &str, p: &Part) {
        let Part {
            refdes,
            fit,
            attach,
            ev,
        } = p;
        self.fact(&format!("{what}.refdes"), refdes);
        self.prose.extend(refdes.value());
        match fit {
            Fitment::One(p) => self.part_ref(what, p),
            Fitment::Alternatives { parts, default: _, ev } => {
                for p in *parts {
                    self.part_ref(what, p);
                }
                self.ev(what, ev);
            }
            Fitment::NotFitted => {}
        }
        for a in *attach {
            self.attach(what, a);
        }
        self.ev(what, ev);
    }

    fn upp_point(&mut self, what: &str, point: &UppPoint) {
        match point {
            UppPoint::FlashCs0 | UppPoint::CameraSensor | UppPoint::RfBusNoReset => {}
            UppPoint::ExtRam { base, window } => {
                self.fact(&format!("{what}.ram.base"), base);
                self.fact(&format!("{what}.ram.window"), window);
            }
            UppPoint::Lcd { reset_genio, view } => {
                self.fact(&format!("{what}.lcd.reset_genio"), reset_genio);
                self.fact(&format!("{what}.lcd.view"), view);
            }
            UppPoint::Camera { ce_genio } => self.fact(&format!("{what}.camera.ce_genio"), ce_genio),
            UppPoint::Ir {
                sd_genio,
                sd_active_high,
            } => {
                self.fact(&format!("{what}.ir.sd_genio"), sd_genio);
                self.fact(&format!("{what}.ir.sd_active_high"), sd_active_high);
            }
            UppPoint::Cbus { device } => self.fact(&format!("{what}.cbus.device"), device),
            UppPoint::Gauge { device, id } => {
                self.fact(&format!("{what}.gauge.device"), device);
                self.fact(&format!("{what}.gauge.id"), id);
            }
            UppPoint::Amplifier { shutdown_genio } => {
                self.fact(&format!("{what}.amplifier.shutdown_genio"), shutdown_genio);
            }
            UppPoint::HeadsetAmp {
                enable,
                clk,
                data,
                radio_step,
                radio_below_db,
            } => {
                self.fact(&format!("{what}.headset_amp.enable"), enable);
                self.fact(&format!("{what}.headset_amp.clk"), clk);
                self.fact(&format!("{what}.headset_amp.data"), data);
                self.fact(&format!("{what}.headset_amp.radio_step"), radio_step);
                self.fact(&format!("{what}.headset_amp.radio_below_db"), radio_below_db);
                assert!(
                    radio_step.value().is_none_or(|s| s < 32) && radio_below_db.value().is_none_or(|d| d % 2 == 0),
                    "{what}.headset_amp: a step of its 32, and an even number of dB"
                );
            }
            UppPoint::Genio3Wire { wr, clk, data } => {
                self.fact(&format!("{what}.3wire.wr"), wr);
                self.fact(&format!("{what}.3wire.clk"), clk);
                self.fact(&format!("{what}.3wire.data"), data);
            }
            UppPoint::FmWithStatus {
                wr,
                clk,
                data,
                status,
                reference,
                reference_hz,
            } => {
                self.fact(&format!("{what}.fm.wr"), wr);
                self.fact(&format!("{what}.fm.clk"), clk);
                self.fact(&format!("{what}.fm.data"), data);
                self.fact(&format!("{what}.fm.status"), status);
                self.fact(&format!("{what}.fm.reference"), reference);
                self.fact(&format!("{what}.fm.reference_hz"), reference_hz);
            }
            UppPoint::RfBus {
                reset_genio,
                reset_active_high,
            } => {
                self.fact(&format!("{what}.rfbus.reset_genio"), reset_genio);
                self.fact(&format!("{what}.rfbus.reset_active_high"), reset_active_high);
            }
        }
    }

    fn attach(&mut self, what: &str, a: &Attach) {
        match a {
            Attach::Upp(point) => self.upp_point(what, point),
            Attach::Wd2(point) => match point {
                Wd2Point::FlashBank { base } | Wd2Point::Sdram { base } => self.fact(&format!("{what}.base"), base),
                Wd2Point::Mmc => {}
                Wd2Point::MmcLp3928 { en1, en2 } => {
                    self.fact(&format!("{what}.mmc.en1"), en1);
                    self.fact(&format!("{what}.mmc.en2"), en2);
                }
                Wd2Point::Ccp { clock, i2c, enable } => {
                    self.fact(&format!("{what}.ccp.clock"), clock);
                    self.fact(&format!("{what}.ccp.i2c"), i2c);
                    self.fact(&format!("{what}.ccp.enable"), enable);
                }
                Wd2Point::Dif { view, reset } => {
                    self.fact(&format!("{what}.dif.view"), view);
                    self.fact(&format!("{what}.dif.reset"), reset);
                }
                Wd2Point::RfBus { reset, txp } => {
                    self.fact(&format!("{what}.rfbus.reset"), reset);
                    self.fact(&format!("{what}.rfbus.txp"), txp);
                }
                Wd2Point::Cbus { device, id, interrupt } => {
                    self.fact(&format!("{what}.cbus.device"), device);
                    self.fact(&format!("{what}.cbus.id"), id);
                    if let Some(pin) = interrupt {
                        self.fact(&format!("{what}.cbus.interrupt"), pin);
                    }
                }
                Wd2Point::CbusBluetooth { device, interrupt } => {
                    self.fact(&format!("{what}.cbus.device"), device);
                    self.fact(&format!("{what}.cbus.interrupt"), interrupt);
                }
                Wd2Point::FlashUsb {
                    base,
                    interrupt,
                    reset,
                    suspend,
                    wakeup,
                    vbus,
                } => {
                    self.fact(&format!("{what}.flash_usb.base"), base);
                    self.fact(&format!("{what}.flash_usb.interrupt"), interrupt);
                    self.fact(&format!("{what}.flash_usb.reset"), reset);
                    self.fact(&format!("{what}.flash_usb.suspend"), suspend);
                    self.fact(&format!("{what}.flash_usb.wakeup"), wakeup);
                    self.fact(&format!("{what}.flash_usb.vbus"), vbus);
                }
                Wd2Point::Pins { carries: _, pins } => self.fact(&format!("{what}.pins"), pins),
            },
            Attach::Tiku(point) => match point {
                TikuPoint::Nor { base } | TikuPoint::Sdram { base } => self.fact(&format!("{what}.base"), base),
                TikuPoint::Nand { cs, interrupt } => {
                    self.fact(&format!("{what}.nand.cs"), cs);
                    self.fact(&format!("{what}.nand.interrupt"), interrupt);
                }
                TikuPoint::Mmc { supply } => self.fact(&format!("{what}.mmc.supply"), supply),
                TikuPoint::Dif { view, reset, tearing } => {
                    self.fact(&format!("{what}.dif.view"), view);
                    self.fact(&format!("{what}.dif.reset"), reset);
                    self.fact(&format!("{what}.dif.tearing"), tearing);
                }
                TikuPoint::Ccp { clock, i2c, shutdown } => {
                    self.fact(&format!("{what}.ccp.clock"), clock);
                    self.fact(&format!("{what}.ccp.i2c"), i2c);
                    self.fact(&format!("{what}.ccp.shutdown"), shutdown);
                }
                TikuPoint::Usb { control } => self.fact(&format!("{what}.usb.control"), control),
                TikuPoint::RfBus { reset, pa_mode } => {
                    self.fact(&format!("{what}.rfbus.reset"), reset);
                    self.fact(&format!("{what}.rfbus.pa-mode"), pa_mode);
                }
                TikuPoint::Cbus { device } => self.fact(&format!("{what}.cbus.device"), device),
                TikuPoint::Pins { carries: _, pins } => self.fact(&format!("{what}.pins"), pins),
            },
            Attach::Omap1(point) => self.omap1_point(what, point),
            Attach::Mad(point) => match point {
                MadPoint::Flash { base } | MadPoint::Sram { base } => self.fact(&format!("{what}.base"), base),
                MadPoint::Lcd { reset_genio, cd, view } => {
                    self.fact(&format!("{what}.lcd.reset_genio"), reset_genio);
                    self.fact(&format!("{what}.lcd.cd"), cd);
                    self.fact(&format!("{what}.lcd.view"), view);
                }
                MadPoint::Codec { bus } => self.fact(&format!("{what}.codec.bus"), bus),
                MadPoint::Eeprom { genio } => self.fact(&format!("{what}.eeprom.genio"), genio),
                MadPoint::RfBus => {}
            },
            Attach::Rap(point) => match point {
                RapPoint::MemNor | RapPoint::MemDram | RapPoint::MemNand | RapPoint::Card | RapPoint::Vissi => {}
            },
        }
    }

    fn omap1_point(&mut self, what: &str, point: &Omap1Point) {
        match point {
            Omap1Point::Emifs { cs } => self.fact(&format!("{what}.emifs.cs"), cs),
            Omap1Point::DiskOnChip { cs, irq_gpio } => {
                self.fact(&format!("{what}.mdoc.cs"), cs);
                if let Some(irq_gpio) = irq_gpio {
                    self.fact(&format!("{what}.mdoc.irq_gpio"), irq_gpio);
                }
            }
            Omap1Point::Lcd { view, cs, reset_gpio } => {
                self.fact(&format!("{what}.lcd.view"), view);
                self.fact(&format!("{what}.lcd.cs"), cs);
                self.fact(&format!("{what}.lcd.reset_gpio"), reset_gpio);
            }
            Omap1Point::UwireLcd { cs, reset_gpio, view } => {
                self.fact(&format!("{what}.uwire.cs"), cs);
                self.fact(&format!("{what}.uwire.reset_gpio"), reset_gpio);
                self.fact(&format!("{what}.uwire.view"), view);
            }
            Omap1Point::Codec { address } => self.fact(&format!("{what}.codec.address"), address),
            Omap1Point::Amplifier { port } => self.fact(&format!("{what}.amplifier.port"), port),
            Omap1Point::KeyController {
                address,
                irq_mpuio,
                reset_gpio,
            } => {
                self.fact(&format!("{what}.key_controller.address"), address);
                self.fact(&format!("{what}.key_controller.irq_mpuio"), irq_mpuio);
                self.fact(&format!("{what}.key_controller.reset_gpio"), reset_gpio);
            }
            Omap1Point::Camera {
                address,
                identity,
                supplies,
            } => {
                self.fact(&format!("{what}.camera.address"), address);
                if let Some(identity) = identity {
                    self.fact(&format!("{what}.camera.identity"), identity);
                }
                if let Some(supplies) = supplies {
                    self.fact(&format!("{what}.camera.supplies"), supplies);
                }
            }
            Omap1Point::Bluetooth {
                uart,
                reset_gpio,
                wake_gpio,
                host_wake_mpuio,
            } => {
                self.fact(&format!("{what}.bluetooth.uart"), uart);
                self.fact(&format!("{what}.bluetooth.reset_gpio"), reset_gpio);
                self.fact(&format!("{what}.bluetooth.wake_gpio"), wake_gpio);
                self.fact(&format!("{what}.bluetooth.host_wake_mpuio"), host_wake_mpuio);
            }
            Omap1Point::Infrared { uart } => self.fact(&format!("{what}.infrared.uart"), uart),
            Omap1Point::Wlan {
                cs,
                irq_mpuio,
                power_gpio,
                reset_gpio,
            } => {
                self.fact(&format!("{what}.wlan.cs"), cs);
                self.fact(&format!("{what}.wlan.irq_mpuio"), irq_mpuio);
                self.fact(&format!("{what}.wlan.power_gpio"), power_gpio);
                self.fact(&format!("{what}.wlan.reset_gpio"), reset_gpio);
            }
            Omap1Point::Mmc { host } => self.fact(&format!("{what}.mmc.host"), host),
            Omap1Point::CardSupply { gpio } => self.fact(&format!("{what}.card_supply.gpio"), gpio),
            Omap1Point::Touch {
                cs,
                irq_mpuio,
                film,
                pace,
            } => {
                self.fact(&format!("{what}.touch.cs"), cs);
                self.fact(&format!("{what}.touch.irq_mpuio"), irq_mpuio);
                self.fact(&format!("{what}.touch.film"), film);
                self.fact(&format!("{what}.touch.pace"), pace);
                // an app lays a finger's way out by it: without it the display takes no touch
                let paced = pace.value().is_some_and(|p| {
                    let PenPace {
                        place_ms,
                        step,
                        stand_ms,
                        lifted_ms,
                    } = p;
                    [place_ms, step, stand_ms, lifted_ms].iter().all(|n| *n > 0)
                });
                assert!(paced, "{what}: a display that takes touch says how it is read");
            }
            Omap1Point::UsbSupply { gpio } => self.fact(&format!("{what}.usb_supply.gpio"), gpio),
            Omap1Point::DoorSwitch { mpuio } => self.fact(&format!("{what}.door_switch.mpuio"), mpuio),
            Omap1Point::PullUp { gpio } => self.fact(&format!("{what}.pull_up.gpio"), gpio),
            Omap1Point::Emiff | Omap1Point::Nand => {}
        }
    }

    fn wlan(&mut self, what: &str, x: &WlanPart) {
        let WlanPart {
            name: _,
            nokia_code,
            model,
        } = x;
        self.fact(&format!("{what}.wlan.nokia_code"), nokia_code);
        self.fact(&format!("{what}.wlan.model"), model);
    }

    fn usb_transceiver(&mut self, what: &str, x: &UsbTransceiverPart) {
        let UsbTransceiverPart {
            name: _,
            nokia_code,
            model,
        } = x;
        self.fact(&format!("{what}.usb_transceiver.nokia_code"), nokia_code);
        self.fact(&format!("{what}.usb_transceiver.model"), model);
    }

    fn usb_supply(&mut self, what: &str, x: &UsbSupplyPart) {
        let UsbSupplyPart { name: _, nokia_code } = x;
        self.fact(&format!("{what}.usb_supply.nokia_code"), nokia_code);
    }

    fn usb_controller(&mut self, what: &str, x: &UsbControllerPart) {
        let UsbControllerPart {
            name: _,
            nokia_code,
            model,
        } = x;
        self.fact(&format!("{what}.usb_controller.nokia_code"), nokia_code);
        self.fact(&format!("{what}.usb_controller.model"), model);
    }

    fn key_controller(&mut self, what: &str, x: &KeyControllerPart) {
        let KeyControllerPart {
            name: _,
            nokia_code,
            model,
        } = x;
        self.fact(&format!("{what}.key_controller.nokia_code"), nokia_code);
        self.fact(&format!("{what}.key_controller.model"), model);
    }

    fn touch_controller(&mut self, what: &str, x: &TouchControllerPart) {
        let TouchControllerPart {
            name: _,
            nokia_code,
            model,
        } = x;
        self.fact(&format!("{what}.touch_controller.nokia_code"), nokia_code);
        self.fact(&format!("{what}.touch_controller.model"), model);
    }

    fn hall_switch(&mut self, what: &str, x: &HallSwitchPart) {
        let HallSwitchPart { name: _, nokia_code } = x;
        self.fact(&format!("{what}.hall_switch.nokia_code"), nokia_code);
    }

    fn resistor(&mut self, what: &str, x: &ResistorPart) {
        let ResistorPart { name: _, ohms } = x;
        self.fact(&format!("{what}.resistor.ohms"), ohms);
    }

    fn part_ref(&mut self, what: &str, p: &PartRef) {
        match p {
            PartRef::Mem(m) => {
                let MemPackage {
                    nokia_code,
                    desc,
                    vendor_die,
                    nor,
                    ram,
                } = m;
                self.fact(&format!("{what}.mem.nokia_code"), nokia_code);
                self.fact(&format!("{what}.mem.desc"), desc);
                self.prose.extend(desc.value());
                self.fact(&format!("{what}.mem.vendor_die"), vendor_die);
                if let Some(n) = nor {
                    let NorDie {
                        title,
                        jedec,
                        geometry,
                        timing,
                    } = n;
                    self.prose.push(*title);
                    self.fact(&format!("{what}.nor.jedec"), jedec);
                    let NorGeometry {
                        title,
                        regions,
                        total_bytes,
                        bank_bytes,
                    } = geometry;
                    self.prose.push(*title);
                    self.fact(&format!("{what}.nor.regions"), regions);
                    self.fact(&format!("{what}.nor.total_bytes"), total_bytes);
                    self.fact(&format!("{what}.nor.bank_bytes"), bank_bytes);
                    let NorTiming {
                        program_ns,
                        erase_us,
                        erase_small_us,
                        suspend_ns,
                    } = timing;
                    for f in [program_ns, erase_us, erase_small_us, suspend_ns] {
                        self.fact(&format!("{what}.nor.timing"), f);
                    }
                }
                if let Some(r) = ram {
                    let RamDie { title, bytes, kind } = r;
                    self.prose.push(*title);
                    self.fact(&format!("{what}.ram.bytes"), bytes);
                    self.fact(&format!("{what}.ram.kind"), kind);
                }
            }
            PartRef::Panel(x) => {
                let PanelPart {
                    id: _,
                    title,
                    model,
                    ram,
                    glass,
                } = x;
                self.prose.push(*title);
                self.fact(&format!("{what}.panel.model"), model);
                self.fact(&format!("{what}.panel.ram"), ram);
                if let Some(GlassLook {
                    pitch_um,
                    round_um,
                    unlit,
                    lit,
                    detail,
                }) = glass
                {
                    self.fact(&format!("{what}.panel.glass.pitch"), pitch_um);
                    self.fact(&format!("{what}.panel.glass.round"), round_um);
                    self.fact(&format!("{what}.panel.glass.unlit"), unlit);
                    self.fact(&format!("{what}.panel.glass.lit"), lit);
                    let GlassDetail {
                        line_um,
                        shadow,
                        grain,
                        own_light_pct,
                        clear_permille,
                    } = detail;
                    self.fact(&format!("{what}.panel.glass.line"), line_um);
                    self.fact(&format!("{what}.panel.glass.shadow"), shadow);
                    self.fact(&format!("{what}.panel.glass.grain"), grain);
                    self.fact(&format!("{what}.panel.glass.own_light"), own_light_pct);
                    self.fact(&format!("{what}.panel.glass.clear"), clear_permille);
                }
            }
            PartRef::CameraHwa(x) => {
                let CameraHwaPart {
                    id: _,
                    title,
                    nokia_code,
                    model,
                } = x;
                self.prose.push(*title);
                self.fact(&format!("{what}.hwa.nokia_code"), nokia_code);
                self.fact(&format!("{what}.hwa.model"), model);
            }
            PartRef::CameraModule(x) => {
                let CameraModulePart {
                    title,
                    nokia_code,
                    sensor,
                    size,
                } = x;
                self.prose.push(*title);
                self.fact(&format!("{what}.camera.nokia_code"), nokia_code);
                self.fact(&format!("{what}.camera.sensor"), sensor);
                self.fact(&format!("{what}.camera.size"), size);
            }
            PartRef::Ir(x) => {
                let IrPart { name: _, nokia_code } = x;
                self.fact(&format!("{what}.ir.nokia_code"), nokia_code);
            }
            PartRef::Fm(x) => {
                let FmPart {
                    name: _,
                    nokia_code,
                    write_level,
                    status,
                } = x;
                self.fact(&format!("{what}.fm.nokia_code"), nokia_code);
                self.fact(&format!("{what}.fm.write_level"), write_level);
                self.fact(&format!("{what}.fm.status"), status);
            }
            PartRef::Compass(x) => {
                let CompassPart {
                    name: _,
                    nokia_code,
                    sensor,
                    sensor_code,
                    id,
                    counts_per_mgauss,
                    model,
                } = x;
                self.fact(&format!("{what}.compass.nokia_code"), nokia_code);
                self.fact(&format!("{what}.compass.sensor"), sensor);
                self.fact(&format!("{what}.compass.sensor_code"), sensor_code);
                self.fact(&format!("{what}.compass.id"), id);
                self.fact(&format!("{what}.compass.counts_per_mgauss"), counts_per_mgauss);
                self.fact(&format!("{what}.compass.model"), model);
            }
            PartRef::Nand(x) => {
                let NandPart {
                    title,
                    nokia_code,
                    kind,
                    bytes,
                    model,
                } = x;
                self.prose.push(*title);
                self.fact(&format!("{what}.nand.nokia_code"), nokia_code);
                self.fact(&format!("{what}.nand.kind"), kind);
                self.fact(&format!("{what}.nand.bytes"), bytes);
                self.fact(&format!("{what}.nand.model"), model);
            }
            PartRef::Rf(x) => {
                let RfPart {
                    name: _,
                    nokia_code,
                    model,
                    version,
                    tx_lead,
                    rx_delay,
                } = x;
                self.fact(&format!("{what}.rf.nokia_code"), nokia_code);
                self.fact(&format!("{what}.rf.model"), model);
                self.fact(&format!("{what}.rf.version"), version);
                if let Some(lead) = tx_lead {
                    self.fact(&format!("{what}.rf.tx_lead"), lead);
                }
                if let Some(delay) = rx_delay {
                    self.fact(&format!("{what}.rf.rx_delay"), delay);
                }
            }
            PartRef::Eeprom(x) => {
                let EepromPart {
                    title,
                    nokia_code,
                    bytes,
                    model,
                } = x;
                self.prose.push(*title);
                self.fact(&format!("{what}.eeprom.nokia_code"), nokia_code);
                self.fact(&format!("{what}.eeprom.bytes"), bytes);
                self.fact(&format!("{what}.eeprom.model"), model);
            }
            PartRef::Codec(x) => {
                let CodecPart {
                    name: _,
                    nokia_code,
                    model,
                } = x;
                self.fact(&format!("{what}.codec.nokia_code"), nokia_code);
                self.fact(&format!("{what}.codec.model"), model);
            }
            PartRef::Charger(x) => {
                let ChargerPart {
                    name: _,
                    nokia_code,
                    model,
                } = x;
                self.fact(&format!("{what}.charger.nokia_code"), nokia_code);
                self.fact(&format!("{what}.charger.model"), model);
            }
            PartRef::Bluetooth(x) => {
                let BluetoothPart {
                    name: _,
                    nokia_code,
                    model,
                } = x;
                self.fact(&format!("{what}.bluetooth.nokia_code"), nokia_code);
                self.fact(&format!("{what}.bluetooth.model"), model);
            }
            PartRef::Wlan(x) => self.wlan(what, x),
            PartRef::CurrentGauge(x) => {
                let CurrentGaugePart {
                    name: _,
                    nokia_code,
                    model,
                } = x;
                self.fact(&format!("{what}.current_gauge.nokia_code"), nokia_code);
                self.fact(&format!("{what}.current_gauge.model"), model);
            }
            PartRef::MmcInterface(x) => {
                let MmcInterfacePart { name: _, nokia_code } = x;
                self.fact(&format!("{what}.mmc_interface.nokia_code"), nokia_code);
            }
            PartRef::UsbTransceiver(x) => self.usb_transceiver(what, x),
            PartRef::UsbController(x) => self.usb_controller(what, x),
            PartRef::UsbSupply(x) => self.usb_supply(what, x),
            PartRef::Amplifier(x) => {
                let AmplifierPart {
                    name: _,
                    nokia_code,
                    model,
                    gain_q16,
                    level_q16,
                } = x;
                self.fact(&format!("{what}.amplifier.nokia_code"), nokia_code);
                self.fact(&format!("{what}.amplifier.model"), model);
                self.fact(&format!("{what}.amplifier.gain_q16"), gain_q16);
                self.fact(&format!("{what}.amplifier.level_q16"), level_q16);
            }
            PartRef::KeyController(x) => self.key_controller(what, x),
            PartRef::TouchController(x) => self.touch_controller(what, x),
            PartRef::HallSwitch(x) => self.hall_switch(what, x),
            PartRef::Resistor(x) => self.resistor(what, x),
        }
    }

    /// A media slot of `board`: on one of its nodes, its parts fitted on that node, a region a window of a slot of
    /// that node.
    fn media(&mut self, board: &Board, s: &MediaSlot) {
        let MediaSlot {
            name,
            node,
            kind,
            source: _,
            ev,
        } = s;
        let what = format!("{}.{name}", node.id);
        assert!(
            board.nodes.iter().any(|n| core::ptr::eq(*n, *node)),
            "{what}: its node is not one of {}'s",
            board.id
        );
        match kind {
            MediaKind::Parts(parts) => {
                assert!(!parts.is_empty(), "{what}: a medium of no part");
                for p in *parts {
                    assert!(
                        node.parts.iter().any(|q| core::ptr::eq(*q, *p)),
                        "{what}: a part its node does not fit"
                    );
                }
            }
            MediaKind::Region { of, offset, bytes } => {
                assert!(core::ptr::eq(of.node, *node), "{what}: a region of another node's slot");
                self.fact(&format!("{what}.offset"), offset);
                self.fact(&format!("{what}.bytes"), bytes);
            }
            MediaKind::OnDie { bytes } => self.fact(&format!("{what}.bytes"), bytes),
            MediaKind::Card { at } => self.attach(&what, at),
        }
        self.ev(&what, ev);
    }

    fn link(&mut self, what: &str, l: &Link) {
        let Link { kind, a, b, ev } = l;
        match kind {
            LinkKind::NetDelay { ns } => self.fact(&format!("{what}.link.delay"), ns),
            LinkKind::Xbus { baud, start_ms } => {
                self.fact(&format!("{what}.link.baud"), baud);
                if let Some(f) = start_ms {
                    self.fact(&format!("{what}.link.start_ms"), f);
                }
            }
            _ => {}
        }
        for e in [a, b] {
            if let Endpoint::Node(n, _) = e {
                assert!(!n.id.is_empty());
            }
        }
        self.ev(&format!("{what}.link"), ev);
    }

    /// A board's clocks: each one's rate, a derived clock from a clock of the graph, a node's from a node of the board.
    fn clocks(&mut self, what: &str, g: &ClockGraph, nodes: &[&Node]) {
        let ClockGraph { master_hz, clocks } = g;
        self.fact(&format!("{what}.master_hz"), master_hz);
        for c in *clocks {
            let Clock {
                id,
                role: _,
                hz,
                source,
            } = c;
            self.fact(&format!("{what}.clock.{id}"), hz);
            match source {
                ClockSource::Crystal => {}
                ClockSource::Derived(from) => assert!(
                    clocks.iter().any(|c| std::ptr::eq(*c, *from)),
                    "{what}: {id} derives from a clock off the graph"
                ),
                ClockSource::Node(n) => assert!(
                    nodes.iter().any(|m| std::ptr::eq(*m, *n)),
                    "{what}: {id} comes from a node not on the board"
                ),
            }
        }
    }
}

/// The later families' sketches keep the registered boards' rules: the same walk over their products and media, each
/// board's media slots on that board.
#[test]
fn the_sketches_keep_the_same_rules() {
    let mut w = Walker::default();
    for p in ngfxe_products_sketches::PRODUCTS {
        w.product(p);
    }
    for (b, media) in ngfxe_products_sketches::BOARDS {
        for s in media {
            w.media(b, s);
        }
    }
    assert!(w.failures.is_empty(), "{:#?}", w.failures);
    // mostly unknown, often contested, and every tag in use but [R]: the sketches' last secondary-source fact, the
    // RAPGSM's Lead3 PH3, is a manual's -- a sketch cites its product catalog folder's cells
    assert!(
        w.unknown > w.contested && w.contested > 10,
        "{} unknown, {} contested",
        w.unknown,
        w.contested
    );
    for tag in [Tag::C, Tag::D, Tag::S, Tag::U] {
        assert!(w.tags.get(&tag).is_some_and(|n| *n > 0), "{tag:?} used");
    }
}

/// `BOARDS` holds every sketch board once, in product order; each board's walk, media slots included, reaches the facts
/// pinned here: all of them (a part fitted at four positions counts four times), the unknown ones, the contested ones.
/// A count that moves says what the data did.
#[test]
fn every_sketch_board_is_listed_and_its_facts_counted() {
    use ngfxe_products_sketches::{BOARDS, PRODUCTS};
    let listed: Vec<&str> = BOARDS.iter().map(|(b, _)| b.id).collect();
    let boards: Vec<&str> = PRODUCTS.iter().flat_map(|p| p.boards.iter().map(|b| b.id)).collect();
    assert_eq!(listed, boards, "BOARDS: every sketch board, in PRODUCTS' order");
    for (b, _) in BOARDS {
        assert!(
            PRODUCTS.iter().any(|p| p.boards.iter().any(|x| core::ptr::eq(*x, b))),
            "{}: a board of a sketch product",
            b.id
        );
    }
    let counts: Vec<(&str, usize, usize, usize)> = BOARDS
        .iter()
        .map(|(b, media)| {
            let mut w = Walker::default();
            w.board(b);
            for s in *media {
                w.media(b, s);
            }
            assert!(w.failures.is_empty(), "{:#?}", w.failures);
            (b.id, w.facts, w.unknown, w.contested)
        })
        .collect();
    assert_eq!(
        counts,
        [
            ("nhl10-8214", 113, 63, 7),
            ("nhm5", 104, 52, 0),
            ("nse1-up8r", 81, 40, 0),
            ("nse1-up8p", 81, 40, 0),
            ("rm356", 45, 28, 1),
            ("rm84", 84, 39, 4),
            ("rm86", 44, 27, 0),
        ],
        "(board, facts, unknown, contested)"
    );
}

/// The `tiku` family's products (registered only under feature `tiku`) keep the registered boards' rules whatever this
/// build enables: the same walk over their products and the family's own media slot (the first board's card,
/// `rh12::MMC`).
#[test]
fn the_tiku_family_keeps_the_same_rules() {
    use ngfxe_products_tiku::products::rh12;
    let mut w = Walker::default();
    for p in ngfxe_products_tiku::PRODUCTS {
        w.product(p);
    }
    w.media(&rh12::RH12_0660, &rh12::MMC);
    assert!(w.failures.is_empty(), "{:#?}", w.failures);
    assert!(
        w.unknown > 0 && w.contested > 0,
        "{} unknown, {} contested",
        w.unknown,
        w.contested
    );
}

/// The `wd2` family's products (registered only under feature `wd2`) keep the registered boards' rules whatever this
/// build enables, including the MMC socket on each board.
#[test]
fn the_wd2_family_keeps_the_same_rules() {
    use ngfxe_products_wd2::products::{nhl10, rh51};
    let mut w = Walker::default();
    for p in ngfxe_products_wd2::PRODUCTS {
        w.product(p);
    }
    w.media(&nhl10::NHL10_8414, &nhl10::MMC);
    w.media(&rh51::RH51_R1, &rh51::MMC);
    assert!(w.failures.is_empty(), "{:#?}", w.failures);
    assert!(
        w.unknown > 0 && w.contested > 0,
        "{} unknown, {} contested",
        w.unknown,
        w.contested
    );
}

/// The `upp-omap1` family's products (registered only under feature `upp-omap1`) keep the registered boards' rules
/// whatever this build enables: the same walk over their products and the family's own media slots, both nodes'.
#[test]
fn the_upp_omap1_family_keeps_the_same_rules() {
    use ngfxe_products_upp_omap1::products::{ra2, rm12};
    let mut w = Walker::default();
    for p in ngfxe_products_upp_omap1::PRODUCTS {
        w.product(p);
    }
    for (b, media) in [(&ra2::RA2_R1, ra2::MEDIA), (&rm12::RM12_R1, rm12::MEDIA)] {
        for s in media {
            w.media(b, s);
        }
    }
    assert!(w.failures.is_empty(), "{:#?}", w.failures);
    assert!(
        w.unknown > 0 && w.contested > 0,
        "{} unknown, {} contested",
        w.unknown,
        w.contested
    );
}

#[test]
fn every_hardware_fact_carries_its_evidence() {
    let mut w = Walker::default();
    for f in CATALOGUE.families {
        w.family(f);
    }
    assert!(w.failures.is_empty(), "{:#?}", w.failures);
    // The census (a change in it is a change in the evidence; the numbers are the walk's, repeats included).
    let total: usize = w.tags.values().sum();
    assert!(total > 200, "{total} cited values");
    assert!(w.contested >= 4, "the contested ASIC ids and the A-die's JEDEC triple");
    assert!(w.unknown >= 5, "the unknowns are first-class");
    for tag in [Tag::C, Tag::D, Tag::S, Tag::U, Tag::R] {
        assert!(w.tags.get(&tag).is_some_and(|n| *n > 0), "{tag:?} used");
    }
}

/// The bytes of an encoding.
struct Bytes(Vec<u8>);

impl ngfxe_desc::digest::Sink for Bytes {
    fn write(&mut self, bytes: &[u8]) {
        self.0.extend_from_slice(bytes);
    }
}

fn encoded<T: ngfxe_desc::DigestRecord + ?Sized>(value: &T) -> Vec<u8> {
    let mut out = Bytes(Vec::new());
    ngfxe_desc::digest::encode(value, &mut out);
    out.0
}

/// The machine digest's data side: no title, parts list's words, reference designator, citation or unknown fact's
/// reason held by the catalogue, the sketches or the `tiku`, `wd2` or `upp-omap1` family is in any board's encoding or
/// media slot: what documents a value never moves a digest. Texts under eight bytes are left out (a short designator
/// such as `D450` may be a substring of a value by chance), as is a text that is also a fact's value (a sketch die's
/// title is its marking). The negative controls of `tests/machine_digest.rs` change those on the registered boards.
#[test]
fn no_board_s_digest_holds_what_documents_a_value() {
    let mut w = Walker::default();
    for f in CATALOGUE.families {
        w.family(f);
    }
    for p in ngfxe_products_sketches::PRODUCTS
        .iter()
        .chain(ngfxe_products_tiku::PRODUCTS)
        .chain(ngfxe_products_wd2::PRODUCTS)
        .chain(ngfxe_products_upp_omap1::PRODUCTS)
    {
        w.product(p);
    }
    let mut encodings: Vec<(String, Vec<u8>)> = CATALOGUE.boards().map(|b| (b.id.to_owned(), encoded(b))).collect();
    for p in ngfxe_products_tiku::PRODUCTS
        .iter()
        .chain(ngfxe_products_wd2::PRODUCTS)
        .chain(ngfxe_products_upp_omap1::PRODUCTS)
    {
        encodings.extend(p.boards.iter().map(|b| (b.id.to_owned(), encoded(*b))));
    }
    {
        use ngfxe_products_tiku::products::rh12;
        w.media(&rh12::RH12_0660, &rh12::MMC);
        encodings.push((format!("{}.{}", rh12::MMC.node.id, rh12::MMC.name), encoded(&rh12::MMC)));
    }
    {
        use ngfxe_products_wd2::products::rh51;
        w.media(&rh51::RH51_R1, &rh51::MMC);
        encodings.push((format!("{}.{}", rh51::MMC.node.id, rh51::MMC.name), encoded(&rh51::MMC)));
    }
    {
        use ngfxe_products_upp_omap1::products::{ra2, rm12};
        for (b, media) in [(&ra2::RA2_R1, ra2::MEDIA), (&rm12::RM12_R1, rm12::MEDIA)] {
            for s in media {
                w.media(b, s);
                encodings.push((format!("{}.{}", s.node.id, s.name), encoded(s)));
            }
        }
    }
    for (b, media) in ngfxe_products_sketches::BOARDS {
        encodings.push((b.id.to_owned(), encoded(b)));
        for s in media {
            w.media(b, s);
            encodings.push((format!("{}.{}", s.node.id, s.name), encoded(*s)));
        }
    }
    let texts = std::mem::take(&mut w.texts);
    w.prose.retain(|p| p.len() >= 8 && !texts.contains(p));
    w.prose.sort_unstable();
    w.prose.dedup();
    assert!(w.prose.len() > 100, "{} texts", w.prose.len());
    for (what, bytes) in &encodings {
        for p in &w.prose {
            assert!(
                !bytes.windows(p.len()).any(|x| x == p.as_bytes()),
                "{what}'s encoding holds {p:?}"
            );
        }
    }
}
