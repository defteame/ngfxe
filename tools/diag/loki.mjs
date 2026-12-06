// SPDX-License-Identifier: MPL-2.0
// Summarises a development build's diagnostics over a span of time: the gateway's `"event":"diag"` lines
// (`src/hosting/apps/ngfxe-gateway/src/diag.rs`) that dev's log sends to the cluster's Loki. It reports the sessions and
// their devices, the visits that ended unexpectedly (with the memory their last beats show, the browser's own figures
// apart from the page's estimates), and the errors, grouped. Credentials come from the environment only.
//
//   GRAFANA_LOGS_URL=…  GRAFANA_LOGS_USER=…  GRAFANA_READ_TOKEN=…  (a read-only token)
//   node tools/diag/loki.mjs --out DIR [--since 24h | --from ISO --to ISO] [--namespace ngfxe-dev]
//
// Writes `DIR/diag-<from>.md` and `.html` (the operator's own folder, never this repository) and prints where. Its
// requests carry a generic User-Agent and nothing of the person running it.
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const args = process.argv.slice(2);
const opt = (n, d) => {
  const i = args.indexOf(n);
  return i >= 0 ? args[i + 1] : d;
};
const out = opt("--out");
if (!out) {
  console.error(
    "usage: node tools/diag/loki.mjs --out DIR [--since 24h | --from ISO --to ISO] [--namespace ngfxe-dev]",
  );
  process.exit(2);
}
const need = (k) => {
  const v = process.env[k];
  if (!v) {
    console.error(`loki: ${k} is not set (source the operator's read-only file first)`);
    process.exit(2);
  }
  return v;
};
const base = need("GRAFANA_LOGS_URL")
  .replace(/\/loki\/api\/v1\/push\/?$/, "")
  .replace(/\/$/, "");
const auth = `Basic ${Buffer.from(`${need("GRAFANA_LOGS_USER")}:${need("GRAFANA_READ_TOKEN")}`).toString("base64")}`;
const namespace = opt("--namespace", "ngfxe-dev");
const UA = "ngfxe-diag-review/1";

/** A span: `--since 24h|90m|7d`, or `--from`/`--to`. */
function span() {
  const to = opt("--to") ? new Date(opt("--to")) : new Date();
  if (opt("--from")) return { from: new Date(opt("--from")), to };
  const m = /^(\d+)([mhd])$/.exec(opt("--since", "24h"));
  if (!m) throw new Error("--since: a number of minutes, hours or days (90m, 24h, 7d)");
  const ms = Number(m[1]) * { m: 60_000, h: 3_600_000, d: 86_400_000 }[m[2]];
  return { from: new Date(to.getTime() - ms), to };
}

/** Every diag line in the span, oldest first: `{ ns, line }`. */
async function lines({ from, to }) {
  const query = `{namespace="${namespace}"} |= "\\"event\\":\\"diag\\""`;
  const all = [];
  let start = BigInt(from.getTime()) * 1_000_000n;
  const end = BigInt(to.getTime()) * 1_000_000n;
  for (;;) {
    const u = new URL(`${base}/loki/api/v1/query_range`);
    u.searchParams.set("query", query);
    u.searchParams.set("start", String(start));
    u.searchParams.set("end", String(end));
    u.searchParams.set("limit", "5000");
    u.searchParams.set("direction", "forward");
    const r = await fetch(u, { headers: { Authorization: auth, "User-Agent": UA } });
    if (!r.ok) throw new Error(`loki: ${r.status} ${await r.text()}`);
    const body = await r.json();
    const page = (body.data?.result ?? []).flatMap((s) => s.values.map(([ns, line]) => ({ ns: BigInt(ns), line })));
    page.sort((a, b) => (a.ns < b.ns ? -1 : a.ns > b.ns ? 1 : 0));
    all.push(...page);
    if (page.length < 5000) break;
    start = page[page.length - 1].ns + 1n;
  }
  return all;
}

/** A line's event (its JSON object; the line may carry a prefix before it). */
function eventOf(line) {
  const at = line.indexOf("{");
  if (at < 0) return null;
  try {
    const e = JSON.parse(line.slice(at));
    return e.event === "diag" ? e : null;
  } catch {
    return null;
  }
}

/** A device in a few words, from its start: the platform's kind, the screen, the pixel ratio. */
function device(start) {
  if (!start) return "unknown";
  const ua = start.ua ?? "";
  const kind = /iPhone/.test(ua)
    ? `iPhone (${/CriOS/.test(ua) ? "Chrome" : /FxiOS/.test(ua) ? "Firefox" : "Safari"})`
    : /iPad/.test(ua)
      ? "iPad"
      : /Android/.test(ua)
        ? "Android"
        : /Macintosh/.test(ua)
          ? "Mac"
          : /Windows/.test(ua)
            ? "Windows"
            : start.platform || "other";
  const screen = start.screen ? `${start.screen[0]}×${start.screen[1]}` : "?";
  return `${kind}, ${screen} @${start.dpr ?? "?"}x${start.device_memory ? `, ${start.device_memory} GB` : ""}`;
}

const mb = (x) => (typeof x === "number" ? x.toFixed(0) : "–");

/** A small chart of a session's last beats: the core's memory and the page's estimated layers, MB over time. */
function spark(beats) {
  const w = 360;
  const h = 80;
  const pts = beats.filter((b) => typeof b.t === "number");
  if (pts.length < 2) return "";
  const t0 = pts[0].t;
  const t1 = pts[pts.length - 1].t;
  const top = Math.max(1, ...pts.map((b) => Math.max(b.wasm_mb ?? 0, b.est?.layer_mb ?? 0, b.js_heap_mb ?? 0)));
  const line = (f, colour) =>
    `<polyline fill="none" stroke="${colour}" stroke-width="1.5" points="${pts
      .map((b) => `${(((b.t - t0) / Math.max(1, t1 - t0)) * w).toFixed(1)},${(h - ((f(b) ?? 0) / top) * h).toFixed(1)}`)
      .join(" ")}"/>`;
  return `<svg width="${w}" height="${h}" viewBox="0 0 ${w} ${h}" role="img" aria-label="memory over the last beats">${line(
    (b) => b.wasm_mb,
    "#2563eb",
  )}${line((b) => b.est?.layer_mb, "#d97706")}${line((b) => b.js_heap_mb, "#16a34a")}</svg>`;
}

const s = span();
const raw = await lines(s);
const events = raw.map((r) => ({ ...eventOf(r.line), _ns: r.ns })).filter((e) => e.kind);
const sessions = new Map();
for (const e of events) {
  const x = sessions.get(e.session) ?? { start: null, beats: [], errors: [], other: [] };
  if (e.kind === "start") x.start = e;
  else if (e.kind === "beat") x.beats.push(e);
  else if (e.kind === "error") x.errors.push(e);
  else x.other.push(e);
  sessions.set(e.session, x);
}
const crashes = events.filter((e) => e.kind === "unclean");
const errors = new Map();
for (const e of events.filter((x) => x.kind === "error")) {
  const k = `${e.source ?? "?"}: ${(e.message ?? "").slice(0, 160)}`;
  errors.set(k, (errors.get(k) ?? 0) + 1);
}

const md = [];
md.push(`# Diagnostics, ${s.from.toISOString()} to ${s.to.toISOString()} (${namespace})`, "");
md.push(`${sessions.size} sessions, ${events.length} events, ${crashes.length} unexpected ends.`, "");
md.push(
  "## Sessions",
  "",
  "| session | device | beats | peak wasm MB | peak layers MB (est) | peak JS heap MB | errors |",
  "|---|---|---|---|---|---|---|",
);
for (const [id, x] of sessions) {
  const peak = (f) => Math.max(0, ...x.beats.map(f).filter((v) => typeof v === "number"));
  md.push(
    `| ${id} | ${device(x.start)} | ${x.beats.length} | ${mb(peak((b) => b.wasm_mb))} | ${mb(peak((b) => b.est?.layer_mb))} | ${mb(peak((b) => b.js_heap_mb))} | ${x.errors.length} |`,
  );
}
md.push("", "## Unexpected ends", "");
const html = [];
for (const c of crashes) {
  const prev = sessions.get(c.prev_session);
  const last = c.last ?? {};
  md.push(
    `- **${c.prev_session}** (${device(prev?.start)}), reported by ${c.session}: last beat ${Math.round((c.age_ms ?? 0) / 1000)} s before the next load, ` +
      `${c.prev_visible ? "the page shown" : "the page hidden (perhaps put away in the background)"}; ` +
      `wasm ${mb(last.wasm_mb)} MB, layers ${mb(last.est?.layer_mb)} MB (est), decoded ${mb(last.est?.decoded_mb)} MB (est), ` +
      `scale ${last.scale ?? "?"}, lights lit ${last.lights_lit ?? "?"}, speed ${last.speed_pct ?? "?"} %`,
  );
  const tail = (prev?.beats ?? []).slice(-30);
  if (tail.length > 0) {
    const events2 = (prev?.other ?? []).filter((o) => o.kind !== "beat").slice(-10);
    md.push(`  - its last ${tail.length} beats: wasm ${tail.map((b) => mb(b.wasm_mb)).join(" ")} MB`);
    md.push(`  - layers (est) ${tail.map((b) => mb(b.est?.layer_mb)).join(" ")} MB`);
    if (events2.length)
      md.push(
        `  - before the end: ${events2.map((o) => `${o.kind}${o.action ? ` ${o.action}` : ""}${o.to ? ` →${o.to}` : ""}`).join(", ")}`,
      );
    html.push(
      `<h3>${c.prev_session} — ${device(prev?.start)}</h3>${spark(tail)}<p>blue: the core's wasm; amber: layers (est); green: JS heap</p>`,
    );
  }
}
md.push("", "## Errors", "", "| count | error |", "|---|---|");
for (const [k, n] of [...errors].sort((a, b) => b[1] - a[1])) md.push(`| ${n} | ${k.replace(/\|/g, "\\|")} |`);
md.push(
  "",
  "Layer, decoded and canvas figures are the page's own estimates (`est`), not the browser's: its own layers, the stage's floor; the browser may promote more by overlap at large sizes. Wasm and the JS heap are the browser's.",
);

mkdirSync(out, { recursive: true });
const stem = `diag-${s.from.toISOString().replace(/[:.]/g, "-")}`;
writeFileSync(join(out, `${stem}.md`), `${md.join("\n")}\n`);
const esc = (t) => t.replace(/&/g, "&amp;").replace(/</g, "&lt;");
writeFileSync(
  join(out, `${stem}.html`),
  `<!doctype html><meta charset="utf-8"><title>${esc(stem)}</title><body style="font:14px system-ui;max-width:960px;margin:24px auto;padding:0 16px">` +
    `<pre style="white-space:pre-wrap">${esc(md.join("\n"))}</pre>${html.join("\n")}</body>`,
);
console.log(
  `loki: ${events.length} events, ${sessions.size} sessions, ${crashes.length} unexpected ends -> ${join(out, stem)}.md/.html`,
);
