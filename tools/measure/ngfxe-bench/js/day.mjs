// SPDX-License-Identifier: MPL-2.0
// A phone's day judged: the scenes of a day's file (`../days/PHONE.json`), each a stretch of one paced run from
// power-on, by the driver's own timeline, so the desktop's trace and the page's are read the same way.
//
//   node day.mjs --day FILE.json --trace FILE.json [--trace FILE.json ...] [--out FILE.json]
//
// A trace is `scene_speed --paced --day FILE --trace FILE`'s, or `paced.mjs --scenes FILE --trace --out FILE`'s (the
// day its only scene; with `--sessions` a day a session, each its own table). The timeline has a row for each tenth of
// a second of wall time with the guest's time at its end; between two rows the guest's time is taken as even. For each
// scene and trace:
//
// - `mean`: the scene's guest time over the wall time it took. 1 is real time; the pacer lets a run catch up after a
//   stall, so a scene can be a little over it.
// - `worst`: the slowest stretch of one guest second wholly in the scene, wherever it starts (a row's end).
// - `slow`: the share of those stretches under 0.95.
// - `resets`: how often the pacer gave up time it could not make up (it fell more than 250 ms behind).
// - `breaks`: the sound's runs dry while the phone was sounding (a row within a quarter of a second of the gap has a
//   sample over the quiet level), and their milliseconds; a run dry in silence is counted apart (`silent`).
// - `run`: the machine's own share of the wall time, percent (the rest is the driver's work and sleep): what is left
//   to spare where the scene keeps real time.
import { readFile, writeFile } from "node:fs/promises";

const args = process.argv.slice(2);
const all = (name) => args.flatMap((a, i) => (a === name ? [args[i + 1]] : []));
const [dayFile] = all("--day");
const traces = all("--trace");
const [out] = all("--out");
if (!dayFile || traces.length === 0) {
  console.error("usage: node day.mjs --day FILE.json --trace FILE.json [--trace FILE.json ...] [--out FILE.json]");
  process.exit(2);
}

/** Steps a guest microsecond. */
const PER_US = 26;
/** A guest second, microseconds. */
const SECOND = 1_000_000;
/** The slowest rate that is still as good as real time. */
const FLOOR = 0.95;
/** The loudest sample of a quiet row (`ngfxe_app_proto::protocol::sound_ring::QUIET`). */
const QUIET = 256;
/** How far from a gap a sounding row counts, microseconds of wall. */
const NEAR = 250_000;
/** The gaps' kinds that are runs dry, in a page: the sound output's own, and its stalls. */
const OUTPUT_DRY = new Set([1, 3]);
/** And in the native tool, whose host plays nothing: the driver's model's. A page has both, of the same sound. */
const MODEL_DRY = new Set([11]);

/** A step count as the scripts spell it (`430M`, `1.5G`, digits), as guest microseconds. */
function us(x) {
  const m = /^([\d.]+)([KMG]?)$/i.exec(String(x));
  if (!m) throw new Error(`not a step count: ${x}`);
  return (Number(m[1]) * { "": 1, K: 1e3, M: 1e6, G: 1e9 }[m[2].toUpperCase()]) / PER_US;
}

/** `y` where `x` is, on the line through the points, ascending in both; null outside them. */
function at(points, x) {
  let lo = 0;
  let hi = points.length - 1;
  if (hi < 1 || x < points[0][0] || x > points[hi][0]) return null;
  while (hi - lo > 1) {
    const mid = (lo + hi) >> 1;
    if (points[mid][0] <= x) lo = mid;
    else hi = mid;
  }
  const [[x0, y0], [x1, y1]] = [points[lo], points[hi]];
  return x1 === x0 ? y0 : y0 + ((y1 - y0) * (x - x0)) / (x1 - x0);
}

/** One scene of one trace, whose runs dry are the gaps of the kinds `dryKinds`. */
function judge(scene, trace, dryKinds) {
  const [from, to] = [us(scene.from), us(scene.to)];
  const rows = trace.rows;
  // the wall's time by the guest's: the rows' ends, a row in which the guest stood still kept at its last end
  const points = [];
  for (const r of rows) {
    if (points.length > 0 && r.g <= points.at(-1)[0]) points.at(-1)[1] = r.t;
    else points.push([r.g, r.t]);
  }
  const first = points[0]?.[0] ?? 0;
  const start = Math.max(from, first);
  const end = Math.min(to, points.at(-1)?.[0] ?? 0);
  const [t0, t1] = [at(points, start), at(points, end)];
  if (t0 === null || t1 === null || end - start < SECOND) return { name: scene.name, error: "not in the trace" };
  const rates = [];
  for (const [g, t] of [[start, t0], ...points]) {
    if (g < start || g + SECOND > end) continue;
    rates.push(SECOND / (at(points, g + SECOND) - t));
  }
  const inside = rows.filter((r) => r.t > t0 && r.t <= t1);
  const before = rows.filter((r) => r.t <= t0).at(-1);
  const sounding = rows.filter((r) => r.level >= QUIET);
  const dry = trace.gaps.filter((g) => dryKinds.has(g.kind) && g.t >= t0 && g.t < t1);
  const heard = dry.filter((g) => sounding.some((r) => r.t >= g.t - NEAR && r.t <= g.t + g.len + NEAR));
  const sum = (v, f) => v.reduce((s, x) => s + f(x), 0);
  return {
    name: scene.name,
    guest_s: (end - start) / SECOND,
    mean: (end - start) / (t1 - t0),
    worst: Math.min(...rates),
    slow: rates.filter((x) => x < FLOOR).length / rates.length,
    resets: (inside.at(-1)?.reanchors ?? 0) - (before?.reanchors ?? 0),
    breaks: heard.length,
    breaks_ms: sum(heard, (g) => g.len) / 1e3,
    silent: dry.length - heard.length,
    run: (100 * sum(inside, (r) => r.run)) / (t1 - t0),
  };
}

const day = JSON.parse(await readFile(dayFile, "utf8"));
const results = [];
for (const file of traces) {
  const v = JSON.parse(await readFile(file, "utf8"));
  // `paced.mjs --sessions`'s file holds a day a session
  const days = Array.isArray(v) ? v.filter((r, i) => i === 0 || r.session !== undefined) : [{ trace: v }];
  for (const { trace, session, error, underruns } of days) {
    const named = session === undefined ? file : `${file}, session ${session}`;
    if (trace === undefined) throw new Error(`${named}: no trace (${error ?? "run without --trace"})`);
    // only a page's output counts its underruns
    const dryKinds = underruns === undefined || underruns === null ? MODEL_DRY : OUTPUT_DRY;
    const scenes = day.scenes.map((s) => judge(s, trace, dryKinds));
    results.push({ trace: file, ...(session === undefined ? {} : { session }), scenes });
    console.log(`${day.phone}, ${named}`);
    console.log("scene                mean   worst  slow  resets  breaks        silent  run");
    for (const s of scenes) {
      console.log(
        s.error !== undefined
          ? `${s.name.padEnd(20)} ${s.error}`
          : `${s.name.padEnd(20)} ${s.mean.toFixed(3)}  ${s.worst.toFixed(3)}  ${(100 * s.slow).toFixed(0).padStart(3)}%  ` +
              `${String(s.resets).padStart(6)}  ${`${s.breaks} (${s.breaks_ms.toFixed(0)} ms)`.padEnd(12)}  ` +
              `${String(s.silent).padStart(6)}  ${s.run.toFixed(0).padStart(3)}%`,
      );
    }
  }
}
if (out) await writeFile(out, `${JSON.stringify(results, null, 1)}\n`);
