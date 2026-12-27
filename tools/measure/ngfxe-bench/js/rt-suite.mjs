// SPDX-License-Identifier: MPL-2.0
// The browser real-time suite's tool (its rows in rt-rows.mjs): the die with its card, the held states for one set of
// the phone's options, each leg's list of the rows, and the counts the heavy load's scenes show in their cells.
//
//   node rt-suite.mjs die   --ngfxe EXE --die FINAL.NOR --media DIR --out DIR
//   node rt-suite.mjs hold  --ngfxe EXE --die DIR --media DIR --set bare|a|w --out DIR [--only NAME,...]
//   node rt-suite.mjs scenes --held DIR --out FILE.json [--cap] [--only NAME,...]
//   node rt-suite.mjs args  --held DIR --row NAME [--cap]
//   node rt-suite.mjs rows
//   node rt-suite.mjs strip PNG...
//   node rt-suite.mjs walk  --row NAME --shot PNG [--ref PNG]
//
// `die` copies the die (its `final.nor` and the `final.nand` beside it) and makes its card (`final.mmc`, `ngfxe card
// new`) from the media folder: the files of tests/media, the assets' test-media and the heavy load's JAD and JAR. `hold`
// makes every held state for the options SET (bare: `ngfxe run`'s own, the bench's and Chrome harness's; a: a new phone's
// in the desktop app, GPRS and the internet through this computer; w: a page's with no gateway, the internet through the
// operator), with each one's screen beside it and their steps in `held.json`; with the network the operator's settings
// are saved first. `scenes` writes the page's paced list (js/paced.mjs) and `args` one row's `--snapshot-in`, `--steps`
// and `--keys` for the scene tool and the Chrome harness (`--cap`: the capacity legs' shorter stretch). `strip` reads the
// cells a scene of the heavy load draws on its bottom eight rows (tests/midlets/rt-load: Scene.java) from screenshots at
// any whole scale. `walk` says whether a leg's walk reached the row's screen (`{ "ok": true|false|null, "why" }`): a
// heavy-load row by its cells (its own scene, done, not failed), any other by its end screen against `--ref`, the scene
// tool's at the same step (its keys land on their steps), within WALK_LIMIT; `null` where there is nothing to hold it to.
import { spawnSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { png, screenDistance, strip } from "./cells.mjs";
import { BASE, CARD, HELD, INSTALL, ROWS, WELCOME } from "./rt-rows.mjs";

const USAGE =
  "usage: node rt-suite.mjs die|hold|scenes|args|rows|strip|walk ... (the header of rt-suite.mjs says each one's options)";
const M = 1_000_000;
/** How far a leg's end screen may be from the scene tool's for its walk to count as the row's (`screenDistance`): the
 *  rows that walked right in the window of 2026-12-11 were at most 24 from it, the ones that did not at least 35. */
const WALK_LIMIT = 30;
/** The options of each set's phone (`ngfxe run --net`); the network sends no time, so Applications asks for the clock
 *  on every image, and `java`'s walk answers it. */
const NET = {
  bare: ["--net", "time=off"],
  a: ["--net", "gprs=1,internet=host,content=served,poc=on,relay=on,time=off"],
  w: ["--net", "gprs=1,internet=operator,content=served,poc=on,time=off"],
};
const CALLER = "+15551234";

const [cmd, ...rest] = process.argv.slice(2);
const opt = (name) => {
  const i = rest.indexOf(name);
  return i >= 0 ? rest[i + 1] : null;
};
const need = (name) => {
  const v = opt(name);
  if (v === null) {
    console.error(`${cmd}: ${name} is needed\n${USAGE}`);
    process.exit(2);
  }
  return v;
};
const only = (opt("--only") ?? "").split(",").filter((x) => x !== "");

/** `STEP:KEY[:HOLD]` keys (their steps and holds in M) moved on by `from` steps, spelt in steps as `ngfxe run
 *  --keys` takes them. */
function keysFrom(keys, from) {
  return keys
    .map((k) => {
      const [at, key, hold] = k.split(":");
      return `${from + Math.round(Number(at) * M)}:${key}${hold ? `:${Math.round(Number(hold) * M)}` : ""}`;
    })
    .join(",");
}

/** Runs the CLI; its output (both streams) kept beside the held state. */
function run(exe, args, log) {
  const r = spawnSync(exe, args, { encoding: "utf8", maxBuffer: 1 << 28 });
  const out = `${r.stdout ?? ""}${r.stderr ?? ""}`;
  const code = r.status ?? 1;
  writeFileSync(
    log,
    `${exe} ${args.join(" ")}
${out}
exit ${code}
`,
  );
  if (code !== 0) throw new Error(`${exe} exit ${code}: see ${log}`);
  return out;
}

if (cmd === "die") {
  const exe = need("--ngfxe");
  const nor = need("--die");
  const media = need("--media");
  const out = need("--out");
  mkdirSync(out, { recursive: true });
  copyFileSync(nor, join(out, "final.nor"));
  copyFileSync(nor.replace(/\.nor$/, ".nand"), join(out, "final.nand"));
  // the card's files under their names on it
  const staged = join(out, "card-files");
  rmSync(staged, { recursive: true, force: true });
  mkdirSync(staged);
  for (const [name, source] of Object.entries(CARD)) copyFileSync(join(media, source), join(staged, name));
  run(
    exe,
    ["card", "new", join(out, "final.mmc"), ...Object.keys(CARD).map((n) => join(staged, n))],
    join(out, "card.log"),
  );
  rmSync(staged, { recursive: true, force: true });
  console.log(`die       ${out}: final.nor, final.nand, final.mmc (${Object.keys(CARD).length} files)`);
} else if (cmd === "hold") {
  const exe = need("--ngfxe");
  const die = join(need("--die"), "final.nor");
  const media = need("--media");
  const set = need("--set");
  const out = need("--out");
  if (!(set in NET)) throw new Error(`no set ${set}: bare, a or w`);
  mkdirSync(out, { recursive: true });
  const book = join(out, "held.json");
  let steps = {};
  try {
    steps = JSON.parse(readFileSync(book, "utf8"));
  } catch {
    // none yet
  }
  const net = NET[set];
  const want = (name) => only.length === 0 || only.includes(name);
  if (want("base")) {
    // power-on; with the network the operator's settings saved first, the installs then; the idle screen held
    const at = (set === "bare" ? BASE.bare : BASE.net) * M;
    const k = set === "bare" ? [] : ["--keys", keysFrom(WELCOME, 0)];
    const after = set === "bare" ? [] : ["--install-at", `${900 * M}`];
    run(
      exe,
      [
        "run",
        "--flash",
        die,
        ...net,
        "--steps",
        `${at}`,
        ...k,
        ...INSTALL.flatMap((f) => ["--install", join(media, f)]),
        ...after,
        "--snapshot-out",
        join(out, "base.snap"),
        "--screenshot",
        join(out, "base.png"),
        "--quiet",
      ],
      join(out, "base.log"),
    );
    steps.base = at;
    console.log(`held      base at ${at}`);
  }
  // each held state after the one it starts from, in the table's order (each `from` comes before it)
  for (const [name, h] of Object.entries(HELD)) {
    if (!want(name)) continue;
    const from = steps[h.from];
    if (from === undefined) throw new Error(`${name}: its start ${h.from} is not held yet`);
    const call = h.callIn === undefined ? [] : ["--call-in", `${from + h.callIn * M}:${CALLER}`];
    run(
      exe,
      [
        "run",
        "--flash",
        die,
        ...net,
        "--snapshot-in",
        join(out, `${h.from}.snap`),
        "--steps",
        `${h.steps * M}`,
        "--keys",
        keysFrom(h.keys, from),
        ...call,
        "--snapshot-out",
        join(out, `${name}.snap`),
        "--screenshot",
        join(out, `${name}.png`),
        "--quiet",
      ],
      join(out, `${name}.log`),
    );
    steps[name] = from + h.steps * M;
    writeFileSync(book, JSON.stringify(steps, null, 1));
    console.log(`held      ${name} at ${steps[name]}`);
  }
  writeFileSync(book, JSON.stringify({ ...steps, set }, null, 1));
} else if (cmd === "scenes" || cmd === "args") {
  const held = resolve(need("--held"));
  const steps = JSON.parse(readFileSync(join(held, "held.json"), "utf8"));
  const cap = rest.includes("--cap");
  const pick = cmd === "args" ? [need("--row")] : only;
  const rows = ROWS.filter((r) => pick.length === 0 || pick.includes(r.name));
  if (rows.length === 0) throw new Error(`no row ${pick.join(",")}`);
  const scene = (r) => {
    const from = steps[r.held];
    if (from === undefined) throw new Error(`${r.name}: no held state ${r.held} in ${held}`);
    const stretch = Math.round((cap && r.cap !== undefined ? r.cap : r.steps) * M);
    return {
      name: r.name,
      snapshot: join(held, `${r.held}.snap`),
      from,
      steps: `${stretch}`,
      keys: keysFrom(r.keys, from),
    };
  };
  if (cmd === "args") {
    const s = scene(rows[0]);
    console.log(`--snapshot-in ${s.snapshot} --steps ${s.steps}${s.keys ? ` --keys ${s.keys}` : ""}`);
  } else {
    const out = need("--out");
    mkdirSync(dirname(resolve(out)), { recursive: true });
    writeFileSync(out, JSON.stringify(rows.map(scene), null, 1));
    console.log(`scenes    ${rows.length} to ${out}`);
  }
} else if (cmd === "rows") {
  for (const r of ROWS) console.log(r.name);
} else if (cmd === "strip") {
  for (const f of rest) console.log(`${f} ${JSON.stringify(strip(png(readFileSync(f))))}`);
} else if (cmd === "walk") {
  // whether a leg's walk reached the row's screen, by its end screen: a heavy-load row by its cells (its own scene,
  // done, not failed); any other by the screen the scene tool ends on at the same step (its keys land on their steps)
  const name = need("--row");
  const row = ROWS.find((r) => r.name === name);
  const shot = existsSync(need("--shot")) ? png(readFileSync(need("--shot"))) : null;
  const ref = opt("--ref");
  let ok = null;
  let why = "no end screen";
  if (shot !== null && row?.java !== undefined) {
    const c = strip(shot);
    ok = c !== null && c.scene === row.java && c.done === 1 && c.failed === 0;
    why =
      c === null
        ? "no cells on its end screen"
        : `scene ${c.scene} done ${c.done} failed ${c.failed} (the row's scene ${row.java})`;
  } else if (shot !== null && ref !== null && existsSync(ref)) {
    const d = screenDistance(shot, png(readFileSync(ref)));
    ok = d <= WALK_LIMIT;
    why = `its end screen ${d.toFixed(1)} from the scene tool's (at most ${WALK_LIMIT})`;
  } else if (shot !== null) {
    why = "no screen to hold it to";
  }
  console.log(JSON.stringify({ row: name, ok, why }));
} else {
  console.error(USAGE);
  process.exit(2);
}
