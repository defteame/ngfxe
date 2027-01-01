// SPDX-License-Identifier: MPL-2.0
// The client of the real core, against a scripted core on a MessageChannel: the envelopes it writes, the files and
// ports it puts beside them, the requests that resolve on their answers and reject on refusals, the key rule applied
// before a key leaves the page, the protocol's version, the core's death; the live camera's frames and the live
// microphone's port.

import { afterEach, describe, expect, it, vi } from "vitest";

import {
  createCore,
  DEFAULT_OPTIONS,
  PROTOCOL,
  WEB_DEFAULT_KEYS,
  type Endpoint,
  type NgfxeCore,
} from "../src/index.ts";
import { FRAME_MS } from "../src/live.ts";
import { PCM_HEADER, pcmMessage } from "../src/pcm.ts";
import type {
  Capability,
  ImageOffer,
  Event,
  Model,
  PersonalList,
  PersonalState,
  PhoneApp,
  PhoneFile,
  PhoneStatus,
} from "../src/generated/protocol.ts";
import { MOCK_FACE } from "../src/mock/index.ts";
import { patternCamera } from "./synthetic.ts";

interface Received {
  protocol: number;
  command: { type: string; [k: string]: unknown };
  /** The request's id, where the client waits for its answers. */
  req?: number;
  files?: unknown[];
  port?: unknown;
  canvas?: unknown;
  pixels?: unknown;
  credentials?: unknown;
}

/** A core on the other end of a channel: it records what came, and answers when told. */
class FakeCore {
  readonly channel = new MessageChannel();
  readonly got: Received[] = [];
  private waiters: ((r: Received) => void)[] = [];

  constructor() {
    this.channel.port2.onmessage = (ev: MessageEvent) => {
      const r = ev.data as Received;
      this.got.push(r);
      for (const w of this.waiters.splice(0)) {
        w(r);
      }
    };
  }

  get endpoint(): Endpoint {
    return this.channel.port1;
  }

  /** The next message that comes (or one that came already of this type). */
  async next(type: string): Promise<Received> {
    for (;;) {
      const done = this.got.find((r) => r.command.type === type);
      if (done) {
        this.got.splice(this.got.indexOf(done), 1);
        return done;
      }
      await new Promise<Received>((ok) => this.waiters.push(ok));
    }
  }

  send(event: Event, blob?: Blob, protocol = PROTOCOL): void {
    this.channel.port2.postMessage({ protocol, event, ...(blob ? { blob } : {}) });
  }

  /** An answer of the request `r` (its id beside the event, as the core sends it). */
  answer(r: Received, event: Event, blob?: Blob): void {
    this.channel.port2.postMessage({ protocol: PROTOCOL, event, req: r.req, ...(blob ? { blob } : {}) });
  }

  close(): void {
    this.channel.port1.close();
    this.channel.port2.close();
  }
}

const MODEL: Model = {
  panels: [],
  options: [],
  defaults: DEFAULT_OPTIONS,
  sources: "memory",
  busy: false,
  machine_behaviour: 4,
  kept_behaviours: [],
  phones: [],
  images: [],
  used: 0,
};

/** A running phone's status as the core sends it (the values are made up). */
const STATUS: PhoneStatus = {
  powered: true,
  drawn: true,
  display_light: 100,
  keypad_light: 0,
  vibra: false,
  vibra_level: 0,
  sound: false,
  sound_hz: 0,
  charger: false,
  charging: false,
  headset: false,
  usb_cable: false,
  hook: false,
  sim: "in",
  attached: [],
  vbat_mv: 3950,
  battery_cell: false,
  battery_permille: 0,
  net: "searching",
  net_dbm: -62,
  net_name: "",
  call: "none",
  call_peer: "",
  other_call: "none",
  other_call_peer: "",
  takes_positions: null,
  guest_ms: 0,
  steps: 0,
  speed_pct: 100,
  paused: false,
  fast: false,
  offscreen: false,
  keys_down: [],
  live_camera: null,
  live_mic: null,
  camera_in_use: false,
  mic_in_use: false,
  mic_level: 0,
  internet: null,
  not_kept: "",
  files_gone: false,
  card_not_kept: false,
  no_sound: "",
  links: {
    fbus: { state: { is: "off" }, web_requests: 0, tool_stopped: false },
    ir: { state: { is: "off" }, web_requests: 0, tool_stopped: false },
  },
  compass: "none",
};

const open: { fake: FakeCore; core: NgfxeCore }[] = [];

async function started(
  dsp?: "hle" | "lle",
  capabilities: Capability[] = [],
): Promise<{ fake: FakeCore; core: NgfxeCore }> {
  const fake = new FakeCore();
  const core = createCore({
    endpoint: fake.endpoint,
    store: "memory",
    links: "ws://h",
    macos: false,
    ...(dsp ? { dsp } : {}),
  });
  open.push({ fake, core });
  const hello = await fake.next("hello");
  expect(hello).toEqual({
    protocol: PROTOCOL,
    command: { type: "hello", protocol: PROTOCOL, macos: false, store: "memory", links: "ws://h" },
  });
  fake.send({
    type: "ready",
    protocol: PROTOCOL,
    version: "test",
    storage: "memory",
    host: "a test",
    capabilities,
    unavailable: [],
  });
  fake.send({ type: "keys", ...WEB_DEFAULT_KEYS });
  fake.send({ type: "library", ...MODEL });
  await core.ready();
  // the answers after `ready` (the key map, the library) are in: a test's requests wait for their own
  await core.library();
  return { fake, core };
}

afterEach(() => {
  for (const { fake, core } of open.splice(0)) {
    core.dispose();
    fake.close();
  }
});

/** Resolves once the client has taken everything the fake core sent so far (a notice sent after it, awaited: a
 *  port's messages come in the order sent). */
function taken(fake: FakeCore, core: NgfxeCore): Promise<void> {
  return new Promise((ok) => {
    const off = core.on("notice", (n) => {
      if (n.text === "taken so far") {
        off();
        ok();
      }
    });
    fake.send({ type: "notice", text: "taken so far", error: false });
  });
}

/** The `phone` commands the fake core got, in the order sent: their `cmd`s. */
async function phoneCommands(fake: FakeCore, n: number): Promise<unknown[]> {
  const out: unknown[] = [];
  for (let i = 0; i < n; i++) {
    out.push((await fake.next("phone")).command.cmd);
  }
  return out;
}

describe("the pace asked for", () => {
  it("decides a toggle from what it asked, whatever a status sent before the command says", async () => {
    const { fake, core } = await started();
    fake.send({ type: "opened", face: MOCK_FACE, folder: "f" });
    fake.send({ type: "state", state: "running" });
    // the web tier's driver between two taps of a letter: the machine paused, a key pressed
    fake.send({ type: "status", ...STATUS, paused: true });
    await taken(fake, core);
    expect(core.status?.paused).toBe(true);
    const said: boolean[] = [];
    core.on("status", (s) => said.push(s.paused));
    // Alt+Shift+P (resume); the key's status, sent while the machine was paused, comes after it
    core.runShortcut("pause");
    expect(core.status?.paused).toBe(false);
    fake.send({ type: "status", ...STATUS, paused: true, keys_down: [2] });
    await taken(fake, core);
    expect(core.status?.paused).toBe(false);
    expect(core.status?.keys_down).toEqual([2]);
    // 60 ms on, Alt+Shift+P (pause), and at once Alt+Shift+P again (resume): the core has reported neither yet
    core.runShortcut("pause");
    expect(core.status?.paused).toBe(true);
    core.runShortcut("pause");
    expect(core.status?.paused).toBe(false);
    expect(await phoneCommands(fake, 3)).toEqual(["resume", "pause", "resume"]);
    // the core's reports of the three, in the order it took them: the page's last word stands through each
    fake.send({ type: "status", ...STATUS, paused: false, guest_ms: 60 });
    fake.send({ type: "status", ...STATUS, paused: true, guest_ms: 61 });
    fake.send({ type: "status", ...STATUS, paused: false, guest_ms: 62 });
    await taken(fake, core);
    expect(said).toEqual([false, false, false, false]);
    expect(core.status).toMatchObject({ paused: false, guest_ms: 62 });
    // every change asked for is reported: the core's word again
    fake.send({ type: "status", ...STATUS, paused: true });
    await taken(fake, core);
    expect(core.status?.paused).toBe(true);
  });

  it("holds full speed likewise, and starts a new session with nothing asked", async () => {
    const { fake, core } = await started();
    fake.send({ type: "opened", face: MOCK_FACE, folder: "f" });
    fake.send({ type: "state", state: "running" });
    fake.send({ type: "status", ...STATUS });
    await taken(fake, core);
    core.runShortcut("speed");
    fake.send({ type: "status", ...STATUS, guest_ms: 250 });
    await taken(fake, core);
    expect(core.status).toMatchObject({ fast: true, guest_ms: 250 });
    core.runShortcut("speed");
    expect((await fake.next("phone")).command).toMatchObject({ cmd: "full_speed", on: true });
    expect((await fake.next("phone")).command).toMatchObject({ cmd: "full_speed", on: false });
    expect(core.status?.fast).toBe(false);
    // a pause asked for and never reported: the phone closed first; the next phone opens running
    core.command({ cmd: "pause" });
    expect(core.status?.paused).toBe(true);
    fake.send({ type: "state", state: "closed" });
    fake.send({ type: "opened", face: MOCK_FACE, folder: "f" });
    fake.send({ type: "state", state: "running" });
    fake.send({ type: "status", ...STATUS });
    await taken(fake, core);
    expect(core.status).toMatchObject({ paused: false, fast: false });
  });

  it("asks nothing of a phone that does not show", async () => {
    const { fake, core } = await started();
    core.command({ cmd: "pause" });
    fake.send({ type: "opened", face: MOCK_FACE, folder: "f" });
    fake.send({ type: "state", state: "running" });
    fake.send({ type: "status", ...STATUS });
    await taken(fake, core);
    expect(core.status?.paused).toBe(false);
  });
});

/** An offer as the core answers `catalog`. */
const OFFER: ImageOffer = {
  server: "http://127.0.0.1:8431/images/",
  source: "http://127.0.0.1:8431/images/manifest.json",
  made: "2026-09-25T12:00:00Z",
  summary: "1 image of 1 model, 0 in the cache",
  error: null,
  groups: [
    {
      title: "Test Phone (AB-12)",
      model: "Test Phone",
      product: "AB-12",
      rows: [
        {
          id: "ab12-0100-r3-m2",
          build: "ab12-0100",
          firmware: "V 01.00",
          revision: "ab12-0100 (HWID 0100)",
          board: "ab12-0100",
          hwid: "0100",
          size: 4096,
          download: 100,
          made: "2026-09-25T12:00:00Z",
          state: "not downloaded",
          note: null,
          notes: "",
          fits: true,
          action: "download",
          key: null,
        },
      ],
    },
  ],
};

describe("the ready-made images", () => {
  it("asks for an offer at the server named, or the core's configured one, and resolves with its answer", async () => {
    const { fake, core } = await started();
    const c = core.catalog("http://127.0.0.1:8431/images/");
    expect((await fake.next("catalog")).command).toEqual({ type: "catalog", server: "http://127.0.0.1:8431/images/" });
    // an answer to another server's offer (an earlier call's) is not this one's
    fake.send({ type: "catalog", ...OFFER, server: "https://elsewhere.example/", summary: "another server's" });
    fake.send({ type: "catalog", ...OFFER });
    expect((await c).summary).toBe(OFFER.summary);
    expect((await c).groups[0]?.rows[0]?.action).toBe("download");
    // no page (Node) and no server configured: the core builds in no server
    await expect(core.catalog()).rejects.toThrow(/no registry/);
    const fake2 = new FakeCore();
    const configured = createCore({ endpoint: fake2.endpoint, images: "https://objects.example/b/" });
    open.push({ fake: fake2, core: configured });
    const answered = configured.catalog();
    expect((await fake2.next("catalog")).command).toEqual({ type: "catalog", server: "https://objects.example/b/" });
    fake2.send({
      type: "catalog",
      ...OFFER,
      server: "https://objects.example/b/",
      error: "the server answered 404",
    });
    expect((await answered).error).toBe("the server answered 404");
  });

  it("asks its own server with the site's cookies where its options say so, and another server without", async () => {
    const fake = new FakeCore();
    const core = createCore({
      endpoint: fake.endpoint,
      images: "https://files.example/manifest-dev.json",
      imagesCredentials: "include",
    });
    open.push({ fake, core });
    // never answered here: the core's end rejects them
    const quiet = () => undefined;
    core.catalog().catch(quiet);
    const own = await fake.next("catalog");
    expect(own.command).toEqual({ type: "catalog", server: "https://files.example/manifest-dev.json" });
    expect(own.credentials).toBe("include");
    core.catalog("https://elsewhere.example/").catch(quiet);
    const other = await fake.next("catalog");
    expect(other.command).toEqual({ type: "catalog", server: "https://elsewhere.example/" });
    expect("credentials" in other, "another server: the browser's default").toBe(false);
    // options without it: nothing beside the command
    const fake2 = new FakeCore();
    const plain = createCore({ endpoint: fake2.endpoint, images: "https://objects.example/b/" });
    open.push({ fake: fake2, core: plain });
    plain.catalog().catch(quiet);
    expect("credentials" in (await fake2.next("catalog"))).toBe(false);
  });

  it("fetches an image: its progress as events, resolves with the library row's key, rejects on a failure", async () => {
    const { fake, core } = await started();
    const progress: number[] = [];
    core.on("image", (e) => {
      if (e.transfer.kind === "running") {
        progress.push(e.transfer.done);
      }
    });
    const p = core.fetchImage("ab12-0100-r3-m2", { replace: true });
    expect((await fake.next("fetch_image")).command).toEqual({
      type: "fetch_image",
      id: "ab12-0100-r3-m2",
      replace: true,
    });
    fake.send({ type: "image", id: "ab12-0100-r3-m2", transfer: { kind: "running", done: 0, total: 100, resumed: 0 } });
    fake.send({ type: "image", id: "other-r3-m2", transfer: { kind: "done", key: "dies/other/r3/final.nor" } });
    fake.send({
      type: "image",
      id: "ab12-0100-r3-m2",
      transfer: { kind: "running", done: 100, total: 100, resumed: 0 },
    });
    fake.send({ type: "image", id: "ab12-0100-r3-m2", transfer: { kind: "done", key: "dies/ab12-0100/r3/final.nor" } });
    expect(await p).toBe("dies/ab12-0100/r3/final.nor");
    expect(progress).toEqual([0, 100]);
    const bad = core.fetchImage("ab12-0100-r3-m2");
    expect((await fake.next("fetch_image")).command.replace).toBe(false);
    fake.send({
      type: "image",
      id: "ab12-0100-r3-m2",
      transfer: { kind: "failed", why: "the image file's SHA-256 is 00; the manifest says 11 (nothing was installed)" },
    });
    await expect(bad).rejects.toThrow(/SHA-256/);
  });

  it("reads personal data: resolves once every list came, rejects as one fails, stops or the phone does", async () => {
    const { fake, core } = await started();
    const none = { contacts: null, messages: null, calendar: null, calls: null };
    const row = (list: PersonalList, state: PersonalState, why?: string) => ({
      list,
      state,
      done: 0,
      total: 0,
      ...(why === undefined ? {} : { why }),
    });
    expect(await core.readPersonal([])).toEqual({ found: none, lost: 0 });
    const p = core.readPersonal(["contacts", "calls"]);
    expect((await fake.next("read_personal")).command).toEqual({ type: "read_personal", lists: ["contacts", "calls"] });
    fake.send({ type: "personal_found", list: "messages", found: { ...none, messages: [] }, lost: 9 });
    fake.send({ type: "personal_found", list: "calls", found: { ...none, calls: [] }, lost: 1 });
    fake.send({ type: "personal", rows: [row("calls", "ready"), row("contacts", "reading")] });
    fake.send({ type: "personal_found", list: "contacts", found: { ...none, contacts: [] }, no_sim: "pin", lost: 2 });
    expect(await p).toEqual({ found: { ...none, contacts: [], calls: [] }, no_sim: "pin", lost: 3 });

    const failed = core.readPersonal(["messages"]);
    fake.send({ type: "personal", rows: [row("messages", "failed", "The phone didn't answer.")] });
    await expect(failed).rejects.toThrow("The phone didn't answer.");
    const stopped = core.readPersonal(["messages"]);
    core.stopPersonal();
    await fake.next("stop_personal");
    fake.send({ type: "personal", rows: [row("messages", "stopped")] });
    await expect(stopped).rejects.toMatchObject({ name: "AbortError" });
    const gone = core.readPersonal(["messages"]);
    fake.send({ type: "state", state: "closed" });
    await expect(gone).rejects.toThrow("The phone was stopped.");
  });

  it("deletes files by what the listing says of them, and puts files into a folder", async () => {
    const { fake, core } = await started();
    const held = { id: 7, folder: ["Gallery", "Images"], name: "a.jpg", crc: 9 };
    const file = { group: "photos", folder: held.folder, crc: 9, id: "7-a", kind: "jpeg", kind_by: "magic", size: 1 };
    const listed = { ...file, marks: [], held } as unknown as PhoneFile;
    const other = { ...file, marks: [] } as unknown as PhoneFile;
    expect(await core.deleteFiles([other])).toEqual({ files: 0 });
    // a Java app is named by its folder, and goes with the files
    const golf = { id: 11, folder: ["java", "games"], name: "Golf", app: { name: "Golf", files: [held] } };
    const app = { id: "8-b", name: "Golf", files: ["8-b"], size: 1, marks: [], crc: 9, held: golf } satisfies PhoneApp;
    const p = core.deleteFiles([listed, other, app]);
    expect((await fake.next("delete_files")).command).toEqual({ type: "delete_files", files: [held, golf] });
    fake.send({ type: "files_deleting", done: 0, of: 1 });
    fake.send({ type: "files_deleted", files: 1 });
    expect(await p).toEqual({ files: 1 });
    const gone = core.deleteFiles([listed]);
    await fake.next("delete_files");
    core.stopDelete();
    await fake.next("stop_delete");
    fake.send({ type: "state", state: "closed" });
    expect(await gone).toMatchObject({ files: 0, error: "The phone was stopped." });

    const card = { path: ["Images"], words: "Memory card › Images", card: true };
    const images = { folder: ["Memory card", "Images"], held: card };
    const whole = core.deleteFiles([listed], [images]);
    expect((await fake.next("delete_files")).command).toEqual({ type: "delete_files", files: [held], folders: [card] });
    fake.send({ type: "files_deleted", files: 1, folders: 1 });
    expect(await whole).toEqual({ files: 1, folders: 1 });
    const made = core.makeFolder(images, "Holiday");
    expect((await fake.next("make_folder")).command).toEqual({ type: "make_folder", folder: card, name: "Holiday" });
    fake.send({ type: "folder_made", path: "Images/Holiday" });
    expect(await made).toEqual({ path: "Images/Holiday" });

    const folder = { path: ["Gallery", "Images"], words: "Gallery › Images" };
    core.install([{ name: "a.gif", bytes: new Uint8Array([1]) }], { folder: folder.path, held: folder });
    expect((await fake.next("install")).command).toEqual({ type: "install", names: ["a.gif"], folder });
    core.pick("content", { folder: folder.path, held: folder });
    expect((await fake.next("pick")).command).toEqual({ type: "pick", what: "content", folder });
  });

  it("cancels a download: the command goes, and the fetch rejects as aborted", async () => {
    const { fake, core } = await started();
    const p = core.fetchImage("ab12-0100-r3-m2");
    await fake.next("fetch_image");
    core.cancelImage("ab12-0100-r3-m2");
    expect((await fake.next("cancel_image")).command).toEqual({ type: "cancel_image", id: "ab12-0100-r3-m2" });
    fake.send({ type: "image", id: "ab12-0100-r3-m2", transfer: { kind: "cancelled" } });
    await expect(p).rejects.toMatchObject({ name: "AbortError" });
    // a fetch still waiting when the core ends is refused
    const late = core.fetchImage("ab12-0100-r3-m2");
    core.dispose();
    await expect(late).rejects.toThrow(/ended/);
  });
});

describe("the client", () => {
  it("says hello and resolves ready, the library and the key map from the answers", async () => {
    const { core } = await started();
    expect((await core.library()).sources).toBe("memory");
    expect(core.keys.keys.length).toBe(WEB_DEFAULT_KEYS.keys.length);
    // the interface is the mock's too: no member tells the two apart
    expect("mock" in core).toBe(false);
  });

  it("refuses a core of another protocol", async () => {
    const fake = new FakeCore();
    const core = createCore({ endpoint: fake.endpoint });
    open.push({ fake, core });
    await fake.next("hello");
    fake.send({
      type: "ready",
      protocol: PROTOCOL + 1,
      version: "x",
      storage: "memory",
      host: "",
      capabilities: [],
      unavailable: [],
    });
    await expect(core.ready()).rejects.toThrow(`protocol ${PROTOCOL + 1}`);
    const errors: string[] = [];
    core.on("error", (e) => errors.push(e.message));
    fake.send({ type: "notice", text: "x", error: false }, undefined, 7);
    await new Promise((ok) => setTimeout(ok, 20));
    expect(errors[0]).toMatch(/protocol 7/);
  });

  it("opens a phone: resolves with its face once it runs, rejects with a refusal's lines", async () => {
    const { fake, core } = await started();
    const p = core.open("images/x.nor", DEFAULT_OPTIONS);
    const cmd = await fake.next("open");
    // the core's DSP goes with every open: the stand-in unless the core was made for the phone's own
    expect(core.dsp).toBe("hle");
    expect(cmd.command).toEqual({
      type: "open",
      key: "images/x.nor",
      options: DEFAULT_OPTIONS,
      from: "kept",
      dsp: "hle",
    });
    fake.answer(cmd, { type: "opened", face: MOCK_FACE, folder: "f" });
    fake.send({ type: "state", state: "running" });
    expect(await p).toEqual(MOCK_FACE);
    expect(core.face).toEqual(MOCK_FACE);
    const refused = core.open("images/y.nor", DEFAULT_OPTIONS, { snapshot: "a.snap" }, true);
    const second = await fake.next("open");
    expect(second.command.from).toEqual({ snapshot: "a.snap" });
    expect(second.command.fast).toBe(true);
    fake.answer(second, { type: "state", state: { refused: ["no", "way"] } });
    await expect(refused).rejects.toThrow("no\nway");
    expect(core.face).toBeNull();
    // a fast start chosen off is said too: left out, the phone's own default counts
    const plain = core.open("images/y.nor", DEFAULT_OPTIONS, "kept", false);
    const third = await fake.next("open");
    expect(third.command.fast).toBe(false);
    fake.answer(third, { type: "state", state: { refused: ["no"] } });
    await expect(plain).rejects.toThrow("no");
  });

  it("makes a phone from a snapshot of another version, which no phone goes on from", async () => {
    const { fake, core } = await started();
    const refused = core.open("phone:a", DEFAULT_OPTIONS, { snapshot: "a.snap" });
    const old = {
      key: "phone:a",
      file: "a.snap",
      later: false,
      without_card: false,
      with_sim: true,
      lines: ["no", "way"],
    };
    fake.answer(await fake.next("open"), { type: "state", state: { old_snapshot: old } });
    await expect(refused).rejects.toThrow("no\nway");
    expect(core.face).toBeNull();
    const made = core.copyPhone("phone:a", "", "a.snap");
    const copy = await fake.next("copy_phone");
    expect(copy.command).toMatchObject({ key: "phone:a", name: "", snapshot: "a.snap" });
    fake.answer(copy, { type: "made", key: "phone:b" });
    expect(await made).toBe("phone:b");
  });

  it("opens its phones with the phone's own DSP code when made for it, and says at once when it is gone", async () => {
    const { fake, core } = await started("lle");
    expect(core.dsp).toBe("lle");
    const p = core.open("images/x.nor", DEFAULT_OPTIONS);
    const cmd = await fake.next("open");
    expect(cmd.command).toMatchObject({ type: "open", dsp: "lle" });
    fake.answer(cmd, { type: "state", state: { refused: ["This module runs the stand-in only"] } });
    await expect(p).rejects.toThrow(/stand-in only/);
    // a core that is gone answers nothing: an open is refused at once, never left waiting
    core.dispose();
    await expect(core.open("images/x.nor", DEFAULT_OPTIONS)).rejects.toThrow(/ended/);
  });

  it("checks key maps without writing them, each answer to its own request", async () => {
    const { fake, core } = await started();
    const first = core.checkKeymap("[keys]\nKeyA = 1\n");
    const second = core.checkKeymap("[keys]\nKeyA = nosuchkey\n");
    const a = await fake.next("check_keymap");
    expect(a.command).toEqual({ type: "check_keymap", text: "[keys]\nKeyA = 1\n" });
    const b = await fake.next("check_keymap");
    expect(b.command.text).toBe("[keys]\nKeyA = nosuchkey\n");
    // answered the other way round: each to its own request, by its id
    fake.answer(b, { type: "keymap_checked", ...WEB_DEFAULT_KEYS, errors: ["line 2: no such key"] });
    fake.answer(a, { type: "keymap_checked", ...WEB_DEFAULT_KEYS, errors: [] });
    expect((await first).errors).toEqual([]);
    expect((await second).errors).toEqual(["line 2: no such key"]);
    expect(fake.got.some((r) => r.command.type === "write_config")).toBe(false);
    // a check still waiting when the core ends is refused
    const late = core.checkKeymap("x");
    core.dispose();
    await expect(late).rejects.toThrow(/ended/);
  });

  it("saves a skin package from the editor, its answer to its own request, a refusal in the core's words", async () => {
    const { fake, core } = await started();
    const saved = core.skinSave("my-skin", '{"version":3}');
    const clash = core.skinSave("my-skin", '{"version":2}');
    const refused = expect(clash).rejects.toThrow(
      "`my-skin` was saved as version 4 since this one, version 2, was opened",
    );
    const a = await fake.next("skin_save");
    expect(a.command).toEqual({ type: "skin_save", package: "my-skin", manifest: '{"version":3}' });
    const b = await fake.next("skin_save");
    fake.answer(b, {
      type: "failed",
      message: "`my-skin` was saved as version 4 since this one, version 2, was opened: open it again",
    });
    fake.answer(a, { type: "skin_saved", package: "my-skin", error: null, mine: false, version: 4 });
    expect(await saved).toMatchObject({ package: "my-skin", version: 4 });
    await refused;
  });

  it("saves a skin package with the files it brings in the message, in base64, and its copies, in the order asked", async () => {
    const { fake, core } = await started();
    // a large picture asked first still goes first: the bytes of each are read before it is sent, in turn
    const big = new Blob([new Uint8Array(300_000).fill(7)]);
    const first = core.skinSave("my-skin", '{"version":3}', {
      files: [{ name: "front-2.webp", file: big }],
      copies: [{ name: "back-2.webp", from: "back.webp" }],
    });
    const second = core.skinSave("my-skin", '{"version":4}');
    const a = await fake.next("skin_save");
    const bytes = new Uint8Array(300_000).fill(7);
    expect(a.command).toEqual({
      type: "skin_save",
      package: "my-skin",
      manifest: '{"version":3}',
      files: [{ name: "front-2.webp", bytes: Buffer.from(bytes).toString("base64") }],
      copies: [{ name: "back-2.webp", from: "back.webp" }],
    });
    expect(a.files ?? []).toEqual([]);
    const b = await fake.next("skin_save");
    expect(b.command).toEqual({ type: "skin_save", package: "my-skin", manifest: '{"version":4}' });
    fake.answer(a, { type: "skin_saved", package: "my-skin", error: null, mine: false, version: 4 });
    fake.answer(b, { type: "skin_saved", package: "my-skin", error: null, mine: false, version: 5 });
    expect(await first).toMatchObject({ version: 4 });
    expect(await second).toMatchObject({ version: 5 });
    // a copy's save: a built-in package's files beside, what it brings in the message
    const copy = core.skinSaveCopy("built-in", '{"id":"mine"}', {
      builtIn: [{ name: "front.webp", file: new Blob(["front"]) }],
      files: [{ name: "front-3.png", file: new Blob(["new"]) }],
    });
    const c = await fake.next("skin_save_copy");
    expect(c.command).toEqual({
      type: "skin_save_copy",
      from: "built-in",
      manifest: '{"id":"mine"}',
      paths: ["front.webp"],
      replace: false,
      files: [{ name: "front-3.png", bytes: "bmV3" }],
    });
    expect(c.files).toHaveLength(1);
    fake.answer(c, { type: "skin_saved", package: "mine", error: null, mine: false, version: 1 });
    expect(await copy).toMatchObject({ package: "mine" });
  });

  it("saves a skin package as a copy, a built-in one's files beside, its answer to its own request", async () => {
    const { fake, core } = await started();
    const front = new Blob(["front"]);
    const copied = core.skinSaveCopy("built-in", '{"id":"mine"}', { builtIn: [{ name: "front.webp", file: front }] });
    const taken = core.skinSaveCopy("my-skin", '{"id":"mine"}');
    const refused = expect(taken).rejects.toThrow("`mine` is one of your skins already");
    const a = await fake.next("skin_save_copy");
    expect(a.command).toEqual({
      type: "skin_save_copy",
      from: "built-in",
      manifest: '{"id":"mine"}',
      paths: ["front.webp"],
      replace: false,
    });
    expect(a.files).toEqual([front]);
    const b = await fake.next("skin_save_copy");
    fake.answer(b, {
      type: "failed",
      message: "`mine` is one of your skins already: replace it, or give the new one another id",
    });
    fake.answer(a, { type: "skin_saved", package: "mine", error: null, mine: false, version: 3 });
    expect(await copied).toMatchObject({ package: "mine", version: 3 });
    await refused;
  });

  it("makes a new skin package from a manifest and the photo it names, its answer to its own request", async () => {
    const { fake, core } = await started();
    const made = core.skinNew('{"id":"my-6220"}', [{ name: "front.png", file: new Blob(["png"]) }]);
    const plain = core.skinNew('{"id":"rh-20"}');
    const refused = expect(plain).rejects.toThrow("`rh-20` is a built-in skin's id");
    const a = await fake.next("skin_new");
    // the photo's bytes in the message, as a save's: nothing beside it
    expect(a.command).toEqual({
      type: "skin_new",
      manifest: '{"id":"my-6220"}',
      files: [{ name: "front.png", bytes: "cG5n" }],
    });
    expect(a.files ?? []).toEqual([]);
    const b = await fake.next("skin_new");
    expect(b.command).toEqual({ type: "skin_new", manifest: '{"id":"rh-20"}' });
    fake.answer(b, { type: "failed", message: "`rh-20` is a built-in skin's id: give yours another" });
    fake.answer(a, { type: "skin_saved", package: "my-6220", error: null, mine: false, version: 1 });
    expect(await made).toMatchObject({ package: "my-6220", version: 1 });
    await refused;
  });

  it("opens a skin package for the editor, its answer to its own request, a package of no such id refused in words", async () => {
    const { fake, core } = await started();
    const mine = core.skinOpen("my-skin");
    const none = core.skinOpen("no-such-skin");
    const refused = expect(none).rejects.toThrow("no skin `no-such-skin` is built in or imported");
    const a = await fake.next("skin_open");
    expect(a.command).toEqual({ type: "skin_open", package: "my-skin" });
    const b = await fake.next("skin_open");
    fake.answer(b, { type: "failed", message: "no skin `no-such-skin` is built in or imported" });
    fake.answer(a, {
      type: "skin_doc",
      package: "my-skin",
      manifest: '{"schema":"ngfxe.skin/4"}',
      files: ["front.webp"],
      builtin: [],
    });
    expect(await mine).toMatchObject({
      package: "my-skin",
      manifest: '{"schema":"ngfxe.skin/4"}',
      files: ["front.webp"],
    });
    await refused;
  });

  it("keeps a skin draft, its new pictures and copies in the message, then reads it back, each answer to its own request", async () => {
    const { fake, core } = await started();
    const front = new Blob(["front"]);
    const kept = core.skinKeepDraft("built-in-copy", {
      package: "built-in",
      manifest: '{"id":"built-in-copy"}',
      editor: '{"format":5,"mirror":{"on":true,"axes":{},"locked":false}}',
      files: [{ name: "front.png", file: front }],
      copies: [{ name: "back.png", from: "front.png" }],
    });
    const plain = core.skinKeepDraft("my-skin", { package: "my-skin", manifest: "{}" });
    const refused = expect(core.skinKeepDraft("built-in", { package: "built-in", manifest: "{}" })).rejects.toThrow(
      "it is edited as a copy",
    );
    const a = await fake.next("skin_draft");
    expect(a.command).toEqual({
      type: "skin_draft",
      op: "keep",
      id: "built-in-copy",
      package: "built-in",
      manifest: '{"id":"built-in-copy"}',
      editor: '{"format":5,"mirror":{"on":true,"axes":{},"locked":false}}',
      files: [{ name: "front.png", bytes: "ZnJvbnQ=" }],
      copies: [{ name: "back.png", from: "front.png" }],
    });
    expect(a.files ?? []).toEqual([]);
    const b = await fake.next("skin_draft");
    expect(b.command).toEqual({
      type: "skin_draft",
      op: "keep",
      id: "my-skin",
      package: "my-skin",
      manifest: "{}",
    });
    const c = await fake.next("skin_draft");
    fake.answer(c, {
      type: "failed",
      message: "`built-in` is a built-in skin: it is edited as a copy, its draft kept under the copy's id",
    });
    fake.answer(b, { type: "skin_draft_kept", id: "my-skin", changed: 2 });
    fake.answer(a, { type: "skin_draft_kept", id: "built-in-copy", changed: 1 });
    expect(await kept).toMatchObject({ id: "built-in-copy", changed: 1 });
    expect(await plain).toMatchObject({ id: "my-skin", changed: 2 });
    await refused;
    // read back; a draft that is none refused in the core's words
    const back = core.skinReadDraft("built-in-copy");
    const none = expect(core.skinReadDraft("none")).rejects.toThrow("no skin draft none");
    const r = await fake.next("skin_draft");
    expect(r.command).toEqual({ type: "skin_draft", op: "read", id: "built-in-copy" });
    const n = await fake.next("skin_draft");
    fake.answer(n, { type: "failed", message: "no skin draft none" });
    fake.answer(r, {
      type: "skin_draft_read",
      id: "built-in-copy",
      package: "built-in",
      changed: 1,
      manifest: '{"id":"built-in-copy"}',
      editor: '{"format":5,"mirror":{"on":true,"axes":{},"locked":false}}',
      files: ["front.png"],
      copies: [{ name: "back.png", from: "front.png" }],
    });
    expect(await back).toMatchObject({
      package: "built-in",
      files: ["front.png"],
      copies: [{ name: "back.png", from: "front.png" }],
      editor: '{"format":5,"mirror":{"on":true,"axes":{},"locked":false}}',
    });
    await none;
    // a draft's picture asked as a draft's
    const pic = core.skinFile("built-in-copy", "front.png", true);
    const f = await fake.next("skin_file");
    expect(f.command).toEqual({ type: "skin_file", id: "built-in-copy", file: "front.png", draft: true });
    fake.send({ type: "skin_file", id: "built-in-copy", file: "front.png", error: null }, new Blob(["png"]));
    expect((await pic).size).toBe(3);
  });

  it("tells the host's window the folder of the phone's a drop goes into, and that there is none", async () => {
    const { fake, core } = await started();
    const held = { path: ["Gallery", "Music"], words: "Gallery › Music" };
    core.dropInto({ folder: ["Gallery", "Music"], held });
    expect((await fake.next("drop_into")).command).toEqual({ type: "drop_into", folder: held });
    core.dropInto(null);
    expect((await fake.next("drop_into")).command).toEqual({ type: "drop_into" });
    // a phone that takes its content by its memory card: everything dropped goes there
    core.dropInto(null, true);
    expect((await fake.next("drop_into")).command).toEqual({ type: "drop_into", card: true });
  });

  it("waits until the phone has written what it is writing, or has stopped", async () => {
    const { fake, core } = await started();
    const still = core.finishWriting();
    expect((await fake.next("phone")).command).toEqual({ type: "phone", cmd: "finish_writing" });
    fake.send({ type: "finished_writing", still: true });
    expect(await still).toBe(true);
    const busy = core.finishWriting();
    fake.send({ type: "finished_writing", still: false });
    expect(await busy).toBe(false);
    // one that stopped meanwhile writes nothing more
    const stopped = core.finishWriting();
    fake.send({ type: "state", state: "closed" });
    expect(await stopped).toBe(true);
  });

  it("changes nothing on a memory card for a file or a folder that is not on it", async () => {
    const { core, fake } = await started();
    const folder = { folder: ["Phone memory", "Nokia"], held: { path: ["Nokia"], words: "Phone memory › Nokia" } };
    const file = { held: { folder: ["Nokia"], name: "Lake.jpg", size: 5 } } as unknown as PhoneFile;
    const none = "Memory card: that folder is not on it";
    await expect(core.cardAdd("phone:a", folder, [])).rejects.toThrow(none);
    await expect(core.cardFolder("phone:a", folder, "Mine")).rejects.toThrow(none);
    await expect(core.cardDelete("phone:a", [], [folder])).rejects.toThrow(none);
    await expect(core.cardDelete("phone:a", [file])).rejects.toThrow("Memory card: that file is not on it");
    core.stopDelete();
    await fake.next("stop_delete");
    // the stop came, and nothing was asked for before it
    expect(fake.got.filter((r) => r.command.type.includes("card"))).toEqual([]);
  });

  it("has a folder made on a memory card, and one deleted with what is in it", async () => {
    const { core, fake } = await started();
    const held = { path: ["Holiday"], words: "Memory card › Holiday", card: true };
    const folder = { folder: ["Memory card", "Holiday"], held };
    const made = core.cardFolder("phone:a", folder, "Day 1");
    const make = await fake.next("card_folder");
    expect(make.command).toEqual({ type: "card_folder", key: "phone:a", folder: held, name: "Day 1" });
    fake.answer(make, { type: "memory_card", key: "phone:a", done: true, put: ["Holiday/Day 1"] });
    await made;
    const gone = core.cardDelete("phone:a", [], [folder]);
    const del = await fake.next("card_delete");
    expect(del.command).toEqual({ type: "card_delete", key: "phone:a", files: [], folders: [held] });
    fake.answer(del, { type: "memory_card", key: "phone:a", done: true });
    await gone;
  });

  it("puts what the host's dialog gave onto a memory card, and says where it went", async () => {
    const { fake, core } = await started();
    const picked = core.pickCardFiles();
    const asked = await fake.next("pick_card_files");
    fake.answer(asked, { type: "memory_card", key: "", done: true });
    expect(await picked).toBe(true);
    const put = core.cardAdd("phone:a", null);
    const add = await fake.next("card_add");
    expect(add.command).toEqual({ type: "card_add", key: "phone:a" });
    fake.answer(add, { type: "memory_card", key: "phone:a", done: true, put: ["Images/Beach.jpg", "Game.jar"] });
    expect(await put).toEqual(["Images/Beach.jpg", "Game.jar"]);
  });

  it("holds the host's window's close and lets it go, and closes the window", async () => {
    const { fake, core } = await started();
    core.holdClose(true);
    expect((await fake.next("hold_close")).command).toEqual({ type: "hold_close", hold: true });
    core.holdClose(false);
    expect((await fake.next("hold_close")).command).toEqual({ type: "hold_close", hold: false });
    core.closeWindow();
    expect((await fake.next("close_window")).command).toEqual({ type: "close_window" });
  });

  it("checks a skin's manifest without saving it, each answer to its own request, a refusal in the core's words", async () => {
    const { fake, core } = await started();
    const first = core.skinCheck('{"schema":"ngfxe.skin/4"}');
    const second = core.skinCheck("{}", "rh20-0901");
    const third = core.skinCheck("{}", "xx00-0000");
    const refused = expect(third).rejects.toThrow("board xx00-0000 is not registered");
    const a = await fake.next("skin_check");
    expect(a.command).toEqual({ type: "skin_check", manifest: '{"schema":"ngfxe.skin/4"}' });
    const b = await fake.next("skin_check");
    expect(b.command).toEqual({ type: "skin_check", manifest: "{}", board: "rh20-0901" });
    const c = await fake.next("skin_check");
    // answered the other way round: each to its own request, by its id
    fake.answer(c, { type: "failed", message: "board xx00-0000 is not registered" });
    const row = { kind: "key" as const, name: "5", function: null, state: "placed" as const, shapes: [4] };
    fake.answer(b, {
      type: "skin_checked",
      findings: [],
      board: "rh20-0901",
      views: [{ skin: 0, view: 0, rows: [row] }],
    });
    const finding = { words: "`title` is empty", error: true, skin: null, view: null, shape: null, field: "title" };
    fake.answer(a, { type: "skin_checked", findings: [finding], board: null, views: [] });
    expect((await first).findings).toEqual([finding]);
    expect((await second).views[0]?.rows).toEqual([row]);
    await refused;
    // a check writes nothing
    expect(fake.got.some((r) => r.command.type === "write_config")).toBe(false);
  });

  it("keeps a row's options while its phone runs", async () => {
    const { fake, core } = await started();
    core.remember("images/x.nor", { ...DEFAULT_OPTIONS, look: "drawn" });
    expect((await fake.next("remember")).command).toEqual({
      type: "remember",
      key: "images/x.nor",
      options: { ...DEFAULT_OPTIONS, look: "drawn" },
    });
  });

  it("applies the key rule before a key leaves the page, and names drawn keys", async () => {
    const { fake, core } = await started();
    // no phone: a bound key is not kept from the browser, and nothing goes
    expect(core.keyboard({ code: "Digit5", down: true }).prevent).toBe(false);
    core.keyboard({ code: "Digit5", down: false });
    fake.send({ type: "opened", face: MOCK_FACE, folder: "f" });
    fake.send({ type: "state", state: "running" });
    await new Promise((ok) => setTimeout(ok, 10));
    const v = core.keyboard({ code: "NumpadMultiply", down: true });
    expect(v.prevent).toBe(true);
    const key = await fake.next("phone");
    expect(key.command).toEqual({
      type: "phone",
      cmd: "key",
      code: "NumpadMultiply",
      mods: 0,
      down: true,
      repeat: false,
    });
    core.pressKey("5", true);
    expect((await fake.next("phone")).command).toEqual({
      type: "phone",
      cmd: "press",
      key: MOCK_FACE.names.indexOf("5"),
      down: true,
    });
    core.pressKey("5", false);
    expect((await fake.next("phone")).command).toEqual({ type: "phone", cmd: "press", key: 13, down: false });
    core.command({ cmd: "full_speed", on: true });
    expect((await fake.next("phone")).command).toEqual({ type: "phone", cmd: "full_speed", on: true });
    core.focusLost();
    expect((await fake.next("phone")).command).toEqual({ type: "phone", cmd: "focus_lost" });
  });

  it("takes a key for the phone whose start was asked for, before the core says that it opens", async () => {
    const { fake, core } = await started();
    const panel = { rows: [], why: null, note: null, has_folder: true, kept: true, face: MOCK_FACE };
    const listed = { ...MODEL, panels: [["phone:a", panel]] } as unknown as Model;
    fake.send({ type: "library", ...listed });
    // the phone before it, which finishes what it writes
    fake.send({ type: "opened", face: MOCK_FACE, folder: "f" });
    fake.send({ type: "state", state: "running" });
    const settled = () => new Promise((ok) => setTimeout(ok, 10));
    await settled();
    core.close();
    const digit = { cmd: "key", code: "Digit5", mods: 0, repeat: false };
    const sent = async () => (await fake.next("phone")).command;
    expect((await sent()).cmd).toBe("close");
    const failed = core.open("phone:a", DEFAULT_OPTIONS);
    const first = await fake.next("open");
    fake.send({ type: "state", state: "closed" });
    await settled();
    expect(core.face).toBeNull();
    expect(core.keyboard({ code: "Digit5", down: true }).prevent).toBe(true);
    expect(await sent()).toMatchObject({ ...digit, down: true });
    // opened with the key still down: its release is kept from the browser as its press was
    fake.answer(first, { type: "opened", face: MOCK_FACE, folder: "f" });
    await settled();
    expect(core.keyboard({ code: "Digit5", down: false }).prevent).toBe(true);
    expect(await sent()).toMatchObject({ ...digit, down: false });
    fake.send({ type: "state", state: { refused: ["no"] } });
    await expect(failed).rejects.toThrow("no");
    // refused, given up, or not listed: there is no phone to press a key of
    const nothing = () => {
      expect(core.keyboard({ code: "Digit5", down: true }).prevent).toBe(false);
      expect(core.keyboard({ code: "Digit5", down: false }).prevent).toBe(false);
    };
    nothing();
    const refused = core.open("phone:a", DEFAULT_OPTIONS);
    fake.answer(await fake.next("open"), { type: "failed", message: "no" });
    await expect(refused).rejects.toThrow("no");
    nothing();
    void core.open("phone:a", DEFAULT_OPTIONS).catch(() => undefined);
    core.close();
    nothing();
    void core.open("phone:b", DEFAULT_OPTIONS).catch(() => undefined);
    nothing();
  });

  it("puts files beside an import and resolves with the report", async () => {
    const { fake, core } = await started();
    const f = new File([new Uint8Array([1, 2])], "a.nor");
    const p = core.import([f, { file: new Blob([new Uint8Array(3)]), path: "dies/b/r3/final.nor" }]);
    const cmd = await fake.next("import");
    expect(cmd.command).toEqual({ type: "import", purpose: "images", paths: ["a.nor", "dies/b/r3/final.nor"] });
    expect(cmd.files).toHaveLength(2);
    expect((cmd.files?.[0] as Blob).size).toBe(2);
    // another import's answers (a host's own pick) never answer this one
    fake.send({ type: "imported", purpose: "images", path: "images/other.nor" });
    const report = (images: number) => ({ images, phones: 0, left_out: [], notes: [] });
    fake.send({ type: "import_report", ...report(7) });
    fake.answer(cmd, { type: "imported", purpose: "images", path: "images/a.nor" });
    fake.answer(cmd, { type: "import_report", ...report(1) });
    expect(await p).toEqual({ report: report(1), paths: ["images/a.nor"] });
  });

  it("resolves an export with its download, and rejects on the core's refusal", async () => {
    const { fake, core } = await started();
    const p = core.exportPhone("images/a.nor");
    const ex = await fake.next("export");
    expect(ex.command).toEqual({ type: "export", key: "images/a.nor" });
    fake.answer(ex, { type: "download", name: "a.zip" }, new Blob(["zip"]));
    const d = await p;
    expect(d.name).toBe("a.zip");
    if (d.type !== "download") throw new Error("the web's export is a download");
    expect(await d.blob.text()).toBe("zip");
    const notices: string[] = [];
    core.on("notice", (n) => notices.push(n.text));
    const q = core.exportPhone("nothing");
    const failing = await fake.next("export");
    fake.answer(failing, { type: "failed", message: "Export: nothing is not in this browser's storage" });
    await expect(q).rejects.toThrow("Export: nothing is not in this browser's storage");
    // its failure is shown as an error notice, once
    expect(notices).toEqual(["Export: nothing is not in this browser's storage"]);
  });

  it("goes on past what the core says of the zip: its words said, the zip the export's", async () => {
    const { fake, core } = await started();
    const notices: string[] = [];
    core.on("notice", (n) => notices.push(n.text));
    const p = core.exportPhone("images/a.nor");
    const ex = await fake.next("export");
    // the core says that the zip holds an older state, and hands it over
    const older = "Export holds this phone as last kept, 40 s ago: what it did since could not be kept.";
    fake.send({ type: "notice", text: older, error: true });
    fake.answer(ex, { type: "download", name: "a.zip" }, new Blob(["zip"]));
    expect((await p).name).toBe("a.zip");
    expect(notices).toEqual([older]);
  });

  it("gives up an export whose core says nothing for 90 s, in words, where the zip is a download", async () => {
    const { fake, core } = await started();
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    try {
      const timers = vi.getTimerCount();
      const p = core.exportPhone("images/a.nor");
      let settled = false;
      p.then(
        () => (settled = true),
        () => (settled = true),
      );
      const refused = expect(p).rejects.toThrow("Export: no zip came in 90 s: nothing exported");
      await fake.next("export");
      // the core's own bounds say which stage did not answer before this: it is for a core that died or went silent
      await vi.advanceTimersByTimeAsync(89_999);
      expect(settled).toBe(false);
      await vi.advanceTimersByTimeAsync(1);
      await refused;
      expect(vi.getTimerCount()).toBe(timers);
      // a zip that comes in time is the export's, its backstop let go
      const q = core.exportPhone("images/b.nor");
      const b = await fake.next("export");
      fake.answer(b, { type: "download", name: "b.zip" }, new Blob(["zip"]));
      expect((await q).name).toBe("b.zip");
      expect(vi.getTimerCount()).toBe(timers);
    } finally {
      vi.useRealTimers();
    }
  });

  it("never saves a zip that comes after the page gave up on its export: said once, the next export its own", async () => {
    const { fake, core } = await started();
    const downloads: string[] = [];
    const notices: { text: string; error: boolean }[] = [];
    core.on("download", (d) => downloads.push(d.name));
    core.on("notice", (n) => notices.push({ text: n.text, error: n.error }));
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    try {
      const p = core.exportPhone("images/a.nor");
      const refused = expect(p).rejects.toThrow("Export: no zip came in 90 s: nothing exported");
      const a = await fake.next("export");
      await vi.advanceTimersByTimeAsync(90_000);
      await refused;
      // the next export asked for meanwhile: each answer goes with its own request's id, the given-up one's zip first
      const q = core.exportPhone("images/b.nor");
      const b = await fake.next("export");
      fake.answer(a, { type: "download", name: "a.zip" }, new Blob(["late"]));
      fake.answer(b, { type: "download", name: "b.zip" }, new Blob(["zip"]));
      expect((await q).name).toBe("b.zip");
      // the page was told nothing was exported: the late zip is not handed on to save, and is reported once
      expect(downloads).toEqual(["b.zip"]);
      expect(notices).toEqual([
        { text: "Export: a.zip arrived too late and was not saved: export again", error: true },
      ]);
    } finally {
      vi.useRealTimers();
    }
  });

  it("takes a given-up export's own words as its end: they never refuse the next export", async () => {
    const { fake, core } = await started();
    const downloads: string[] = [];
    const notices: string[] = [];
    core.on("download", (d) => downloads.push(d.name));
    core.on("notice", (n) => notices.push(n.text));
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    try {
      const p = core.exportPhone("images/a.nor");
      const refused = expect(p).rejects.toThrow("Export: no zip came in 90 s: nothing exported");
      const a = await fake.next("export");
      await vi.advanceTimersByTimeAsync(90_000);
      await refused;
      const q = core.exportPhone("images/b.nor");
      const b = await fake.next("export");
      // the given-up export ends in the core's words (shown as they come), then the next one's zip
      const words = "Export: listing the phone's files did not answer in 30 s: nothing exported";
      fake.answer(a, { type: "failed", message: words });
      fake.answer(b, { type: "download", name: "b.zip" }, new Blob(["zip"]));
      expect((await q).name).toBe("b.zip");
      expect(downloads).toEqual(["b.zip"]);
      expect(notices).toEqual([words]);
      // and a zip after that is an export's again (nothing given up is left waiting)
      const r = core.exportPhone("images/c.nor");
      const c = await fake.next("export");
      fake.answer(c, { type: "download", name: "c.zip" }, new Blob(["zip"]));
      expect((await r).name).toBe("c.zip");
      expect(downloads).toEqual(["b.zip", "c.zip"]);
    } finally {
      vi.useRealTimers();
    }
  });

  it("takes a given-up export's report on its zip as no ending: given up, then kept state older, then the next export", async () => {
    const { fake, core } = await started();
    const downloads: string[] = [];
    const notices: string[] = [];
    core.on("download", (d) => downloads.push(d.name));
    core.on("notice", (n) => notices.push(n.text));
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    try {
      const p = core.exportPhone("images/a.nor");
      const refused = expect(p).rejects.toThrow("Export: no zip came in 90 s: nothing exported");
      const a = await fake.next("export");
      await vi.advanceTimersByTimeAsync(90_000);
      await refused;
      const q = core.exportPhone("images/b.nor");
      const b = await fake.next("export");
      // the given-up export ends in its zip, and the core reports on that zip: the state in it the one last kept
      const holds =
        "Export holds this phone as last kept, 12 s ago: what it did since could not be kept. Save a snapshot to keep it.";
      fake.answer(a, { type: "download", name: "a.zip" }, new Blob(["late"]));
      fake.send({ type: "notice", text: holds, error: true });
      fake.answer(b, { type: "download", name: "b.zip" }, new Blob(["zip"]));
      // one outcome each: the given-up one's zip not saved, its report shown, the next export its own zip
      expect((await q).name).toBe("b.zip");
      expect(downloads).toEqual(["b.zip"]);
      expect(notices).toEqual(["Export: a.zip arrived too late and was not saved: export again", holds]);
    } finally {
      vi.useRealTimers();
    }
  });

  it("is refused by its own failure alone: another request's, and any notice, never refuse it", async () => {
    const { fake, core } = await started();
    const q = core.exportPhone("images/a.nor");
    const ex = await fake.next("export");
    const image = core.exportImage("phone:x", "x.nor", "phones/x/snapshots/a.snap");
    const im = await fake.next("export_image");
    expect(im.command).toEqual({
      type: "export_image",
      key: "phone:x",
      name: "x.nor",
      snapshot: "phones/x/snapshots/a.snap",
    });
    // an image's export failing meanwhile (its own id), a skin's words, an export's own non-fatal words: not this one's
    fake.answer(im, { type: "failed", message: "Export flash image: images/x.nor is not in this browser's storage" });
    fake.send({ type: "notice", text: "Export skin: the package was not written", error: true });
    fake.send({ type: "notice", text: "Export holds this phone as last kept, 40 s ago", error: true });
    await expect(image).rejects.toThrow("Export flash image: images/x.nor is not in this browser's storage");
    fake.answer(ex, { type: "download", name: "a.zip" }, new Blob(["zip"]));
    expect((await q).name).toBe("a.zip");
  });

  it("gives up a flash image's export whose core says nothing for 90 s, for good: its late file never saved", async () => {
    const { fake, core } = await started();
    const downloads: string[] = [];
    const notices: string[] = [];
    core.on("download", (d) => downloads.push(d.name));
    core.on("notice", (n) => notices.push(n.text));
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    try {
      const timers = vi.getTimerCount();
      const p = core.exportImage("images/a.nor", "AB-12 V 01.00.nor");
      let settled = false;
      p.then(
        () => (settled = true),
        () => (settled = true),
      );
      const refused = expect(p).rejects.toThrow("Export flash image: no file came in 90 s: nothing exported");
      const a = await fake.next("export_image");
      await vi.advanceTimersByTimeAsync(89_999);
      expect(settled).toBe(false);
      await vi.advanceTimersByTimeAsync(1);
      await refused;
      expect(vi.getTimerCount()).toBe(timers);
      // the next one asked for meanwhile: each answer goes with its own request's id, the given-up one's file first
      const q = core.exportImage("images/b.nor", "AB-12 V 02.00.nor");
      const b = await fake.next("export_image");
      fake.answer(a, { type: "download", name: "AB-12 V 01.00.nor" }, new Blob(["late"]));
      fake.answer(b, { type: "download", name: "AB-12 V 02.00.nor" }, new Blob(["nor"]));
      expect((await q).name).toBe("AB-12 V 02.00.nor");
      expect(downloads).toEqual(["AB-12 V 02.00.nor"]);
      expect(notices).toEqual([
        "Export flash image: AB-12 V 01.00.nor arrived too late and was not saved: export again",
      ]);
      // and a given-up one ended by its words: they refuse no later export
      const r = core.exportImage("images/c.nor", "AB-12 V 03.00.nor");
      const g = expect(r).rejects.toThrow("Export flash image: no file came in 90 s: nothing exported");
      const c = await fake.next("export_image");
      await vi.advanceTimersByTimeAsync(90_000);
      await g;
      const s = core.exportImage("images/d.nor", "AB-12 V 04.00.nor");
      const d = await fake.next("export_image");
      const words = "Export flash image: reading images/c.nor did not answer in 30 s: nothing exported";
      fake.answer(c, { type: "failed", message: words });
      fake.answer(d, { type: "download", name: "AB-12 V 04.00.nor" }, new Blob(["nor"]));
      expect((await s).name).toBe("AB-12 V 04.00.nor");
      expect(notices.at(-1)).toBe(words);
    } finally {
      vi.useRealTimers();
    }
  });

  it("saves an image's NAND beside it, as a download of its own after the answer; a given-up one drops both, said once", async () => {
    const { fake, core } = await started();
    const downloads: string[] = [];
    const notices: string[] = [];
    core.on("download", (d) => downloads.push(d.name));
    core.on("notice", (n) => notices.push(n.text));
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    try {
      // both files go to the page, the answer the image's own
      const p = core.exportImage("dies/rh12-v0550/r3/final.nor", "RH-12 V 05.50.nor");
      const a = await fake.next("export_image");
      fake.answer(a, { type: "download", name: "RH-12 V 05.50.nor" }, new Blob(["nor"]));
      fake.answer(a, { type: "download", name: "RH-12 V 05.50.nand" }, new Blob(["nand"]));
      expect((await p).name).toBe("RH-12 V 05.50.nor");
      // given up: its image and its NAND, late, neither saved, said once
      const q = core.exportImage("images/b.nor", "RH-12 V 05.50 b.nor");
      const refused = expect(q).rejects.toThrow("Export flash image: no file came in 90 s: nothing exported");
      const b = await fake.next("export_image");
      await vi.advanceTimersByTimeAsync(90_000);
      await refused;
      fake.answer(b, { type: "download", name: "RH-12 V 05.50 b.nor" }, new Blob(["late"]));
      fake.answer(b, { type: "download", name: "RH-12 V 05.50 b.nand" }, new Blob(["late"]));
      // the next export its own file alone (every message before its answer has come by then)
      const r = core.exportImage("images/c.nor", "AB-12 V 03.00.nor");
      const c = await fake.next("export_image");
      fake.answer(c, { type: "download", name: "AB-12 V 03.00.nor" }, new Blob(["nor"]));
      expect((await r).name).toBe("AB-12 V 03.00.nor");
      expect(downloads).toEqual(["RH-12 V 05.50.nor", "RH-12 V 05.50.nand", "AB-12 V 03.00.nor"]);
      expect(notices).toEqual([
        "Export flash image: RH-12 V 05.50 b.nor arrived too late and was not saved: export again",
      ]);
    } finally {
      vi.useRealTimers();
    }
  });

  it("waits as long as the person takes on a host with its own save dialog", async () => {
    const { fake, core } = await started(undefined, ["host_dialogs"]);
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    try {
      const p = core.exportPhone("k");
      const ex = await fake.next("export");
      // the dialog open ten minutes: the export still waits for it
      await vi.advanceTimersByTimeAsync(600_000);
      fake.answer(ex, { type: "saved", name: "k.zip", path: "C:/Users/me/k.zip" });
      expect(await p).toEqual({ type: "saved", name: "k.zip", path: "C:/Users/me/k.zip" });
      // a flash image's export likewise
      const i = core.exportImage("k.nor", "AB-12 V 01.00.nor");
      const k = await fake.next("export_image");
      await vi.advanceTimersByTimeAsync(600_000);
      fake.answer(k, { type: "saved", name: "AB-12 V 01.00.nor", path: "C:/Users/me/AB-12 V 01.00.nor" });
      expect((await i).name).toBe("AB-12 V 01.00.nor");
    } finally {
      vi.useRealTimers();
    }
  });

  it("tells a host that builds itself which files are shown for a build no more", async () => {
    const { fake, core } = await started(undefined, ["build_images", "host_dialogs"]);
    core.letGoFirmware(["in/1/ab12_100.exe"]);
    expect((await fake.next("let_go_firmware")).command).toEqual({
      type: "let_go_firmware",
      paths: ["in/1/ab12_100.exe"],
    });
  });

  it("refuses a duplicate in the core's words, said once: the stage that did not answer named", async () => {
    const { fake, core } = await started();
    const notices: { text: string; error: boolean }[] = [];
    core.on("notice", (n) => notices.push({ text: n.text, error: n.error }));
    const p = core.copyPhone("phone:a", "b");
    const copy = await fake.next("copy_phone");
    const words = "The phone was not duplicated: listing the phone's files did not answer in 30 s";
    fake.answer(copy, { type: "failed", message: words });
    await expect(p).rejects.toThrow(words);
    expect(notices).toEqual([{ text: words, error: true }]);
  });

  it("clears all data, or refuses in the core's words where another tab has a phone open", async () => {
    const { fake, core } = await started();
    const refused = core.clearData();
    const words = "Nothing was deleted: Kitchen is open in another tab. Close it there, then try again.";
    fake.answer(await fake.next("clear_data"), { type: "failed", message: words });
    await expect(refused).rejects.toThrow(words);
    const done = core.clearData();
    fake.answer(await fake.next("clear_data"), {
      type: "storage",
      parts: [],
      leftovers: 0,
      leftover_files: 0,
      folders: [],
    });
    expect((await done).parts).toEqual([]);
  });

  it("refuses a download that came without its file: said in words, nothing handed on to save", async () => {
    const { fake, core } = await started();
    const downloads: { name: string; size: number }[] = [];
    const notices: { text: string; error: boolean }[] = [];
    core.on("download", (d) => downloads.push({ name: d.name, size: d.blob.size }));
    core.on("notice", (n) => notices.push({ text: n.text, error: n.error }));
    const last = new Promise<void>((ok) =>
      core.on("download", (d) => {
        if (d.name === "empty.txt") ok();
      }),
    );
    // a download's message with no Blob beside it, then a file, then an empty file the core meant
    fake.send({ type: "download", name: "red.ngfxe-skin" });
    fake.send({ type: "download", name: "a.png" }, new Blob(["png"]));
    fake.send({ type: "download", name: "empty.txt" }, new Blob([]));
    await last;
    // the one without its file is reported, which and why, and never handed on as an empty file to save
    expect(notices).toEqual([
      { text: "Download red.ngfxe-skin: the core's message came without its file; nothing saved", error: true },
    ]);
    // a real Blob goes on as it came, an empty one too
    expect(downloads).toEqual([
      { name: "a.png", size: 3 },
      { name: "empty.txt", size: 0 },
    ]);
    // an export waiting for its zip is refused with the same words, never resolved with an empty file
    const p = core.exportPhone("images/a.nor");
    const ex = await fake.next("export");
    fake.answer(ex, { type: "download", name: "a.zip" });
    await expect(p).rejects.toThrow("Download a.zip: the core's message came without its file; nothing saved");
  });

  it("refuses a skin's picture that came without its file: said in words, the request refused", async () => {
    const { fake, core } = await started();
    const notices: { text: string; error: boolean }[] = [];
    core.on("notice", (n) => notices.push({ text: n.text, error: n.error }));
    const ask = async (file: string, blob?: Blob, error: string | null = null): Promise<Blob> => {
      const p = core.skinFile("my-skin", file);
      await fake.next("skin_file");
      fake.send({ type: "skin_file", id: "my-skin", file, error }, blob);
      return p;
    };
    // a picture's message with neither its Blob nor the core's reason: refused with the words, never an empty picture
    const words = "Skin my-skin's front.png: the core's message came without its file; nothing shown";
    await expect(ask("front.png")).rejects.toThrow(words);
    expect(notices).toEqual([{ text: words, error: true }]);
    // the core's own refusal (no bytes, its reason) as it was: the request refused with the core's words
    await expect(ask("back.png", undefined, "no such file")).rejects.toThrow("no such file");
    // a picture with its Blob goes on as it came, an empty one too
    expect((await ask("left.png", new Blob(["png"]))).size).toBe(3);
    expect((await ask("right.png", new Blob([]))).size).toBe(0);
    expect(notices).toHaveLength(1);
  });

  it("sends a probe's image as bytes and resolves with its folds", async () => {
    const { fake, core } = await started();
    const p = core.probe(
      { steps: 10, slice: 0, image: "x.nor", firmware: false, quiet: false, no_hashes: false, no_landmarks: false },
      new Uint8Array([9, 9]),
    );
    const cmd = await fake.next("probe");
    expect(cmd.command.sliced).toBe(true);
    expect(new Uint8Array(cmd.files?.[0] as ArrayBuffer)).toEqual(new Uint8Array([9, 9]));
    fake.answer(cmd, {
      type: "probe",
      steps: 10,
      ran: 10,
      folds: ["FOLD 1"],
      lines: 1,
      lines_fnv: "ab",
      screen_fnv: "cd",
      snapshot_sha256: "",
      die_sha256: "",
      stop: null,
      slices: 1,
      ms: 1,
      msteps_per_s: 0.01,
      error: null,
    });
    expect((await p).folds).toEqual(["FOLD 1"]);
    await expect(
      core.probe(
        {
          steps: 1,
          slice: 0,
          image: "x",
          firmware: false,
          snapshot: "s",
          quiet: false,
          no_hashes: false,
          no_landmarks: false,
        },
        new Uint8Array(1),
      ),
    ).rejects.toThrow(/snapshot/);
  });

  it("writes the key map and resolves with the bindings the core read", async () => {
    const { fake, core } = await started();
    const p = core.writeKeymap("[keys]\nF1 = lsk\n");
    expect((await fake.next("write_config")).command).toEqual({
      type: "write_config",
      name: "keymap.ini",
      text: "[keys]\nF1 = lsk\n",
    });
    fake.send({ type: "config", name: "keymap.ini", text: "[keys]\nF1 = lsk\n" });
    fake.send({ type: "keys", ...WEB_DEFAULT_KEYS, errors: ["line 2: x"] });
    expect((await p).errors).toEqual(["line 2: x"]);
    expect(core.keymapText()).toBe("[keys]\nF1 = lsk\n");
  });

  it("refuses a canvas it cannot hand over, and changes the display's scale", async () => {
    const { fake, core } = await started();
    expect(() => core.attachDisplay({} as HTMLCanvasElement)).toThrow(/OffscreenCanvas/);
    core.setDisplay({ scale: 3 });
    expect((await fake.next("display")).command).toEqual({ type: "display", scale: 3, dim: true });
    // a monochrome display's glass round its cells, kept until it is set again
    core.setDisplay({ margin: 25 });
    expect((await fake.next("display")).command).toEqual({ type: "display", scale: 3, dim: true, margin: 25 });
    core.setDisplay({ scale: 2, margin: 0 });
    expect((await fake.next("display")).command).toEqual({ type: "display", scale: 2, dim: true });
    // another display's own: its number, and what it alone was given
    core.setDisplay({ display: 1, scale: 1 });
    expect((await fake.next("display")).command).toEqual({ type: "display", display: 1, scale: 1, dim: true });
    core.setDisplay({ display: 1, dim: false });
    expect((await fake.next("display")).command).toEqual({ type: "display", display: 1, scale: 1, dim: false });
    // its pixels flat, until they are asked for as they look
    core.setDisplay({ plain: true });
    expect((await fake.next("display")).command).toEqual({ type: "display", scale: 2, dim: true, plain: true });
    core.setDisplay({ plain: false });
    expect((await fake.next("display")).command).toEqual({ type: "display", scale: 2, dim: true });
    // how strongly they show, until it is the display's own again
    core.setDisplay({ strength: 150 });
    expect((await fake.next("display")).command).toEqual({ type: "display", scale: 2, dim: true, strength: 150 });
    core.setDisplay({ strength: 100 });
    expect((await fake.next("display")).command).toEqual({ type: "display", scale: 2, dim: true });
  });

  it("attaches a live camera: its name, a frame for each ask at 15 a second at most, its pixels beside", async () => {
    const { fake, core } = await started();
    const cam = patternCamera(64, 48);
    const live = await core.attachCamera(cam);
    expect([live.name, live.description]).toEqual(["Pattern camera", "64 × 48, synthetic"]);
    expect((await fake.next("live_camera")).command).toEqual({ type: "live_camera", name: "Pattern camera" });
    // nothing is sent until the core asks
    await new Promise((ok) => setTimeout(ok, 30));
    expect(fake.got.some((r) => r.command.type === "camera_frame")).toBe(false);
    fake.send({ type: "need_frame", width: 352, height: 288 });
    const first = await fake.next("camera_frame");
    const t1 = performance.now();
    expect(first.command).toEqual({ type: "camera_frame", width: 64, height: 48 });
    const px = new Uint8Array(first.pixels as ArrayBuffer);
    expect(px.length).toBe(64 * 48 * 4);
    // the pattern's left half red, its right half blue
    expect([...px.subarray(0, 4)]).toEqual([255, 0, 0, 255]);
    expect([...px.subarray((64 * 47 + 63) * 4)]).toEqual([0, 0, 255, 255]);
    expect(cam.asked).toEqual([[352, 288]]);
    // the next ask at once: its frame no sooner than the pace allows
    fake.send({ type: "need_frame", width: 352, height: 288 });
    await fake.next("camera_frame");
    expect(performance.now() - t1).toBeGreaterThan(FRAME_MS * 0.6);
    expect(live.frames).toBe(2);
    // detached: the core told, and an ask after it goes unanswered
    live.detach();
    expect((await fake.next("live_camera")).command).toEqual({ type: "live_camera", name: null });
    expect(await live.ended).toBe("detached");
    fake.send({ type: "need_frame", width: 352, height: 288 });
    await new Promise((ok) => setTimeout(ok, 100));
    expect(fake.got.some((r) => r.command.type === "camera_frame")).toBe(false);
  });

  it("replaces a camera by the next one, and detaches one that fails, saying why", async () => {
    const { fake, core } = await started();
    const a = await core.attachCamera(patternCamera(), { name: "A" });
    expect((await fake.next("live_camera")).command.name).toBe("A");
    const b = await core.attachCamera({ name: "B", frame: () => Promise.reject(new Error("unplugged")) });
    expect((await fake.next("live_camera")).command.name).toBe("B");
    expect(await a.ended).toBe("a newer camera was attached");
    fake.send({ type: "need_frame", width: 352, height: 288 });
    expect(await b.ended).toBe("the camera failed: unplugged");
    expect((await fake.next("live_camera")).command.name).toBeNull();
    // the core's end ends a live source too
    const c = await core.attachCamera(patternCamera());
    core.dispose();
    expect(await c.ended).toMatch(/^the core ended/);
  });

  it("attaches a live microphone: its port beside, its sound going to the core through it", async () => {
    const { fake, core } = await started();
    const { port1, port2 } = new MessageChannel();
    const live = await core.attachMic({ name: "Tone", description: "48000 Hz", port: port1 });
    expect([live.name, live.frames]).toEqual(["Tone", 0]);
    const cmd = await fake.next("live_mic");
    expect(cmd.command).toEqual({ type: "live_mic", name: "Tone" });
    const got = cmd.port as MessagePort;
    const heard = new Promise<ArrayBuffer>((ok) => {
      got.onmessage = (ev: MessageEvent) => ok(ev.data as ArrayBuffer);
    });
    // what the worklet posts on its end reaches the core's, never the page
    const msg = pcmMessage(new Int16Array([1, -2, 3]), 0, 48000);
    port2.postMessage(msg, [msg]);
    const back = await heard;
    expect(new DataView(back).getUint32(4, true)).toBe(48000);
    expect([...new Int16Array(back, PCM_HEADER)]).toEqual([1, -2, 3]);
    live.detach();
    expect((await fake.next("live_mic")).command).toEqual({ type: "live_mic", name: null });
    got.close();
    port2.close();
  });

  it("dies with the core's panic: pending requests reject, nothing more is sent", async () => {
    const { fake, core } = await started();
    const dead: string[] = [];
    core.on("dead", (e) => dead.push(e.message));
    const p = core.refresh();
    await fake.next("refresh");
    fake.send({ type: "panic", message: "boom" });
    await expect(p).rejects.toThrow(/boom/);
    expect(dead).toEqual(["the core panicked: boom"]);
    await expect(core.refresh()).rejects.toThrow(/boom/);
  });

  it("says at once that a core that is gone answers no request, never a wait without end", async () => {
    const { core } = await started();
    core.dispose();
    /** How a request ends: its rejection's words, or that it resolved or had not settled 50 ms on. */
    const ending = (p: Promise<unknown>): Promise<string> =>
      Promise.race([
        p.then(
          () => "resolved",
          (e: unknown) => (e instanceof Error ? e.message : String(e)),
        ),
        new Promise<string>((ok) => setTimeout(() => ok("not settled"), 50)),
      ]);
    const file = new File(["x"], "a.nor");
    const asks: [string, () => Promise<unknown>][] = [
      ["refresh", () => core.refresh()],
      ["import", () => core.import([file])],
      ["exportPhone", () => core.exportPhone("phone:a")],
      ["exportImage", () => core.exportImage("images/a.nor", "a.nor")],
      ["makePhone", () => core.makePhone("images/a.nor", "a", DEFAULT_OPTIONS, "hle")],
      ["copyPhone", () => core.copyPhone("phone:a", "b")],
      ["snapshots", () => core.snapshots("phone:a")],
      ["firmware", () => core.firmware()],
      ["firmwareFiles", () => core.firmwareFiles(["a.exe"])],
      ["firmwareVariants", () => core.firmwareVariants("ab12-0100", ["a.exe"])],
      ["buildImage", () => core.buildImage("ab12-0100", ["a.exe"])],
      ["devices", () => core.devices()],
      ["open", () => core.open("phone:a", DEFAULT_OPTIONS)],
      ["writeKeymap", () => core.writeKeymap("[keys]\n")],
      ["checkKeymap", () => core.checkKeymap("[keys]\n")],
      ["skinCheck", () => core.skinCheck("{}")],
      ["skinOpen", () => core.skinOpen("s")],
      ["skinSave", () => core.skinSave("s", "{}")],
      ["skinSaveCopy", () => core.skinSaveCopy("s", "{}")],
      [
        "probe",
        () =>
          core.probe(
            {
              steps: 1,
              slice: 0,
              image: "a.nor",
              firmware: false,
              quiet: false,
              no_hashes: false,
              no_landmarks: false,
            },
            new Uint8Array(1),
          ),
      ],
      ["hash", () => core.hash("a.nor")],
      ["skinFile", () => core.skinFile("s", "front.webp")],
      ["skinDuplicate", () => core.skinDuplicate("s", "t", "T")],
      ["skinRename", () => core.skinRename("s", "T")],
      ["catalog", () => core.catalog("https://images.example/")],
      ["readPersonal", () => core.readPersonal(["contacts"])],
      ["deleteFiles", () => core.deleteFiles([{ held: { folder: [], name: "a" } } as unknown as PhoneFile])],
      ["finishWriting", () => core.finishWriting()],
      ["fetchImage", () => core.fetchImage("ab12-0100-r3-m2")],
    ];
    const ends = await Promise.all(asks.map(async ([name, ask]) => [name, await ending(ask())] as const));
    expect(Object.fromEntries(ends)).toEqual(Object.fromEntries(asks.map(([name]) => [name, "the core was ended"])));
  });
});
