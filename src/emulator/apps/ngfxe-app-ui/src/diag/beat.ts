// SPDX-License-Identifier: MPL-2.0
// What the collector reads of the app and the events it makes of it: the app's state as the drivers' hook gives it
// (`window.__ngfxe.state()`, in every build), read at each beat and between them to see what changed (the phone started
// or stopped, its size, the bars, a sound kept), and the start's facts of the browser and the device. Pure functions
// over that state, each tested without a page.

/** The parts of the app's state the collector reads (`../app/page.ts`'s `testState`). */
export interface AppView {
  phase?: string;
  stage?: string;
  immersive?: boolean | null;
  dsp?: string;
  phone?: {
    open?: boolean;
    key?: string;
    session?: number;
    state?: string;
    speed_pct?: number;
    guest_ms?: number;
    scale?: number;
    fit?: boolean;
    measure?: { fit?: number } | null;
    skin?: string | null;
  };
  phones?: { key?: string; model?: string }[];
  sounds?: unknown[];
  sound?: { state?: string | null } | null;
  core?: {
    dsp?: string;
    stats?: { wasm_bytes?: number; wasm_table?: number; xlat_compile_us?: number } | null;
  };
}

/** The page's own readings at a beat: its frames, its estimates, what the browser says of the JS heap. */
export interface PageReadings {
  frames: {
    frames_ms: number;
    fps: number;
    frame_p95_ms: number;
    frames_over_50: number;
    long_tasks: number;
    long_task_ms: number;
  };
  /** The page's own estimates (`./estimate.ts`): its own layers, the stage's floor; the browser may promote more by
   *  overlap at large sizes. */
  est: { decoded_mb: number; canvas_mb: number; layer_mb: number; layers: number };
  lights_lit: number;
  js_heap_mb: number | null;
  stage: [number, number] | null;
  dpr: number;
  visible: boolean;
  t: number;
  cost_us?: number;
}

const MB = 1024 * 1024;

/** The model of the running phone, by its key in the library's list. */
export function modelOf(s: AppView): string | undefined {
  const key = s.phone?.key;
  return key === undefined ? undefined : s.phones?.find((p) => p.key === key)?.model;
}

/** A beat's fields (the wire cleans them: `./wire.ts`). */
export function beatFields(s: AppView, r: PageReadings): Record<string, unknown> {
  const p = s.phone?.open ? s.phone : undefined;
  const stats = s.core?.stats ?? null;
  return {
    t: Math.round(r.t),
    phone: p ? (p.state ?? "open") : "none",
    ...(p?.speed_pct !== undefined ? { speed_pct: Math.round(p.speed_pct) } : {}),
    ...(p?.guest_ms !== undefined ? { guest_ms: Math.round(p.guest_ms) } : {}),
    ...(r.frames.frames_ms > 0
      ? r.frames
      : { frames_ms: 0, long_tasks: r.frames.long_tasks, long_task_ms: r.frames.long_task_ms }),
    ...(r.js_heap_mb !== null ? { js_heap_mb: r.js_heap_mb } : {}),
    ...(stats?.wasm_bytes !== undefined ? { wasm_mb: stats.wasm_bytes / MB } : {}),
    ...(stats?.wasm_table !== undefined ? { wasm_table: stats.wasm_table } : {}),
    ...(stats?.xlat_compile_us !== undefined ? { xlat_compile_ms: stats.xlat_compile_us / 1000 } : {}),
    ...(r.stage ? { stage: r.stage } : {}),
    ...(p?.scale !== undefined ? { scale: p.scale } : {}),
    // the scale that fits the stage now (the view's measure), beside the scale shown
    ...(p?.measure?.fit !== undefined ? { fit: p.measure.fit } : {}),
    dpr: r.dpr,
    lights_lit: r.lights_lit,
    visible: r.visible,
    ...(s.sound?.state ? { audio: s.sound.state } : {}),
    ...(r.cost_us !== undefined ? { cost_us: r.cost_us } : {}),
    est: r.est,
  };
}

/** The browser's and the device's facts at the start, and the build's. */
export function startFields(
  nav: { userAgent?: string; platform?: string; deviceMemory?: number; hardwareConcurrency?: number },
  screen: { width: number; height: number },
  dpr: number,
  build: { version?: string | undefined; commit?: string | undefined },
  doc: { theme?: string | undefined; mode?: string | undefined },
  isolated: boolean,
  t: number,
): Record<string, unknown> {
  return {
    t: Math.round(t),
    ua: nav.userAgent,
    platform: nav.platform,
    screen: [Math.round(screen.width), Math.round(screen.height)],
    dpr,
    device_memory: nav.deviceMemory,
    cores: nav.hardwareConcurrency,
    version: build.version,
    commit: build.commit,
    theme: doc.theme,
    mode: doc.mode,
    isolated,
  };
}

/** What changed between two readings of the app, as events (`kind`, fields): the phone started, stopped or failed,
 *  its size, the bars, a sound kept. */
export function changes(
  before: AppView | null,
  now: AppView,
  t: number,
): { kind: string; fields: Record<string, unknown> }[] {
  const out: { kind: string; fields: Record<string, unknown> }[] = [];
  const t0 = Math.round(t);
  const a = before?.phone?.open ? before.phone : undefined;
  const b = now.phone?.open ? now.phone : undefined;
  const phoneFields = (s: AppView, p: NonNullable<AppView["phone"]>) => ({
    model: modelOf(s),
    skin: p.skin ?? undefined,
    dsp: s.core?.dsp ?? s.dsp,
  });
  if (b && (!a || a.session !== b.session))
    out.push({ kind: "phone", fields: { t: t0, action: "start", ...phoneFields(now, b) } });
  if (a && !b) out.push({ kind: "phone", fields: { t: t0, action: "stop", ...phoneFields(before ?? now, a) } });
  if (a && b && a.session === b.session && a.state !== b.state && b.state !== "running")
    out.push({ kind: "phone", fields: { t: t0, action: b.state ?? "changed", ...phoneFields(now, b) } });
  if (a && b && a.session === b.session && a.scale !== b.scale && a.scale !== undefined && b.scale !== undefined)
    out.push({ kind: "zoom", fields: { t: t0, from: a.scale, to: b.scale } });
  if (before && before.immersive !== now.immersive && now.immersive !== undefined && now.immersive !== null)
    out.push({ kind: "bars", fields: { t: t0, shown: !now.immersive } });
  const kept = (now.sounds?.length ?? 0) - (before?.sounds?.length ?? 0);
  if (before && kept > 0) out.push({ kind: "sound", fields: { t: t0, action: "kept" } });
  return out;
}
