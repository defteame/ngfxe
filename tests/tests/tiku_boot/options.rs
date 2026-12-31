// SPDX-License-Identifier: MPL-2.0

//! Every option of `ngfxe run` on a TIKU image, taken or refused. `CASES` puts each option on one side; an option the
//! parser has but the table lacks fails, so a new option must be placed (`ngfxe-cli`'s `run::bringup` says why the node
//! refuses the rest). Each case parses its arguments as `ngfxe run` does: a taken option is refused nothing, a refused
//! one gets a line naming it.

use std::collections::BTreeSet;

use ngfxe_testkit::trial::{Checks, Failed};
use ngfxe_tests::fail;

/// What a TIKU image's run does with an option.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum Side {
    /// The node takes it.
    Takes,
    /// The run refuses it, by its name.
    Refuses,
}

use Side::{Refuses, Takes};

/// One case: the arguments after `ngfxe run`, and the side.
type Case = (&'static [&'static str], Side);

/// Each option by its long name, and its cases. `img` stands for the image: nothing is read.
const CASES: &[(&str, &[Case])] = &[
    // the image and the machine
    ("flash", &[(&["--flash", "die.bin"], Takes)]),
    ("ppm", &[(&["img", "--ppm", "p.bin"], Refuses)]),
    ("pmm", &[(&["img", "--pmm", "p.bin"], Refuses)]),
    ("pmm-base", &[(&["img", "--pmm-base", "0x01B00000"], Refuses)]),
    ("nor-out", &[(&["img", "--nor-out", "n.bin"], Takes)]),
    ("board", &[(&["img", "--board", "rh12"], Takes)]),
    ("flash-id", &[(&["img", "--flash-id", "0089:8876:0001"], Refuses)]),
    ("lcd", &[(&["img", "--lcd", "none"], Refuses)]),
    (
        "fit",
        &[
            (&["img", "--fit", "pop-port=car-kit"], Takes),
            (&["img", "--fit", "cover=fun-shell"], Refuses),
        ],
    ),
    ("nor-instant", &[(&["img", "--nor-instant"], Refuses)]),
    ("signatures", &[(&["img", "--signatures", "s.toml"], Refuses)]),
    ("no-osmo", &[(&["img", "--no-osmo"], Refuses)]),
    (
        "expect-flash-sha256",
        &[(&["img", "--expect-flash-sha256", SHA], Takes)],
    ),
    (
        "power-hold",
        &[
            (&["img", "--power-hold", "0"], Takes),
            (&["img", "--power-hold", "5M"], Takes),
        ],
    ),
    ("dsp", &[(&["img", "--dsp", "hle"], Refuses)]),
    // the run's length and pacing
    ("steps", &[(&["img", "--steps", "10M"], Takes)]),
    ("speed-every", &[(&["img", "--speed-every", "10M"], Takes)]),
    ("quiet", &[(&["img", "--quiet"], Takes)]),
    ("mute", &[(&["img", "--mute"], Takes)]),
    // the user and the world
    ("keys", &[(&["img", "--keys", "250M:5"], Takes)]),
    ("scenario", &[(&["img", "--scenario", "a.scn"], Takes)]),
    (
        "scenario-shots",
        &[(&["img", "--scenario", "a.scn", "--scenario-shots", "d"], Takes)],
    ),
    ("sms-in", &[(&["img", "--sms-in", "100M:+15551234:hi"], Takes)]),
    ("broadcast-in", &[(&["img", "--broadcast-in", "100M:40:hi"], Takes)]),
    ("port-in", &[(&["img", "--port-in", "100M:+15551234:5000:hi"], Takes)]),
    (
        "smart-in",
        &[(&["img", "--smart-in", "100M:+15551234:tone:Up:d=8:c"], Takes)],
    ),
    ("flash-in", &[(&["img", "--flash-in", "100M:+15551234:hi"], Takes)]),
    ("position-in", &[(&["img", "--position-in", "100M:ask:Taxi"], Takes)]),
    ("time-in", &[(&["img", "--time-in", "100M:1765900000,+02:00"], Takes)]),
    ("call-in", &[(&["img", "--call-in", "100M:+15551234"], Takes)]),
    ("hangup", &[(&["img", "--hangup", "100M"], Takes)]),
    ("settings-in", &[(&["img", "--settings-in", "100M"], Takes)]),
    (
        "service-in",
        &[(&["img", "--service-in", "100M:open:http://a.example/"], Takes)],
    ),
    ("net", &[(&["img", "--net", "arfcn=5"], Takes)]),
    ("sim", &[(&["img", "--sim", "none"], Takes)]),
    ("battery", &[(&["img", "--battery", "50"], Refuses)]),
    ("adc", &[(&["img", "--adc", "0=100"], Refuses)]),
    ("camera", &[(&["img", "--camera", "none"], Takes)]),
    ("mic", &[(&["img", "--mic", "none"], Takes)]),
    ("rtc", &[(&["img", "--rtc", "r.bin"], Takes)]),
    // cable and air
    ("fbus-send", &[(&["img", "--fbus-send", "100M:0x40:00"], Takes)]),
    ("fbus-until", &[(&["img", "--fbus-until", "0x7f:0x01"], Takes)]),
    ("fbus-log", &[(&["img", "--fbus-log"], Takes)]),
    ("fbus-walk", &[(&["img", "--fbus-walk", "100M"], Takes)]),
    ("fbus-tcp", &[(&["img", "--fbus-tcp", "6000"], Takes)]),
    ("ir-tcp", &[(&["img", "--ir-tcp", "6001"], Takes)]),
    ("bluetooth", &[(&["img", "--bluetooth", "100M:near"], Takes)]),
    (
        "bluetooth-out",
        &[(&["img", "--bluetooth", "100M:near", "--bluetooth-out", "d"], Takes)],
    ),
    ("link-log", &[(&["img", "--fbus-tcp", "6000", "--link-log"], Takes)]),
    // outputs
    ("screenshot", &[(&["img", "--screenshot", "s.png"], Takes)]),
    ("shot-every", &[(&["img", "--shot-every", "10M"], Takes)]),
    ("shot-scale", &[(&["img", "--shot-scale", "2"], Takes)]),
    ("audio-out", &[(&["img", "--audio-out", "a.wav"], Takes)]),
    // state
    (
        "snapshot-at",
        &[(&["img", "--snapshot-at", "10M", "--snapshot-out", "s.snap"], Takes)],
    ),
    ("snapshot-out", &[(&["img", "--snapshot-out", "s.snap"], Takes)]),
    ("snapshot-in", &[(&["img", "--snapshot-in", "s.snap"], Takes)]),
    ("rewind", &[(&["img", "--rewind", "10M"], Refuses)]),
    (
        "rewind-out",
        &[(&["img", "--rewind", "10M", "--rewind-out", "r.snap"], Refuses)],
    ),
    // instruments
    ("trace", &[(&["img", "--trace", "t.dr4t"], Takes)]),
    ("lstrace", &[(&["img", "--lstrace", "l.lst1"], Refuses)]),
    (
        "lstrace-from",
        &[(&["img", "--lstrace", "l.lst1", "--lstrace-from", "5"], Refuses)],
    ),
    (
        "lstrace-steps",
        &[(&["img", "--lstrace", "l.lst1", "--lstrace-steps", "5"], Refuses)],
    ),
    ("fold-at", &[(&["img", "--fold-at", "100,200"], Takes)]),
    ("watch", &[(&["img", "--watch", "0x200"], Takes)]),
    (
        "watch-max",
        &[(&["img", "--watch", "0x200", "--watch-max", "3"], Takes)],
    ),
    ("watch-pc", &[(&["img", "--watch-pc", "0x200"], Takes)]),
    ("pc-hist", &[(&["img", "--pc-hist"], Takes)]),
    ("mmio-hist", &[(&["img", "--mmio-hist"], Takes)]),
    ("coverage", &[(&["img", "--coverage"], Takes)]),
    ("coverage-out", &[(&["img", "--coverage-out", "c.tsv"], Takes)]),
    ("mmio-log", &[(&["img", "--mmio-log", "0x0C300000+0x100"], Takes)]),
    (
        "mmio-log-max",
        &[(&["img", "--mmio-log", "0x0C300000", "--mmio-log-max", "10"], Takes)],
    ),
    ("uem-log", &[(&["img", "--uem-log", "all"], Takes)]),
    ("report-top", &[(&["img", "--report-top", "5"], Takes)]),
    ("swi-log", &[(&["img", "--swi-log"], Takes)]),
    ("dsp-log", &[(&["img", "--dsp-log"], Refuses)]),
    ("poll-k", &[(&["img", "--poll-k", "500"], Takes)]),
    // machine options
    ("wdt-strict", &[(&["img", "--wdt-strict"], Takes)]),
    ("wdt-permissive", &[(&["img", "--wdt-permissive"], Takes)]),
    ("no-irq-deliver", &[(&["img", "--no-irq-deliver"], Refuses)]),
    ("irq-deliver", &[(&["img", "--irq-deliver"], Takes)]),
    ("abort-at", &[(&["img", "--abort-at", "5M"], Refuses)]),
    ("swi-nop", &[(&["img", "--swi-nop"], Refuses)]),
    ("bootrom-legacy", &[(&["img", "--bootrom-legacy"], Refuses)]),
    // `ngfxe`'s own
    ("json", &[(&["img", "--json"], Takes)]),
    ("log", &[(&["img", "--log", "l.log"], Takes)]),
    ("replay", &[(&["img", "--replay", "l.log"], Takes)]),
    (
        "snapshots",
        &[(&["img", "--replay", "l.log", "--snapshots", "d"], Takes)],
    ),
    ("no-landmarks", &[(&["img", "--no-landmarks"], Takes)]),
    ("mdi-transcript", &[(&["img", "--mdi-transcript", "m.bin"], Refuses)]),
    ("install", &[(&["img", "--install", "a.jar"], Takes)]),
    (
        "install-at",
        &[(&["img", "--install", "a.jar", "--install-at", "5M"], Takes)],
    ),
    (
        "install-over",
        &[(&["img", "--install", "a.jar", "--install-over", "cable"], Takes)],
    ),
    (
        "install-into",
        &[(
            &["img", "--install", "a.mp3", "--install-into", "Gallery/Music files"],
            Takes,
        )],
    ),
    ("cover-suite", &[(&["img", "--cover-suite", "a.jad"], Refuses)]),
    ("internet-from", &[(&["img", "--internet-from", "d"], Takes)]),
    ("internet-late", &[(&["img", "--internet-late", "5M"], Takes)]),
    ("mms-in", &[(&["img", "--mms-in", "100M:+15551234:hi"], Takes)]),
    ("mms-echo", &[(&["img", "--mms-echo"], Takes)]),
    ("mms-out", &[(&["img", "--mms-out", "d"], Takes)]),
    (
        "mail-in",
        &[(&["img", "--mail-in", "100M:a@example.com:Lunch:hi"], Takes)],
    ),
    ("mail-out", &[(&["img", "--mail-out", "d"], Takes)]),
    (
        "mailbox",
        &[(
            &["img", "--net", "gprs=1,internet=operator,mail=on", "--mailbox", "d"],
            Takes,
        )],
    ),
    ("sync-in", &[(&["img", "--sync-in", "100M:a.vcf"], Takes)]),
    ("sync-out", &[(&["img", "--sync-out", "d"], Takes)]),
    ("pictures-out", &[(&["img", "--pictures-out", "d"], Takes)]),
    ("ota-offer", &[(&["img", "--ota-offer", "a.jad"], Takes)]),
    ("plug", &[(&["img", "--plug", "100M:pop-port=car-kit"], Takes)]),
    ("unplug", &[(&["img", "--unplug", "100M:pop-port=car-kit"], Takes)]),
    ("poc-link", &[(&["img", "--poc-link", "6002"], Refuses)]),
    ("sounds", &[(&["img", "--sounds", "none"], Refuses)]),
    ("placement", &[(&["img", "--placement", "off"], Takes)]),
];

/// A SHA-256 as `--expect-flash-sha256` spells one.
const SHA: &str = "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";

/// Checks each option's cases against the parser and the TIKU run's refusals.
pub(super) fn every_option() -> Result<(), Failed> {
    let mut c = Checks::new("every run option");
    let cmd = ngfxe_cli::bringup::run_command();
    let parser: BTreeSet<String> = cmd
        .get_arguments()
        .filter_map(|a| a.get_long().map(String::from))
        .collect();
    let table: BTreeSet<String> = CASES.iter().map(|(l, _)| String::from(*l)).collect();
    let missing: Vec<&String> = parser.difference(&table).collect();
    c.ok(
        &format!(
            "every option of `ngfxe run` ({}) is in the table: missing {missing:?}; decide whether the TIKU node takes or refuses it",
            parser.len()
        ),
        missing.is_empty(),
    )?;
    let stale: Vec<&String> = table.difference(&parser).collect();
    c.ok(
        &format!("no row for an option `ngfxe run` lacks: {stale:?}"),
        stale.is_empty(),
    )?;
    c.eq(
        "the bare run refuses nothing",
        ngfxe_cli::bringup::refusals(&["img"]),
        Ok(Vec::new()),
    )?;
    let (mut takes, mut refuses) = (0, 0);
    for (long, cases) in CASES {
        let flag = format!("--{long}");
        for (args, side) in *cases {
            let got = ngfxe_cli::bringup::refusals(args);
            let what = format!("{flag}: {args:?}");
            match side {
                Takes => {
                    takes += 1;
                    c.eq(&format!("{what} taken"), got, Ok(Vec::new()))?;
                }
                Refuses => {
                    refuses += 1;
                    let lines = got.map_err(|e| fail(format!("{what}: the parser refused it: {e}")))?;
                    c.ok(
                        &format!("{what} refused in words: {lines:?}"),
                        lines
                            .iter()
                            .any(|l| l.split(':').next().is_some_and(|f| f.split(", ").any(|x| x == flag))),
                    )?;
                }
            }
        }
    }
    c.ok(
        &format!("{takes} case(s) taken, {refuses} refused by the TIKU run"),
        true,
    )?;
    c.finish()
}
