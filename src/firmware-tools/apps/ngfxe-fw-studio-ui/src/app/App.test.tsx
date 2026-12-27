// SPDX-License-Identifier: MPL-2.0
// The studio's page over a fake core (the unit tier): the events drawn — the empty explorer by host, the tree's rows as
// ARIA's tree, Details and the Die view of a die, the hex window's bytes and holes, the jobs, the status — and the
// commands each control sends: a row clicked and toggled, a region picked on the strip, a go-to, an export with no
// question, a job cancelled, the menus by capability, the view's preferences kept per browser and nothing else.

import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";

import type {
  Capability,
  Command,
  DieReport,
  Event,
  HexWindow,
  JobView,
  NodeRecord,
  SelectionView,
} from "@ngfxe/fw-studio-client";

import { StudioApp } from "./App";
import { createStudioStore, readView, type Prefs, type StudioStore } from "../store/store";

/** A fake client and storage: the commands sent, what was kept. */
function rig(caps: Capability[] = ["page_files", "downloads", "probe"], kept = new Map<string, string>()) {
  const sent: { command: Command; files: readonly File[] | undefined }[] = [];
  const prefs: Prefs = {
    get: (k) => kept.get(k) ?? null,
    set: (k, v) => {
      kept.set(k, v);
    },
  };
  const store = createStudioStore(
    {
      send(command, files) {
        sent.push({ command, files });
      },
    },
    prefs,
  );
  act(() => {
    store.getState().apply({
      type: "ready",
      protocol: 1,
      version: "0.1.0",
      host: caps.includes("host_paths") ? "Native · 3 workers" : "Web · 1 worker",
      capabilities: caps,
      recent: caps.includes("recent") ? ["C:/dies/final.nor"] : [],
      about: ["test host"],
    });
  });
  return { store, sent, kept };
}

/** The `i`-th of a list (from the end when negative); the test fails when there is none. */
function nth<T>(list: readonly T[], i: number): T {
  const v = list.at(i);
  if (v === undefined) throw new Error(`no element ${i} of ${list.length}`);
  return v;
}

const apply = (store: StudioStore, e: Event) => {
  act(() => {
    store.getState().apply(e);
  });
};

function record(over: Partial<NodeRecord> = {}): NodeRecord {
  return {
    path: "synthetic.nor",
    name: "synthetic.nor",
    kind: "root",
    size: 16 << 20,
    privacy: "private",
    origin: { kind: "root", parent: null, offset: null, via: null },
    depth: 0,
    info: {
      format: null,
      outcome: { kind: "unknown" },
      integrity: { state: "unverified", checks: [] },
      facets: ["bytes"],
      children: 0,
      privacy: "private",
    },
    ...over,
  };
}

const die: DieReport = {
  kind: "die",
  base: 0x1000000,
  size: 16 << 20,
  regions: [
    {
      kind: "mcu",
      label: "MCU",
      range: { start: 0, end: 0x20000 },
      address: 0x1000000,
      privacy: "private",
      note: "the span",
    },
    {
      kind: "hole",
      label: "hole",
      range: { start: 0x2c, end: 0x64 },
      address: 0x100002c,
      privacy: "unit-data",
      note: "per unit",
    },
  ],
  checks: [
    { id: "size", required: true, verdict: "pass", detail: "16777216 B at base" },
    { id: "span", required: false, verdict: "fail", detail: "advisory" },
  ],
  window: { kind: "ppm", len: 136, banner: ["V z9.99"], letter: "t", chunks: 1, bad_sums: 0, languages: 1 },
  pmm: {
    devices: 1,
    slots: 103,
    used_pages: 2,
    records: 2,
    payload_bytes: 10,
    errors: 0,
    warnings: 0,
    types: 3,
  },
  fm: null,
};

function selection(over: Partial<SelectionView> = {}): SelectionView {
  return {
    path: "synthetic.nor",
    region: null,
    record: record(),
    interpreting: false,
    info_error: null,
    image: null,
    identify: {
      state: "done",
      value: { input: "synthetic.nor", format: null, outcome: "Unknown", privacy: "private", size: 16 << 20 },
      error: null,
    },
    die: { state: "done", value: die, error: null },
    diagnostics: [],
    ...over,
  };
}

/** What the label of a phone's own data says (the core's words). */
const OWN_DATA = "The phone's own data: its IMEI, its settings, a person's files";

const tree: Event = {
  type: "tree",
  total: 3,
  first: 0,
  scroll_to: null,
  rows: [
    {
      kind: "node",
      depth: 0,
      label: "synthetic.nor",
      detail: "16.0 MiB",
      expandable: true,
      expanded: true,
      loading: false,
      selected: true,
      view: false,
      badges: [{ text: "die", tone: "ok", tip: "a DCT-4 image: its map shows below" }],
      tip: "synthetic.nor",
    },
    {
      kind: "region",
      depth: 1,
      label: "MCU",
      detail: "0x01000000  128.0 KiB",
      expandable: false,
      expanded: false,
      loading: false,
      selected: false,
      view: false,
      badges: [],
      tip: "the span",
    },
    {
      kind: "region",
      depth: 1,
      label: "hole",
      detail: "0x0100002C  56 B",
      expandable: false,
      expanded: false,
      loading: false,
      selected: false,
      view: false,
      badges: [{ text: "unit data", tone: "privacy", tip: OWN_DATA }],
      tip: "per unit",
    },
  ],
};

const status = (): Event => ({
  type: "status",
  status: {
    backend: "Web · 1 worker",
    roots: 1,
    in_flight: 0,
    running: 0,
    last_open_ms: 73.4,
    notice: "Opened synthetic.nor",
  },
});

function window16(over: Partial<HexWindow> = {}): HexWindow {
  return {
    path: "synthetic.nor",
    start: 0,
    len: 64,
    address: 0x1000000,
    top: 0,
    cols: 16,
    rows: 4,
    cursor: null,
    jumped: false,
    bytes: Array.from({ length: 64 }, (_, i) => (i < 4 ? 0x41 + i : 0)),
    marks: "dddd" + "hhhh" + "-".repeat(56),
    spans: [],
    failure: null,
    ...over,
  };
}

afterEach(() => {
  vi.restoreAllMocks();
});

describe("the studio's page", () => {
  it("says how files come in, by host", () => {
    render(<StudioApp store={rig().store} />);
    expect(screen.getByText("Or drop one here. It never leaves this tab.")).toBeInTheDocument();
    render(<StudioApp store={rig(["host_dialogs", "host_paths", "saves", "recent", "die_cache", "quit"]).store} />);
    expect(screen.getByText("Or drop one here.")).toBeInTheDocument();
  });

  it("opens the page's files beside the command, and the host's dialog where it has one", async () => {
    const { store, sent } = rig();
    render(<StudioApp store={store} />);
    const input = screen.getByTestId("studio-file");
    const f = new File([new Uint8Array(4)], "a.nor");
    fireEvent.change(input, { target: { files: [f] } });
    expect(sent.at(-1)?.command).toEqual({ type: "open", inputs: [{ file: 0 }] });
    expect(sent.at(-1)?.files).toEqual([f]);
    const d = rig(["host_dialogs", "host_paths", "saves"]);
    render(<StudioApp store={d.store} />);
    await userEvent.click(nth(screen.getAllByRole("button", { name: "Open…" }), -1));
    expect(d.sent.at(-1)?.command).toEqual({ type: "pick" });
  });

  it("draws the tree's rows as ARIA's tree, a click selecting, the disclosure toggling", async () => {
    const { store, sent } = rig();
    apply(store, status());
    apply(store, tree);
    render(<StudioApp store={store} />);
    const t = screen.getByRole("tree", { name: "Explorer" });
    const items = within(t).getAllByRole("treeitem");
    expect(items.map((i) => i.getAttribute("aria-label"))).toEqual(["synthetic.nor", "MCU", "hole"]);
    expect(items[0]).toHaveAttribute("aria-level", "1");
    expect(items[0]).toHaveAttribute("aria-expanded", "true");
    expect(items[0]).toHaveAttribute("aria-selected", "true");
    expect(within(nth(items, 2)).getByText("unit data")).toHaveAttribute("title", OWN_DATA);
    await userEvent.click(nth(items, 1));
    expect(sent.at(-1)?.command).toEqual({ type: "select_row", row: 1 });
    await userEvent.click(screen.getByRole("button", { name: "Collapse synthetic.nor" }));
    expect(sent.at(-1)?.command).toEqual({ type: "toggle_row", row: 0 });
    // the keys move in the tree while nothing else has them
    fireEvent.keyDown(window, { key: "ArrowDown", code: "ArrowDown" });
    expect(sent.at(-1)?.command).toEqual({ type: "nav", key: "down" });
  });

  it("marks the tree's chosen row without the accent, its words and its tags as clear as the others'", () => {
    const { store } = rig();
    apply(store, status());
    apply(store, tree);
    render(<StudioApp store={store} />);
    const items = within(screen.getByRole("tree", { name: "Explorer" })).getAllByRole("treeitem");
    const [chosen, other] = [nth(items, 0), nth(items, 1)];
    const classes = (e: Element | null) => (e?.className ?? "").split(/\s+/);
    // it says where one is, as a menu's section does: the neutral fill and no line
    expect(classes(chosen)).toContain("bg-nav-current");
    expect(chosen.className).not.toMatch(/selected|shadow/);
    expect(classes(within(chosen).getByText("16.0 MiB"))).toContain("text-foreground");
    expect(classes(within(chosen).getByText("die").parentElement)).toContain("bg-background");
    expect(classes(other)).not.toContain("bg-nav-current");
    expect(classes(within(other).getByText(/128\.0 KiB/))).toContain("text-muted-foreground");
  });

  it("draws Details and the Die view of a die, a region picked on the strip", async () => {
    const { store, sent } = rig();
    apply(store, tree);
    apply(store, { type: "selection", selection: selection() });
    render(<StudioApp store={store} />);
    expect(screen.getByRole("heading", { name: "synthetic.nor" })).toBeInTheDocument();
    expect(screen.getAllByText("16.0 MiB (16,777,216 bytes)", { selector: "dd" }).length).toBeGreaterThan(0);
    expect(screen.getByText("2 regions · 1 pass, 1 fail")).toBeInTheDocument();
    await userEvent.click(screen.getByRole("tab", { name: "Die" }));
    expect(
      screen.getByRole("heading", { name: /a DCT-4 die of 16\.0\sMiB \(16,777,216\sbytes\) at 0x01000000/ }),
    ).toBeInTheDocument();
    const checks = screen.getByRole("table", { name: "Die checks" });
    expect(within(checks).getByText("size")).toBeInTheDocument();
    expect(within(checks).getAllByText("advisory")).toHaveLength(2);
    expect(screen.getByText("Permanent memory")).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: /^hole: 0x0100002C \.\. 0x01000064, 56\sB/ }));
    expect(sent.at(-1)?.command).toEqual({ type: "select", path: "synthetic.nor", region: 1 });
    expect(store.getState().tab).toBe("die");
  });

  it("shows a NOR read off the chip by its MCU's identity, its language pack beside, and leads to its flash image", async () => {
    const { store, sent } = rig();
    const format = { id: "phone.dct4-nor-stored", confidence: 90, fit: "exact" as const, at: 0, evidence: [] };
    const info = {
      format,
      outcome: { kind: "supported" as const },
      integrity: { state: "intact" as const, checks: [] },
      facets: ["bytes" as const],
      children: 1,
      privacy: "private" as const,
    };
    apply(store, tree);
    apply(store, {
      type: "selection",
      selection: selection({
        record: record({ path: "read.bin", name: "read.bin", info }),
        path: "read.bin",
        identify: {
          state: "done",
          value: {
            input: "read.bin",
            format: format.id,
            outcome: "Supported",
            privacy: "private",
            size: 16 << 20,
            mcu: {
              identity: { va: "0x01004000", version: "z9.99", date: "01-01-01", product: "ZZ-0" },
              entry: { word: "0xEA0003BE", target: "0x01001000" },
              span: 0x20000,
              ppm_base: "0x01800000",
              checksum: {
                stored: "0x1234",
                computed: "0x1234",
                range: ["0x01000100", "0x0101FFFF"],
                verdict: "Match",
              },
              e1: { ident: "OK", entry: "OK", ppm: "0x01800000" },
            },
            pack: {
              kind: "language",
              letter: "T",
              banner: ["V z9.99", "01-01-01", "ZZ-0"],
              languages: [],
              files: null,
            },
          },
          error: null,
        },
      }),
    });
    render(<StudioApp store={store} />);
    expect(screen.getByText("ZZ-0 z9.99 01-01-01 (block 0x01004000)")).toBeInTheDocument();
    expect(screen.getByText("T · V z9.99 · 01-01-01 · ZZ-0 · 0 languages")).toBeInTheDocument();
    expect(screen.getByText(/the MCU is stored scrambled/)).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Show its flash image" }));
    expect(sent.at(-1)?.command).toEqual({ type: "select", path: "read.bin!/@die", region: null });
  });

  it("writes words in the text's face and a literal alone in the code's, the lists' values lined up", () => {
    const { store } = rig();
    apply(store, tree);
    apply(store, { type: "selection", selection: selection() });
    render(<StudioApp store={store} />);
    const dd = (list: string, name: string) => {
      const dl = screen.getByLabelText(list);
      const kv = [...dl.querySelectorAll('[data-slot="key-value"]')].find(
        (e) => e.querySelector("dt")?.textContent === name,
      );
      const v = kv?.querySelector("dd");
      if (!v) throw new Error(`no ${name} in ${list}`);
      return v;
    };
    expect(dd("Node", "Privacy")).not.toHaveClass("font-mono");
    expect(dd("Node", "Kind")).not.toHaveClass("font-mono");
    // each list's names in the form's column, the same width in each
    for (const l of ["Node"]) expect(screen.getByLabelText(l)).toHaveAttribute("data-layout", "form");
  });

  it("puts a region's measure under its row where the view is narrow", async () => {
    const { store } = rig();
    apply(store, tree);
    apply(store, { type: "selection", selection: selection() });
    vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockReturnValue(560);
    render(<StudioApp store={store} />);
    await userEvent.click(screen.getByRole("tab", { name: "Die" }));
    const regions = screen.getByRole("table", { name: "Regions" });
    expect(regions).toHaveAttribute("data-measure", "under");
    expect(
      within(regions)
        .getAllByRole("columnheader")
        .map((h) => h.textContent),
    ).toEqual(["Region", "Address", "Size", "Privacy"]);
    expect(regions.querySelectorAll('[data-slot="table-note"]').length).toBeGreaterThan(0);
  });

  it("puts a region's privacy under its row too where the view is a phone's width", async () => {
    const { store } = rig();
    apply(store, tree);
    apply(store, { type: "selection", selection: selection() });
    vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockReturnValue(360);
    render(<StudioApp store={store} />);
    await userEvent.click(screen.getByRole("tab", { name: "Die" }));
    const regions = screen.getByRole("table", { name: "Regions" });
    expect(regions).toHaveAttribute("data-privacy", "under");
    expect(
      within(regions)
        .getAllByRole("columnheader")
        .map((h) => h.textContent),
    ).toEqual(["Region", "Address", "Size"]);
    expect([...regions.querySelectorAll('[data-slot="table-note"]')].map((n) => n.textContent)).toEqual([
      "private · the span",
      "unit-data · per unit",
    ]);
    // the checks too: each one's detail under its row
    const checks = screen.getByRole("table", { name: "Die checks" });
    expect(checks).toHaveAttribute("data-detail", "under");
    expect([...checks.querySelectorAll('[data-slot="table-note"]')].map((n) => n.textContent)).toEqual([
      "16777216 B at base",
      "advisory",
    ]);
  });

  it("leaves the backend and the open's timing out of the status bar at a phone's width, a line between the rest", () => {
    const { store } = rig();
    apply(store, status());
    render(<StudioApp store={store} />);
    const parts = [...screen.getByRole("status", { name: "Status" }).children];
    expect(parts.map((p) => p.textContent)).toEqual([
      "Web · 1 worker",
      "1 open",
      "Opened in 73 ms",
      "Opened synthetic.nor",
    ]);
    expect(parts.filter((p) => p.classList.contains("@max-md/studio:hidden")).map((p) => p.textContent)).toEqual([
      "Web · 1 worker",
      "Opened in 73 ms",
    ]);
    // the first part a phone shows has no line before it
    expect(parts[1]).toHaveClass("border-l", "@max-md/studio:border-l-0");
    expect(parts[2]).toHaveClass("border-l");
    expect(parts[2]).not.toHaveClass("@max-md/studio:border-l-0");
  });

  it("says why a greyed command is off: no file open, or none chosen", async () => {
    const { store } = rig();
    render(<StudioApp store={store} />);
    await userEvent.click(screen.getByRole("menuitem", { name: "File" }));
    const exp = await screen.findByRole("menuitem", { name: /^Export…/ });
    expect(exp).toHaveAttribute("data-disabled");
    expect(exp).toHaveTextContent("Open a file first");
    expect(screen.getByRole("menuitem", { name: /^Close/ })).toHaveTextContent("Open a file first");
  });

  it("opens Settings on the kit's menu, its sign the settings' as on every ngfxe page", async () => {
    const { store } = rig();
    render(<StudioApp store={store} />);
    await userEvent.click(screen.getByRole("button", { name: "Settings" }));
    const menu = await screen.findByRole("menu");
    // the mode's choices in words alone, as the app's
    for (const m of ["Dark", "Light", "System"]) {
      const row = within(menu).getByRole("menuitemradio", { name: m });
      expect(row.querySelector("svg.lucide-moon, svg.lucide-sun, svg.lucide-monitor")).toBeNull();
    }
  });

  it("gives the focus back to Settings after a choice made in its menu by the keyboard", async () => {
    const { store } = rig();
    render(<StudioApp store={store} />);
    const user = userEvent.setup();
    const settings = screen.getByRole("button", { name: "Settings" });
    act(() => {
      settings.focus();
    });
    await user.keyboard("{Enter}");
    const light = await screen.findByRole("menuitemradio", { name: "Light" });
    act(() => {
      light.focus();
    });
    await user.keyboard("{Enter}");
    await waitFor(() => {
      expect(screen.queryByRole("menu")).toBeNull();
    });
    await waitFor(() => {
      expect(settings).toHaveFocus();
    });
  });

  it("draws the hex window's bytes and holes, and asks a go-to", async () => {
    const { store, sent } = rig();
    apply(store, { type: "selection", selection: selection() });
    apply(store, { type: "hex", window: window16() });
    act(() => {
      store.getState().setTab("hex");
    });
    render(<StudioApp store={store} />);
    const grid = screen.getByRole("grid");
    expect(grid.getAttribute("aria-label")).toMatch(/^Hex 0x0 \.\. 0x/);
    expect(grid.textContent).toContain("01000000  41 42 43 44 .. .. .. ..");
    const goto = screen.getByRole("textbox", { name: "Go to" });
    await userEvent.type(goto, "0x01000010{Enter}");
    expect(sent.filter((s) => s.command.type === "hex_goto").at(-1)?.command).toEqual({
      type: "hex_goto",
      text: "0x01000010",
    });
  });

  it("exports the selection at once, whatever it holds", async () => {
    const { store, sent } = rig();
    const own = record();
    apply(store, { type: "selection", selection: selection({ record: { ...own, privacy: "unit-data" } }) });
    render(<StudioApp store={store} />);
    const bar = screen.getByRole("button", { name: "Export…" }).parentElement;
    expect([...(bar?.querySelectorAll("button:not([role])") ?? [])].map((b) => b.textContent)).toEqual([
      "Export…",
      "Copy path",
    ]);
    await userEvent.click(screen.getByRole("button", { name: "Export…" }));
    expect(sent.at(-1)?.command).toEqual({ type: "export" });
    expect(screen.queryByRole("alertdialog")).toBeNull();
  });

  it("lists the jobs, cancels a running one and clears the finished", async () => {
    const { store, sent } = rig();
    apply(store, {
      type: "jobs",
      jobs: [
        { id: 3, label: "Export synthetic.nor", done: 10, total: 100, state: { kind: "running" } },
        {
          id: 2,
          label: "Export MCU of synthetic.nor",
          done: 4,
          total: 4,
          state: { kind: "done", text: "Downloaded x" },
        },
      ],
    });
    render(<StudioApp store={store} />);
    expect(screen.getByRole("tab", { name: "Jobs (1 running)" })).toBeInTheDocument();
    expect(screen.getByText("Downloaded x")).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(sent.at(-1)?.command).toEqual({ type: "cancel_job", id: 3 });
    await userEvent.click(screen.getByRole("button", { name: "Clear finished" }));
    expect(sent.at(-1)?.command).toEqual({ type: "clear_jobs" });
  });

  it("toasts an export the host wrote to a file, and not one downloaded", async () => {
    const { store } = rig();
    render(<StudioApp store={store} />);
    const job = (id: number, state: JobView["state"]): JobView => ({ id, label: "Export x", done: 4, total: 4, state });
    apply(store, { type: "jobs", jobs: [job(1, { kind: "running" }), job(2, { kind: "running" })] });
    apply(store, {
      type: "jobs",
      jobs: [
        job(1, { kind: "done", text: "Wrote 4 B to x.bin", written: true }),
        job(2, { kind: "done", text: "Downloaded y" }),
      ],
    });
    const toasts = await screen.findAllByText("Wrote 4 B to x.bin", { selector: "[data-sonner-toast] *" });
    expect(toasts.length).toBeGreaterThan(0);
    expect(screen.queryByText("Downloaded y", { selector: "[data-sonner-toast] *" })).toBeNull();
  });

  it("says that a file went to the downloads, with its name and size, not that it is saved", async () => {
    const { store } = rig();
    render(<StudioApp store={store} />);
    act(() => {
      store.setState({ downloaded: { name: "mcu.bin", size: 4096, at: 1 } });
    });
    const said = (await screen.findByText("Sent to your downloads")).closest("[data-sonner-toast]");
    expect(said?.textContent).toMatch(/mcu\.bin · 4/);
    expect(said?.textContent).not.toMatch(/saved/i);
  });

  it("keeps the view's preferences per browser, never a path", () => {
    const kept = new Map<string, string>();
    const { store } = rig(undefined, kept);
    act(() => {
      store.getState().setTab("die");
      store.getState().setHexCols(32);
      store.getState().setBottomShown(false);
    });
    const text = kept.get("ngfxe.studio.view") ?? "";
    expect(readView(text)).toEqual({ tab: "die", bottom: false, hexCols: 32 });
    expect(text).not.toMatch(/nor/i);
    expect(rig(undefined, kept).store.getState().tab).toBe("die");
    expect(readView("{not json")).toEqual({ tab: "details", bottom: true, hexCols: 16 });
    expect(readView('{"hex_cols": 7, "tab": "x"}')).toEqual({ tab: "details", bottom: true, hexCols: 16 });
  });

  it("keeps the log's tail and the diagnostics' newest", () => {
    const { store } = rig();
    apply(store, { type: "log", lines: Array.from({ length: 600 }, (_, i) => `l${i}`), dropped: 2 });
    expect(store.getState().log).toHaveLength(500);
    expect(store.getState().log[0]).toBe("l100");
    expect(store.getState().logDropped).toBe(102);
  });

  it("gives the keyboard back from the palette closed with Escape: to the control that had it, or the menu's title", async () => {
    const user = userEvent.setup();
    render(<StudioApp store={rig().store} />);
    const open = nth(screen.getAllByRole("button", { name: "Open…" }), -1);
    act(() => {
      open.focus();
    });
    await user.keyboard("{Control>}k{/Control}");
    let palette = await screen.findByRole("dialog", { name: "Commands" });
    await user.keyboard("{Escape}");
    await waitFor(() => expect(palette).not.toBeInTheDocument());
    expect(document.activeElement).toBe(open);
    // from Help › Commands…: the row gone with its menu, back on Help
    const help = screen.getByRole("menuitem", { name: "Help" });
    await user.click(help);
    await user.click(await screen.findByRole("menuitem", { name: /Commands…/ }));
    palette = await screen.findByRole("dialog", { name: "Commands" });
    await user.keyboard("{Escape}");
    await waitFor(() => expect(palette).not.toBeInTheDocument());
    expect(document.activeElement).toBe(help);
  });

  it("shows About with the engine's facts", async () => {
    const { store } = rig();
    apply(store, {
      type: "engine",
      capabilities: {
        protocol: "ngfxe.fw.request/1",
        version: "0.1.0",
        formats: ["a", "b"],
        kb_digest: "0123456789abcdef0123",
        max_read: 1 << 20,
      },
    });
    render(<StudioApp store={store} />);
    await userEvent.click(screen.getByRole("menuitem", { name: "Help" }));
    await userEvent.click(await screen.findByRole("menuitem", { name: "About" }));
    // its facts as names and values, each said once
    const about = await screen.findByLabelText("About");
    const pairs = [...about.querySelectorAll('[data-slot="key-value"]')].map((kv) => [
      kv.querySelector("dt")?.textContent,
      kv.querySelector("dd")?.textContent,
    ]);
    expect(pairs).toEqual(
      expect.arrayContaining([
        ["Engine", "0.1.0 · 2 formats"],
        ["Knowledge base", "0123456789abcdef"],
        ["Runs", "test host"],
      ]),
    );
    expect(screen.getByText("Your files are never uploaded.")).toBeInTheDocument();
    expect(screen.queryByText("ngfxe's firmware studio")).toBeNull();
  });
});
