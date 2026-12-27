// SPDX-License-Identifier: MPL-2.0
// The content layer in the core's worker, against a fake core (its handle: the running phone, the hook, the wake) and a
// fake PC module (a queue that answers exchanges): the PC's module loaded once, when a page first installs something or
// a phone that sends files opens its link, which waits for the PC then, but not for long;
// its virtual PC made for the running phone and made again for a new one; the files' bytes handed over; the queue
// posted as `content`; personal data asked for, posted as it comes, stopped, and refused where nothing can read it; a
// module that never comes said so, and what waits for it stopped; the
// hook's exchange within the slice; a trap reported, and nothing more sent; the page's other messages passed to the core
// untouched.

import { describe, expect, it, vi } from "vitest";

import type {
  ContentView,
  Event,
  HeadsetCmd,
  HeadsetView,
  PersonalFound,
  PersonalList,
  PersonalRow,
  ReceivedView,
  SendsFiles,
} from "../src/generated/protocol.ts";
import { PROTOCOL } from "../src/generated/protocol.ts";
import {
  type CoreHandle,
  type LoadPc,
  type PcModule,
  type PhoneSent,
  type PhoneSentDownload,
  type VirtualPc,
  AGAIN_MS,
  WAIT_MS,
  withContent,
} from "../src/content/layer.ts";

const NONE = new Uint8Array();

/** A PC the fake module made: what it was given, what it answers. */
class FakePc implements VirtualPc {
  static made: FakePc[] = [];
  added: { names: string[]; bytes: number[][]; folder?: string }[] = [];
  dates: (number | null)[][] = [];
  removed: string[] = [];
  folders: string[] = [];
  made: string[] = [];
  busy: string | undefined;
  ends: string[] = [];
  commands: string[] = [];
  exchanges: unknown[][] = [];
  freed = false;
  trap = false;
  rows: PersonalRow[] = [];
  moved = false;
  found: PersonalFound[] = [];
  /** The files the phone sent, by id. */
  sent = new Map<string, PhoneSent>();
  sentMoved = false;
  sync: string | undefined;
  private changed = false;
  readonly product: string;
  readonly version: string;
  readonly links: number;
  readonly memory: boolean;

  constructor(product: string, version: string, links: number, memory: boolean) {
    this.product = product;
    this.version = version;
    this.links = links;
    this.memory = memory;
    FakePc.made.push(this);
  }

  add(names: string[], files: Uint8Array[], dates: (number | null)[], folder?: string): void {
    this.dates.push(dates);
    this.added.push({ names, bytes: files.map((f) => [...f]), ...(folder === undefined ? {} : { folder }) });
    this.changed = true;
  }

  command(json: string): void {
    if (!json.includes('"op"')) {
      throw new Error("not a queue command");
    }
    this.commands.push(json);
    this.changed = true;
  }

  exchange(...args: never[]): unknown {
    if (this.trap) {
      throw new Error("unreachable");
    }
    this.exchanges.push(args);
    this.changed = true;
    const out = [new Uint8Array([1, 2]), new Uint8Array(), new Uint8Array(), new Uint8Array()];
    const cable = { cable_in: false, cable_again: false, cable_free: true };
    return { out, want: 1, there: 0, ...cable, lines: ["PC        a line"], busy: true };
  }

  view(): string | undefined {
    if (!this.changed) {
      return undefined;
    }
    this.changed = false;
    const v: ContentView = {
      phone: `${this.product} ${this.version}`,
      items: this.added.flatMap((a, i) =>
        a.names.map((n) => ({
          id: i + 1,
          files: [n],
          title: n,
          kind: "a thing",
          bytes: 1,
          routes: [],
          route: null,
          stage: { stage: "checked" as const },
          warnings: [],
        })),
      ),
    };
    return JSON.stringify(v);
  }

  read_personal(lists: string): void {
    this.rows = (JSON.parse(lists) as PersonalList[]).map((list) => ({ list, state: "waiting", done: 0, total: 0 }));
    this.moved = true;
  }

  stop_personal(): void {
    this.rows = this.rows.map((r) => ({ ...r, state: "stopped" }));
    this.moved = true;
  }

  personal(): string | undefined {
    if (!this.moved) {
      return undefined;
    }
    this.moved = false;
    return JSON.stringify({ rows: this.rows });
  }

  personal_found(): string[] {
    return this.found.splice(0).map((f) => JSON.stringify(f));
  }

  delete_files(files: string, folders: string): void {
    this.removed.push(files);
    this.folders.push(folders);
    this.busy = JSON.stringify({ done: 0, of: (JSON.parse(files) as unknown[]).length });
  }

  make_folder(into: string, name: string): void {
    this.made.push(JSON.stringify({ path: `${(JSON.parse(into) as { path: string[] }).path.join("/")}/${name}` }));
  }

  folders_made(): string[] {
    return this.made.splice(0);
  }

  stop_delete(): void {
    this.ends.push(JSON.stringify({ files: 0, error: "Stopped." }));
  }

  deleting(): string | undefined {
    const b = this.busy;
    this.busy = undefined;
    return b;
  }

  deleted(): string[] {
    return this.ends.splice(0);
  }

  synchronise(restart: boolean, air: boolean): void {
    this.sync = JSON.stringify({ stage: restart ? "restarting" : "waiting", ...(air ? { air } : {}) });
  }

  stop_synchronise(): void {
    this.sync = JSON.stringify({ stage: "failed", why: "Stopped." });
  }

  synchronised(): string | undefined {
    const s = this.sync;
    this.sync = undefined;
    return s;
  }

  received(): string | undefined {
    if (!this.sentMoved) return undefined;
    this.sentMoved = false;
    const view: ReceivedView = {
      pc: "ngfxe PC",
      files: [...this.sent].map(([id, f]) => ({
        id,
        name: f.name,
        kind: "vcard" as const,
        kind_by: "magic" as const,
        size: f.bytes.length,
        stage: { stage: "here" as const },
      })),
    };
    return JSON.stringify(view);
  }

  clear_received(ids: string[]): void {
    for (const id of ids) this.sent.delete(id);
    this.sentMoved = true;
  }

  /** The headset's commands, and how it stands where that is not told yet. */
  readonly heard: HeadsetCmd[] = [];
  private stands: HeadsetView | undefined;

  headset(cmd: string): void {
    const c = JSON.parse(cmd) as HeadsetCmd;
    this.heard.push(c);
    if (c.op === "near") this.stands = { near: c.on, connected: false, call: false };
  }

  headset_view(): string | undefined {
    const s = this.stands;
    this.stands = undefined;
    return s === undefined ? undefined : JSON.stringify(s);
  }

  received_file(id: string): PhoneSent | undefined {
    return this.sent.get(id);
  }

  received_download(ids: string[], today: string): PhoneSentDownload | undefined {
    const files = ids.flatMap((id) => this.sent.get(id) ?? []);
    const [first] = files;
    if (first === undefined) return undefined;
    const size = files.reduce((n, f) => n + f.bytes.length, 0);
    return files.length === 1
      ? { ...first, files: 1, size }
      : { name: `${today}.zip`, mime: "application/zip", bytes: new Uint8Array([0]), files: files.length, size };
  }

  free(): void {
    this.freed = true;
  }
}

/** What the test's steps have made by now (`what`, for the failure that says they have not). */
function had<T>(v: T | null | undefined, what: string): T {
  if (v === null || v === undefined) throw new Error(`no ${what} yet`);
  return v;
}

/** A fake core: its handle, the page's messages it got, the hook it holds. */
function fakeCore() {
  const state = {
    phone: 1 as number | null,
    hook: null as ((...args: never[]) => unknown) | null,
    wakes: 0,
    got: [] as unknown[],
    port: null as { onmessage: ((ev: MessageEvent) => void) | null; postMessage(m: unknown): void } | null,
  };
  const handle: CoreHandle = {
    pc_ident: () =>
      state.phone === null
        ? undefined
        : { product: "XX-1", version: "v1.00", links: 3, memory: true, phone: state.phone },
    set_pc_hook: (h) => {
      state.hook = h ?? null;
    },
    pc_wake: () => {
      state.wakes++;
    },
  };
  const core = {
    start(port: unknown) {
      state.port = port as typeof state.port;
      had(state.port, "port").onmessage = (ev: MessageEvent) => state.got.push(ev.data);
      return handle;
    },
    factory_revision: () => 3,
    machine_behaviour: () => 2,
  };
  return { state, core };
}

/** The layer started on a page's port: what the page sees, and how it speaks. */
function started(load: LoadPc, loadMs?: number) {
  const { state, core } = fakeCore();
  const seen: Event[] = [];
  const answers: { event: Event; req?: number; blob?: Blob }[] = [];
  const page = {
    onmessage: null as ((ev: MessageEvent) => void) | null,
    postMessage(m: unknown) {
      const { event, req, blob } = m as { event: Event; req?: number; blob?: Blob };
      seen.push(event);
      if (req !== undefined) answers.push({ event, req, ...(blob === undefined ? {} : { blob }) });
    },
  };
  withContent(core, load, loadMs).start(page);
  const say = (command: object, files?: unknown[]) =>
    page.onmessage?.({ data: { protocol: PROTOCOL, command, ...(files ? { files } : {}) } } as MessageEvent);
  const ask = (req: number, command: object) =>
    page.onmessage?.({ data: { protocol: PROTOCOL, command, req } } as MessageEvent);
  const event = (e: object) => state.port?.postMessage({ protocol: PROTOCOL, event: e });
  return { state, seen, answers, say, ask, event };
}

const settle = () => new Promise((ok) => setTimeout(ok, 0));

function loader(): { load: LoadPc; loads: () => number } {
  let n = 0;
  const m: PcModule = { VirtualPc: FakePc };
  return {
    load: () => {
      n++;
      return Promise.resolve(m);
    },
    loads: () => n,
  };
}

describe("the content layer", () => {
  it("loads the PC's module when a page first installs, and hands it the files", async () => {
    FakePc.made = [];
    const { load, loads } = loader();
    const { state, seen, say } = started(load);
    expect(loads()).toBe(0);
    say({ type: "install", names: ["Game.jad", "Game.jar"] }, [
      new Blob([new Uint8Array([1, 2, 3])]),
      new Uint8Array([4, 5]).buffer,
    ]);
    await settle();
    await settle();
    expect(loads()).toBe(1);
    const pc = had(FakePc.made[0], "PC module");
    expect([pc.product, pc.version, pc.links, pc.memory]).toEqual(["XX-1", "v1.00", 3, true]);
    expect(pc.added).toEqual([
      {
        names: ["Game.jad", "Game.jar"],
        bytes: [
          [1, 2, 3],
          [4, 5],
        ],
      },
    ]);
    expect(state.hook).not.toBeNull();
    expect(state.wakes).toBe(1);
    const content = seen.filter((e) => e.type === "content");
    expect(content.length).toBe(1);
    expect(content[0]).toMatchObject({ type: "content", phone: "XX-1 v1.00" });
    // the core never saw the install
    expect(state.got).toEqual([]);
  });

  /** A phone opens and runs. */
  const runs = async (event: (e: object) => void, sends?: SendsFiles) => {
    event({ type: "opened", face: sends === undefined ? {} : { sends }, folder: "" });
    event({ type: "state", state: "running" });
    await settle();
  };
  const INFRARED: SendsFiles = { pc: "a PC", by: ["infrared"] };
  /** A slice's exchange: whether the phone opens its infrared, what it said on it, and the pictures it uploads. */
  const slice = (
    state: { hook: ((...args: never[]) => unknown) | null },
    opens: boolean,
    ir: number[] = [],
    uploads?: unknown[],
  ) => {
    const said = [NONE, new Uint8Array(ir), NONE, NONE];
    return had(
      state.hook,
      "hook",
    )(...([1n, 2n, 0, 0, said, [], 0, true, undefined, undefined, uploads, opens] as never[]));
  };
  /** The hook's answer that the PC is there on the infrared link, with nothing to do. */
  const THERE = { want: 0, there: 2, busy: false, lines: [] };

  it("is there for a phone that sends files, and loads the PC's module once the phone opens the link", async () => {
    FakePc.made = [];
    const { load, loads } = loader();
    const { state, seen, event } = started(load);
    await runs(event);
    expect([loads(), state.hook, state.wakes]).toEqual([0, null, 0]);
    // the phone says that it runs before the core has it
    state.phone = null;
    await runs(event, INFRARED);
    expect(state.hook).toBeNull();
    state.phone = 2;
    event({ type: "status" });
    event({ type: "status" });
    // the core is in hand until its message is out
    expect(state.hook).toBeNull();
    await settle();
    expect([loads(), state.wakes]).toEqual([0, 1]);
    expect(seen.at(-1)).toEqual({ type: "received", pc: "a PC", files: [] });
    // its infrared is off: nothing is loaded
    expect(slice(state, false)).toMatchObject(THERE);
    await settle();
    expect(loads()).toBe(0);
    // it opens its infrared, and looks for a computer before the PC is made: it waits, and the PC hears it
    expect(slice(state, true)).toMatchObject(THERE);
    expect(slice(state, false, [7])).toMatchObject({ late: true });
    await settle();
    await settle();
    expect([loads(), FakePc.made.length, state.wakes]).toEqual([1, 1, 2]);
    expect(slice(state, false, [7])).toMatchObject({ busy: true });
    expect(had(FakePc.made[0], "PC module").exchanges.map((x) => (x[4] as Uint8Array[])[1])).toEqual([
      new Uint8Array([7]),
    ]);
    // it runs on after a pause: the same PC
    event({ type: "state", state: "running" });
    await settle();
    expect([FakePc.made.length, state.wakes]).toEqual([1, 2]);
  });

  it("loads the PC's module for a picture the phone uploads, which waits for it", async () => {
    FakePc.made = [];
    const { load, loads } = loader();
    const { state, event } = started(load);
    await runs(event, INFRARED);
    expect(slice(state, false)).toMatchObject(THERE);
    const picture = [["Image(1).jpg", new Uint8Array([0xff, 0xd8])]];
    // no link is open and the phone says nothing on one: the picture alone asks for the PC
    expect(slice(state, false, [], picture)).toMatchObject({ late: true });
    await settle();
    await settle();
    expect([loads(), FakePc.made.length]).toEqual([1, 1]);
    expect(slice(state, false, [], picture)).toMatchObject({ busy: true });
    expect(had(FakePc.made[0], "PC module").exchanges.map((x) => x.at(-2))).toEqual([picture]);
  });

  it("is there for the next phone without the PC of the one before", async () => {
    FakePc.made = [];
    const { load } = loader();
    const { state, event } = started(load);
    await runs(event, INFRARED);
    slice(state, true);
    await settle();
    await settle();
    state.phone = 2;
    await runs(event, INFRARED);
    expect(had(FakePc.made[0], "PC module").freed).toBe(true);
    expect(slice(state, false)).toMatchObject(THERE);
    slice(state, true);
    await settle();
    await settle();
    expect(FakePc.made.length).toBe(2);
  });

  it("keeps the PC an install made for a phone that sends files", async () => {
    FakePc.made = [];
    const { load } = loader();
    const { seen, say, event } = started(load);
    event({ type: "opened", face: { sends: INFRARED }, folder: "" });
    say({ type: "install", names: ["a.gif"] }, [new Uint8Array([9])]);
    await settle();
    event({ type: "state", state: "running" });
    await settle();
    expect([FakePc.made.length, had(FakePc.made[0], "PC module").freed]).toEqual([1, false]);
    expect(seen.filter((e) => e.type === "received")).toEqual([]);
  });

  it("lets the phone go on when the PC's module takes long", async () => {
    const clock = vi.spyOn(performance, "now");
    try {
      clock.mockReturnValue(1_000);
      const { state, seen, event } = started(() => new Promise(() => undefined));
      await runs(event, INFRARED);
      expect(slice(state, false, [7])).toMatchObject({ late: true });
      clock.mockReturnValue(1_000 + WAIT_MS - 1);
      expect(slice(state, false, [7])).toMatchObject({ late: true });
      clock.mockReturnValue(1_000 + WAIT_MS);
      expect(slice(state, false, [7])).toMatchObject(THERE);
      expect(slice(state, false, [7])).toMatchObject(THERE);
      expect(seen.filter((e) => e.type === "notice")).toEqual([
        {
          type: "notice",
          text: "The virtual PC is still loading. If the phone finds no computer, send the file again.",
          error: false,
        },
      ]);
    } finally {
      clock.mockRestore();
    }
  });

  it("says that files from the phone don't arrive where the PC's module does not load, and tries again later", async () => {
    const clock = vi.spyOn(performance, "now");
    try {
      clock.mockReturnValue(1_000);
      let n = 0;
      const { state, seen, event } = started(() => {
        n++;
        return Promise.reject(new Error("offline"));
      });
      await runs(event, INFRARED);
      expect(slice(state, false, [7])).toMatchObject({ late: true });
      await settle();
      await settle();
      expect(seen.at(-1)).toEqual({
        type: "notice",
        text: "The virtual PC did not load: offline. Files sent from the phone don't arrive here.",
        error: true,
      });
      // the phone isn't held up, and the line isn't asked at each slice
      expect(slice(state, false, [7])).toMatchObject(THERE);
      await settle();
      expect(n).toBe(1);
      clock.mockReturnValue(1_000 + AGAIN_MS);
      expect(slice(state, false, [7])).toMatchObject({ late: true });
      await settle();
      expect(n).toBe(2);
    } finally {
      clock.mockRestore();
    }
  });

  it("exchanges within the slice through the hook, and says the queue after", async () => {
    FakePc.made = [];
    const { load } = loader();
    const { state, seen, say } = started(load);
    say({ type: "install", names: ["a.gif"] }, [new Uint8Array([9])]);
    await settle();
    await settle();
    const before = seen.length;
    const answer = had(state.hook, "hook")(...([1n, 2n, 1, 1, [new Uint8Array([7])], [[]], 0, false] as never[]));
    expect(answer).toMatchObject({ want: 1, busy: true, lines: ["PC        a line"] });
    expect(had(FakePc.made[0], "PC module").exchanges.length).toBe(1);
    expect(seen.slice(before).map((e) => e.type)).toEqual(["content"]);
  });

  it("gives a file's own date with it, where it has one", async () => {
    FakePc.made = [];
    const { load } = loader();
    const { say } = started(load);
    const dated = new File([new Uint8Array([1])], "a.gif", { lastModified: 1_095_768_000_000 });
    say({ type: "install", names: ["a.gif", "b.gif"] }, [dated, new Uint8Array([2])]);
    await settle();
    await settle();
    expect(had(FakePc.made[0], "PC module").dates).toEqual([[1_095_768_000_000, null]]);
  });

  it("makes a new PC for a new phone, and says so when none runs", async () => {
    FakePc.made = [];
    const { load, loads } = loader();
    const { state, seen, say } = started(load);
    say({ type: "install", names: ["a.mid"] }, [new Uint8Array([1])]);
    await settle();
    await settle();
    state.phone = 2;
    say({ type: "install", names: ["b.mid"] }, [new Uint8Array([2])]);
    await settle();
    await settle();
    expect(loads()).toBe(1);
    expect(FakePc.made.length).toBe(2);
    expect(had(FakePc.made[0], "PC module").freed).toBe(true);
    state.phone = null;
    say({ type: "install", names: ["c.mid"] }, [new Uint8Array([3])]);
    await settle();
    await settle();
    expect(seen.at(-1)).toEqual({
      type: "notice",
      text: "No phone is running: start one first",
      error: true,
    });
  });

  it("changes the queue, and refuses what is no queue command", async () => {
    FakePc.made = [];
    const { load } = loader();
    const { seen, say } = started(load);
    say({ type: "content", cmd: { op: "clear" } });
    await settle();
    await settle();
    expect(had(FakePc.made[0], "PC module").commands).toEqual(['{"op":"clear"}']);
    say({ type: "content", cmd: "clear" });
    await settle();
    await settle();
    expect(seen.at(-1)).toMatchObject({ type: "notice", error: true });
  });

  it("says a PC module that did not load, and tries again at the next install", async () => {
    let n = 0;
    const load: LoadPc = () =>
      ++n === 1 ? Promise.reject(new Error("no such file")) : Promise.resolve({ VirtualPc: FakePc });
    const { seen, say } = started(load);
    say({ type: "install", names: ["a.gif"] }, [new Uint8Array([1])]);
    await settle();
    await settle();
    expect(seen.at(-1)).toEqual({ type: "notice", text: "The virtual PC did not load: no such file", error: true });
    say({ type: "install", names: ["a.gif"] }, [new Uint8Array([1])]);
    await settle();
    await settle();
    expect(n).toBe(2);
    expect(seen.at(-1)).toMatchObject({ type: "content" });
  });

  it("stops the PC after a trap: said once, nothing more sent", async () => {
    FakePc.made = [];
    const { load } = loader();
    const { state, seen, say } = started(load);
    say({ type: "install", names: ["a.gif"] }, [new Uint8Array([1])]);
    await settle();
    await settle();
    had(FakePc.made[0], "PC module").trap = true;
    const args = [1n, 2n, 0, 0, [], [], 0, false] as never[];
    expect(had(state.hook, "hook")(...args)).toMatchObject({ want: 0, busy: false });
    expect(seen.at(-1)).toEqual({ type: "notice", text: "The virtual PC stopped: unreachable", error: true });
    expect(had(state.hook, "hook")(...args)).toMatchObject({ want: 0, busy: false, lines: [] });
    say({ type: "install", names: ["b.gif"] }, [new Uint8Array([1])]);
    await settle();
    await settle();
    expect(seen.at(-1)).toMatchObject({ type: "notice", error: true });
    expect((seen.at(-1) as { text: string }).text).toContain("reload the page");
  });

  it("reads personal data, and says each list as it comes", async () => {
    FakePc.made = [];
    const { load } = loader();
    const { state, seen, say } = started(load);
    say({ type: "read_personal", lists: ["contacts", "calls"] });
    await settle();
    await settle();
    const waiting = (list: PersonalList) => ({ list, state: "waiting", done: 0, total: 0 });
    expect(seen).toEqual([{ type: "personal", rows: [waiting("contacts"), waiting("calls")] }]);
    expect(state.wakes).toBe(1);
    const pc = had(FakePc.made[0], "PC module");
    const found = { contacts: [], messages: null, calendar: null, calls: null };
    pc.found = [{ list: "contacts", found, lost: 0 }];
    pc.rows = [{ ...pc.rows[0], list: "contacts", state: "ready", done: 0, total: 0 }];
    pc.moved = true;
    seen.length = 0;
    const args = [1n, 2n, 0, 0, [], [], 0, false] as never[];
    had(state.hook, "hook")(...args);
    // the list is there by the time its row says so
    expect(seen.map((e) => e.type)).toEqual(["content", "personal_found", "personal"]);
    expect(seen[1]).toEqual({ type: "personal_found", list: "contacts", found, lost: 0 });
    say({ type: "stop_personal" });
    await settle();
    expect(seen.at(-1)).toMatchObject({ type: "personal", rows: [{ state: "stopped" }] });
    // a trap ends those under way
    say({ type: "read_personal", lists: ["messages"] });
    await settle();
    await settle();
    pc.trap = true;
    had(state.hook, "hook")(...args);
    expect(seen.at(-1)).toMatchObject({ type: "personal", rows: [{ list: "messages", state: "failed" }] });
    say({ type: "read_personal", lists: ["calls"] });
    await settle();
    await settle();
    expect(seen.at(-1)).toMatchObject({ type: "personal", rows: [{ list: "calls", state: "failed" }] });
  });

  it("says a PC module that never comes, and loads it again at the next read", async () => {
    FakePc.made = [];
    let n = 0;
    const load: LoadPc = () =>
      ++n === 1 ? new Promise<PcModule>(() => undefined) : Promise.resolve({ VirtualPc: FakePc });
    const { seen, say } = started(load, 20);
    say({ type: "read_personal", lists: ["messages", "contacts"] });
    say({ type: "delete_files", files: [{ id: 7, folder: [], name: "a.jpg" }] });
    await vi.waitFor(() => {
      expect(seen).toHaveLength(2);
    });
    const why = "The virtual PC did not load: its download stopped";
    const failed = (list: PersonalList) => ({ list, state: "failed", done: 0, total: 0, why });
    expect(seen[0]).toEqual({ type: "personal", rows: [failed("messages"), failed("contacts")] });
    // what waited behind it goes on
    expect(seen[1]).toMatchObject({ type: "files_deleting", of: 1 });
    expect(n).toBe(2);
  });

  it("stops what waits for the PC's module at once", async () => {
    FakePc.made = [];
    const there: ((m: PcModule) => void)[] = [];
    const { seen, say } = started(
      () =>
        new Promise((ok) => {
          there.push(ok);
        }),
    );
    const files = [{ id: 7, folder: [], name: "a.jpg" }];
    say({ type: "read_personal", lists: ["messages"] });
    say({ type: "delete_files", files });
    say({ type: "read_personal", lists: ["calls"] });
    await settle();
    expect(seen).toEqual([]);
    say({ type: "stop_personal" });
    say({ type: "stop_delete" });
    const stopped = (list: PersonalList) => ({ list, state: "stopped", done: 0, total: 0 });
    expect(seen).toEqual([
      { type: "personal", rows: [stopped("messages"), stopped("calls")] },
      { type: "files_deleted", files: 0, error: "Cancelled. The list shows what is left." },
    ]);
    // the module came after all: nothing that was stopped is begun, and what is asked now is
    had(there[0], "load")({ VirtualPc: FakePc });
    say({ type: "read_personal", lists: ["contacts"] });
    await settle();
    await settle();
    const pc = had(FakePc.made[0], "PC module");
    expect([pc.rows.map((r) => r.list), pc.removed]).toEqual([["contacts"], []]);
  });

  it("says that personal data needs a running phone", async () => {
    const { load, loads } = loader();
    const { state, seen, say } = started(load);
    state.phone = null;
    say({ type: "read_personal", lists: ["messages"] });
    await settle();
    await settle();
    expect(loads()).toBe(0);
    expect(seen).toEqual([
      {
        type: "personal",
        rows: [
          {
            list: "messages",
            state: "failed",
            done: 0,
            total: 0,
            why: "Start the phone first: its contacts and messages are read while it runs.",
          },
        ],
      },
    ]);
  });

  it("has files deleted, and says what became of them", async () => {
    FakePc.made = [];
    const { load } = loader();
    const { state, seen, say } = started(load);
    const files = [{ id: 7, folder: ["Gallery"], name: "a.jpg" }];
    say({ type: "delete_files", files });
    await settle();
    await settle();
    const pc = had(FakePc.made[0], "PC module");
    expect(pc.removed.map((r) => JSON.parse(r) as unknown)).toEqual([files]);
    expect(seen).toEqual([{ type: "files_deleting", done: 0, of: 1 }]);
    say({ type: "stop_delete" });
    await settle();
    expect(seen.at(-1)).toEqual({ type: "files_deleted", files: 0, error: "Stopped." });
    // a trap ends the one under way
    say({ type: "delete_files", files });
    await settle();
    pc.trap = true;
    const args = [1n, 2n, 0, 0, [], [], 0, false] as never[];
    had(state.hook, "hook")(...args);
    expect(seen.at(-1)).toMatchObject({ type: "files_deleted", files: 0 });
    state.phone = null;
    const none = started(load);
    none.state.phone = null;
    none.say({ type: "delete_files", files });
    await settle();
    await settle();
    expect(none.seen).toEqual([
      { type: "files_deleted", files: 0, error: "Start the phone first: its files are changed while it runs." },
    ]);
  });

  it("has a folder made and one deleted with what is in it", async () => {
    FakePc.made = [];
    const { load } = loader();
    const { seen, say } = started(load);
    const folder = { path: ["Images"], words: "Images" };
    say({ type: "make_folder", folder, name: "Holiday" });
    await settle();
    await settle();
    expect(seen).toEqual([{ type: "folder_made", path: "Images/Holiday" }]);
    const files = [{ folder: ["Images"], name: "a.jpg" }];
    say({ type: "delete_files", files, folders: [folder] });
    await settle();
    const pc = had(FakePc.made[0], "PC module");
    expect([pc.removed, pc.folders]).toEqual([[JSON.stringify(files)], [JSON.stringify([folder])]]);
    const none = started(load);
    none.state.phone = null;
    none.say({ type: "make_folder", folder, name: "Holiday" });
    await settle();
    await settle();
    const error = "Start the phone first: its files are changed while it runs.";
    expect(none.seen).toEqual([{ type: "folder_made", error }]);
  });

  it("synchronises the phone, and says how it goes", async () => {
    FakePc.made = [];
    const { load } = loader();
    const { state, seen, say } = started(load);
    say({ type: "synchronise" });
    // stopped before the PC's module is there: it never hears of it
    say({ type: "stop_synchronise" });
    const why = "Cancelled. Synchronise again when you like: nothing is doubled.";
    expect(seen).toEqual([{ type: "pc_sync", stage: "failed", why }]);
    await settle();
    await settle();
    expect(FakePc.made).toEqual([]);
    say({ type: "synchronise" });
    await settle();
    await settle();
    expect(seen.at(-1)).toEqual({ type: "pc_sync", stage: "waiting" });
    const pc = had(FakePc.made[0], "PC module");
    say({ type: "stop_synchronise" });
    expect(seen.at(-1)).toEqual({ type: "pc_sync", stage: "failed", why: "Stopped." });
    say({ type: "synchronise", restart: true });
    await settle();
    expect(seen.at(-1)).toEqual({ type: "pc_sync", stage: "restarting" });
    say({ type: "synchronise", air: true });
    await settle();
    expect(seen.at(-1)).toEqual({ type: "pc_sync", stage: "waiting", air: true });
    // a trap ends the one under way, and the phone's service is no longer lent
    pc.trap = true;
    const args = [1n, 2n, 0, 0, [], [], 0, false, undefined] as never[];
    expect(had(state.hook, "hook")(...args)).toMatchObject({ sync_asks: false, sync_out: false });
    expect(seen.at(-1)).toMatchObject({ type: "pc_sync", stage: "failed" });
    const none = started(load);
    none.state.phone = null;
    none.say({ type: "synchronise" });
    await settle();
    await settle();
    const start = "Start the phone first: it synchronises while it runs.";
    expect(none.seen).toEqual([{ type: "pc_sync", stage: "failed", why: start }]);
  });

  it("gives and saves what the phone sent, by its own ids, only when the page asks", async () => {
    FakePc.made = [];
    const { load } = loader();
    const { state, seen, answers, say, ask } = started(load);
    say({ type: "install", names: ["a.gif"] }, [new Uint8Array([1])]);
    await settle();
    await settle();
    const pc = had(FakePc.made[0], "PC module");
    pc.sent.set("received/1", { name: "Iris.vcf", mime: "text/x-vcard", bytes: new Uint8Array([1, 2]) });
    pc.sent.set("received/2", { name: "Otto.vcf", mime: "text/x-vcard", bytes: new Uint8Array([3]) });
    pc.sentMoved = true;
    const args = [1n, 2n, 0, 0, [], [], 0, false] as never[];
    had(state.hook, "hook")(...args);
    expect(seen.at(-1)).toMatchObject({ type: "received", files: [{ id: "received/1" }, { id: "received/2" }] });
    // nothing goes out by itself
    expect(seen.some((e) => e.type === "download")).toBe(false);
    ask(7, { type: "file_bytes", key: "", id: "received/1" });
    ask(8, { type: "file_bytes", key: "", id: "received/1", picture: true });
    ask(9, { type: "file_bytes", key: "", id: "received/5" });
    ask(10, { type: "save_files", key: "", ids: ["received/1"] });
    ask(11, { type: "save_files", key: "", ids: ["received/1", "received/2"] });
    ask(12, { type: "save_files", key: "", ids: ["received/5"] });
    const words = answers.map((a) => [a.req, a.event.type, a.blob?.size ?? null]);
    expect(words).toEqual([
      [7, "file_bytes", 2],
      [8, "file_bytes", null],
      [9, "file_bytes", null],
      [10, "download", 2],
      [10, "files_saved", null],
      [11, "download", 1],
      [11, "files_saved", null],
      [12, "failed", null],
    ]);
    expect(answers[1]?.event).toMatchObject({ error: "kind" });
    expect(answers[4]?.event).toEqual({ type: "files_saved", key: "", name: "Iris.vcf", files: 1, bytes: 2 });
    expect(answers[5]?.event).toMatchObject({ name: expect.stringMatching(/^\d{4}-\d\d-\d\d\.zip$/) as string });
    expect(answers[6]?.event).toMatchObject({ files: 2, bytes: 3 });
    say({ type: "clear_received", ids: ["received/1"] });
    expect(seen.at(-1)).toMatchObject({ type: "received", files: [{ id: "received/2" }] });
    expect(state.got).toEqual([]);
    // the phone's own files are not the layer's
    say({ type: "save_files", key: "", ids: ["a/1"] });
    expect(state.got).toHaveLength(1);
  });

  it("has a headset near the phone with its PC, made for it where there is none", async () => {
    FakePc.made = [];
    const { load } = loader();
    const { state, seen, say, event } = started(load);
    const near = (on: boolean) => ({ type: "headset", cmd: { op: "near", on } });
    // nothing near and no PC: a button or a going away needs none
    say({ type: "headset", cmd: { op: "press" } });
    say(near(false));
    await settle();
    expect(FakePc.made).toEqual([]);
    // asked before the core has its phone in hand: there with the PC made then
    const phone = state.phone;
    state.phone = null;
    say(near(true));
    await settle();
    await settle();
    expect(FakePc.made).toEqual([]);
    state.phone = phone;
    event({ type: "state", state: "running" });
    await settle();
    await settle();
    const pc = had(FakePc.made[0], "PC module");
    expect(pc.heard).toEqual([{ op: "near", on: true }]);
    const stands = () => seen.filter((e) => e.type === "headset");
    expect(stands()).toEqual([{ type: "headset", near: true, connected: false, call: false }]);
    say({ type: "headset", cmd: { op: "press" } });
    say(near(false));
    await settle();
    await settle();
    expect(pc.heard.slice(1)).toEqual([{ op: "press" }, { op: "near", on: false }]);
    expect(stands().at(-1)).toMatchObject({ near: false });
    expect(state.got).toEqual([]);
  });

  it("hands an install the folder a person chose", async () => {
    FakePc.made = [];
    const { load } = loader();
    const { say } = started(load);
    const folder = { id: 9, path: ["Gallery", "Images"], words: "Gallery › Images" };
    say({ type: "install", names: ["a.gif"], folder }, [new Uint8Array([1])]);
    await settle();
    await settle();
    expect(JSON.parse(had(FakePc.made[0], "PC module").added[0]?.folder ?? "null")).toEqual(folder);
  });

  it("passes the page's other messages to the core, and the core's to the page", async () => {
    const { load } = loader();
    const { state, seen, say } = started(load);
    say({ type: "refresh" });
    expect(state.got).toEqual([{ protocol: PROTOCOL, command: { type: "refresh" } }]);
    had(state.port, "port").postMessage({ protocol: PROTOCOL, event: { type: "log", lines: ["x"] } });
    expect(seen.at(-1)).toEqual({ type: "log", lines: ["x"] });
    await settle();
  });
});
