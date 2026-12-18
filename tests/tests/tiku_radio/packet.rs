// SPDX-License-Identifier: MPL-2.0

//! The 6230's packet data: the same phone on a cell that offers GPRS.
//!
//! - the attach: Always online chosen in the menus attaches the phone to the network, with no settings and no context;
//! - the operator's settings, client provisioning with the multimedia messages' part, which the network sends by itself
//!   when the phone first registers: delivered, received, saved;
//! - the operator's home page through the phone's browser: the context active, the page fetched and shown;
//! - a site of the internet typed into Go to address, from the canned internet (`tests/scenarios/internet`), its page and
//!   pictures adapted for the phone by the operator's gateway, and as the site served them;
//! - a multimedia message in: the phone told of it, fetches it and shows its picture and its text;
//! - a multimedia message out: a text and one of the phone's own pictures, sent through the operator's MMSC;
//! - a Java app over the air: offered on the home page, fetched, saved and opened (needs `cargo xtask midlets`);
//! - the home page again, under the machine's audit: sampled throughout its fetch, full over stretches of it;
//! - the operator's streaming server (`--net stream=on`): `rtsp://operator` typed into the Media player's Go to address,
//!   its clip played in real time at each of the PDCH's coding schemes, in the AMR mode the scheme carries.
//!
//! All but the attach start from one snapshot, taken once the settings are saved and the phone is idle ([`settled`]).

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use ngfxe_emu_machine::{Audit, Sampling};
use ngfxe_emu_proto::api::Command;
use ngfxe_emu_proto::options::{CellOptions, Content, Internet, NetOptions, PdchCoding};
use ngfxe_emu_proto::payload::MmsPart;
use ngfxe_testkit::Corpus;
use ngfxe_testkit::corpus::repo_root;
use ngfxe_testkit::trial::{self, Checks, Failed};
use ngfxe_tests::fail;
use ngfxe_tests::skip::skip;

use super::{CAMPED_BY, HOLD, PEER, Phone, SECOND, media_of};

/// The glass below the title bar, whose GPRS mark comes and goes with the traffic: x, y, width, height.
const PAGE: [usize; 4] = [0, 18, 128, 110];
/// A note's text, without the mark that is drawn beside it in steps.
const NOTE: [usize; 4] = [0, 18, 96, 110];

/// From power-on to the last of the settings' three short messages. They go out as the phone first registers, before its
/// messaging is up: it refuses the first, and the service centre tries again half a minute later (about 60 guest seconds
/// to the last on 05.50).
const SETTINGS_WITHIN: u64 = 100 * SECOND;
/// "Connection settings received".
const SETTINGS_FNV: u64 = 0xC9A8_F62A_6312_F67B;
/// "Settings saved and activated".
const SAVED_FNV: u64 = 0xF149_F76F_3C5F_9618;
/// The idle screen, below its title bar.
const IDLE_FNV: u64 = 0x4C41_BA61_C1DA_8816;
/// The idle screen with the mark of a phone attached to GPRS, the whole glass.
const ATTACHED_FNV: u64 = 0x9E37_B8BD_DF6C_8F2C;
/// The operator's home page.
const HOME_FNV: u64 = 0x07BA_A0E3_58D8_F77E;
/// mix.test's deck, adapted: its GIF scaled to the screen.
const SITE_FNV: u64 = 0xAFB9_E564_FBA9_A7A1;
/// The same deck as served: the GIF at its own 160 pixels, cut by the screen.
const SITE_SERVED_FNV: u64 = 0xC2CB_29B6_D727_814B;
/// "Multimedia message received".
const MMS_RECEIVED_FNV: u64 = 0xB273_F0B5_F78D_2FDB;
/// The message opened: its picture ([`scene`]) and the start of its text.
const MMS_SHOWN_FNV: u64 = 0x9FE9_1159_90AB_4E63;
/// "Multimedia message sent".
const MMS_SENT_FNV: u64 = 0xD720_112E_4DF5_ED71;
/// Hello's form.
const HELLO_FNV: u64 = 0xD61B_615F_26D5_CB05;

/// How far from its place, in τ (64 a bit period), the network finds every uplink burst for it to count as on time: half
/// a bit \[S\]. 05.50's bursts land from -28 to -12, on the packet channel as on the signalling one \[C:run\].
const UPLINK_TIMING: i32 = 32;
/// From choosing Always online to the phone attached.
const ATTACH_WITHIN: u64 = 8 * SECOND;
/// From the browser's start, or a message's, to the network's line: the attach, the context and the transfer (about 5
/// guest seconds for a page).
const FETCH_WITHIN: u64 = 20 * SECOND;
/// From a page's or a message's last octet to its picture on the glass.
const DRAWN_AFTER: u64 = 3 * SECOND;
/// From the phone's note that it wants the clock to the time's editor, and from one of the clock's editors to the next.
const NOTE_UP: u64 = 37_000_000;
/// From the zone's list to the date's editor.
const DATE_UP: u64 = 47_000_000;
/// A menu's key: the steps after it.
const KEY: u64 = 7_000_000;
/// A key that opens another view: the steps after it.
const VIEW: u64 = 27_000_000;

/// The recipient of the message out.
const TO: &str = "5550100";
/// The text of the message in.
const MMS_TEXT: &str = "Hello from the network";

/// To Always online from the idle screen: Menu, Settings, Connectivity, GPRS, GPRS connection, the second choice.
const ALWAYS_ONLINE: &[(&str, u64)] = &[
    ("select", VIEW),
    ("down", KEY),
    ("down", KEY),
    ("down", KEY),
    ("select", VIEW),
    ("down", KEY),
    ("down", KEY),
    ("down", KEY),
    ("down", KEY),
    ("down", KEY),
    ("select", VIEW),
    ("down", KEY),
    ("down", KEY),
    ("select", VIEW),
    ("select", VIEW),
    ("down", KEY),
    ("select", 0),
];

/// To the home page from the idle screen: Menu, Web, Home; the phone's note that it wants the clock first; the clock as
/// it stands: the time, the zone and the date.
const HOME: &[(&str, u64)] = &[
    ("select", VIEW),
    ("down", KEY),
    ("down", KEY),
    ("down", KEY),
    ("down", KEY),
    ("down", KEY),
    ("down", KEY),
    ("down", KEY),
    ("down", KEY),
    ("select", VIEW),
    ("select", NOTE_UP),
    ("select", NOTE_UP),
    ("select", NOTE_UP),
    ("select", DATE_UP),
    ("select", 0),
];

/// To the address editor from the idle screen: Menu, Web, Go to address (the seventh); the note and the clock as in
/// [`HOME`]; the editor.
const GO_TO: &[(&str, u64)] = &[
    ("select", VIEW),
    ("down", KEY),
    ("down", KEY),
    ("down", KEY),
    ("down", KEY),
    ("down", KEY),
    ("down", KEY),
    ("down", KEY),
    ("down", KEY),
    ("select", VIEW),
    ("down", KEY),
    ("down", KEY),
    ("down", KEY),
    ("down", KEY),
    ("down", KEY),
    ("down", KEY),
    ("select", NOTE_UP),
    ("select", NOTE_UP),
    ("select", NOTE_UP),
    ("select", DATE_UP),
    ("select", 110_000_000),
];

/// "mix.test" in the editor's multi-tap mode: each key and its presses.
const MIX_TEST: &[(&str, usize)] = &[
    ("6", 1),
    ("4", 3),
    ("9", 2),
    ("1", 1),
    ("8", 1),
    ("3", 2),
    ("7", 4),
    ("8", 1),
];

/// A multimedia message from the idle screen: Menu, Messages, Multimedia msgs., Create message; "Hi"; Options, Insert,
/// Image, Graphics, Clip-arts, the first; Options, Insert; Send, Phone number.
const COMPOSE: &[(&str, u64)] = &[
    ("select", VIEW),
    ("select", VIEW),
    ("down", KEY),
    ("select", VIEW),
    ("select", VIEW),
    ("4", HOLD),
    ("4", 61_000_000),
    ("4", HOLD),
    ("4", HOLD),
    ("4", 65_000_000),
    ("lsk", VIEW),
    ("select", VIEW),
    ("select", VIEW),
    ("down", KEY),
    ("down", KEY),
    ("down", KEY),
    ("select", VIEW),
    ("select", VIEW),
    ("select", VIEW),
    ("lsk", VIEW),
    ("select", 3 * VIEW),
    ("select", VIEW),
    ("select", VIEW),
];

/// The phone with its settings saved, once for every trial of the run.
static SETTLED: OnceLock<Result<Settled, String>> = OnceLock::new();

/// What [`settled`] saw and left.
#[derive(Clone)]
struct Settled {
    /// The parts of the settings' message that were delivered.
    delivered: usize,
    /// The note on their arrival, hashed.
    note: u64,
    /// The note once they are saved, hashed.
    saved: u64,
    /// The machine at the idle screen after it.
    snapshot: Vec<u8>,
}

/// The cell: GPRS with the internet through the host (the operator's own pages and its MMSC are the operator's still), a
/// site's content as `content`.
fn operator(content: Content) -> NetOptions {
    NetOptions {
        cell: CellOptions {
            gprs: true,
            internet: Internet::Host,
            content,
            ..CellOptions::default()
        },
        host: Vec::new(),
    }
}

/// The phone once its settings are saved, made once for every trial of the run.
fn settled(fw: &Corpus) -> Result<Settled, Failed> {
    SETTLED
        .get_or_init(|| settle(fw).map_err(|e| e.message().unwrap_or("the settings are not saved").to_owned()))
        .clone()
        .map_err(fail)
}

/// [`settled`]'s making: the settings' note, Options, Save, the idle screen.
fn settle(fw: &Corpus) -> Result<Settled, Failed> {
    settle_on(fw, operator(Content::Adapted))
}

/// [`settle`] on the cell `net`.
fn settle_on(fw: &Corpus, net: NetOptions) -> Result<Settled, Failed> {
    let mut p = Phone::open_on("settings", media_of(fw)?, net)?;
    p.until(
        "NET  settings delivered to the phone (message 3 of 3)",
        0,
        SETTINGS_WITHIN,
    )?;
    p.run_to(p.f.s.steps() + 2 * SECOND)?;
    p.say_lines(0);
    let delivered = p
        .net
        .iter()
        .filter(|(_, t)| t.starts_with("NET  settings delivered to the phone"))
        .count();
    let note = p.area(PAGE);
    p.press("lsk", VIEW)?;
    p.press("down", KEY)?;
    p.press("select", VIEW)?;
    let saved = p.area(NOTE);
    p.run_to(p.f.s.steps() + 3 * SECOND)?;
    if p.area(PAGE) != IDLE_FNV {
        return Err(fail(format!(
            "not at the idle screen after the settings: {:016X}",
            p.area(PAGE)
        )));
    }
    p.f.s.command(Command::SaveSnapshot);
    p.run_to(p.f.s.steps() + 1)?;
    let (step, snapshot) =
        p.f.saves
            .pop()
            .ok_or_else(|| fail("no snapshot of the settled phone"))?;
    trial::say(&format!("settled at step {step}"));
    Ok(Settled {
        delivered,
        note,
        saved,
        snapshot,
    })
}

/// A phone as [`settled`] left it, in a session of its own, a site's content as `content`.
fn resumed(test: &str, fw: &Corpus, content: Content) -> Result<Phone, Failed> {
    let snapshot = settled(fw)?.snapshot;
    let mut p = Phone::open_on(test, media_of(fw)?, operator(content))?;
    p.f.s.command(Command::LoadSnapshot(snapshot));
    resumed_in(p)
}

/// [`resumed`] in a session that starts from [`settled`]'s machine and whose runs stop where they are asked to
/// ([`Phone::open_exact`]).
fn resumed_exact(test: &str, fw: &Corpus, content: Content) -> Result<Phone, Failed> {
    let snapshot = settled(fw)?.snapshot;
    resumed_in(Phone::open_exact(test, media_of(fw)?, operator(content), &snapshot)?)
}

/// Phone `p`, holding [`settled`]'s machine, one step on.
fn resumed_in(mut p: Phone) -> Result<Phone, Failed> {
    p.run_to(p.f.s.steps() + 1)?;
    if p.f.s.steps() < CAMPED_BY {
        return Err(fail("the snapshot of the settled phone is not taken"));
    }
    p.net.clear();
    Ok(p)
}

/// The attach: on a cell that offers GPRS (no internet, no settings), Always online ([`ALWAYS_ONLINE`]) attaches the
/// phone: the network's packet node counts one attach, completed, and no context; the idle screen shows its mark.
pub(crate) fn attach(fw: &Corpus, c: &mut Checks) -> Result<(), Failed> {
    let net = NetOptions {
        cell: CellOptions {
            gprs: true,
            ..CellOptions::default()
        },
        host: Vec::new(),
    };
    let mut p = Phone::open_on("gprs attach", media_of(fw)?, net)?;
    p.run_to(CAMPED_BY)?;
    p.walk(ALWAYS_ONLINE)?;
    p.run_to(p.f.s.steps() + ATTACH_WITHIN)?;
    p.press("end", 4 * SECOND)?;
    let got = p.area([0, 0, 128, 128]);
    trial::say(&format!("the idle screen's FNV-1a 64 {got:016X}"));
    c.eq("the idle screen with the mark of an attached phone", got, ATTACHED_FNV)?;
    let report = p.report();
    for l in report.iter().filter(|l| l.starts_with("vnet: ")) {
        trial::say(l);
    }
    let sgsn = report.iter().find(|l| l.starts_with("vnet: sgsn "));
    c.ok(
        "the network holds the phone attached",
        sgsn.is_some_and(|l| l.starts_with("vnet: sgsn gmm attached ") && l.contains(" attach=1 complete=1 ")),
    )?;
    c.ok("with no context", p.line("NET  PDP context", 0).is_none())?;
    // the uplink's bursts, the signalling channel's and the packet channel's, where the network expects them
    let timing = report
        .iter()
        .find_map(|l| l.split_once("their timing from ").map(|(_, t)| t))
        .and_then(|t| {
            let mut w = t.split_whitespace();
            let lo = w.next()?.parse::<i32>().ok()?;
            let hi = w.nth(1)?.parse::<i32>().ok()?;
            Some((lo, hi))
        });
    trial::say(&format!("the uplink bursts' timing, τ: {timing:?}"));
    c.ok(
        &format!("every uplink burst within {UPLINK_TIMING} τ of its place"),
        timing.is_some_and(|(lo, hi)| lo.abs() <= UPLINK_TIMING && hi.abs() <= UPLINK_TIMING),
    )?;
    Ok(())
}

/// [`attach`]'s presses as keys scheduled at their own steps (`--keys`' spelling, the default hold): Always online's
/// walk from the camp at [`CAMPED_BY`], each key [`HOLD`] down then its wait, and End after [`ATTACH_WITHIN`]; and the
/// step the run ends at, End's four seconds after it. The steps follow the camp, so a clock that moves it moves them.
fn attach_schedule() -> (String, u64) {
    let mut keys = Vec::new();
    let mut at = CAMPED_BY;
    for &(key, after) in ALWAYS_ONLINE {
        keys.push(format!("{at}:{key}"));
        at += HOLD + after;
    }
    at += ATTACH_WITHIN;
    keys.push(format!("{at}:end"));
    (keys.join(","), at + HOLD + 4 * SECOND)
}

/// [`attach`] with its keys scheduled and its run ending where [`attach_schedule`] says ([`Phone::open_scripted`]): the
/// machine at that very step however it skips, for the on/off trial of a switch that moves the node's dues.
pub(crate) fn attach_scheduled(fw: &Corpus, c: &mut Checks) -> Result<(), Failed> {
    let net = NetOptions {
        cell: CellOptions {
            gprs: true,
            ..CellOptions::default()
        },
        host: Vec::new(),
    };
    let (keys, end) = attach_schedule();
    let mut p = Phone::open_scripted("gprs attach, keys scheduled", media_of(fw)?, net, &keys, end)?;
    p.run_to(end)?;
    c.eq("the run's end", p.f.s.steps(), end)?;
    let report = p.report();
    let sgsn = report.iter().find(|l| l.starts_with("vnet: sgsn "));
    c.ok(
        "the network holds the phone attached",
        sgsn.is_some_and(|l| l.starts_with("vnet: sgsn gmm attached ") && l.contains(" attach=1 complete=1 ")),
    )?;
    Ok(())
}

/// The operator's settings: the three short messages of the client provisioning delivered with nobody asking for them,
/// the phone's note on them ([`SETTINGS_FNV`]), Options and Save, its note that they are saved and activated
/// ([`SAVED_FNV`]).
pub(crate) fn settings(fw: &Corpus, c: &mut Checks) -> Result<(), Failed> {
    let s = settled(fw)?;
    trial::say(&format!("the notes' FNV-1a 64: {:016X}, {:016X}", s.note, s.saved));
    c.eq("the settings' three messages delivered", s.delivered, 3)?;
    c.eq("the phone shows the settings received", s.note, SETTINGS_FNV)?;
    c.eq("Save saves and activates them", s.saved, SAVED_FNV)?;
    Ok(())
}

/// The home page: [`HOME`] from the idle screen; the phone activates a context on the operator's access point, fetches
/// the page through its proxy, and shows it ([`HOME_FNV`]).
pub(crate) fn home_page(fw: &Corpus, c: &mut Checks) -> Result<(), Failed> {
    let mut p = resumed("home page", fw, Content::Adapted)?;
    let from = p.f.s.steps();
    p.walk(HOME)?;
    p.until(
        "NET  the operator's gateway: HTTP (proxy) GET http://10.64.0.1/ -> 200 OK",
        from,
        FETCH_WITHIN,
    )?;
    p.run_to(p.f.s.steps() + DRAWN_AFTER)?;
    p.say_lines(from);
    c.ok(
        "a context on the operator's access point",
        p.line("NET  PDP context 5 active: 10.64.1.5, APN \"internet\"", from)
            .is_some(),
    )?;
    let got = p.area(PAGE);
    trial::say(&format!("the page's FNV-1a 64 {got:016X}"));
    c.eq("the home page shown", got, HOME_FNV)?;
    Ok(())
}

/// Steps of the machine's full audit at a time ([`home_page_audited`]): it saves, reruns and compares the machine at every
/// skip, so a stretch at a time.
const AUDITED: u64 = 20_000;
/// Steps between two fully audited stretches, under the sampled audit.
const SAMPLED: u64 = SECOND / 8;
/// The fully audited stretches.
const STRETCHES: usize = 2;

/// The operator's home page as [`home_page`] fetches it, under the machine's audit from the context's activation to the
/// page drawn: the sampled audit throughout (`ngfxe_emu_machine::Sampling::DEFAULT`, the default tier's), and the full
/// audit over [`STRETCHES`] stretches of [`AUDITED`] steps while the page comes ([`SAMPLED`] steps apart), every skipped
/// device phase, sleep and batch checked against the work it skips, the DSPs' quiet ports among them. A finding stops
/// the session. The page is shown as there.
pub(crate) fn home_page_audited(fw: &Corpus, c: &mut Checks) -> Result<(), Failed> {
    let mut p = resumed("home page, audited", fw, Content::Adapted)?;
    let from = p.f.s.steps();
    let fetched = "NET  the operator's gateway: HTTP (proxy) GET http://10.64.0.1/ -> 200 OK";
    p.walk(HOME)?;
    p.until("NET  PDP context 5 active", from, FETCH_WITHIN)?;
    let mut full = 0;
    while full < STRETCHES && p.line(fetched, from).is_none() {
        p.f.s.audit_mode(Audit::Full);
        p.run_to(p.f.s.steps() + AUDITED)?;
        full += 1;
        p.f.s.audit_mode(Audit::Sampled(Sampling::DEFAULT));
        p.run_to(p.f.s.steps() + SAMPLED)?;
    }
    p.until(fetched, from, FETCH_WITHIN)?;
    p.run_to(p.f.s.steps() + DRAWN_AFTER)?;
    p.f.s.audit_mode(Audit::Off);
    trial::say(&format!("{full} stretch(es) of {AUDITED} steps under the full audit"));
    p.say_lines(from);
    c.ok("the fetch under the full audit", full > 0)?;
    c.eq("the home page shown", p.area(PAGE), HOME_FNV)?;
    Ok(())
}

/// A site of the internet: mix.test typed into Go to address ([`GO_TO`], [`MIX_TEST`]); the gateway hands the phone the
/// deck and its two pictures, a WBMP and a GIF wider than the screen, with `words` in its lines for the GIF, and the
/// phone shows them (`shown`).
fn site(fw: &Corpus, c: &mut Checks, test: &str, content: Content, words: &str, shown: u64) -> Result<(), Failed> {
    let mut p = resumed(test, fw, content)?;
    p.internet = Some(canned()?);
    let from = p.f.s.steps();
    p.walk(GO_TO)?;
    for &(key, n) in MIX_TEST {
        for _ in 0..n {
            p.press(key, HOLD)?;
        }
        p.run_to(p.f.s.steps() + 2 * HOLD)?;
    }
    p.run_to(p.f.s.steps() + VIEW)?;
    p.press("select", 0)?;
    p.until(
        &format!(
            "NET  the operator's gateway: HTTP (proxy) GET http://mix.test/bars.gif -> 200 OK (the internet: {words}"
        ),
        from,
        FETCH_WITHIN,
    )?;
    // the browser asks for the page and its pictures a second time, then shows them
    let by = p.f.s.steps() + FETCH_WITHIN;
    let mut got = p.area(PAGE);
    while got != shown && p.f.s.steps() < by {
        p.run_to(p.f.s.steps() + SECOND)?;
        got = p.area(PAGE);
    }
    p.say_lines(from);
    trial::say(&format!("the page's FNV-1a 64 {got:016X}"));
    c.eq("the page and its pictures shown", got, shown)?;
    Ok(())
}

/// The canned internet's sites (`tests/scenarios/internet`).
fn canned() -> Result<ngfxe_host_fetch::Canned, Failed> {
    let dir = repo_root().join("tests").join("scenarios").join("internet");
    ngfxe_host_fetch::Canned::from_dir(&dir).map_err(|e| fail(format!("{}: {e}", dir.display())))
}

/// [`site`], the content adapted for the phone (the default).
pub(crate) fn site_adapted(fw: &Corpus, c: &mut Checks) -> Result<(), Failed> {
    site(
        fw,
        c,
        "site adapted",
        Content::Adapted,
        "picture 120x24 image/gif, ",
        SITE_FNV,
    )
}

/// [`site`], the content as the site served it.
pub(crate) fn site_served(fw: &Corpus, c: &mut Checks) -> Result<(), Failed> {
    site(
        fw,
        c,
        "site served",
        Content::Served,
        "as served, 1564 octets)",
        SITE_SERVED_FNV,
    )
}

/// The picture of the message in: 160 x 120, colour ramps with a pattern over them, as a binary PPM (the MMSC makes it
/// what the phone takes).
fn scene() -> Vec<u8> {
    let mut out = b"P6\n160 120\n255\n".to_vec();
    for y in 0..120u32 {
        for x in 0..160u32 {
            out.extend_from_slice(&[(x * 255 / 160) as u8, (y * 255 / 120) as u8, (x ^ y) as u8]);
        }
    }
    out
}

/// A multimedia message in: the MMSC has one for the phone ([`scene`] and [`MMS_TEXT`]); the phone is told of it by
/// short message, fetches it at once over GPRS and says it has it; its note ([`MMS_RECEIVED_FNV`]), and Show shows the
/// picture and the text ([`MMS_SHOWN_FNV`]).
pub(crate) fn mms_in(fw: &Corpus, c: &mut Checks) -> Result<(), Failed> {
    mms_in_on(resumed("mms in", fw, Content::Adapted)?, c)
}

/// [`mms_in`] in a session whose runs stop where they are asked to ([`Phone::open_exact`]), for the on/off trials of a
/// switch that moves where a run stops: the phone it starts from sleeps, and as the apps run it a run goes past its
/// slice by a skip taken whole, so each key, sent where the last run stopped, would land at another step \[C:run: the
/// first run from the settled 05.50, asked for 1 step, stops 931 steps later with the phase marks on and where asked with
/// them off\].
pub(crate) fn mms_in_exact(fw: &Corpus, c: &mut Checks) -> Result<(), Failed> {
    mms_in_on(resumed_exact("mms in, exact runs", fw, Content::Adapted)?, c)
}

/// [`mms_in`] on phone `p`, as [`settled`] left it.
fn mms_in_on(mut p: Phone, c: &mut Checks) -> Result<(), Failed> {
    let from = p.f.s.steps();
    let parts = vec![
        MmsPart {
            content_type: String::from("image/x-portable-pixmap"),
            name: String::from("scene.ppm"),
            data: scene(),
        },
        MmsPart {
            content_type: String::from("text/plain; charset=utf-8"),
            name: String::new(),
            data: MMS_TEXT.as_bytes().to_vec(),
        },
    ];
    p.f.s.command(Command::MmsIn {
        from: String::from(PEER),
        subject: String::new(),
        parts,
    });
    p.until(
        "NET  the MMSC: message 1 retrieved by the phone (m-notifyresp-ind)",
        from,
        2 * FETCH_WITHIN,
    )?;
    p.run_to(p.f.s.steps() + 2 * DRAWN_AFTER)?;
    p.say_lines(from);
    c.ok(
        "the phone told of the message",
        p.line("NET  MMS notification delivered to the phone (message 1 of 1)", from)
            .is_some(),
    )?;
    c.ok(
        "and fetches it",
        p.line("NET  the MMSC: the phone fetched message 1 (", from).is_some(),
    )?;
    let got = p.area(PAGE);
    trial::say(&format!("the note's FNV-1a 64 {got:016X}"));
    c.eq("the phone shows the message received", got, MMS_RECEIVED_FNV)?;
    p.press("select", 2 * SECOND)?;
    let got = p.area(PAGE);
    trial::say(&format!("the message's FNV-1a 64 {got:016X}"));
    c.eq("Show shows it: its picture and its text", got, MMS_SHOWN_FNV)?;
    Ok(())
}

/// A multimedia message out: [`COMPOSE`] writes "Hi" under the first of the phone's own clip-arts, the number and OK
/// send it; the operator's MMSC takes it, with the text and the picture as the phone wrote them, and the phone says it
/// is sent ([`MMS_SENT_FNV`]).
pub(crate) fn mms_out(fw: &Corpus, c: &mut Checks) -> Result<(), Failed> {
    let mut p = resumed("mms out", fw, Content::Adapted)?;
    let from = p.f.s.steps();
    p.walk(COMPOSE)?;
    p.type_digits(TO)?;
    p.press("select", 0)?;
    p.until(
        &format!("NET  the MMSC: the phone sent message 1 to {TO}: 3 part(s) "),
        from,
        FETCH_WITHIN,
    )?;
    p.until(
        "NET  the operator's gateway: HTTP (proxy) POST http://mms.operator/ -> 200 OK",
        from,
        SECOND,
    )?;
    let mut sent = p.area(NOTE);
    let by = p.f.s.steps() + 4 * SECOND;
    while sent != MMS_SENT_FNV && p.f.s.steps() < by {
        p.run_to(p.f.s.steps() + SECOND / 4)?;
        sent = p.area(NOTE);
    }
    p.say_lines(from);
    c.eq("the phone shows the message sent", sent, MMS_SENT_FNV)?;
    let m = p
        .mms
        .first()
        .ok_or_else(|| fail("the host is not told of the message"))?;
    c.eq("to the number typed", m.0.as_slice(), &[String::from(TO)][..])?;
    let part = |kind: &str| m.1.iter().find(|x| x.content_type.starts_with(kind));
    c.eq(
        "its text",
        part("text/plain").map(|x| String::from_utf8_lossy(&x.data).into_owned()),
        Some(String::from("Hi")),
    )?;
    c.ok(
        "its picture, a GIF",
        part("image/gif").is_some_and(|x| x.data.starts_with(b"GIF8")),
    )?;
    Ok(())
}

/// Hello's descriptor from `cargo xtask midlets` (`<target>/midlets/hello/hello.jad`), or where it would be.
fn hello() -> Result<PathBuf, PathBuf> {
    let target = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .parent()
        .map_or_else(PathBuf::new, Path::to_path_buf);
    let jad = target.join("midlets").join("hello").join("hello.jad");
    if jad.is_file() { Ok(jad) } else { Err(jad) }
}

/// A Java app over the air: Hello (`tests/midlets/hello`) offered by the operator, on its home page; the link, Yes to
/// the unknown source, Accept, Yes to "Open now?"; the phone fetches its descriptor and its archive, and Hello's form is
/// shown ([`HELLO_FNV`]).
pub(crate) fn java(fw: &Corpus, c: &mut Checks) -> Result<(), Failed> {
    let jad = match hello() {
        Ok(jad) => jad,
        Err(at) => {
            skip(
                "tiku: a Java app over the air",
                &format!(
                    "no {}: build it with `cargo xtask midlets` (a JDK 8 and ProGuard)",
                    at.display()
                ),
            );
            return Ok(());
        }
    };
    let read = |p: &Path| std::fs::read(p).map_err(|e| fail(format!("{}: {e}", p.display())));
    let mut p = resumed("java", fw, Content::Adapted)?;
    let from = p.f.s.steps();
    p.f.s.command(Command::OtaOffer {
        jad: read(&jad)?,
        jar: read(&jad.with_extension("jar"))?,
    });
    let got = |what: &str| format!("NET  the operator's gateway: HTTP (proxy) GET http://{what} -> 200 OK");
    p.walk(HOME)?;
    p.until(&got("10.64.0.1/"), from, FETCH_WITHIN)?;
    p.run_to(p.f.s.steps() + DRAWN_AFTER)?;
    p.press("down", VIEW)?;
    p.press("down", VIEW)?;
    p.press("select", 0)?;
    p.until(&got("apps.operator/Hello.jad"), from, FETCH_WITHIN)?;
    p.run_to(p.f.s.steps() + DRAWN_AFTER)?;
    p.press("lsk", 2 * VIEW)?;
    p.press("select", 0)?;
    p.until(&got("apps.operator/hello.jar"), from, FETCH_WITHIN)?;
    p.run_to(p.f.s.steps() + 2 * DRAWN_AFTER)?;
    p.press("lsk", 4 * SECOND)?;
    p.say_lines(from);
    let form = p.area(PAGE);
    trial::say(&format!("the form's FNV-1a 64 {form:016X}"));
    c.eq("the app opened: its form", form, HELLO_FNV)?;
    Ok(())
}

// ---------------------------------------------------------------------------------------------------------------
// Streaming: the Media player's Go to address, rtsp://operator, on a cell with the operator's streaming server

/// To the address editor of the Media player from the idle screen: Menu, Media (the sixth), Media player (the second),
/// Go to address (the third); the clock's three notes and its date first, as the browser asks.
const MEDIA_GO_TO: &[(&str, u64)] = &[
    ("select", VIEW),
    ("down", KEY),
    ("down", KEY),
    ("down", KEY),
    ("down", KEY),
    ("down", KEY),
    ("select", VIEW),
    ("down", KEY),
    ("select", VIEW),
    ("down", KEY),
    ("down", KEY),
    ("select", NOTE_UP),
    ("select", NOTE_UP),
    ("select", NOTE_UP),
    ("select", DATE_UP),
    ("select", 110_000_000),
];

/// "operator" in the editor's multi-tap mode, after the `rtsp://` it holds: each key and its presses.
const OPERATOR: &[(&str, usize)] = &[
    ("6", 3),
    ("7", 1),
    ("3", 2),
    ("7", 3),
    ("2", 1),
    ("8", 1),
    ("6", 3),
    ("7", 3),
];

/// The streaming server's note on the PLAY it answered.
const PLAYS: &str = "NET  the operator's streaming server: PLAY ";
/// From Load to the PLAY: the context, the DESCRIBE, the SETUP \[C:run: about 4 s on 05.50\].
const PLAY_WITHIN: u64 = 20 * SECOND;
/// How long after the PLAY the clip is heard: the player's buffering (about 5 s \[C:run\]) and the clip to its last
/// pattern's start.
const LISTEN: u64 = 34 * SECOND;
/// A tone's strength in a 10 ms block at 16 kHz (a Goertzel amplitude, full scale 32767) above which the block carries
/// it \[S\]: the pips play at about 3,000 \[C:run: 05.50, CS-4\], the quiet under 100.
const TONE_LEVEL: f64 = 400.0;
/// The counting pips (`calls/counting-pips`, the clip's first pattern): fifteen pips of 1 kHz in groups of one to five,
/// then one of 1.5 kHz.
const PIPS: usize = 15;
/// The second group's first pip, the 1.5 kHz pip and the keypad tones' first pair (the digit 1, at the start of the
/// clip's fourth pattern, after the 326, 451 and 526 frames of the first three), each from the clip's start,
/// milliseconds: what the trial reckons from (the first pip may meet the player's start), and what it reaches in real
/// time.
const SECOND_GROUP_MS: u64 = 800;
const HIGH_PIP_MS: u64 = 6_000;
const KEYPAD_MS: u64 = 26_060;
/// The glide's start in the clip (after the 326 and 451 frames of the first two patterns), milliseconds.
const GLIDE_MS: u64 = 15_540;
/// How far a play in real time may stray: two blocks and the codec's delay \[S\].
const REAL_TIME_MS: u64 = 40;

/// The cell with the operator's streaming server: [`operator`]'s, its PDCH's data blocks in `cs`.
fn streaming(cs: PdchCoding) -> NetOptions {
    let mut n = operator(Content::Adapted);
    n.cell.stream = true;
    n.cell.air.cs = cs;
    n
}

/// The phone with its settings saved on [`streaming`]'s cell, once a run for each scheme (the scheme is a fact of the
/// network's state, so each has its own).
static STREAM_SETTLED: [OnceLock<Result<Settled, String>>; 4] = [const { OnceLock::new() }; 4];

/// The amplitude of `hz` in `block` at the phone's rate.
#[allow(
    clippy::disallowed_methods,
    reason = "a Goertzel filter: a test's analysis in floating point, never the machine's"
)]
fn goertzel(block: &[i16], hz: f64) -> f64 {
    let k = 2.0 * (2.0 * std::f64::consts::PI * hz / super::RATE as f64).cos();
    let (mut s1, mut s2) = (0.0f64, 0.0f64);
    for &x in block {
        let s0 = f64::from(x) + k * s1 - s2;
        (s2, s1) = (s1, s0);
    }
    let n = block.len().max(1) as f64;
    2.0 * (s1 * s1 + s2 * s2 - k * s1 * s2).max(0.0).sqrt() / n
}

/// The phone's sound's sample at step `step`: the session's sound starts where its machine was restored, so the place
/// is reckoned back from now (`p.pcm` holds every sample up to the current step).
fn sample_at(p: &Phone, step: u64) -> usize {
    let back = (p.f.s.steps().saturating_sub(step) * super::RATE / SECOND) as usize;
    p.pcm.len().saturating_sub(back)
}

/// What sounds in each 10 ms block of the phone's sound from sample `at` on: 1 kHz, 1.5 kHz, and the keypad's pair for
/// the digit 1 (697 and 1,209 Hz together, each louder than 1 kHz: a pip's edges spill into both).
fn tones_heard(p: &Phone, at: usize) -> Vec<[bool; 3]> {
    let at = at.min(p.pcm.len());
    let block = (super::RATE / 100) as usize;
    p.pcm[at..]
        .chunks_exact(block)
        .map(|b| {
            let (low, high) = (goertzel(b, 1_000.0), goertzel(b, 1_500.0));
            let (row, column) = (goertzel(b, 697.0), goertzel(b, 1_209.0));
            [
                low > TONE_LEVEL && low > high,
                high > TONE_LEVEL && high > low,
                row > TONE_LEVEL && column > TONE_LEVEL && low < row.min(column),
            ]
        })
        .collect()
}

/// When each of `tones_heard`'s tones starts, milliseconds from its first block.
fn onsets(heard: &[[bool; 3]], tone: usize) -> Vec<u64> {
    heard
        .windows(2)
        .enumerate()
        .filter(|(_, w)| !w[0][tone] && w[1][tone])
        .map(|(i, _)| (i as u64 + 1) * 10)
        .collect()
}

/// The streaming server's clip in the phone's Media player on a cell whose PDCH carries `cs`: the phone asks the
/// description, sets up the AMR track and plays it; the server's PLAY note names the mode the scheme carries; the
/// player's view runs; the phone plays the counting pips, fifteen of 1 kHz before the 1.5 kHz one, and the clip in
/// real time to its last pattern: the 1.5 kHz pip and the keypad tones each when the clip has them, from the second
/// group of pips.
fn stream_plays(fw: &Corpus, c: &mut Checks, cs: PdchCoding, mode: &str) -> Result<(), Failed> {
    let k = usize::from(cs.number()) - 1;
    let net = streaming(cs);
    let settled = STREAM_SETTLED[k]
        .get_or_init(|| {
            settle_on(fw, streaming(cs)).map_err(|e| e.message().unwrap_or("the settings are not saved").to_owned())
        })
        .clone()
        .map_err(fail)?;
    let mut p = Phone::open_on(&format!("streaming at CS-{}", k + 1), media_of(fw)?, net)?;
    p.f.s.command(Command::LoadSnapshot(settled.snapshot));
    let mut p = resumed_in(p)?;
    let from = p.f.s.steps();
    p.walk(MEDIA_GO_TO)?;
    for &(key, n) in OPERATOR {
        for _ in 0..n {
            p.press(key, HOLD)?;
        }
        p.run_to(p.f.s.steps() + 2 * HOLD)?;
    }
    p.run_to(p.f.s.steps() + VIEW)?;
    // Load
    p.press("select", 0)?;
    p.until(PLAYS, from, PLAY_WITHIN)?;
    let play = p.line(PLAYS, from).unwrap_or(from);
    let play_sample = sample_at(&p, play);
    let said = p
        .net
        .iter()
        .find(|(s, t)| *s == play && t.starts_with(PLAYS))
        .map(|(_, t)| t.clone())
        .unwrap_or_default();
    trial::say(&said);
    c.ok(
        &format!("the play goes in AMR {mode}, the mode CS-{} carries", k + 1),
        said.contains(&format!("-> 200, AMR {mode} from 0.000 s to 32.080 s")),
    )?;
    p.run_to(play + LISTEN / 2)?;
    let midway = p.screen();
    p.run_to(play + LISTEN)?;
    c.ok("the player's view runs on as the clip plays", p.screen() != midway)?;
    let heard = tones_heard(&p, play_sample);
    let (low, high, pair) = (onsets(&heard, 0), onsets(&heard, 1), onsets(&heard, 2));
    trial::say(&format!(
        "from the PLAY, ms: 1 kHz starts at {low:?}; 1.5 kHz at {high:?}; 697 + 1,209 Hz at {pair:?}"
    ));
    // the clip's start: the second group's first pip, less its place in the clip
    let start = low.get(1).map_or(0, |t| t.saturating_sub(SECOND_GROUP_MS));
    let after = |v: &[u64], from: u64| v.iter().copied().find(|&t| t > start + from).map_or(0, |t| t - start);
    // the keypad tones are the clip's last pattern: the pair is looked for past its glide's start
    let (high_at, pair_at) = (after(&high, 0), after(&pair, GLIDE_MS));
    let pips = low.iter().filter(|&&t| t < start + high_at).count();
    c.eq("the counting pips' 1 kHz pips before the 1.5 kHz one", pips, PIPS)?;
    trial::say(&format!(
        "the clip starts {start} ms after the PLAY; the 1.5 kHz pip at {high_at} ms of it ({HIGH_PIP_MS} in real time), \
         the keypad tones at {pair_at} ms ({KEYPAD_MS})"
    ));
    c.ok(
        "the clip plays in real time: the 1.5 kHz pip six seconds in",
        high_at.abs_diff(HIGH_PIP_MS) <= REAL_TIME_MS,
    )?;
    c.ok(
        "the clip plays in real time to its last pattern: the keypad tones 26.06 s in",
        pair_at.abs_diff(KEYPAD_MS) <= REAL_TIME_MS,
    )?;
    p.say_lines(from);
    for l in p
        .report()
        .iter()
        .filter(|l| l.starts_with("ipnet: streaming") || l.contains("sndcp"))
    {
        trial::say(l);
    }
    Ok(())
}

pub(crate) fn stream_cs1(fw: &Corpus, c: &mut Checks) -> Result<(), Failed> {
    stream_plays(fw, c, PdchCoding::Cs1, "4.75 kbit/s")
}

pub(crate) fn stream_cs2(fw: &Corpus, c: &mut Checks) -> Result<(), Failed> {
    stream_plays(fw, c, PdchCoding::Cs2, "7.95 kbit/s")
}

pub(crate) fn stream_cs3(fw: &Corpus, c: &mut Checks) -> Result<(), Failed> {
    stream_plays(fw, c, PdchCoding::Cs3, "10.2 kbit/s")
}

pub(crate) fn stream_cs4(fw: &Corpus, c: &mut Checks) -> Result<(), Failed> {
    stream_plays(fw, c, PdchCoding::Cs4, "12.2 kbit/s")
}
