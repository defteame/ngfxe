// SPDX-License-Identifier: MPL-2.0

//! The register's shape: every row cites sources that exist, carries evidence and a deciding test, and says where it
//! stands; the status table covers the four registers' 64 bits once each; the rows the tests name by id are present.

use std::collections::BTreeSet;

use ngfxe_c55x_deltas::{
    Access, ENTRIES, Kind, Role, SOURCES, ST_ALIAS_MMRS, ST_MMRS, STATUS_BITS, Standing, StatusBit, Tag, entry,
    lead3_bit, rev2_bit, source, status_bit, status_index, status_register,
};

#[test]
fn ids_are_unique_and_prefixed() {
    let mut seen = BTreeSet::new();
    for e in ENTRIES {
        assert!(seen.insert(e.id), "duplicate id {}", e.id);
        let retired = e.kind == Kind::Retired;
        assert_eq!(
            e.id.starts_with("X-"),
            retired,
            "{}: X- marks a retired row, L3- a delta, R2- a fact of the revision-2 cores",
            e.id
        );
        assert!(
            retired || e.id.starts_with("L3-") || e.id.starts_with("R2-"),
            "{}",
            e.id
        );
        assert_eq!(e.standing == Standing::Retired, retired, "{}", e.id);
    }
}

#[test]
fn every_row_has_evidence_from_a_known_source_and_a_test() {
    for e in ENTRIES {
        assert!(!e.evidence.is_empty(), "{} has no evidence", e.id);
        for f in e.evidence {
            assert!(source(f.source).is_some(), "{} cites unknown source {}", e.id, f.source);
            assert!(!f.fact.is_empty(), "{}", e.id);
        }
        assert!(
            !e.title.is_empty() && !e.hypothesis.is_empty() && !e.test.is_empty(),
            "{}",
            e.id
        );
        if e.standing == Standing::Open {
            assert_ne!(e.test, "none", "{}: an open row needs its deciding test", e.id);
        }
    }
}

#[test]
fn sources_are_unique_and_ti_documents_pinned() {
    let mut seen = BTreeSet::new();
    for s in SOURCES {
        assert!(seen.insert(s.id), "duplicate source {}", s.id);
        if s.id.starts_with("SP") || s.id.starts_with("SWPU") {
            assert_eq!(s.sha256.len(), 64, "{} is pinned by SHA-256", s.id);
            assert!(
                s.sha256
                    .bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()),
                "{}",
                s.id
            );
            assert!(s.at.starts_with("https://"), "{}", s.id);
        }
    }
}

#[test]
fn patterns_are_in_ti_notation() {
    // four-character groups of 0, 1, E, x and TI's field letters, separated by spaces; alternatives by ';' or '/'
    for e in ENTRIES
        .iter()
        .filter(|e| !e.pattern.is_empty() && e.kind != Kind::Clarification)
    {
        for alt in e.pattern.split([';', '/']) {
            let body = alt.split('(').next().unwrap_or("").trim();
            let body = body.split(" except ").next().unwrap_or("");
            for g in body.split_whitespace() {
                assert_eq!(g.len(), 4, "{}: group {g:?} in {:?}", e.id, e.pattern);
                assert!(g.bytes().all(|b| b.is_ascii_alphanumeric()), "{}: {g:?}", e.id);
            }
        }
    }
}

#[test]
fn the_first_rows_are_there() {
    // the rows the register started with: the survey's and the image census's findings
    for id in [
        "L3-MDP-K7",
        "L3-MDP-LOAD",
        "L3-MDP-STORE",
        "L3-NOP16",
        "L3-5E-FREE",
        "L3-XAR",
        "L3-OVERLAP-SUB",
        "L3-OVERLAP-MOV",
        "L3-SD-FAMILY",
        "L3-SD-8A",
        "L3-SD-8D",
        "L3-SD-8F",
        "L3-FREE-HEADS",
        "X-78-1001",
        "X-B9",
        "X-RESET-FALLTHROUGH",
        "X-UNMAPPED",
        "L3-MMR-2C",
        "L3-MMR-2D",
        "L3-MMR-37",
        "L3-MMR-5C",
        "L3-MMR-05",
        "L3-MMR-1F",
        "L3-MMR-RSVD",
        "L3-INTM-BIT10",
        "L3-ST1-LAYOUT",
        "L3-ST1-BIT5",
        "L3-ST0-LAYOUT",
        "L3-ALIAS-OPEN",
        "L3-CDP-PAGE",
        "L3-IDLE-ICR0",
        "L3-CIRC-BSA",
        "L3-MEM-INTERNAL",
        "L3-MEM-API",
    ] {
        assert!(entry(id).is_some(), "missing {id}");
    }
    assert_eq!(entry("L3-XAR").map(|e| e.standing), Some(Standing::Stop));
}

#[test]
fn the_rows_added_since_are_there() {
    // MMR 0x05 (the critical-section trial's finding): a fresh core's CPL = 0 made @5 an MMR access
    let mmr = entry("X-MMR-05").expect("X-MMR-05");
    assert_eq!((mmr.kind, mmr.standing), (Kind::Retired, Standing::Retired));
    // the 9Eh XCC's pairing (the P unit's request); both settled by the core against its reference
    let xcc = entry("L3-XCC-9E").expect("L3-XCC-9E");
    assert_eq!(
        (xcc.kind, xcc.standing, xcc.tag),
        (Kind::Clarification, Standing::Adopted, Tag::D)
    );
    assert!(xcc.evidence.iter().any(|f| f.source == "firmware" && f.tag == Tag::C));
    // AADD K8, SP moves SP alone (the bare boot) and family A's bad return: one row, adopted, the patent's and the
    // firmware's evidence beside the manual's
    let stack = entry("L3-STACK").expect("L3-STACK");
    assert_eq!(
        (stack.kind, stack.standing, stack.tag),
        (Kind::Behaviour, Standing::Adopted, Tag::D)
    );
    for (source, tag) in [
        ("SPRU371F", Tag::C),
        ("US6658578", Tag::R),
        ("firmware", Tag::C),
        ("firmware", Tag::D),
        ("bare-boot", Tag::D),
    ] {
        assert!(
            stack.evidence.iter().any(|f| f.source == source && f.tag == tag),
            "L3-STACK: no {source} [{tag:?}]"
        );
    }
    // MOV TAx, HI(ACx) clears ACx(15-0) -- the manual's page silent, its sibling's example and the firmware's compiled
    // idioms deciding it
    let hi = entry("L3-MOV-HI-TA").expect("L3-MOV-HI-TA");
    assert_eq!(
        (hi.kind, hi.standing, hi.tag),
        (Kind::Clarification, Standing::Adopted, Tag::D)
    );
    for (source, tag) in [("SPRU374G", Tag::C), ("firmware", Tag::C), ("firmware", Tag::D)] {
        assert!(
            hi.evidence.iter().any(|f| f.source == source && f.tag == tag),
            "L3-MOV-HI-TA: no {source} [{tag:?}]"
        );
    }
    // a soft-dual packet's second member reading an MMR through its Ymem: the bus error, the packet gone on from --
    // both documents' bus and the WD2 build's tone routine; the word given is the core's choice
    let ymem = entry("L3-SD-YMEM-MMR").expect("L3-SD-YMEM-MMR");
    assert_eq!(
        (ymem.kind, ymem.standing, ymem.tag),
        (Kind::Behaviour, Standing::Adopted, Tag::D)
    );
    for source in ["US6658578", "SPRU371F", "wd2-firmware"] {
        assert!(
            ymem.evidence.iter().any(|f| f.source == source),
            "L3-SD-YMEM-MMR: no {source}"
        );
    }
    // The same of revision 2's dual instructions: the manual's bus error and a video filter that reads through a list's
    // end
    let y2 = entry("R2-YMEM-MMR").expect("R2-YMEM-MMR");
    assert_eq!(
        (y2.kind, y2.standing, y2.tag),
        (Kind::Behaviour, Standing::Adopted, Tag::D)
    );
    for (source, tag) in [("SPRU371F", Tag::C), ("omap-coders", Tag::C), ("omap-coders", Tag::D)] {
        assert!(
            y2.evidence.iter().any(|f| f.source == source && f.tag == tag),
            "R2-YMEM-MMR: no {source} [{tag:?}]"
        );
    }
    // MMR 0x05 reads 0 -- the patent's and the manual's reserved word, read through the speech encoder's null table
    // pointer; the value chosen, a write still stopping
    let m05 = entry("L3-MMR-05").expect("L3-MMR-05");
    assert_eq!(
        (m05.kind, m05.standing, m05.tag),
        (Kind::Mmr, Standing::Adopted, Tag::S)
    );
    for (source, tag) in [
        ("US6658578", Tag::R),
        ("SPRU371F", Tag::C),
        ("firmware", Tag::C),
        ("firmware", Tag::D),
    ] {
        assert!(
            m05.evidence.iter().any(|f| f.source == source && f.tag == tag),
            "L3-MMR-05: no {source} [{tag:?}]"
        );
    }
    // MMR 0x1F reads 0 -- the manual's reserved word, read by the enhanced full rate's pointer update whose product is
    // dead; the value chosen, a write still stopping
    let m1f = entry("L3-MMR-1F").expect("L3-MMR-1F");
    assert_eq!(
        (m1f.kind, m1f.standing, m1f.tag),
        (Kind::Mmr, Standing::Adopted, Tag::S)
    );
    for (source, tag) in [("SPRU371F", Tag::C), ("firmware", Tag::C), ("firmware", Tag::D)] {
        assert!(
            m1f.evidence.iter().any(|f| f.source == source && f.tag == tag),
            "L3-MMR-1F: no {source} [{tag:?}]"
        );
    }
    // MMRs 0x4E-0x5F read 0 under the Lead3 -- the adaptive multi-rate's activation reads them through a table pointer
    // still 0; L3-MMR-5C's stop adopted into it
    let rsvd = entry("L3-MMR-RSVD").expect("L3-MMR-RSVD");
    assert_eq!(
        (rsvd.kind, rsvd.standing, rsvd.tag),
        (Kind::Mmr, Standing::Adopted, Tag::S)
    );
    for (source, tag) in [
        ("SPRU371F", Tag::C),
        ("US6658578", Tag::R),
        ("firmware", Tag::C),
        ("firmware", Tag::D),
    ] {
        assert!(
            rsvd.evidence.iter().any(|f| f.source == source && f.tag == tag),
            "L3-MMR-RSVD: no {source} [{tag:?}]"
        );
    }
    assert_eq!(entry("L3-MMR-5C").map(|e| e.standing), Some(Standing::Adopted));
    // revision 2's reserved words too: an OMAP phone's rate converter
    let r2 = entry("R2-MMR-RSVD").expect("R2-MMR-RSVD");
    assert_eq!((r2.kind, r2.standing, r2.tag), (Kind::Mmr, Standing::Adopted, Tag::S));
    for (source, tag) in [("SPRU371F", Tag::C), ("omap-coders", Tag::C), ("omap-coders", Tag::D)] {
        assert!(
            r2.evidence.iter().any(|f| f.source == source && f.tag == tag),
            "R2-MMR-RSVD: no {source} [{tag:?}]"
        );
    }
    // RPTC read under a single repeat -- the manual forbids it, and a reset handler's copy list without an end does it;
    // the value chosen, a write still stopping
    let rptc = entry("L3-RPTC-READ").expect("L3-RPTC-READ");
    assert_eq!(
        (rptc.kind, rptc.standing, rptc.tag),
        (Kind::Mmr, Standing::Adopted, Tag::S)
    );
    for (source, tag) in [("SPRU374G", Tag::C), ("firmware", Tag::C), ("firmware", Tag::D)] {
        assert!(
            rptc.evidence.iter().any(|f| f.source == source && f.tag == tag),
            "L3-RPTC-READ: no {source} [{tag:?}]"
        );
    }
    // A bit-reversed pointer configured circular moves, its index held to no buffer -- the manual's note and its two
    // readings against the firmware's FFT, its boot call and the replay it makes audible
    let rc = entry("L3-REV-CIRC").expect("L3-REV-CIRC");
    assert_eq!(
        (rc.kind, rc.standing, rc.tag),
        (Kind::Behaviour, Standing::Adopted, Tag::D)
    );
    for (source, tag) in [
        ("SPRU371F", Tag::C),
        ("SPRU371F", Tag::D),
        ("firmware", Tag::C),
        ("firmware", Tag::D),
    ] {
        assert!(
            rc.evidence.iter().any(|f| f.source == source && f.tag == tag),
            "L3-REV-CIRC: no {source} [{tag:?}]"
        );
    }
    assert!(rc.hypothesis.contains("held to no buffer"));
    assert!(rc.hypothesis.contains("revision 2 reads the note the same way"));
    // on revision 2 too: the FFT of an OMAP phone's audio framework
    let rr = entry("R2-REV-CIRC").expect("R2-REV-CIRC");
    assert_eq!(
        (rr.kind, rr.standing, rr.tag),
        (Kind::Behaviour, Standing::Adopted, Tag::D)
    );
    for (source, tag) in [("SPRU371F", Tag::C), ("omap-coders", Tag::C), ("omap-coders", Tag::D)] {
        assert!(
            rr.evidence.iter().any(|f| f.source == source && f.tag == tag),
            "R2-REV-CIRC: no {source} [{tag:?}]"
        );
    }
    assert!(rr.hypothesis.contains("held to no buffer"));
    // A circular pointer's index is held to no range -- the manual's contract and the patent's algorithm against two
    // firmwares' speech filters, whose pointer to AC3H lies outside whatever buffer BK47 holds
    let ci = entry("L3-CIRC-INDEX").expect("L3-CIRC-INDEX");
    assert_eq!(
        (ci.kind, ci.standing, ci.tag),
        (Kind::Behaviour, Standing::Adopted, Tag::D)
    );
    for (source, tag) in [
        ("SPRU371F", Tag::C),
        ("US6363470", Tag::R),
        ("firmware", Tag::C),
        ("firmware", Tag::D),
    ] {
        assert!(
            ci.evidence.iter().any(|f| f.source == source && f.tag == tag),
            "L3-CIRC-INDEX: no {source} [{tag:?}]"
        );
    }
    assert!(ci.hypothesis.contains("R2-CIRC-INDEX"));
    // The same on revision 2: the patent's algorithm and a music decoder's filter, whose pointer stands at its ring's
    // size
    let ri = entry("R2-CIRC-INDEX").expect("R2-CIRC-INDEX");
    assert_eq!(
        (ri.kind, ri.standing, ri.tag),
        (Kind::Behaviour, Standing::Adopted, Tag::D)
    );
    for (source, tag) in [
        ("SPRU371F", Tag::C),
        ("US6363470", Tag::R),
        ("omap-coders", Tag::C),
        ("omap-coders", Tag::D),
    ] {
        assert!(
            ri.evidence.iter().any(|f| f.source == source && f.tag == tag),
            "R2-CIRC-INDEX: no {source} [{tag:?}]"
        );
    }
    // A programmed step of the whole buffer -- the manual's bound and the patent's algorithm against a ring's reader,
    // which steps back by the fill of a full ring
    let cs = entry("L3-CIRC-STEP").expect("L3-CIRC-STEP");
    assert_eq!(
        (cs.kind, cs.standing, cs.tag),
        (Kind::Behaviour, Standing::Adopted, Tag::D)
    );
    for (source, tag) in [
        ("SPRU371F", Tag::C),
        ("US6363470", Tag::R),
        ("firmware", Tag::C),
        ("firmware", Tag::D),
    ] {
        assert!(
            cs.evidence.iter().any(|f| f.source == source && f.tag == tag),
            "L3-CIRC-STEP: no {source} [{tag:?}]"
        );
    }
    assert!(cs.hypothesis.contains("a longer one still stops"));
    assert!(cs.hypothesis.contains("R2-CIRC-STEP"));
    // Revision 2's own rule for the step: a music decoder's filter, whose step is its ring and two words more
    let rs = entry("R2-CIRC-STEP").expect("R2-CIRC-STEP");
    assert_eq!(
        (rs.kind, rs.standing, rs.tag),
        (Kind::Behaviour, Standing::Adopted, Tag::D)
    );
    for (source, tag) in [
        ("SPRU371F", Tag::C),
        ("US6363470", Tag::R),
        ("omap-coders", Tag::C),
        ("omap-coders", Tag::D),
    ] {
        assert!(
            rs.evidence.iter().any(|f| f.source == source && f.tag == tag),
            "R2-CIRC-STEP: no {source} [{tag:?}]"
        );
    }
    assert!(rs.hypothesis.contains("the core stops"));
    // A pair writing one data word in one phase with one value writes it once -- the manual's rule against the downlink
    // speech processing's clearing loop, whose two pointers meet in the middle
    let ow = entry("L3-PAIR-ONE-WORD").expect("L3-PAIR-ONE-WORD");
    assert_eq!(
        (ow.kind, ow.standing, ow.tag),
        (Kind::Behaviour, Standing::Adopted, Tag::D)
    );
    for (source, tag) in [("SPRU374G", Tag::C), ("firmware", Tag::C), ("firmware", Tag::D)] {
        assert!(
            ow.evidence.iter().any(|f| f.source == source && f.tag == tag),
            "L3-PAIR-ONE-WORD: no {source} [{tag:?}]"
        );
    }
    assert!(ow.hypothesis.contains("two values"));
    assert!(ow.hypothesis.contains("one member's own two writes of a word"));
    assert!(ow.hypothesis.contains("revision 2 keeps the manual's rule"));
    // A status bit both halves of a pair write in one phase -- the manual's undefined value, and family B's packet path
    // runs such a pair (CARRY, dead two instructions on): the second's value, counted; the value [S]
    let ps = entry("L3-PAIR-STATUS").expect("L3-PAIR-STATUS");
    assert_eq!(
        (ps.kind, ps.standing, ps.tag),
        (Kind::Behaviour, Standing::Adopted, Tag::S)
    );
    for (source, tag) in [("SPRU374G", Tag::C), ("firmware", Tag::C), ("gprs-run", Tag::D)] {
        assert!(
            ps.evidence.iter().any(|f| f.source == source && f.tag == tag),
            "L3-PAIR-STATUS: no {source} [{tag:?}]"
        );
    }
    assert!(ps.evidence.iter().any(|f| f.fact.contains("0x84D64F")));
    assert!(ps.hypothesis.contains("the second member's value"));
    assert!(ps.hypothesis.contains("revision 2 keeps the manual's undefined value"));
    // but for CARRY, which a revision-2 phone's MP3 decoder writes in both halves of a pair
    let pc = entry("R2-PAIR-CARRY").expect("R2-PAIR-CARRY");
    assert_eq!(
        (pc.kind, pc.standing, pc.tag),
        (Kind::Behaviour, Standing::Adopted, Tag::S)
    );
    for (source, tag) in [("SPRU374G", Tag::C), ("omap-coders", Tag::C), ("omap-coders", Tag::D)] {
        assert!(
            pc.evidence.iter().any(|f| f.source == source && f.tag == tag),
            "R2-PAIR-CARRY: no {source} [{tag:?}]"
        );
    }
    assert!(pc.hypothesis.contains("Any other status bit written twice"));
    // two operands that move one pointer alike move it once, as on the Lead3: two speech encoders of the same phones
    let om = entry("R2-DUAL-ONE-MOD").expect("R2-DUAL-ONE-MOD");
    assert_eq!(
        (om.kind, om.standing, om.tag),
        (Kind::Behaviour, Standing::Adopted, Tag::D)
    );
    for (source, tag) in [("SPRU374G", Tag::C), ("omap-coders", Tag::C), ("omap-coders", Tag::D)] {
        assert!(
            om.evidence.iter().any(|f| f.source == source && f.tag == tag),
            "R2-DUAL-ONE-MOD: no {source} [{tag:?}]"
        );
    }
    assert!(om.hypothesis.contains("at two values stop"));
    // and a circular pointer of a buffer of no words is linear: the narrowband one of the two encoders
    let cz = entry("R2-CIRC-ZERO").expect("R2-CIRC-ZERO");
    assert_eq!(
        (cz.kind, cz.standing, cz.tag),
        (Kind::Behaviour, Standing::Adopted, Tag::D)
    );
    for (source, tag) in [("US6363470", Tag::R), ("omap-coders", Tag::C), ("omap-coders", Tag::D)] {
        assert!(
            cz.evidence.iter().any(|f| f.source == source && f.tag == tag),
            "R2-CIRC-ZERO: no {source} [{tag:?}]"
        );
    }
    // MPYMU multiplies unsigned -- the suffix's definition and the compiled runtime's 32-bit multiply
    let u = entry("L3-MPYMU").expect("L3-MPYMU");
    assert_eq!(
        (u.kind, u.standing, u.tag),
        (Kind::Clarification, Standing::Adopted, Tag::D)
    );
    for (source, tag) in [("SPRU374G", Tag::C), ("firmware", Tag::C), ("firmware", Tag::D)] {
        assert!(
            u.evidence.iter().any(|f| f.source == source && f.tag == tag),
            "L3-MPYMU: no {source} [{tag:?}]"
        );
    }
}

#[test]
fn the_status_table_covers_each_bit_once() {
    assert_eq!(STATUS_BITS.len(), 64);
    let mut seen = BTreeSet::new();
    for b in &STATUS_BITS {
        assert!(b.bit < 16);
        assert!(seen.insert((b.mmr, b.bit)), "{} bit {}", b.register, b.bit);
        assert!(!b.rev2.is_empty() && !b.evidence.is_empty());
    }
    for (reg, mmr) in [("ST0_55", 0x02), ("ST1_55", 0x03), ("ST2_55", 0x4B), ("ST3_55", 0x04)] {
        assert_eq!(
            STATUS_BITS.iter().filter(|b| b.register == reg && b.mmr == mmr).count(),
            16,
            "{reg}"
        );
    }
}

#[test]
fn revision_2s_columns_are_figure_2_16s() {
    // SPRU371F Figure 2-16 as a whole: 13 bits reset to 1, 4 read-only, 11 protected at the aliases
    let set = |f: fn(&StatusBit) -> bool| {
        STATUS_BITS
            .iter()
            .filter(|b| f(b))
            .map(|b| (b.register, b.bit))
            .collect::<BTreeSet<_>>()
    };
    let at = |list: &[(&'static str, u8)]| list.iter().copied().collect::<BTreeSet<_>>();
    assert_eq!(
        set(|b| b.rev2_reset),
        at(&[
            ("ST0_55", 11),
            ("ST0_55", 12),
            ("ST0_55", 13),
            ("ST1_55", 5),
            ("ST1_55", 8),
            ("ST1_55", 11),
            ("ST1_55", 13),
            ("ST2_55", 12),
            ("ST2_55", 13),
            ("ST2_55", 14),
            ("ST3_55", 10),
            ("ST3_55", 11),
            ("ST3_55", 12),
        ])
    );
    assert_eq!(
        set(|b| b.rev2_access == Access::ReadOnly),
        at(&[("ST2_55", 9), ("ST2_55", 13), ("ST2_55", 14), ("ST3_55", 3)])
    );
    assert_eq!(
        set(|b| b.rev2_protected),
        at(&[
            ("ST0_55", 13),
            ("ST0_55", 14),
            ("ST0_55", 15),
            ("ST1_55", 5),
            ("ST1_55", 10),
            ("ST3_55", 5),
            ("ST3_55", 7),
            ("ST3_55", 12),
            ("ST3_55", 13),
            ("ST3_55", 14),
            ("ST3_55", 15),
        ])
    );
}

#[test]
fn each_role_carries_its_name_and_tag() {
    let rev2_names: BTreeSet<&str> = STATUS_BITS.iter().map(|b| b.rev2).collect();
    let mut names = BTreeSet::new();
    for b in &STATUS_BITS {
        let at = format!("{} bit {}", b.register, b.bit);
        if !b.lead3.is_empty() {
            assert!(names.insert(b.lead3), "{at}: {} twice", b.lead3);
            assert_ne!(b.tag, Tag::U, "{at} names a Lead3 bit without evidence");
        }
        match b.role {
            Role::Rev2 if b.tag == Tag::U => assert!(b.lead3.is_empty(), "{at}"),
            Role::Rev2 => assert_eq!(
                b.lead3, b.rev2,
                "{at}: a revision-2 bit the use bears out keeps its name"
            ),
            Role::Moved => {
                assert!(!b.lead3.is_empty() && b.lead3 != b.rev2, "{at}");
                assert!(rev2_names.contains(b.lead3), "{at}: {} is no revision-2 bit", b.lead3);
            }
            Role::IdleRequest(n) => {
                assert_eq!((b.register, b.bit), ("ST3_55", n), "{at}");
                assert_eq!(b.lead3, format!("IDLE_REQ{n}"), "{at}");
            }
            Role::Mode | Role::Latched | Role::Vacated => assert!(b.lead3.is_empty(), "{at}"),
        }
        // a vacated position's revision-2 bit lives elsewhere on the Lead3
        if b.role == Role::Vacated {
            assert!(
                lead3_bit(b.rev2).is_some_and(|m| m.role == Role::Moved),
                "{at}: where did {} go?",
                b.rev2
            );
        }
    }
}

#[test]
fn intm_is_st1_bit_10_and_the_aliases_map() {
    let intm = status_bit(0x03, 10).unwrap();
    assert_eq!(
        (intm.lead3, intm.tag, intm.rev2, intm.role),
        ("INTM", Tag::D, "M40", Role::Moved)
    );
    assert_eq!(
        status_bit(0x03, 11).map(|b| b.role),
        Some(Role::Vacated),
        "revision 2's INTM position"
    );
    // the protected aliases address the same bits
    assert_eq!(status_bit(0x07, 10), Some(intm));
    assert_eq!(status_bit(0x1D, 13).map(|b| b.register), Some("ST3_55"));
    assert_eq!(status_bit(0x06, 0).map(|b| b.register), Some("ST0_55"));
    assert_eq!(status_register(0x07), 0x03);
    // the idle handshake and the cache clear are named by their use
    assert_eq!(lead3_bit("IDLE_REQ0").map(|b| (b.mmr, b.bit)), Some((0x04, 0)));
    assert_eq!(lead3_bit("IDLE_REQ1").map(|b| b.role), Some(Role::IdleRequest(1)));
    assert_eq!(
        lead3_bit("CACLR").map(|b| (b.mmr, b.bit, b.tag)),
        Some((0x04, 13, Tag::D))
    );
}

/// The status registers' addresses are the rows' keys: `STn_55`'s rows carry `ST_MMRS[n]`, each alias maps to the
/// register it views, and `status_index` finds a register's place through its address or its alias's, and nothing else.
#[test]
fn the_status_addresses_key_the_rows() {
    for b in &STATUS_BITS {
        let n = usize::from(b.register.as_bytes()[2] - b'0');
        assert_eq!(b.register, format!("ST{n}_55"));
        assert_eq!(b.mmr, ST_MMRS[n], "{b:?}");
    }
    for (alias, reg) in ST_ALIAS_MMRS.into_iter().zip([0x02, 0x03, 0x04]) {
        assert_eq!(status_register(alias), reg);
    }
    for a in 0..=u8::MAX {
        let want = ST_MMRS
            .iter()
            .position(|&m| m == a)
            .or_else(|| ST_ALIAS_MMRS.iter().position(|&m| m == a).map(|i| [0, 1, 3][i]));
        assert_eq!(status_index(a), want.map(|i| i as u8), "{a:#04x}");
    }
}

/// The `const` lookups by name find the first row bearing the name, as a search of the table does: every Lead3 and
/// revision-2 name, and names no row bears (the rows compared whole: no two share a register and a bit).
#[test]
fn the_name_lookups_are_the_tables_search() {
    let names = STATUS_BITS
        .iter()
        .flat_map(|b| [b.lead3, b.rev2])
        .chain(["", "NOPE", "INTM ", "intm"]);
    for name in names {
        let lead3 = STATUS_BITS.iter().find(|b| !b.lead3.is_empty() && b.lead3 == name);
        let rev2 = STATUS_BITS.iter().find(|b| b.rev2 == name);
        // a row's register and bit are its identity
        assert_eq!(lead3_bit(name), lead3, "{name}");
        assert_eq!(rev2_bit(name), rev2, "{name}");
    }
}

#[test]
fn st0_and_st1_hold_the_lead3_layout_not_revision_2s() {
    // L3-ST1-LAYOUT and L3-ST0-LAYOUT: the positions the firmware's use derives
    for (name, mmr, bit) in [
        ("SXMD", 0x03, 0),
        ("CPL", 0x03, 8),
        ("ARMS", 0x03, 9),
        ("INTM", 0x03, 10),
        ("TC1", 0x02, 9),
        ("TC2", 0x02, 10),
        ("ACOV0", 0x02, 12),
        ("ACOV1", 0x02, 13),
    ] {
        let b = lead3_bit(name).unwrap_or_else(|| panic!("{name}"));
        assert_eq!((b.mmr, b.bit, b.tag, b.role), (mmr, bit, Tag::D, Role::Moved), "{name}");
    }
    // revision 2's CPL and ARMS positions are vacated; bit 5 is an arithmetic mode, not C54CM
    for (mmr, bit, role) in [(0x03, 14, Role::Vacated), (0x4B, 15, Role::Vacated)] {
        let b = status_bit(mmr, bit).unwrap();
        assert!(b.lead3.is_empty() && b.role == role, "{} bit {bit}", b.register);
    }
    assert!(entry("L3-ST1-BIT5").is_some_and(|e| e.evidence.iter().any(|f| f.fact.contains("not C54CM"))));
}

/// L3-ST1-LAYOUT's reading of ST1_55 bits 1-6 (the core against its reference): US 6,658,578's mode order, tagged S
/// with the patent as its source, and RDM's and SATA's revision-2 positions vacated for it; no bit is left an unnamed
/// mode.
#[test]
fn st1_bits_1_to_6_take_the_patents_mode_order() {
    for (bit, name) in [
        (1, "SATD"),
        (2, "M40"),
        (3, "FRCT"),
        (4, "RDM"),
        (5, "SMUL"),
        (6, "SATA"),
    ] {
        let b = status_bit(0x03, bit).unwrap();
        assert_eq!(
            (b.role, b.lead3, b.tag),
            (Role::Moved, name, Tag::S),
            "ST1_55 bit {bit}"
        );
        assert_eq!(lead3_bit(name), Some(b), "{name}");
    }
    for (mmr, bit, name) in [(0x4B, 10, "RDM"), (0x04, 5, "SATA")] {
        let b = status_bit(mmr, bit).unwrap();
        assert_eq!(
            (b.role, b.rev2, b.tag),
            (Role::Vacated, name, Tag::S),
            "{} bit {bit}",
            b.register
        );
    }
    assert!(STATUS_BITS.iter().all(|b| b.role != Role::Mode));
    let layout = entry("L3-ST1-LAYOUT").unwrap();
    assert!(
        layout
            .evidence
            .iter()
            .any(|f| f.tag == Tag::R && f.source == "US6658578")
    );
    assert!(
        layout
            .hypothesis
            .contains("SATD 1, M40 2, FRCT 3, RDM 4, SMUL 5, SATA 6")
    );
    assert_eq!(layout.standing, Standing::Open, "the codec's known answers decide it");
}

#[test]
fn the_soft_dual_rows_the_firmware_decides() {
    // The family, its layout and its two classes adopted from the firmware's evidence, the patent's FIG. 47 as a delta
    // source; the forms no evidence decides a named stop; 88h/89h a stop still
    for id in [
        "L3-SD-FAMILY",
        "L3-SD-LAYOUT",
        "L3-SD-MEM",
        "L3-SD-MAR",
        "L3-SD-8A",
        "L3-SD-8D",
        "L3-SD-8F",
        "L3-SD-CONFLICTS",
    ] {
        let e = entry(id).unwrap_or_else(|| panic!("missing {id}"));
        assert_eq!((e.standing, e.tag), (Standing::Adopted, Tag::D), "{id}");
        assert!(
            e.evidence.iter().any(|f| f.source == "firmware" && f.tag == Tag::D),
            "{id}: adopted on the firmware's derived evidence"
        );
        assert!(e.knob.is_empty(), "{id}: an adopted encoding has no knob left");
    }
    let family = entry("L3-SD-FAMILY").unwrap();
    assert!(
        family
            .evidence
            .iter()
            .any(|f| f.source == "US6658578" && f.tag == Tag::R)
    );
    for id in ["L3-SD-UNDECIDED", "L3-SD-88"] {
        let e = entry(id).unwrap();
        assert_eq!(
            (e.kind, e.standing, e.tag),
            (Kind::Stop, Standing::Stop, Tag::U),
            "{id}"
        );
    }
    // the one-pointer rule reaches a soft-dual's two operands too
    let once = entry("L3-DUAL-ONE-MOD").unwrap();
    assert!(once.hypothesis.contains("L3-SD-MEM"));
}

#[test]
fn the_hardware_extensions_encodings_are_inferred_from_the_a_dsps_code() {
    // TI's hardware extensions (copr()): three encodings adopted as the A-DSP's code and SPRU098's macros read them,
    // each bit's place inferred [S]; the patent a delta source; 0x9B and 0x5E/0x5F 01xx xxxx no longer free
    for id in ["L3-COPR-QUAL", "L3-COPR-K6", "L3-COPR-STORE"] {
        let e = entry(id).unwrap_or_else(|| panic!("missing {id}"));
        assert_eq!(
            (e.kind, e.standing, e.tag),
            (Kind::Encoding, Standing::Adopted, Tag::S),
            "{id}"
        );
        assert!(
            e.evidence
                .iter()
                .any(|f| f.source == "tiku-firmware" && f.tag == Tag::C),
            "{id}: the sites counted"
        );
        assert!(
            e.evidence.iter().any(|f| f.source == "EP0992895A1" && f.tag == Tag::R),
            "{id}: the patent's encoding"
        );
        assert!(e.hypothesis.contains("no-operation"), "{id}: outside the data flows");
    }
    assert!(source("SPRU098").is_some_and(|s| s.sha256.len() == 64));
    // a revision-2 phone's picture and film coders write the same three
    let e = entry("R2-COPR").expect("R2-COPR");
    assert_eq!((e.kind, e.standing, e.tag), (Kind::Encoding, Standing::Adopted, Tag::D));
    for (source, tag) in [("SPRS197D", Tag::C), ("omap-coders", Tag::C), ("omap-coders", Tag::D)] {
        assert!(
            e.evidence.iter().any(|f| f.source == source && f.tag == tag),
            "R2-COPR: no {source} [{tag:?}]"
        );
    }
    for id in ["L3-COPR-QUAL", "L3-COPR-K6", "L3-COPR-STORE"] {
        assert!(e.pattern.contains(id), "R2-COPR reads {id}'s");
    }
    assert!(!entry("L3-FREE-HEADS").unwrap().pattern.contains("1001 1011"));
    assert!(!entry("L3-5E-FREE").unwrap().pattern.contains("01xx xxxx"));
}

#[test]
fn the_reserved_bits_a_later_manual_uses_are_a_stop() {
    let e = entry("R2-LATER-FORMS").expect("R2-LATER-FORMS");
    assert_eq!((e.kind, e.standing, e.tag), (Kind::Stop, Standing::Stop, Tag::U));
    for id in ["SPRU374G", "SWPU067E"] {
        assert!(
            e.evidence.iter().any(|f| f.source == id && f.tag == Tag::C),
            "R2-LATER-FORMS: no {id}"
        );
    }
}

#[test]
fn the_tools_store_of_a_23_bit_register_is_a_reading_the_firmware_settles() {
    let e = entry("R2-XA-STORE").expect("R2-XA-STORE");
    assert_eq!((e.kind, e.standing, e.tag), (Kind::Encoding, Standing::Adopted, Tag::D));
    for (source, tag) in [
        ("SPRU374G", Tag::C),
        ("omap-firmware", Tag::C),
        ("omap-firmware", Tag::D),
    ] {
        assert!(
            e.evidence.iter().any(|f| f.source == source && f.tag == tag),
            "R2-XA-STORE: no {source} [{tag:?}]"
        );
    }
}
