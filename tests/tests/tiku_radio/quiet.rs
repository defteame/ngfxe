// SPDX-License-Identifier: MPL-2.0

//! The DSPs' quiet ports (`ngfxe_node_tiku::quiet`) on the radio's trials: each trial passes with the rule on and off
//! (the speed switch `quiet-ports`, which the node's count of quiet accesses shows taken), and its machine ends the
//! same both ways, byte for byte. So with the CTSI ticked at its acting edges alone and at every input edge (the
//! switch `ctsi-edges`, which the node's count of device phases at a due shows taken), and with the device phases
//! marking stale only what moved or both (the switch `phase-marks`, which the count of phases that marked nothing shows
//! taken), and with a grid point's device phase light where nothing is due or always full (the switch `grid-window`):
//! there the host's events land at the same steps, the phone's network lines the same, each at its step. The machine's
//! audit over a packet transfer is [`super::packet::home_page_audited`].

use ngfxe_node_tiku::levers::{CTSI_EDGES, GRID_WINDOW, PHASE_MARKS, QUIET_PORTS};
use ngfxe_testkit::Corpus;
use ngfxe_testkit::trial::{self, Checks, Failed};
use ngfxe_tests::fail;

use super::{ENDS, End, SPEED, echo_test, packet};

/// A trial of the file's list.
type Trial = fn(&Corpus, &mut Checks) -> Result<(), Failed>;

/// The trials compared, by name: the packet channel's attach and a transfer, the codec's words both ways. The transfer
/// runs in a session whose runs stop where they are asked to ([`packet::mms_in_exact`]): its phone starts asleep, and a
/// run that went past its slice by a skip taken whole would give its keys at other steps with a switch on than off.
/// (The home page, a message out and the recorder end the same too, by hand: each pair of runs takes minutes.)
const COMPARED: [(&str, Trial); 3] = [
    ("the GPRS attach", packet::attach),
    ("a multimedia message in", packet::mms_in_exact),
    ("the echo test", echo_test),
];

/// Runs trial `t` with the node's speed switches `speed`, keeping each phone's machine as it is dropped: the last one's
/// end, the trial's own phone's.
fn end_of(fw: &Corpus, c: &mut Checks, t: Trial, speed: &[(&str, bool)]) -> Result<End, Failed> {
    SPEED.with(|s| *s.borrow_mut() = speed.iter().map(|&(n, on)| (n.to_owned(), on)).collect());
    ENDS.with(|e| *e.borrow_mut() = Some(Vec::new()));
    let r = t(fw, c);
    SPEED.with(|s| s.borrow_mut().clear());
    let kept = ENDS.with(|e| e.borrow_mut().take()).unwrap_or_default();
    r?;
    kept.into_iter().last().ok_or_else(|| fail("no phone's end was kept"))
}

/// Where two ends differ: the step, else the first differing section (`ngfxe_emu_state::diff`), else the first byte.
fn difference(a: &End, b: &End) -> Option<String> {
    if a.0 != b.0 {
        return Some(format!("the step: {} against {}", a.0, b.0));
    }
    if a.1 == b.1 {
        return None;
    }
    let first = a.1.iter().zip(&b.1).position(|(x, y)| x != y);
    let section = ngfxe_emu_state::diff::buffers(&a.1, &b.1)
        .ok()
        .and_then(|d| d.first().map(|d| format!("{d:?}")));
    Some(section.unwrap_or_else(|| {
        format!(
            "{} against {} byte(s), the first difference at {first:?}",
            a.1.len(),
            b.1.len()
        )
    }))
}

/// Each compared trial with the quiet ports as built, then off: it passes both ways and its machine ends the same.
pub(crate) fn off(fw: &Corpus, c: &mut Checks) -> Result<(), Failed> {
    for (name, t) in COMPARED {
        let on = end_of(fw, c, t, &[])?;
        let off = end_of(fw, c, t, &[(QUIET_PORTS, false)])?;
        trial::say(&format!(
            "{name}: ends at step {} with the rule, {} without; {} quiet port accesses with it, {} without",
            on.0, off.0, on.2[0], off.2[0]
        ));
        c.ok(
            &format!("{name}: the rule takes accesses with it on, none off"),
            on.2[0] > 0 && off.2[0] == 0,
        )?;
        c.eq(
            &format!("{name}: the machine as it ends, with the quiet ports off"),
            difference(&on, &off),
            None,
        )?;
    }
    Ok(())
}

/// The trials compared with the CTSI's switch: the attach with its keys scheduled. The others send their keys as they
/// go, each landing where the last run stopped, and a run goes past its slice by a skip taken whole, whose length the
/// switch moves: the two machines would get their keys at different steps.
const SCHEDULED: [(&str, Trial); 1] = [("the GPRS attach, its keys scheduled", packet::attach_scheduled)];

/// Each scheduled trial with the CTSI ticked at its acting edges alone, as built, then at every input edge: it passes
/// both ways, with fewer device phases at a due the first way, and its machine ends the same at the same step.
pub(crate) fn every_edge(fw: &Corpus, c: &mut Checks) -> Result<(), Failed> {
    for (name, t) in SCHEDULED {
        let acting = end_of(fw, c, t, &[])?;
        let every = end_of(fw, c, t, &[(CTSI_EDGES, false)])?;
        trial::say(&format!(
            "{name}: ends at step {} at the acting edges, {} at every edge; {} device phases at a due, {}",
            acting.0, every.0, acting.2[1], every.2[1]
        ));
        c.ok(
            &format!("{name}: fewer device phases at a due at the acting edges"),
            acting.2[1] < every.2[1],
        )?;
        c.eq(
            &format!("{name}: the machine as it ends, with the CTSI ticked at every edge"),
            difference(&acting, &every),
            None,
        )?;
    }
    Ok(())
}

/// Each compared trial with the device phases marking stale only what moved since the cores looked, as built, then
/// marking both (`phase-marks` off): it passes both ways, with phases that marked nothing the first way and none the
/// second, and its machine ends the same.
pub(crate) fn marks_off(fw: &Corpus, c: &mut Checks) -> Result<(), Failed> {
    for (name, t) in COMPARED {
        let on = end_of(fw, c, t, &[])?;
        let off = end_of(fw, c, t, &[(PHASE_MARKS, false)])?;
        trial::say(&format!(
            "{name}: ends at step {} with the marks, {} without; {} device phases marked nothing stale with them, {}",
            on.0, off.0, on.2[2], off.2[2]
        ));
        c.ok(
            &format!("{name}: the marks leave phases unmarked with them on, none off"),
            on.2[2] > 0 && off.2[2] == 0,
        )?;
        c.eq(
            &format!("{name}: the machine as it ends, with every phase marking both"),
            difference(&on, &off),
            None,
        )?;
    }
    Ok(())
}

/// Each compared trial with a grid point's device phase light where nothing is due, as built, then always full
/// (`grid-window` off): it passes both ways, with light phases the first way and none the second; the host's events
/// land at the same steps, so the phone's network lines are the same, each at its step; and its machine ends the same.
pub(crate) fn grid_points(fw: &Corpus, c: &mut Checks) -> Result<(), Failed> {
    for (name, t) in COMPARED {
        let on = end_of(fw, c, t, &[])?;
        let off = end_of(fw, c, t, &[(GRID_WINDOW, false)])?;
        trial::say(&format!(
            "{name}: ends at step {} with the switch, {} without; {} light grid phases, {}; {} network lines",
            on.0,
            off.0,
            on.2[3],
            off.2[3],
            on.3.len()
        ));
        c.ok(
            &format!("{name}: light grid phases with the switch on, none off"),
            on.2[3] > 0 && off.2[3] == 0,
        )?;
        c.eq(
            &format!("{name}: the network's lines, each at its step, with every grid phase full"),
            &on.3,
            &off.3,
        )?;
        c.eq(
            &format!("{name}: the machine as it ends, with every grid phase full"),
            difference(&on, &off),
            None,
        )?;
    }
    Ok(())
}
