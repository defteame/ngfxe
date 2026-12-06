// SPDX-License-Identifier: MPL-2.0

//! The DSP implementation resolved at the edge (`ngfxe_emu_session::dsp`), on the catalogue's builds. Told nothing,
//! every build runs its default, the DSP's own code, with a note. Told per slot, a slot is named by its path or its
//! unique bare agent id; a name the board lacks, or a slot named twice, is refused.

use ngfxe_catalogue::Resolved;
use ngfxe_desc::DspImpl;
use ngfxe_emu_proto::common::HostPath;
use ngfxe_emu_proto::options::DspChoice;
use ngfxe_emu_session::dsp::{DspRequest, resolve};

/// The machine an RH-20 image of `version` resolves to (`board`: `--board`).
fn rh20(version: Option<&str>, board: Option<&str>) -> Resolved {
    let id = ngfxe_catalogue::FirmwareIdentity {
        product: version.map(|_| "RH-20"),
        version,
        product_type: None,
        key: None,
    };
    ngfxe_catalogue::resolve(&id, board).expect("a machine")
}

/// The board's single DSP slot, as the catalogue names it (`NODE.AGENT`).
fn slot(r: &Resolved) -> String {
    let s = ngfxe_catalogue::dsp::slots(r.board);
    assert_eq!(s.len(), 1, "one DSP slot");
    s[0].path.clone()
}

fn per(v: &[(&str, DspChoice)]) -> DspRequest {
    DspRequest::PerSlot(v.iter().map(|(n, c)| (String::from(*n), c.clone())).collect())
}

/// The note a session told nothing prints for an RH-20 build that states no default of its own.
fn rule_note(slot: &str) -> String {
    format!("--dsp not given: {slot} runs lle (the rule for every RH-20 build that states no default of its own)")
}

#[test]
fn told_nothing_every_build_runs_the_dsp_s_own_code() {
    // the two registered builds: their own DSP code, with a note, since they were recorded on the stand-in (their
    // recorded runs name it)
    for v in ["a4.08", "6.34"] {
        let m = rh20(Some(v), None);
        let e = resolve(&DspRequest::Default, &m).expect(v);
        assert_eq!(e.choice, DspChoice::Lle, "{v}");
        assert_eq!(e.slots, [(slot(&m), DspChoice::Lle)], "{v}");
        assert_eq!(e.note.as_deref(), Some(rule_note(&slot(&m)).as_str()), "{v}");
        assert_eq!(e.info.len(), 1);
        assert_eq!(e.info[0].default, DspImpl::Lle);
        assert!(e.info[0].program.is_some(), "{v}: its DSP program's identity");
        assert!(
            e.info[0].offered.contains(&DspImpl::Hle),
            "{v}: the stand-in, still a choice"
        );
        // what they were recorded on: the stand-in, as the catalogue spells their recorded runs' request
        let spelled = ngfxe_catalogue::dsp::recorded_request(m.board, m.build, m.pairing);
        assert_eq!(spelled.as_deref(), Some("hle"), "{v}");
        let r = DspRequest::parse(spelled.as_deref().unwrap_or_default()).expect(v);
        assert_eq!(r, DspRequest::All(DspChoice::Hle), "{v}");
        let e = resolve(&r, &m).expect(v);
        assert_eq!((e.choice, e.note), (DspChoice::Hle, None), "{v}");
    }
    // a build no product lists: the pairing's rule, the DSP's own code, with a note; no record to name
    let m = rh20(Some("5.15"), None);
    let e = resolve(&DspRequest::Default, &m).expect("5.15");
    assert_eq!(e.choice, DspChoice::Lle);
    assert_eq!(e.slots, [(slot(&m), DspChoice::Lle)]);
    assert_eq!(e.note.as_deref(), Some(rule_note(&slot(&m)).as_str()));
    assert_eq!((e.info[0].default, e.info[0].program), (DspImpl::Lle, None));
    assert_eq!(
        ngfxe_catalogue::dsp::recorded_request(m.board, m.build, m.pairing),
        None
    );
    // an image nothing pairs, its board named: nobody verified it either
    let e = resolve(&DspRequest::Default, &rh20(None, Some("rh20-0901"))).expect("--board");
    assert_eq!(e.choice, DspChoice::Lle);
    assert_eq!(
        e.note.as_deref(),
        Some(
            format!(
                "--dsp not given: {} runs lle (an image nothing pairs runs the DSP's own code)",
                slot(&m)
            )
            .as_str()
        )
    );
}

/// The catalogue spells the request a build's recorded runs name (`ngfxe_catalogue::dsp::recorded_request_of`; it
/// cannot reach `--dsp`'s grammar, which is `ngfxe-emu-spec`'s), and the edge reads it by that grammar: every
/// registered build's, and its bare die's, parses and spells back unchanged.
#[test]
fn the_recorded_request_is_spelled_in_the_dsp_grammar() {
    let mut n = 0;
    for (_, b) in ngfxe_catalogue::CATALOGUE.builds() {
        for die in [String::from(b.id), format!("{}-bare", b.id)] {
            if let Some(s) = ngfxe_catalogue::dsp::recorded_request_of(&die) {
                let r = DspRequest::parse(&s).unwrap_or_else(|| panic!("{die}: {s} is no --dsp value"));
                assert_eq!(r.spelling().as_deref(), Some(s.as_str()), "{die}");
                n += 1;
            }
        }
    }
    assert!(n > 0, "the registered builds name the stand-in they were recorded on");
}

#[test]
fn told_one_implementation_every_slot_runs_it() {
    let file = DspChoice::Replay(HostPath(String::from("t.mdit")));
    for c in [DspChoice::Hle, DspChoice::Lle, DspChoice::Shadow, DspChoice::Null, file] {
        for v in ["a4.08", "5.15"] {
            // the stand-in only on a program it admits: below
            if c == DspChoice::Hle && v == "5.15" {
                continue;
            }
            let e = resolve(&DspRequest::All(c.clone()), &rh20(Some(v), None)).expect(v);
            assert_eq!(e.choice, c, "{v}");
            assert_eq!(e.slots, [(slot(&rh20(Some(v), None)), c.clone())], "{v}");
            assert_eq!(e.note, None, "{v}: a choice given needs no note");
        }
    }
}

/// The stand-in asked for by name (`docs/architecture/processors-and-dsp.md#which-runs-by-default`) runs a program it
/// has admitted (a registered build whose recorded program its layouts were measured on) and is refused on any other:
/// a build of a paired product that no product lists, and an image nothing pairs on a named board (neither records a
/// program). Per slot too. The DSP's own code, nothing, a replay and the shadow instrument stand as given there; told
/// nothing, the default runs.
#[test]
fn the_stand_in_by_name_runs_only_a_program_it_has_admitted() {
    let words = "this DSP program has not been admitted for the stand-in; it runs emulated";
    assert_eq!(ngfxe_catalogue::dsp::NOT_ADMITTED, words);
    // admitted: the two registered builds, recorded on it
    for v in ["a4.08", "6.34"] {
        let m = rh20(Some(v), None);
        assert!(
            resolve(&DspRequest::Default, &m).expect(v).info[0]
                .offered
                .contains(&DspImpl::Hle)
        );
        let e = resolve(&DspRequest::All(DspChoice::Hle), &m).expect(v);
        assert_eq!(e.choice, DspChoice::Hle, "{v}");
        let e = resolve(&per(&[(slot(&m).as_str(), DspChoice::Hle)]), &m).expect(v);
        assert_eq!(e.choice, DspChoice::Hle, "{v}");
    }
    // not admitted: no recorded program, so no stand-in offered; refused for all slots or the one
    for m in [rh20(Some("5.15"), None), rh20(None, Some("rh20-0901"))] {
        let info = resolve(&DspRequest::Default, &m).expect("a default").info;
        assert_eq!(
            (info[0].program, info[0].offered.contains(&DspImpl::Hle)),
            (None, false)
        );
        assert_eq!(
            resolve(&DspRequest::All(DspChoice::Hle), &m).map(|e| e.choice),
            Err(String::from(words))
        );
        let path = slot(&m);
        let agent = path.rsplit_once('.').map(|(_, a)| a.to_owned()).expect("NODE.AGENT");
        for name in [path.as_str(), agent.as_str()] {
            assert_eq!(
                resolve(&per(&[(name, DspChoice::Hle)]), &m).map(|e| e.choice),
                Err(String::from(words)),
                "{name}"
            );
        }
        // what is not the stand-in stands as given; told nothing, the default (the DSP's own code)
        let file = DspChoice::Replay(HostPath(String::from("t.mdit")));
        for c in [DspChoice::Lle, DspChoice::Shadow, DspChoice::Null, file] {
            assert_eq!(resolve(&DspRequest::All(c.clone()), &m).map(|e| e.choice), Ok(c));
        }
        assert_eq!(resolve(&DspRequest::Default, &m).map(|e| e.choice), Ok(DspChoice::Lle));
    }
}

#[test]
fn told_per_slot_a_slot_is_named_by_its_path_or_its_unique_agent_id() {
    let m = rh20(Some("a4.08"), None);
    let path = slot(&m);
    let agent = path.rsplit_once('.').map(|(_, a)| a.to_owned()).expect("NODE.AGENT");
    for name in [path.as_str(), agent.as_str()] {
        for c in [DspChoice::Lle, DspChoice::Null, DspChoice::Hle] {
            let e = resolve(&per(&[(name, c.clone())]), &m).expect(name);
            assert_eq!((e.choice, e.note), (c, None), "{name}");
        }
    }
    // a slot the board lacks, in the catalogue's message
    assert_eq!(
        resolve(&per(&[("cdsp", DspChoice::Lle)]), &m).map(|e| e.choice),
        Err(format!(
            "board rh20-0901 has no DSP slot 'cdsp': its DSP slots are {path}"
        ))
    );
    assert_eq!(
        resolve(&per(&[("cmt.dsp", DspChoice::Lle)]), &m).map(|e| e.choice),
        Err(format!(
            "board rh20-0901 has no DSP slot 'cmt.dsp': its DSP slots are {path}"
        ))
    );
    // the slot by both its names
    assert_eq!(
        resolve(
            &per(&[(agent.as_str(), DspChoice::Lle), (path.as_str(), DspChoice::Hle)]),
            &m
        )
        .map(|e| e.choice),
        Err(format!("slot {path} is given twice ('{path}' names it too)"))
    );
}
