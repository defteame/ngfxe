// SPDX-License-Identifier: MPL-2.0
// @ngfxe/core's demo: the smallest page over the web core, and the browser check of the client (test/demo-test.mjs):
// the worker and its module, the LCD drawn into a transferred canvas, the key rule, the sound's worklet, imports; the
// live camera and microphone (the browser's own, after its permission; the status line shows when the phone has them).
// `?mock` runs the mock instead (its module fetched then). `window.__demo` lets a test driver ask what the page shows
// (it cannot click a canvas's keys).

import {
  createCore,
  exactSize,
  filesOfDrop,
  skinImageUrl,
  type CoreEvents,
  type CoreOptions,
  type ImportReport,
  type LiveSource,
  type Model,
  type NgfxeCore,
  type PhoneOptions,
} from "../src/index.ts";

// eslint-disable-next-line @typescript-eslint/no-unnecessary-type-parameters -- the caller names the kind of element the page's own HTML has at that id
const byId = <T extends HTMLElement>(id: string): T => {
  const e = document.getElementById(id);
  if (!e) {
    throw new Error(`no #${id}`);
  }
  return e as T;
};

/** An import's report as the log's lines. */
const reportLines = (r: ImportReport): string[] => [
  `${String(r.images)} image(s) and ${String(r.phones)} phone(s) taken in`,
  ...r.notes,
  ...r.left_out.map((l) => `${l.name}: ${l.why}`),
];

const params = new URLSearchParams(location.search);
/** A test driver's core options, set on the page before it loads (the live trial's `keepLiveInputs`); none otherwise.
 *  Nothing on the page or in its address sets them. */
const testOptions = (globalThis as { ngfxeCoreTest?: Pick<CoreOptions, "keepLiveInputs"> }).ngfxeCoreTest ?? {};
const core: NgfxeCore = params.has("mock")
  ? new (await import("../src/mock/index.ts")).MockCore()
  : createCore(testOptions);
const canvas = byId<HTMLCanvasElement>("lcd");
const rows = byId<HTMLSelectElement>("rows");
const statusEl = byId<HTMLPreElement>("status");
const logEl = byId<HTMLOListElement>("log");

/** What a test driver reads (`window.__demo`). */
const seen = {
  ready: null as CoreEvents["ready"] | null,
  display: null as CoreEvents["display"] | null,
  keys: [] as { code: string; down: boolean; prevented: boolean }[],
  shortcuts: [] as string[],
  notices: [] as string[],
  log: [] as string[],
  downloads: [] as { name: string; type: string; size: number }[],
  errors: [] as string[],
  states: [] as unknown[],
  stats: null as CoreEvents["stats"] | null,
};

function line(text: string): void {
  seen.log.push(text);
  if (seen.log.length > 400) {
    seen.log.shift();
  }
  const li = document.createElement("li");
  li.textContent = text;
  logEl.append(li);
  while (logEl.childElementCount > 50) {
    logEl.firstElementChild?.remove();
  }
}

// the LCD: the canvas's control goes to the core; its CSS size keeps whole device pixels per canvas pixel
core.attachDisplay(canvas, { scale: 2 });
core.on("display", (d) => {
  seen.display = d;
  const { cssWidth, cssHeight } = exactSize(d.width, d.height, { width: d.width, height: d.height }, devicePixelRatio);
  canvas.style.width = `${cssWidth}px`;
  canvas.style.height = `${cssHeight}px`;
});

// keys: the whole rule in one call; this page's own listener, registered after, sees what it decided
core.attachKeyboard(canvas);
for (const [name, down] of [
  ["keydown", true],
  ["keyup", false],
] as const) {
  canvas.addEventListener(name, (ev) => seen.keys.push({ code: ev.code, down, prevented: ev.defaultPrevented }), {
    capture: true,
  });
}
core.on("shortcut", (s) => {
  seen.shortcuts.push(s.name);
  if (!core.runShortcut(s.name)) {
    line(`shortcut ${s.name}: the app's own (this demo does nothing with it)`);
  }
});

/** The library as this page lists it: its flash images, then its phones, each with whether it can run. */
function libraryRows(m: Model | null): { key: string; text: string; ok: boolean }[] {
  return [
    ...(m?.images ?? []).map((i) => ({ key: i.key, text: `${i.model} ${i.firmware} — ${i.key}`, why: i.why })),
    ...(m?.phones ?? []).map((p) => ({ key: p.key, text: `${p.name} — ${p.firmware}`, why: p.why })),
  ].map((r) => ({ key: r.key, text: r.why == null ? r.text : `${r.text} (cannot run: ${r.why})`, ok: r.why == null }));
}

core.on("library", (m) => {
  rows.replaceChildren(
    ...libraryRows(m).map((r) => {
      const o = document.createElement("option");
      o.value = r.key;
      o.textContent = r.text;
      o.disabled = !r.ok;
      return o;
    }),
  );
});
core.on("status", (s) => {
  const live = [s.live_camera ? `camera ${s.live_camera}` : "", s.live_mic ? `microphone ${s.live_mic}` : ""]
    .filter((x) => x !== "")
    .join(", ");
  statusEl.textContent = [
    `powered ${s.powered}  light ${s.display_light} %  steps ${s.steps}  ${s.speed_pct} %${s.paused ? "  paused" : ""}`,
    `keys down ${s.keys_down.toString(2)}`,
    ...(live ? [`LIVE: ${live}`] : []),
  ].join("\n");
});
core.on("state", (e) => seen.states.push(e.state));
core.on("stats", (s) => {
  seen.stats = s;
});
core.on("notice", (n) => {
  seen.notices.push(n.text);
  line(`${n.error ? "!" : "·"} ${n.text}`);
});
core.on("log", (l) => l.lines.forEach(line));
core.on("error", (e) => seen.errors.push(e.message));
core.on("dead", (e) => seen.errors.push(e.message));
core.on("download", (d) => {
  seen.downloads.push({ name: d.name, type: d.blob.type, size: d.blob.size });
  const a = document.createElement("a");
  a.href = URL.createObjectURL(d.blob);
  a.download = d.name;
  a.click();
  setTimeout(() => URL.revokeObjectURL(a.href), 60_000);
});

byId<HTMLInputElement>("images").addEventListener("change", (ev) => {
  const input = ev.target as HTMLInputElement;
  if (input.files) {
    void core.import(input.files).then((r) => reportLines(r.report).forEach(line));
  }
});
byId<HTMLInputElement>("folder").addEventListener("change", (ev) => {
  const input = ev.target as HTMLInputElement;
  if (input.files) {
    void core.import(input.files).then((r) => reportLines(r.report).forEach(line));
  }
});
addEventListener("dragover", (ev) => ev.preventDefault());
addEventListener("drop", (ev) => {
  ev.preventDefault();
  if (ev.dataTransfer) {
    // the drop's items are the event's only: walked now, taken in after
    void filesOfDrop(ev.dataTransfer).then((files) =>
      core.import(files).then((r) => reportLines(r.report).forEach(line)),
    );
  }
});

async function open(key: string): Promise<void> {
  const m = await core.library();
  const options = m.options.find(([k]) => k === key)?.[1] ?? m.defaults;
  const face = await core.open(key, options);
  line(`opened: ${face.title}`);
  canvas.focus();
}

byId<HTMLButtonElement>("open").addEventListener("click", () => {
  void open(rows.value).catch((e: unknown) => line(`not opened: ${String(e)}`));
});
byId<HTMLButtonElement>("pause").addEventListener("click", () => core.runShortcut("pause"));
byId<HTMLButtonElement>("speed").addEventListener("click", () => core.runShortcut("speed"));
byId<HTMLButtonElement>("shot").addEventListener("click", () => core.command({ cmd: "screenshot", scale: 2 }));
byId<HTMLButtonElement>("export").addEventListener("click", () => {
  void core.exportPhone("").catch((e: unknown) => line(String(e)));
});
byId<HTMLButtonElement>("close").addEventListener("click", () => core.close());
byId<HTMLButtonElement>("sound").addEventListener("click", () => {
  const ctx = new AudioContext();
  void core.attachAudio(ctx).then(() => ctx.resume());
});

// the live camera and microphone: the browser asks the person first; a second click detaches
const live: { camera: LiveSource | null; mic: LiveSource | null } = { camera: null, mic: null };
let micContext: AudioContext | null = null;

async function attachLive(video: boolean, audio: boolean): Promise<{ camera: string | null; mic: string | null }> {
  // the phone's own sound path does what a browser's processing would (echo, noise, gain): the sound as it is
  const raw = { echoCancellation: false, noiseSuppression: false, autoGainControl: false };
  const stream = await navigator.mediaDevices.getUserMedia({ video, audio: audio ? raw : false });
  if (video) {
    const cam = await core.attachCamera(stream);
    live.camera = cam;
    line(`camera: ${cam.name} (${cam.description})`);
    void cam.ended.then((why) => {
      line(`camera ${cam.name}: ${why}`);
      if (live.camera === cam) {
        live.camera = null;
      }
    });
  }
  if (audio) {
    micContext ??= new AudioContext();
    const mic = await core.attachMic(stream, { context: micContext });
    live.mic = mic;
    line(`microphone: ${mic.name} (${mic.description})`);
    void mic.ended.then((why) => {
      line(`microphone ${mic.name}: ${why}`);
      if (live.mic === mic) {
        live.mic = null;
      }
    });
  }
  return { camera: live.camera?.description ?? null, mic: live.mic?.description ?? null };
}

byId<HTMLButtonElement>("camera").addEventListener("click", () => {
  if (live.camera) {
    live.camera.detach();
  } else {
    void attachLive(true, false).catch((e: unknown) => line(`no camera: ${String(e)}`));
  }
});
byId<HTMLButtonElement>("mic").addEventListener("click", () => {
  if (live.mic) {
    live.mic.detach();
  } else {
    void attachLive(false, true).catch((e: unknown) => line(`no microphone: ${String(e)}`));
  }
});

/** A row's phone opened with its options changed by `patch` (a test's live camera and microphone). */
async function openWith(key: string, patch: Partial<PhoneOptions>): Promise<void> {
  const m = await core.library();
  const options = { ...(m.options.find(([k]) => k === key)?.[1] ?? m.defaults), ...patch };
  const face = await core.open(key, options);
  line(`opened: ${face.title}`);
}

/** An image's size as this page decodes it (a skin's picture: `skinImageUrl`). */
async function image(url: string): Promise<{ width: number; height: number }> {
  const r = await fetch(url);
  if (!r.ok) {
    throw new Error(`${url}: ${r.status}`);
  }
  const bmp = await createImageBitmap(await r.blob());
  return { width: bmp.width, height: bmp.height };
}

/** The canvas's pixels as the page shows them, read back. */
async function canvasData(): Promise<ImageData> {
  const bmp = await createImageBitmap(canvas);
  const off = new OffscreenCanvas(bmp.width, bmp.height);
  const ctx = off.getContext("2d");
  if (!ctx) {
    throw new Error("no 2D context to read the picture back");
  }
  ctx.drawImage(bmp, 0, 0);
  return ctx.getImageData(0, 0, bmp.width, bmp.height);
}

/** The canvas's picture's FNV-1a (a test waits for a screen to change and hold still). */
async function screenHash(): Promise<string> {
  const d = (await canvasData()).data;
  let h = 0x811c9dc5;
  for (const byte of d) {
    h = Math.imul(h ^ byte, 0x01000193) >>> 0;
  }
  return h.toString(16);
}

/** The canvas's pure red, green and blue pixels (a live camera's pattern): how many of each, and their mean x in the
 *  LCD's pixels. */
async function colours(): Promise<{ red: [number, number]; green: [number, number]; blue: [number, number] }> {
  const img = await canvasData();
  const d = img.data;
  const scale = Math.max(1, Math.round(img.width / (core.face?.lcd_w ?? img.width)));
  const acc = [
    [0, 0],
    [0, 0],
    [0, 0],
  ];
  for (let i = 0; i < d.length; i += 4) {
    const [r, g, b] = [d[i] ?? 0, d[i + 1] ?? 0, d[i + 2] ?? 0];
    const k = r > 160 && g < 80 && b < 80 ? 0 : g > 160 && r < 80 && b < 80 ? 1 : b > 160 && r < 80 && g < 80 ? 2 : -1;
    const a = acc[k];
    if (a) {
      a[0] = (a[0] ?? 0) + 1;
      a[1] = (a[1] ?? 0) + ((i / 4) % img.width) / scale;
    }
  }
  const out = acc.map(([n = 0, sx = 0]) => [Math.round(n / (scale * scale)), n ? sx / n : 0] as [number, number]);
  return { red: out[0] ?? [0, 0], green: out[1] ?? [0, 0], blue: out[2] ?? [0, 0] };
}

/** The canvas's picture as the page shows it, read back: its size, how many colours, how many pixels are not black. */
async function pixels(): Promise<{ width: number; height: number; colours: number; lit: number }> {
  const img = await canvasData();
  const d = img.data;
  const bmp = { width: img.width, height: img.height };
  const colours = new Set<number>();
  let lit = 0;
  for (let i = 0; i < d.length; i += 4) {
    const c = ((d[i] ?? 0) << 16) | ((d[i + 1] ?? 0) << 8) | (d[i + 2] ?? 0);
    colours.add(c);
    if (c !== 0) {
      lit++;
    }
  }
  return { width: bmp.width, height: bmp.height, colours: colours.size, lit };
}

Object.assign(window, {
  __demo: {
    core,
    seen,
    open,
    openWith,
    pixels,
    colours,
    screenHash,
    image,
    skinImageUrl,
    attachLive,
    live: () => ({
      camera: live.camera
        ? { name: live.camera.name, description: live.camera.description, frames: live.camera.frames }
        : null,
      mic: live.mic ? { name: live.mic.name, description: live.mic.description, context: micContext?.state } : null,
    }),
    state: () =>
      JSON.stringify({
        ...seen,
        face: core.face ? { names: core.face.names, lcd: [core.face.lcd_w, core.face.lcd_h] } : null,
        status: core.status,
        rows: libraryRows(core.model).map((r) => ({ key: r.key, ok: r.ok })),
      }),
  },
});

void core
  .ready()
  .then((r) => {
    seen.ready = r;
    line(`ready: protocol ${r.protocol}, core ${r.version}, phones in ${r.storage}`);
  })
  .catch((e: unknown) => {
    seen.errors.push(String(e));
    line(`the core did not start: ${String(e)}`);
  });
