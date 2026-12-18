// SPDX-License-Identifier: MPL-2.0
// The measurement page: the harness in a dedicated module worker -- as the web app runs its core -- over worlds picked
// from this device, or named in the address
// (`?run=gate|ab|warm|entry&world=URL&world=URL&rounds=N&cfg=SPEC&compile=sync|async|worker`, how the drivers run it:
// js/browser.mjs), or a leg no world feeds (`?run=toy|wide|copr|mmr|rptcc`). Every line the worker says is shown and
// kept in `window.__xl` ({ done, lines, results, error }) for a driver to read.

const $ = (id) => document.getElementById(id);
/// The legs no world feeds (worker.mjs's): their results are kept as the gate's are.
const LEGS = ["toy", "wide", "copr", "mmr", "rptcc"];
const out = $("out");
const state = { done: false, lines: [], results: [], error: null, engine: navigator.userAgent };
window.__xl = state;

function show(o) {
  const line = typeof o === "string" ? o : JSON.stringify(o);
  state.lines.push(line);
  out.textContent += `${line}\n`;
  if (o && o.kind === "ab") {
    const p = o.projection;
    const row = document.createElement("tr");
    for (const v of [
      o.file ?? o.world,
      `${o.interp_ns.toFixed(1)} ns`,
      `${o.xlat_ns.toFixed(1)} ns`,
      `×${o.ratio.toFixed(2)}`,
      `${p.dsp_alone.toFixed(2)}× real time`,
      `${p.call.toFixed(2)}× (interpreted ${p.call_interp.toFixed(2)}×)`,
      `${(100 * o.coverage).toFixed(2)} %`,
    ]) {
      const td = document.createElement("td");
      td.textContent = v;
      row.append(td);
    }
    $("summary").hidden = false;
    $("summary").querySelector("tbody").append(row);
  }
}

function start(job) {
  state.done = false;
  state.lines = [];
  state.results = [];
  state.error = null;
  out.textContent = "";
  show({
    kind: "page",
    engine: navigator.userAgent,
    cores: navigator.hardwareConcurrency,
    ...job,
    worlds: job.worlds.map((w) => w.name),
  });
  const w = new Worker(new URL("./worker.mjs", import.meta.url), { type: "module" });
  w.onmessage = (e) => {
    const m = e.data;
    if (m.say) {
      show(m.say);
      if (["ab", "gate", "warm", ...LEGS].includes(m.say.kind)) state.results.push(m.say);
    } else if (m.error) {
      state.error = m.error;
      show(`error: ${m.error}`);
    } else if (m.done) {
      state.done = true;
      show({ kind: "done" });
      w.terminate();
    }
  };
  w.onerror = (e) => {
    state.error = e.message || "the worker failed";
    show(`error: ${state.error}`);
    state.done = true;
  };
  w.postMessage(job);
}

$("go").addEventListener("click", () => {
  const files = [...$("files").files];
  if (!files.length && $("cmd").value !== "entry" && !LEGS.includes($("cmd").value)) {
    show("pick a world first");
    return;
  }
  start({
    cmd: $("cmd").value,
    rounds: Number($("rounds").value) || 10,
    cfg: $("cfg").value.trim(),
    compile: $("compile").value,
    worlds: files.map((f) => ({ name: f.name, file: f })),
  });
});

const q = new URLSearchParams(location.search);
if (q.get("run")) {
  start({
    cmd: q.get("run"),
    rounds: Number(q.get("rounds") ?? 5),
    cfg: q.get("cfg") ?? "",
    compile: q.get("compile") ?? "sync",
    worlds: q.getAll("world").map((u) => ({ name: u.split("/").pop(), url: u })),
  });
}
