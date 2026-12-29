// SPDX-License-Identifier: MPL-2.0

//! The inter-processor UART of a two-node board at the node ([`xbus`]): the port it is wired to, the GenIO pins its
//! flow and wake lines use, and how long the far end waits for the node's first byte after a reset ([`start_ms`]).

use super::*;

/// The board pin label of the accessory block's third port, the only one the node joins to another node's UART.
const PORT: &str = "LPRF UART";

/// The power chip's reset line, the only one that holds a far end in reset.
const PURX: &str = "PURX";

/// The DSP's serial port, the only one the node joins to another node's voice port.
const VOICE: &str = "DSPSIO";

/// How long `node` is silent after each of its resets, its boot ROM at work, in ms (`LinkKind::Xbus::start_ms`); 0 where
/// its first instruction comes at once.
///
/// # Errors
///
/// A time the board does not know.
pub(super) fn start_ms(board: &Board, node: &Node) -> Result<u16, Missing> {
    let time = board.links.iter().find_map(|l| match (l.kind, l.a) {
        (LinkKind::Xbus { start_ms, .. }, Endpoint::Node(n, _)) if n.id == node.id => start_ms,
        _ => None,
    });
    Ok(stated(time.as_ref(), "how long the node is silent after a reset")?.unwrap_or(0))
}

/// The inter-processor UART wired to `node`, with its four lines; `None` where the board has none there.
///
/// # Errors
///
/// A UART on another port, a line missing, wired twice or on a pin that cannot carry it: the flow lines are the PUP's
/// pins, whose clear-to-send raises a GenIO interrupt line, and the wake lines the UIF's.
pub(super) fn xbus(board: &Board, node: &Node) -> Result<Option<XbusPins>, Missing> {
    const WHAT: &str = "the inter-processor UART";
    let ours = |e: &Endpoint| matches!(e, Endpoint::Node(n, _) if n.id == node.id);
    let (mut port, mut rts, mut cts, mut wake_out, mut wake_in) = (None, None, None, None, None);
    let (mut purx, mut voice) = (None, None);
    for l in board.links {
        let from = ours(&l.a);
        if !from && !ours(&l.b) {
            continue;
        }
        let (slot, what) = match (l.kind, from) {
            (LinkKind::Xbus { .. }, _) => (&mut port, "the UART"),
            (LinkKind::Rts, true) => (&mut rts, "the request to send"),
            (LinkKind::Rts, false) => (&mut cts, "the clear to send"),
            (LinkKind::Wake, true) => (&mut wake_out, "the wake line out"),
            (LinkKind::Wake, false) => (&mut wake_in, "the wake line in"),
            (LinkKind::NetDelay { .. }, true) => (&mut purx, "the far end's reset"),
            (LinkKind::Xabus, _) => (&mut voice, "the voice bus"),
            _ => continue,
        };
        let pin = if from { l.a.pin() } else { l.b.pin() };
        if slot.replace(pin).is_some() {
            return Err(missing(WHAT, format!("two links carry {what} at node '{}'", node.id)));
        }
    }
    let Some(port) = port else { return Ok(None) };
    if port != PORT {
        return Err(missing(
            WHAT,
            format!("it is wired to '{port}', and the node joins only '{PORT}'"),
        ));
    }
    if let Some(pin) = purx
        && pin != PURX
    {
        return Err(missing(
            WHAT,
            format!("the far end's reset is on '{pin}', and the node drives it from '{PURX}'"),
        ));
    }
    if let Some(pin) = voice
        && pin != VOICE
    {
        return Err(missing(
            WHAT,
            format!("the voice bus is on '{pin}', and the node joins only '{VOICE}'"),
        ));
    }
    let genio = |pin: Option<&str>, what: &str| {
        let pin = pin.ok_or_else(|| missing(WHAT, format!("the board does not wire {what}")))?;
        let n = pin.strip_prefix("GENIO").and_then(|n| n.parse::<u8>().ok());
        n.ok_or_else(|| missing(WHAT, format!("{what} is on '{pin}', not a GenIO pin")))
    };
    let flow = |pin, what: &str| {
        let n = genio(pin, what)?;
        if u32::from(n) < ngfxe_ip_upp::pup::LINE_PINS {
            Ok(n)
        } else {
            Err(missing(WHAT, format!("{what} is on GenIO {n}, not one of the PUP's")))
        }
    };
    let wake = |pin, what: &str| {
        let n = genio(pin, what)?;
        ngfxe_ip_upp::uif::genio_line(u32::from(n))
            .ok_or_else(|| missing(WHAT, format!("{what} is on GenIO {n}, not one of the UIF's")))
    };
    Ok(Some(XbusPins {
        rts: flow(rts, "the request to send")?,
        cts: flow(cts, "the clear to send")?,
        wake_out: wake(wake_out, "the wake line out")?,
        wake_in: wake(wake_in, "the wake line in")?,
        purx: purx.is_some(),
        voice: voice.is_some(),
    }))
}
