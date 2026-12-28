// SPDX-License-Identifier: MPL-2.0
// The measurement panel: the web app's own core (its worker, its LLE module, the DSP's code translated in the browser)
// runs a held state (a call, from a snapshot `ngfxe run --dsp lle` made) for a number of steps, interpreted and
// translated alternately (the probe's `xlat`), and reports each run's speed against real time (26 M steps a guest
// second). Shown only when the address asks (`?dsp=lle&measure`): a phone opens the app, picks the flash image and the
// snapshot from its own files (none is served) and measures. Every result also goes to `window.__ngfxeMeasure` for a
// driver, with whether the page is cross-origin isolated.

import type { Core, ProbeRequest, ProbeResult } from "../../core/types";
import { flagOn, pageFlags } from "../../core/flags";
import { isolationOf } from "../../model/options/isolation";

/** Steps per guest second (the step clock's 26 MHz). */
const REAL_TIME = 26_000_000;

/** One run's result as the panel keeps it. */
interface MeasureRun {
  round: number;
  xlat: boolean;
  steps: number;
  ms: number;
  realTime: number;
  translated: string;
  snapshot: string;
  error: string | null;
}

/** The first line of a translator's report, shortened to its counts (empty without one). */
function counts(r: ProbeResult): string {
  const first = (r.xlat ?? "").split("\n")[0] ?? "";
  return first.replace(/^xlat\s+/, "").slice(0, 160);
}

function median(xs: number[]): number {
  if (xs.length === 0) return 0;
  const s = [...xs].sort((a, b) => a - b);
  const m = Math.floor(s.length / 2);
  return s.length % 2 === 1 ? (s[m] ?? 0) : ((s[m - 1] ?? 0) + (s[m] ?? 0)) / 2;
}

/** Whether the page asks for the panel: the flag `debug.measure` (`?measure`, or the environment's). */
export function measureAsked(): boolean {
  return flagOn(pageFlags(), "debug.measure");
}

/** Installs the panel over the page, on `core`'s probe. */
export function installMeasurePanel(core: Core): void {
  const box = document.createElement("section");
  box.setAttribute("aria-label", "Measure a held state");
  box.style.cssText =
    "position:fixed;z-index:9999;right:8px;bottom:8px;max-width:min(calc(var(--view-w)*0.96),640px);max-height:calc(var(--view-h)*0.7);overflow:auto;" +
    "background:#111;color:#eee;font:12px/1.4 ui-monospace,monospace;padding:10px;border:1px solid #555;" +
    "border-radius:8px";
  const row = (label: string, input: HTMLElement): HTMLElement => {
    const l = document.createElement("label");
    l.style.cssText = "display:flex;gap:6px;align-items:center;margin:3px 0";
    l.append(label, input);
    return l;
  };
  const die = document.createElement("input");
  die.type = "file";
  die.name = "measure_die";
  die.id = "measure_die";
  const snap = document.createElement("input");
  snap.type = "file";
  snap.name = "measure_snapshot";
  snap.id = "measure_snapshot";
  const steps = document.createElement("input");
  steps.type = "number";
  steps.name = "measure_steps";
  steps.id = "measure_steps";
  steps.value = "52000000";
  steps.style.width = "10em";
  const rounds = document.createElement("input");
  rounds.type = "number";
  rounds.name = "measure_rounds";
  rounds.id = "measure_rounds";
  rounds.value = "3";
  rounds.style.width = "4em";
  const go = document.createElement("button");
  go.type = "button";
  go.textContent = "Measure";
  const out = document.createElement("pre");
  out.style.cssText = "white-space:pre-wrap;margin:6px 0 0";
  const title = document.createElement("strong");
  title.textContent = "LLE mode measured in this browser (interpreted and translated, alternately)";
  box.append(
    title,
    row("flash image (final.nor)", die),
    row("held state (.snap)", snap),
    row("steps", steps),
    row("rounds", rounds),
    go,
    out,
  );
  document.body.append(box);
  const isolation = isolationOf(window);
  const kept: { runs: MeasureRun[]; done: boolean; agent: string; isolated: boolean; ring: boolean } = {
    runs: [],
    done: false,
    agent: navigator.userAgent,
    isolated: isolation.isolated,
    ring: isolation.ring,
  };
  Object.defineProperty(window, "__ngfxeMeasure", { configurable: true, value: kept });
  const say = (line: string) => {
    out.textContent = `${out.textContent}${line}\n`;
  };
  say(`this page: ${isolation.line}`);
  go.addEventListener("click", () => {
    const image = die.files?.[0];
    const held = snap.files?.[0];
    const probe = core.probe;
    if (!image || !held || !probe) {
      say("pick the flash image and the held state first (and open the page with ?dsp=lle)");
      return;
    }
    go.disabled = true;
    const n = Math.max(1, Math.min(20, Number(rounds.value) || 1));
    const request = (xlat: boolean): ProbeRequest => ({
      steps: Math.max(1, Number(steps.value) || 52_000_000),
      slice: 0,
      image: image.name,
      firmware: false,
      snapshot: held.name,
      quiet: true,
      no_hashes: false,
      no_landmarks: true,
      dsp: "lle",
      xlat,
    });
    void (async () => {
      say(navigator.userAgent);
      say(`crossOriginIsolated ${String(isolation.isolated)}`);
      for (let round = 1; round <= n; round++) {
        // alternated: the translated run first in even rounds
        const order = round % 2 === 0 ? [true, false] : [false, true];
        for (const xlat of order) {
          const r = await probe(request(xlat), image, { snapshot: held }).catch((e: unknown): ProbeResult => ({
            steps: 0,
            ran: 0,
            folds: [],
            lines: 0,
            lines_fnv: "",
            screen_fnv: "",
            snapshot_sha256: "",
            die_sha256: "",
            stop: null,
            slices: 0,
            ms: 0,
            msteps_per_s: 0,
            error: String(e),
          }));
          const run: MeasureRun = {
            round,
            xlat,
            steps: r.ran,
            ms: r.ms,
            realTime: r.ms > 0 ? r.ran / REAL_TIME / (r.ms / 1000) : 0,
            translated: counts(r),
            snapshot: r.snapshot_sha256,
            error: r.error ?? null,
          };
          kept.runs.push(run);
          say(
            `round ${round} ${xlat ? "translated " : "interpreted"}: ${run.steps} steps in ${(run.ms / 1000).toFixed(2)} s, ` +
              `${run.realTime.toFixed(3)}x real time${run.error ? `, ERROR ${run.error}` : ""}` +
              (run.translated ? `\n  ${run.translated}` : ""),
          );
        }
      }
      const of = (x: boolean) => median(kept.runs.filter((r) => r.xlat === x && !r.error).map((r) => r.realTime));
      const [i, t] = [of(false), of(true)];
      const same = new Set(kept.runs.filter((r) => !r.error).map((r) => r.snapshot)).size === 1;
      say(
        `median: interpreted ${i.toFixed(3)}x, translated ${t.toFixed(3)}x real time ` +
          `(x${i > 0 ? (t / i).toFixed(2) : "?"}); every run's end ${same ? "the same machine" : "NOT the same machine"}`,
      );
      kept.done = true;
      go.disabled = false;
    })();
  });
}
