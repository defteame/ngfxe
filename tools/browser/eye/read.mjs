// SPDX-License-Identifier: MPL-2.0
// The eye's figures per item, from `eye.mjs`'s reports.
//
//   node read.mjs FILE.jsonl [FILE.jsonl …] [--json]
//
// Each item's phase (the boot, a ring, a call, a held game played), over the reports inside it (one a second, the
// differences between neighbours):
//   speed      the guest's time a host second over the item (the pacer's: at most 1.00, real time)
//   <1.0       the seconds under real time (a second whose guest time ran under 0.99 of its host time) / the seconds
//   stood      the seconds the worker stood still between two reports (no slice run for 2 s or more: a pause, a
//              browser's stall), left out of the rest
//   gap        the longest gap between two slices' ends (the screen and the sound could not move), ms, and the seconds
//              with one over 100 ms
//   und/s      the audio worklet's underruns a second (where the browser has an audio device)
//   run        the worker busy in its slices' run (their run time a host second)
//   out        the worker's time outside its slices' run but inside its steps — the parts (the report's): the sound
//              (snd), the session's events and links (ev), the frame read, compared and handed on (frm; the host's
//              drawing within it, drw), the status (st), the kept state (per), each a share of the host's time
//   between    the time between two steps: after a yield (yld) — the turn back through the worker's loop and what ran
//              on it meanwhile — and after a sleep (slp)
//   fps        frames sent to the canvas a second; st/s statuses posted a second; snd/s the sound's posts a second;
//              yld/s the yields a second, on/s the steps run on in the same turn without one
// A game's seconds are its seconds in play: those with 10 frames made or more (a menu or a game-over screen makes
// none); the boot's, a ring's and a call's every second.
import { readFileSync } from "node:fs";

const args = process.argv.slice(2);
const asJson = args.includes("--json");
const files = args.filter((x) => x !== "--json");
if (files.length === 0) {
  console.error("usage: node read.mjs FILE.jsonl [FILE.jsonl …] [--json]");
  process.exit(2);
}

const rows = [];
for (const f of files) {
  const recs = readFileSync(f, "utf8")
    .split("\n")
    .filter(Boolean)
    .map((l) => JSON.parse(l));
  const label = recs.find((r) => r.label)?.label ?? f;
  const reports = recs.filter((r) => r.kind === "report");
  const phases = [...new Set(reports.map((r) => r.phase))].filter((ph) =>
    recs.some((r) => r.kind === "play" && r.id === ph),
  );
  for (const ph of phases) {
    const rs = reports.filter((r) => r.phase === ph);
    const game = recs.some((r) => r.kind === "loaded" && r.id === ph);
    const secs = [];
    let stood = 0;
    for (let i = 1; i < rs.length; i++) {
      const [a, b] = [rs[i - 1], rs[i]];
      const host = b.host_us - a.host_us;
      if (host <= 0 || b.slices < a.slices) continue;
      // the worker standing still between two reports (no slice for seconds: a pause the page asked for, or a browser
      // stall such as Firefox's ~10 s, about once a phone): counted apart
      if (host > 2_000_000 && b.run_us - a.run_us < 0.2 * host) {
        stood += host;
        continue;
      }
      const made = b.frames_made - a.frames_made;
      if (game && made < 10) continue;
      const d = (k) => (b.parts && a.parts ? b.parts[k] - a.parts[k] : null);
      secs.push({
        host,
        guest: b.guest_us - a.guest_us,
        gap: b.gap_max_us,
        // the worklet's counts start again with its port (a call's audio path, a restore): a fall is a new count
        und: Math.max(0, (b.audio?.underrun_events ?? 0) - (a.audio?.underrun_events ?? 0)),
        rate: b.audio?.device_rate ?? 0,
        run: b.run_us - a.run_us,
        sent: b.frames_sent - a.frames_sent,
        parts: b.parts && a.parts,
        snd: d("audio_us"),
        ev: d("events_us"),
        frm: d("frame_us"),
        drw: d("draw_us"),
        st: d("status_us"),
        per: d("persist_us"),
        step: d("step_us"),
        yld: d("yield_us"),
        slp: d("sleep_us"),
        sts: d("status_posts"),
        sps: d("audio_posts"),
        ylds: d("yields"),
        // a report from before the turn has no count of the steps run on
        ons: b.parts && a.parts ? (b.parts.ran_on ?? 0) - (a.parts.ran_on ?? 0) : null,
      });
    }
    if (secs.length === 0) continue;
    const sum = (k) => secs.reduce((n, s) => n + (s[k] ?? 0), 0);
    const host = sum("host");
    const share = (k) => (secs.every((s) => s.parts) ? sum(k) / host : null);
    const perSec = (k) => (secs.every((s) => s.parts) ? (sum(k) * 1e6) / host : null);
    const audio = secs.some((s) => s.rate > 0);
    rows.push({
      label,
      item: ph,
      secs: secs.length,
      stood_s: stood / 1e6,
      speed: sum("guest") / host,
      under: secs.filter((s) => s.guest < 0.99 * s.host).length,
      gap_ms: Math.max(...secs.map((s) => s.gap)) / 1000,
      over100: secs.filter((s) => s.gap > 100_000).length,
      und_s: audio ? (sum("und") * 1e6) / host : null,
      run: sum("run") / host,
      fps: (sum("sent") * 1e6) / host,
      // the step's own time outside its run: the parts and the rest
      out: share("step") === null ? null : share("step") - sum("run") / host,
      snd: share("snd"),
      ev: share("ev"),
      frm: share("frm"),
      drw: share("drw"),
      st: share("st"),
      per: share("per"),
      yld: share("yld"),
      slp: share("slp"),
      st_s: perSec("sts"),
      snd_s: perSec("sps"),
      yld_s: perSec("ylds"),
      on_s: perSec("ons"),
    });
  }
}

if (asJson) {
  console.log(JSON.stringify(rows, null, 1));
} else {
  const f = (x, n = 2) => (x === null || x === undefined ? "-" : x.toFixed(n));
  const pc = (x) => (x === null || x === undefined ? "-" : (100 * x).toFixed(1));
  console.log(
    [
      "label",
      "item",
      "secs",
      "speed",
      "<1.0",
      "stood s",
      "gap ms (>100)",
      "und/s",
      "run%",
      "out%",
      "snd",
      "ev",
      "frm",
      "drw",
      "st",
      "per",
      "yld%",
      "slp%",
      "fps",
      "st/s",
      "snd/s",
      "yld/s",
      "on/s",
    ].join("\t"),
  );
  for (const r of rows) {
    console.log(
      [
        r.label,
        r.item,
        r.secs,
        f(r.speed),
        `${r.under}/${r.secs}`,
        f(r.stood_s, 0),
        `${f(r.gap_ms, 0)} (${r.over100})`,
        f(r.und_s, 1),
        pc(r.run),
        pc(r.out),
        pc(r.snd),
        pc(r.ev),
        pc(r.frm),
        pc(r.drw),
        pc(r.st),
        pc(r.per),
        pc(r.yld),
        pc(r.slp),
        f(r.fps, 0),
        f(r.st_s, 0),
        f(r.snd_s, 0),
        f(r.yld_s, 0),
        f(r.on_s, 0),
      ].join("\t"),
    );
  }
}
