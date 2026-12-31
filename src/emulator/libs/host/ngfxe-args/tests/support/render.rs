// SPDX-License-Identifier: MPL-2.0

//! Options back into `ngfxe run`'s command line, for the round-trip tests: every value as `--flag=value` (a value may
//! start with a dash), the firmware image last after `--`. Options no command line can say (a kept phone, an
//! interactive session, a network name with a comma) are [`Inexpressible`].

#![allow(dead_code, unreachable_pub)]

use std::fmt;

use ngfxe_emu_proto::options::{
    CellOptions, FBUS_PAYLOAD_MAX, FBUS_SEND_MAX, ImageSource, MMIO_WINDOWS_MAX, NET_HOST_MAX, NetHost, NetHostEvent,
    PMM_BASE_DEFAULT, POLL_K_DEFAULT, REWIND_OUT_DEFAULT, SNAPSHOT_AT_MAX, SessionOptions, WATCH_MAX, Watchdog,
};

use ngfxe_args::values::{self, HostKind};

/// Options no command line can say, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Inexpressible(pub String);

impl fmt::Display for Inexpressible {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "no command line says this: {}", self.0)
    }
}

impl std::error::Error for Inexpressible {}

/// The FBUS script reads a step as `(u64)(strtod(s) + 0.5)`: every step up to 2^52 comes back exactly; above it
/// `n + 0.5` is not a double and an odd `n` rounds up to its even neighbour.
const FBUS_EXACT: u64 = 1 << 52;

fn no(why: impl Into<String>) -> Inexpressible {
    Inexpressible(why.into())
}

/// `ngfxe run`'s arguments for `o` (without the program's name).
///
/// # Errors
/// [`Inexpressible`] for options no command line can say.
pub fn to_run_args(o: &SessionOptions) -> Result<Vec<String>, Inexpressible> {
    if o.machine.dsp != ngfxe_emu_proto::options::DspChoice::Hle {
        return Err(no(format!(
            "--dsp {}: the round trip renders the HLE alone (`ngfxe_run_takes_dsp` says the rest)",
            o.machine.dsp.name()
        )));
    }
    let mut a: Vec<String> = Vec::new();
    let mut image = None;
    let mut put = |flag: &str, value: Option<String>| match value {
        Some(v) => a.push(format!("{flag}={v}")),
        None => a.push(String::from(flag)),
    };
    let s = |x: &str| Some(String::from(x));

    // media
    match &o.media.image {
        Some(ImageSource::Firmware(p)) => image = Some(String::from(p.as_str())),
        Some(ImageSource::Flash(p)) => put("--flash", s(p.as_str())),
        None => {}
    }
    if let Some(p) = &o.media.ppm {
        put("--ppm", s(p.as_str()));
    }
    if let Some(p) = &o.media.pmm {
        put("--pmm", s(p.as_str()));
    }
    if o.media.pmm_base != PMM_BASE_DEFAULT {
        put("--pmm-base", Some(format!("0x{:08X}", o.media.pmm_base)));
    }
    if let Some(p) = &o.media.nor_out {
        put("--nor-out", s(p.as_str()));
    }
    if let Some(h) = &o.media.expect_sha256 {
        put("--expect-flash-sha256", s(h));
    }
    // board
    if let Some(b) = &o.board.id {
        if b == "list" {
            return Err(no("`--board list` is an action, not a board"));
        }
        put("--board", s(b));
    }
    if let Some(j) = o.board.flash_id {
        put("--flash-id", Some(format!("{:X}:{:X}:{:X}", j.mfr, j.dev, j.ext)));
    }
    if let Some(l) = &o.board.lcd {
        put("--lcd", s(l));
    }
    // net
    if let Some(spec) = cell_spec(&o.net.cell)? {
        put("--net", Some(spec));
    }
    if !o.net.cell.on {
        put("--net", s("off"));
    }
    if o.net.host.len() > NET_HOST_MAX {
        return Err(no("more than 16 network host events"));
    }
    for e in &o.net.host {
        let (flag, kind, spec) = match &e.what {
            NetHost::Sms { from, text } => ("--sms-in", HostKind::Sms, format!("{}:{from}:{text}", e.at)),
            NetHost::Call { from } => ("--call-in", HostKind::Call, format!("{}:{from}", e.at)),
            NetHost::Hangup => ("--hangup", HostKind::Hangup, format!("{}", e.at)),
            NetHost::HangupOf { peer } => ("--hangup", HostKind::Hangup, format!("{}:{peer}", e.at)),
            NetHost::Position { notice, from } => (
                "--position-in",
                HostKind::Position,
                format!("{}:{}:{from}", e.at, notice.name()),
            ),
            NetHost::Time {
                clock,
                zone_q,
                dst,
                page,
            } => (
                "--time-in",
                HostKind::Time,
                format!(
                    "{}:{clock},{},{dst}{}",
                    e.at,
                    zone(*zone_q),
                    if *page { "" } else { ",wait" }
                ),
            ),
            NetHost::Settings { format } => (
                "--settings-in",
                HostKind::Settings,
                if format.name().is_empty() {
                    format!("{}", e.at)
                } else {
                    format!("{}:{}", e.at, format.name())
                },
            ),
            NetHost::Service { opens, url, text } => {
                let how = if *opens { "open" } else { "show" };
                let text = if text.is_empty() {
                    String::new()
                } else {
                    format!(" {text}")
                };
                let spec = format!("{}:{how}:{url}{text}", e.at);
                ("--service-in", HostKind::Service, spec)
            }
            NetHost::Broadcast { topic, language, text } => {
                let on = if language.is_empty() { "" } else { "/" };
                let spec = format!("{}:{topic}{on}{language}:{text}", e.at);
                ("--broadcast-in", HostKind::Broadcast, spec)
            }
            NetHost::Port { from, port, text } => {
                ("--port-in", HostKind::Port, format!("{}:{from}:{port}:{text}", e.at))
            }
            NetHost::Smart { from, kind, content } => {
                let spec = format!("{}:{from}:{}:{content}", e.at, kind.name());
                ("--smart-in", HostKind::Smart, spec)
            }
            NetHost::Flash { from, text } => ("--flash-in", HostKind::Flash, format!("{}:{from}:{text}", e.at)),
        };
        if values::net_host(kind, &spec).as_ref() != Some(e) {
            return Err(no(format!("{flag} {spec}: not a host event that reads back")));
        }
        put(flag, Some(spec));
    }
    let pushed = |e: &NetHostEvent| {
        matches!(
            e.what,
            NetHost::Service { .. } | NetHost::Port { .. } | NetHost::Smart { .. } | NetHost::Flash { .. }
        )
    };
    if !o.net.cell.push && o.net.host.iter().any(pushed) {
        return Err(no(
            "a service message, a text for a port, a special or a flash text without the push server",
        ));
    }
    if !o.net.cell.broadcast && o.net.host.iter().any(|e| matches!(e.what, NetHost::Broadcast { .. })) {
        return Err(no("a broadcast text without cell broadcast"));
    }
    // the world
    if o.sim.spec != "mini" {
        put("--sim", s(&o.sim.spec));
    }
    if let Some(b) = &o.battery.cell {
        put("--battery", s(b));
    }
    if let Some(b) = &o.battery.adc {
        put("--adc", s(b));
    }
    if let Some(c) = &o.camera.scene {
        put("--camera", s(c));
    }
    if let Some(m) = &o.mic {
        put("--mic", s(m.wav.as_str()));
    }
    if let Some(r) = &o.rtc.file {
        put("--rtc", s(r.as_str()));
    }
    if o.keep.is_some() {
        return Err(no("a kept phone (the GUI's phone folder)"));
    }
    // links
    if let Some(f) = &o.links.fbus_script {
        if f.sends.is_empty() && f.until.is_none() && f.walk.is_none() {
            put("--fbus-log", None);
        }
        if f.sends.len() > FBUS_SEND_MAX {
            return Err(no("more than 16 FBUS sends"));
        }
        for e in &f.sends {
            if e.at > FBUS_EXACT {
                return Err(no("an FBUS send step past 2^52 (the script reads steps as a double)"));
            }
            if e.payload.is_empty() || e.payload.len() > FBUS_PAYLOAD_MAX {
                return Err(no("an FBUS send with no payload, or more than 1,024 bytes"));
            }
            let hex: String = e.payload.iter().map(|b| format!("{b:02X}")).collect();
            put("--fbus-send", Some(format!("{}:{:X}:{hex}", e.at, e.msg_type)));
        }
        if let Some(u) = f.until {
            if u.grace > FBUS_EXACT {
                return Err(no("an FBUS grace past 2^52"));
            }
            put(
                "--fbus-until",
                Some(format!("{:X}:{:X}:{}", u.msg_type, u.msg_id, u.grace)),
            );
        }
        if let Some(w) = f.walk {
            if w.at > FBUS_EXACT {
                return Err(no("an FBUS walk step past 2^52"));
            }
            put("--fbus-walk", Some(format!("{}:{:X}", w.at, w.id)));
        }
    }
    if let Some(t) = &o.links.fbus_tcp {
        put("--fbus-tcp", s(t));
    }
    if let Some(t) = &o.links.ir_tcp {
        put("--ir-tcp", s(t));
    }
    if o.links.link_log {
        put("--link-log", None);
    }
    render_rest(o, &mut put)?;
    if let Some(img) = image {
        a.extend([String::from("--"), img]);
    }
    if a.iter().any(|x| x.contains('\0')) {
        return Err(no("a NUL in an argument (a C string ends there)"));
    }
    Ok(a)
}

/// The rest of [`to_run_args`], split off to keep each function's frame small.
fn render_rest(o: &SessionOptions, put: &mut dyn FnMut(&str, Option<String>)) -> Result<(), Inexpressible> {
    let s = |x: &str| Some(String::from(x));
    // instruments
    let i = &o.instruments;
    if let Some(p) = &i.trace {
        put("--trace", s(p.as_str()));
    }
    if let Some(p) = &i.lstrace {
        put("--lstrace", s(p.as_str()));
    }
    if i.lstrace_from != 0 {
        put("--lstrace-from", Some(i.lstrace_from.to_string()));
    }
    if i.lstrace_steps != 0 {
        put("--lstrace-steps", Some(i.lstrace_steps.to_string()));
    }
    if let Some(f) = &i.fold_at {
        put("--fold-at", s(f));
    }
    if let Some(p) = &i.signatures {
        put("--signatures", s(p.as_str()));
    }
    let p = &i.probes;
    if p.mmio_windows.len() > MMIO_WINDOWS_MAX || p.watch.len() > WATCH_MAX {
        return Err(no("more than 8 MMIO windows or 64 watched pcs"));
    }
    for w in &p.mmio_windows {
        if w.hi < w.lo {
            return Err(no("an MMIO window that ends before it starts"));
        }
        put("--mmio-log", Some(format!("0x{:X}..0x{:X}", w.lo, w.hi)));
    }
    if p.log_max != 4000 {
        put("--mmio-log-max", Some(p.log_max.to_string()));
    }
    if p.uem_regs == u32::MAX {
        put("--uem-log", s("all"));
    } else if p.uem_regs != 0 {
        let regs: Vec<String> = (0..32)
            .filter(|r| p.uem_regs >> r & 1 == 1)
            .map(|r| r.to_string())
            .collect();
        put("--uem-log", Some(regs.join(",")));
    }
    if p.mmio_hist {
        put("--mmio-hist", None);
    }
    if p.coverage {
        put("--coverage", None);
    }
    if let Some(f) = &p.coverage_out {
        put("--coverage-out", Some(f.0.clone()));
    }
    for w in &p.watch {
        if w & 1 != 0 {
            return Err(no("a watched pc with bit 0 set (the parse clears it)"));
        }
        put("--watch", Some(format!("0x{w:X}")));
    }
    if p.watch_max != 8 {
        put("--watch-max", Some(p.watch_max.to_string()));
    }
    if p.pc_hist {
        put("--pc-hist", None);
    }
    if p.watch_pc != 0 {
        put("--watch-pc", Some(format!("0x{:X}", p.watch_pc)));
    }
    if p.report_top != 40 {
        if p.report_top > 0xFFFF {
            return Err(no("a report longer than 65,535 rows"));
        }
        put("--report-top", Some(p.report_top.to_string()));
    }
    if i.swi_log {
        put("--swi-log", None);
    }
    if i.dsp_log {
        put("--dsp-log", None);
    }
    if i.poll_k != POLL_K_DEFAULT {
        if i.poll_k == 0 {
            return Err(no("a poll threshold of 0"));
        }
        put("--poll-k", Some(i.poll_k.to_string()));
    }
    if i.speed_every != 0 {
        put("--speed-every", Some(i.speed_every.to_string()));
    }
    // scripts
    if let Some(k) = &o.scripts.keys {
        put("--keys", s(k));
    }
    if let Some(p) = &o.scripts.scenario {
        put("--scenario", s(p.as_str()));
    }
    if let Some(p) = &o.scripts.scenario_shots {
        put("--scenario-shots", s(p.as_str()));
    }
    // snapshots
    let sn = &o.snapshots;
    if !sn.at.is_empty() {
        if sn.at.len() > SNAPSHOT_AT_MAX {
            return Err(no("more than 16 snapshot points"));
        }
        if sn.out.is_none() {
            return Err(no("snapshot points without --snapshot-out"));
        }
        let toks: Vec<String> = sn
            .at
            .iter()
            .map(|p| match p.event {
                None => p.at.to_string(),
                Some(e) => format!("{}@{}", e.name(), p.at),
            })
            .collect();
        put("--snapshot-at", Some(toks.join(",")));
    }
    if let Some(p) = &sn.out {
        put("--snapshot-out", s(p.as_str()));
    }
    if let Some(p) = &sn.restore {
        put("--snapshot-in", s(p.as_str()));
    }
    if let Some(r) = sn.rewind {
        if r.every == 0 || r.slots == 0 || r.slots > 64 {
            return Err(no("a rewind ring with no interval or 0 or more than 64 slots"));
        }
        put("--rewind", Some(format!("{}:{}", r.every, r.slots)));
    }
    if sn.rewind_out.as_str() != REWIND_OUT_DEFAULT {
        put("--rewind-out", s(sn.rewind_out.as_str()));
    }
    // machine
    let m = &o.machine;
    if m.watchdog == Watchdog::Permissive {
        put("--wdt-permissive", None);
    }
    if !m.irq_deliver {
        put("--no-irq-deliver", None);
    }
    if let Some(ab) = m.abort_at {
        if ab.step == 0 {
            return Err(no("an --abort-at step of 0"));
        }
        put(
            "--abort-at",
            Some(format!("{}{}", ab.step, if ab.fetch { ":fetch" } else { "" })),
        );
    }
    if m.swi_nop {
        put("--swi-nop", None);
    }
    if m.nor_instant {
        put("--nor-instant", None);
    }
    if !m.osmo {
        put("--no-osmo", None);
    }
    if m.bootrom_legacy {
        put("--bootrom-legacy", None);
    }
    if m.bootrom_discovery.is_some() {
        return Err(no("a boot-ROM discovery record (its flags are removed)"));
    }
    if let Some(h) = m.power_hold {
        if h == u64::MAX {
            return Err(no("a power-hold of 2^64-1 steps (the 'not given' sentinel)"));
        }
        put("--power-hold", Some(h.to_string()));
    }
    // outputs
    let out = &o.outputs;
    if let Some(p) = &out.screenshot {
        put("--screenshot", s(p.as_str()));
    }
    if out.shot_every != 0 {
        put("--shot-every", Some(out.shot_every.to_string()));
    }
    if out.shot_scale != 3 {
        put("--shot-scale", Some(out.shot_scale.to_string()));
    }
    if let Some(p) = &out.audio_out {
        put("--audio-out", s(p.as_str()));
    }
    if out.mute {
        put("--mute", None);
    }
    if out.quiet {
        put("--quiet", None);
    }
    // run
    if o.run.steps != 0 {
        put("--steps", Some(o.run.steps.to_string()));
    }
    if o.run.entry_only {
        return Err(no("the image's identity alone (`ngfxe identify`'s)"));
    }
    if o.run.interactive {
        return Err(no("an interactive session (the GUI's)"));
    }
    if o.run.restarts {
        return Err(no("a phone that restarts by its own reset (the GUI's)"));
    }
    if o.outputs.shot_every > i64::MAX as u64 || o.run.steps > i64::MAX as u64 {
        return Err(no("a step count past 2^63-1 (a signed 64-bit count)"));
    }
    if o.outputs.shot_scale > 0xFFFF {
        return Err(no("a screenshot scale past 65,535"));
    }
    Ok(())
}

/// The `--net KEY=VAL,…` spelling of a cell's values that differ from the default cell (`None`: none differs).
fn cell_spec(c: &CellOptions) -> Result<Option<String>, Inexpressible> {
    let d = CellOptions::default();
    let in_range = (1..=124).contains(&c.arfcn)
        && c.bsic <= 63
        && (1..=0xFFFD).contains(&c.lac)
        && (-120..=-20).contains(&c.rxlev_dbm);
    if !in_range {
        return Err(no("a cell value outside what --net takes"));
    }
    let mut kv: Vec<String> = Vec::new();
    if c.arfcn != d.arfcn {
        kv.push(format!("arfcn={}", c.arfcn));
    }
    if c.bsic != d.bsic {
        kv.push(format!("bsic={}", c.bsic));
    }
    if (c.mcc, c.mnc, c.mnc3) != (d.mcc, d.mnc, d.mnc3) {
        if c.mcc > 999 || c.mnc > if c.mnc3 { 999 } else { 99 } {
            return Err(no("a PLMN wider than its digits"));
        }
        kv.push(if c.mnc3 {
            format!("plmn={:03}-{:03}", c.mcc, c.mnc)
        } else {
            format!("plmn={:03}-{:02}", c.mcc, c.mnc)
        });
    }
    if c.lac != d.lac {
        kv.push(format!("lac={}", c.lac));
    }
    if c.ci != d.ci {
        kv.push(format!("ci={}", c.ci));
    }
    if c.rxlev_dbm != d.rxlev_dbm {
        kv.push(format!("rxlev={}", c.rxlev_dbm));
    }
    for (key, v, dv, cap) in [
        ("name", &c.name, &d.name, 32),
        ("short", &c.short_name, &d.short_name, 16),
    ] {
        if v != dv {
            if v.is_empty() || v.len() >= cap || v.contains(',') {
                return Err(no(format!(
                    "a network {key} the grammar cannot take (empty, too long, or with a comma)"
                )));
            }
            kv.push(format!("{key}={v}"));
        }
    }
    if c.answer_ms != d.answer_ms {
        if !c.answer_ms.is_multiple_of(1000) || c.answer_ms > 600_000 {
            return Err(no("an answer delay not in whole seconds up to 600"));
        }
        kv.push(format!("answer={}", c.answer_ms / 1000));
    }
    if c.gprs != d.gprs {
        kv.push(format!("gprs={}", u8::from(c.gprs)));
    }
    if c.rac != d.rac {
        kv.push(format!("rac={}", c.rac));
    }
    if c.air.ber_ppm != d.air.ber_ppm {
        if c.air.ber_ppm > 1_000_000 {
            return Err(no("a bit-error rate past 1,000,000 ppm"));
        }
        kv.push(format!("ber={}", c.air.ber_ppm));
    }
    if c.air.seed != d.air.seed {
        if c.air.seed > 0x7FFF_FFFF {
            return Err(no("a seed past a 32-bit long"));
        }
        kv.push(format!("seed={}", c.air.seed));
    }
    if c.air.codec != d.air.codec {
        kv.push(format!("codec={}", c.air.codec.name()));
    }
    if c.air.cs != d.air.cs {
        kv.push(format!("cs={}", c.air.cs.number()));
    }
    if c.air.slots != d.air.slots {
        kv.push(format!("slots={}", c.air.slots.number()));
    }
    if c.air.speech != d.air.speech {
        kv.push(format!("speech={}", c.air.speech.name()));
    }
    if c.internet != d.internet {
        kv.push(format!("internet={}", c.internet.name()));
    }
    if c.content != d.content {
        kv.push(format!("content={}", c.content.name()));
    }
    if c.settings != d.settings {
        kv.push(format!("settings={}", if c.settings { "on" } else { "off" }));
    }
    if c.push != d.push {
        kv.push(format!("push={}", if c.push { "on" } else { "off" }));
    }
    let (t, dt) = (&c.time, &d.time);
    if t.on != dt.on {
        kv.push(format!("time={}", if t.on { "on" } else { "off" }));
    }
    if let Some(clock) = t.clock.filter(|_| t.clock != dt.clock) {
        kv.push(format!("clock={clock}"));
    }
    if t.zone_q != dt.zone_q {
        kv.push(format!("zone={}", zone(t.zone_q)));
    }
    if t.dst != dt.dst {
        kv.push(format!("dst={}", t.dst));
    }
    Ok((!kv.is_empty()).then(|| kv.join(",")))
}

/// A zone of so many quarter hours as the flags spell it.
fn zone(q: i8) -> String {
    let m = i32::from(q.unsigned_abs()) * 15;
    let sign = if q < 0 { '-' } else { '+' };
    format!("{sign}{:02}:{:02}", m / 60, m % 60)
}
