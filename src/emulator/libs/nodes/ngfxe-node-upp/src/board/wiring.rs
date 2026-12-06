// SPDX-License-Identifier: MPL-2.0

//! The self-test wiring (`wiring`), made once per build.

use super::*;

/// The self-test wiring from the die's TESTIF lines, the node's nets and the companion's loops, with the backup cell's
/// bits and the float level; `None` when the node has no nets.
pub(super) fn wiring(
    node: &Node,
    u: &UppRevFacts,
    companion: &Companion,
    backup: StatusBits,
) -> Result<Option<PinWiring>, Missing> {
    const NETS: &str = "the self-test nets";
    const MBUS: &str = "the MBUS nets";
    const LOOPS: &str = "the companion's self-test loops";

    let mut net = Vec::new();
    let (mut mbus_tx, mut mbus_rx) = (None, None);
    for l in node.links {
        let LinkKind::Net(role) = l.kind else {
            continue;
        };
        let (Endpoint::Soc(upp_pin), Endpoint::Companion(0, peer_pin)) = (l.a, l.b) else {
            return Err(missing(
                NETS,
                format!("a net that does not join a UPP pin to the PMIC's ({})", l.ev.src()),
            ));
        };
        net.push(PwNet { upp_pin, peer_pin });
        let slot = match role {
            NetRole::Signal => continue,
            NetRole::MbusTx => &mut mbus_tx,
            NetRole::MbusRx => &mut mbus_rx,
        };
        if slot.replace(upp_pin).is_some() {
            return Err(missing(
                MBUS,
                "two nets carry one MBUS line, and the wiring has one of each",
            ));
        }
    }
    if net.is_empty() {
        return Ok(None);
    }
    let lines = need(&u.testif_lines, "the TESTIF lines")?;
    let uem = companion.part.uem().ok_or_else(|| {
        missing(
            LOOPS,
            format!("companion {} is not a UEM-family part", companion.part.id),
        )
    })?;
    let uloops = need(&uem.loops, LOOPS)?;
    let genio_float_level = need(&u.genio_float_level, "the level an undriven GenIO pad reads")?;

    let line: Vec<PwLine> = lines
        .iter()
        .map(|l| PwLine {
            line: l.line,
            genio: l.genio,
            upp_in: l.upp_in,
            pin: l.pin,
        })
        .collect();
    let loops: Vec<PwLoop> = uloops
        .iter()
        .map(|l| PwLoop {
            from: l.from,
            to: l.to,
            gate: l.gate,
            gate_level: l.gate_level,
            idle: l.idle,
            cond: l
                .conds
                .iter()
                .map(|c| PwCond {
                    reg: c.reg,
                    mask: c.mask,
                    eq: c.eq,
                    device: c.device,
                })
                .collect(),
        })
        .collect();
    Ok(Some(PinWiring {
        line: line.into(),
        net: net.into(),
        loops: loops.into(),
        mbus_tx,
        mbus_rx,
        uem_status_set: backup.set,
        uem_status_clear: backup.clear,
        genio_float_level,
    }))
}
