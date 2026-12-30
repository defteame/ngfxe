// SPDX-License-Identifier: MPL-2.0
// The app's opt-in counts, numbers only, no id: how fast phones ran (seconds per band of real time), which failures
// happened, which models started in which DSP mode. Added up between reports and sent as one, in the gateway's shape
// (`@ngfxe/core`'s `counts.json`, held to the gateway's contract by `gen ts`); a model the gateway does not list is
// sent as `other`. No file name, address or anything a person typed or chose. The store sends them
// (`../../store/counts.ts`); this is the tally, with no clock of its own.

import contract from "@ngfxe/core/counts.json" with { type: "json" };

import { tryIdOf } from "../library/tryPhones";

/** The setting in the Settings menu, offered where the page's environment names ngfxe's gateway. */
export const COUNTS_LABEL = "Share anonymous counts";

/** Its note: what it sends. */
export const COUNTS_NOTE =
  "Every few minutes, numbers only go to ngfxe's server: phone speeds, models started, errors. No ids, file names, " +
  "addresses or anything you typed.";

/** A band of the phone's speed, as a share of real time. */
type SpeedBand = "lt25" | "25to50" | "50to75" | "75to97" | "realtime";

/** A failure: the core panicked, its worker died, the page or core did not load, a phone failed. */
export type FailureKind = "panic" | "core_died" | "load_error" | "phone_failed";

/** A report as the gateway takes it. */
export interface Report {
  wire: number;
  period_s: number;
  speed?: Partial<Record<SpeedBand, number>>;
  failures?: Partial<Record<FailureKind, number>>;
  phones?: Record<string, number>;
  dsp?: Partial<Record<"hle" | "lle", number>>;
}

/** The gateway's route for the counts. */
export const COUNTS_PATH: string = contract.path;

/** How often a report goes at most, ms: the gateway's refill (one each five minutes after its burst). */
export const REPORT_EVERY_MS = contract.rate.refill_s * 1000;

/** The band a speed falls in (`speed_pct`, percent of real time). */
export function speedBand(pct: number): SpeedBand {
  if (pct < 25) return "lt25";
  if (pct < 50) return "25to50";
  if (pct < 75) return "50to75";
  if (pct < 97) return "75to97";
  return "realtime";
}

/** A model as the counts name it: the word of its name with its number (`Nokia 6220 (RH-20)` → `6220`), as its address
 *  under `/try/` has it, where the gateway lists it, else `other`. */
export function modelKey(model: string): string {
  const short = tryIdOf(model.replace(/\s*\(.*\)\s*$/, ""));
  return contract.models.find((m) => m.toLowerCase() === short) ?? contract.other;
}

/** The counts' address, where the page's environment names the gateway (`relay`: its internet route,
 *  `…/api/internet/v1`); null where it names none (a local page, the desktop). */
export function countsUrl(relay: string | null | undefined): string | null {
  if (relay == null) return null;
  const base = relay.replace(/\/api\/internet\/v\d+$/, "");
  return base === relay ? null : `${base}${COUNTS_PATH}`;
}

/** The counts added up since the last report. */
export class Tally {
  private speed = new Map<SpeedBand, number>();
  private failures = new Map<FailureKind, number>();
  private phones = new Map<string, number>();
  private dsp = new Map<"hle" | "lle", number>();

  /** Since when, ms (the page's clock). */
  private since: number;

  constructor(now: number) {
    this.since = now;
  }

  /** A second of a running phone at `pct` % of real time (0: not measured yet, not counted). */
  second(pct: number): void {
    if (pct > 0) add(this.speed, speedBand(pct));
  }

  failed(kind: FailureKind): void {
    add(this.failures, kind);
  }

  /** A phone started: its model (the catalogue's name) and DSP mode. */
  started(model: string, dsp: "hle" | "lle"): void {
    add(this.phones, modelKey(model));
    add(this.dsp, dsp);
  }

  empty(): boolean {
    return this.speed.size + this.failures.size + this.phones.size + this.dsp.size === 0;
  }

  /** The report of what was counted since the last at `now` (ms), or null when nothing was; starts afresh. */
  take(now: number): Report | null {
    const period = Math.min(contract.period_s_max, Math.max(1, Math.round((now - this.since) / 1000)));
    const r: Report | null = this.empty()
      ? null
      : {
          wire: contract.wire,
          period_s: period,
          ...family("speed", this.speed),
          ...family("failures", this.failures),
          ...family("phones", this.phones),
          ...family("dsp", this.dsp),
        };
    this.speed.clear();
    this.failures.clear();
    this.phones.clear();
    this.dsp.clear();
    this.since = now;
    return r;
  }
}

function add<K>(m: Map<K, number>, k: K): void {
  m.set(k, Math.min(contract.count_max, (m.get(k) ?? 0) + 1));
}

/** A family of a report, left out when empty. */
function family<N extends string, K extends string>(name: N, m: Map<K, number>): Partial<Record<N, Record<K, number>>> {
  if (m.size === 0) return {};
  return { [name]: Object.fromEntries(m) as Record<K, number> } as Partial<Record<N, Record<K, number>>>;
}
