// SPDX-License-Identifier: MPL-2.0

//! The run's lines as events: a printed line (`OSMO`, `NET` and `Shadow` lines get their own kinds), a scripted user's
//! line, a node's diagnostics in order, and a driver's lines with a scenario's screenshots in place.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_assembly::AnyNode;
use ngfxe_emu_core::{Diag, DiagEvent, Node};
use ngfxe_emu_proto::common::Stream;
use ngfxe_emu_proto::payload::{
    Diagnostic, Line, NetEvent, OsmoLine, ScenarioEvent, ScenarioKind, ShadowEvent, ShadowKind, Shot,
};

use ngfxe_emu_proto::api::Event;
use ngfxe_emu_script::scenario;

/// The protocol's stream of a model's line.
pub(crate) const fn stream_of(s: ngfxe_emu_core::Stream) -> Stream {
    match s {
        ngfxe_emu_core::Stream::Stdout => Stream::Stdout,
        ngfxe_emu_core::Stream::Stderr => Stream::Stderr,
    }
}

/// A printed line as its event: `OSMO`, `NET`, `Shadow`'s findings (`SHADOW ` and the kind's word,
/// `ngfxe-node-upp::shadow`) or a diagnostic.
pub(crate) fn line_event(step: u64, stream: Stream, text: String) -> Event {
    let line = Line { stream, text };
    if let Some(rest) = line.text.strip_prefix("SHADOW ") {
        let kind = match rest.split_whitespace().next() {
            Some("mismatch") => ShadowKind::Mismatch,
            Some("window") => ShadowKind::Window,
            Some("missing") => ShadowKind::Missing,
            Some("extra") => ShadowKind::Extra,
            _ => ShadowKind::Unmapped,
        };
        return Event::Shadow(ShadowEvent { step, kind, line });
    }
    if line.text.starts_with("OSMO") {
        let port = line
            .text
            .find("port=0x")
            .and_then(|at| u8::from_str_radix(line.text.get(at + 7..at + 9)?, 16).ok())
            .unwrap_or(0);
        Event::Osmo(OsmoLine { step, port, line })
    } else if line.text.starts_with("NET  ") {
        Event::Net(NetEvent { step, line })
    } else {
        Event::Diagnostic(Diagnostic { step, line })
    }
}

/// A scripted user's line as its event, of the kind the engine's prefix says (`ngfxe_emu_script::scenario::kind_of`).
pub(crate) fn scenario_event(step: u64, kind: ScenarioKind, text: String) -> Event {
    Event::Scenario(ScenarioEvent {
        step,
        kind,
        line: Line::out(text),
    })
}

/// The node's lines since the last drain, as events, in order. Rewind triggers are skipped: only the panic check at
/// the landmarks and the instruction's abort raise one, and the machine drains those to `Runner::diag`.
pub(crate) fn drain_node(node: &mut AnyNode, sink: &mut Vec<Event>) {
    let mut d: Vec<DiagEvent> = Vec::new();
    node.take_diags(&mut d);
    for e in d {
        if !matches!(e.diag, Diag::Rewind { .. }) {
            sink.push(diag_event(&e));
        }
    }
}

/// A node's diagnostic as its event.
pub(crate) fn diag_event(e: &DiagEvent) -> Event {
    match &e.diag {
        Diag::Line { stream, text } => line_event(e.step, stream_of(*stream), text.clone()),
        _ => line_event(e.step, Stream::Stderr, format!("{e}")),
    }
}

/// Lines a driver printed, as events (a scripted user's as its own kind).
pub(super) fn said(step: u64, out: Vec<Diag>, sink: &mut Vec<Event>) {
    for d in out {
        if let Diag::Line { stream, text } = d {
            if let Some(kind) = scenario::kind_of(&text) {
                sink.push(scenario_event(step, kind, text));
            } else {
                sink.push(line_event(step, stream_of(stream), text));
            }
        }
    }
}

/// A scripted user's lines as events, its screenshots in their places among them.
pub(super) fn said_with_shots(step: u64, out: Vec<Diag>, shots: Vec<(usize, Shot)>, sink: &mut Vec<Event>) {
    let mut shots = shots.into_iter().peekable();
    for (k, d) in out.into_iter().enumerate() {
        while let Some((_, shot)) = shots.next_if(|(at, _)| *at == k) {
            sink.push(Event::Screenshot(shot));
        }
        said(step, alloc::vec![d], sink);
    }
    for (_, shot) in shots {
        sink.push(Event::Screenshot(shot));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A line of the firmware's trace transport says its port (`Event::trace_port`); no other line has one.
    #[test]
    fn a_trace_transport_line_says_its_port_and_no_other_line_has_one() {
        let traced = line_event(
            1,
            Stream::Stdout,
            "OSMO ts=1 port=0xED ch=(unbound)(0) bin len=2 0501".into(),
        );
        assert_eq!(traced.trace_port(), Some(0xED));
        let net = line_event(1, Stream::Stdout, "NET  registered".into());
        assert_eq!(net.trace_port(), None);
        assert_eq!(
            line_event(1, Stream::Stdout, "a model's line".into()).trace_port(),
            None
        );
    }

    /// `Shadow`'s findings become `Shadow` events, their kind from the word after `SHADOW `; other lines keep their
    /// events.
    #[test]
    fn shadow_lines_are_shadow_events_by_kind() {
        for (text, kind) in [
            (
                "SHADOW mismatch E9/07 play @1 (predicted @2): request id: the model's 06, the DSP's 07",
                ShadowKind::Mismatch,
            ),
            (
                "SHADOW window   NO_PSW_FOUND @5 (predicted @1, +4 ticks): outside ±1 frame",
                ShadowKind::Window,
            ),
            (
                "SHADOW missing  F2/04 calibration predicted @9: none posted within ±60 s",
                ShadowKind::Missing,
            ),
            (
                "SHADOW extra    23/04 @11048233: the model predicts no such record",
                ShadowKind::Extra,
            ),
            (
                "SHADOW unmapped 77/01 @3: the model posted a record the evidence map has no class for",
                ShadowKind::Unmapped,
            ),
        ] {
            match line_event(7, Stream::Stdout, String::from(text)) {
                Event::Shadow(e) => assert_eq!((e.step, e.kind, e.line.text.as_str()), (7, kind, text)),
                other => panic!("{other:?}"),
            }
        }
        assert!(matches!(
            line_event(1, Stream::Stdout, String::from("dsp-shadow  predicted 1, posted 1")),
            Event::Diagnostic(_)
        ));
        assert!(matches!(
            line_event(1, Stream::Stdout, String::from("NET  x")),
            Event::Net(_)
        ));
    }
}
