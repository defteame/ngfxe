// SPDX-License-Identifier: MPL-2.0
// The content layer in the core's worker, against a fake core (its handle: the running phone, the hook, the wake) and a
// fake PC module (a queue that answers exchanges): the PC's module loaded once, when a page first installs something;
// its virtual PC made for the running phone and made again for a new one; the files' bytes handed over; the queue
// posted as `content`; the hook's exchange within the slice; a trap reported, and nothing more sent; the page's other
// messages passed to the core untouched.

import { describe, expect, it } from "vitest";

import type { ContentView, Event } from "../src/generated/protocol.ts";
import { PROTOCOL } from "../src/generated/protocol.ts";
import { type CoreHandle, type LoadPc, type PcModule, type VirtualPc, withContent } from "../src/content/layer.ts";

/** A PC the fake module made: what it was given, what it answers. */
class FakePc implements VirtualPc {
  static made: FakePc[] = [];
  added: { names: string[]; bytes: number[][] }[] = [];
  commands: string[] = [];
  exchanges: unknown[][] = [];
  freed = false;
  trap = false;
  private changed = false;
  readonly product: string;
  readonly version: string;
  readonly links: number;

  constructor(product: string, version: string, links: number) {
    this.product = product;
    this.version = version;
    this.links = links;
    FakePc.made.push(this);
  }

  add(names: string[], files: Uint8Array[]): void {
    this.added.push({ names, bytes: files.map((f) => [...f]) });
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
    return { fbus: new Uint8Array([1, 2]), ir: new Uint8Array(), want: 1, lines: ["PC        a line"], busy: true };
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
      state.phone === null ? undefined : { product: "XX-1", version: "v1.00", links: 3, phone: state.phone },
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
function started(load: LoadPc) {
  const { state, core } = fakeCore();
  const seen: Event[] = [];
  const page = {
    onmessage: null as ((ev: MessageEvent) => void) | null,
    postMessage(m: unknown) {
      seen.push((m as { event: Event }).event);
    },
  };
  withContent(core, load).start(page);
  const say = (command: object, files?: unknown[]) =>
    page.onmessage?.({ data: { protocol: PROTOCOL, command, ...(files ? { files } : {}) } } as MessageEvent);
  return { state, seen, say };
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
    expect([pc.product, pc.version, pc.links]).toEqual(["XX-1", "v1.00", 3]);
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

  it("exchanges within the slice through the hook, and says the queue after", async () => {
    FakePc.made = [];
    const { load } = loader();
    const { state, seen, say } = started(load);
    say({ type: "install", names: ["a.gif"] }, [new Uint8Array([9])]);
    await settle();
    await settle();
    const before = seen.length;
    const answer = had(
      state.hook,
      "hook",
    )(...([1n, 2n, 1, new Uint8Array([7]), new Uint8Array(), [], [], 0] as never[]));
    expect(answer).toMatchObject({ want: 1, busy: true, lines: ["PC        a line"] });
    expect(had(FakePc.made[0], "PC module").exchanges.length).toBe(1);
    expect(seen.slice(before).map((e) => e.type)).toEqual(["content"]);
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
    const args = [1n, 2n, 0, new Uint8Array(), new Uint8Array(), [], [], 0] as never[];
    expect(had(state.hook, "hook")(...args)).toMatchObject({ want: 0, busy: false });
    expect(seen.at(-1)).toEqual({ type: "notice", text: "The virtual PC stopped: unreachable", error: true });
    expect(had(state.hook, "hook")(...args)).toMatchObject({ want: 0, busy: false, lines: [] });
    say({ type: "install", names: ["b.gif"] }, [new Uint8Array([1])]);
    await settle();
    await settle();
    expect(seen.at(-1)).toMatchObject({ type: "notice", error: true });
    expect((seen.at(-1) as { text: string }).text).toContain("reload the page");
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
