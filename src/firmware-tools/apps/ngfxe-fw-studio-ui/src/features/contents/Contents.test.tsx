// SPDX-License-Identifier: MPL-2.0
// A phone's flash image on the page, over a fake core: its files by folder, the deleted ones among them, filtered and
// walked with the keys, the chosen one's bytes asked for once and shown, its facts, one saved and all saved with the
// switch for what came with the phone, the records; and the bytes let go with their files.

import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import type { Command, PhoneFile, PhoneFiles, PhoneRecords, SelectionView } from "@ngfxe/fw-studio-client";

import { StudioApp } from "../../app/App";
import { fileItems, holdsWords, memoriesOf, recordItems, savedBy, scopeOf } from "../../model/phone";
import { createStudioStore } from "../../store/store";

const IMAGE = "upp.nor";

function file(folder: string[], name: string, over: Partial<PhoneFile> = {}): PhoneFile {
  return {
    id: "0x10004",
    name,
    folder,
    kind: "gif",
    kind_by: "magic",
    size: 1500,
    time: "2004-12-07T18:03:00",
    marks: [],
    path: `${IMAGE}!/@fm/${[...folder, name].join("/")}`,
    save_as: name,
    label: "object 0x10004, Gallery, GIF picture",
    store: "file-manager",
    recorded_size: 1500,
    attributes: "00 00 00 00",
    record: "158/4",
    ...over,
  };
}

const SUN = file(["Gallery", "Graphics"], "Sun.gif", { marks: ["prebuilt"] });
const MOON = file(["Gallery", "Graphics"], "Moon.gif", { marks: ["cut-short"] });
const TONE = file(["Gallery", "Tones"], "Alert", {
  kind: "midi",
  size: 500,
  marks: ["forward-locked"],
  attributes: "01 00 01 00",
});

function files(over: Partial<PhoneFiles> = {}): PhoneFiles {
  return {
    path: IMAGE,
    prebuilt_known: true,
    at_rest: true,
    verdict: "At rest",
    stores: [{ store: "file-manager", folders: 34, files: 3, bytes: 3500 }],
    deleted: 0,
    older: 0,
    files: [MOON, SUN, TONE],
    ...over,
  };
}

const RECORDS: PhoneRecords = {
  path: IMAGE,
  view: `${IMAGE}!/@pmm`,
  history: `${IMAGE}!/@pmm:history`,
  uses: [
    { record: 157, words: "Files' names and folders", measured: true },
    { record: 158, words: "Files' contents", measured: false },
  ],
  pages: [
    {
      address: 0x1a00000,
      size: 65536,
      category: 2,
      state: "active",
      generation: 3,
      records: 2,
      live: 1,
      dead: 1,
      free: 1,
    },
  ],
  records: [
    { name: "157/4", record: 157, address: 0x1a0000c, len: 232, page: 0, state: "live" },
    { name: "158/4", record: 158, address: 0x1a00104, len: 1500, page: 0, state: "live" },
    { name: "158/9", record: 158, address: 0x1a00800, len: 77, page: 0, state: "deleted" },
  ],
};

function selection(path: string, over: Partial<SelectionView> = {}): SelectionView {
  return {
    path,
    region: null,
    record: {
      path,
      name: path.split("/").at(-1) ?? path,
      kind: path === IMAGE ? "root" : "entry",
      size: 1500,
      privacy: "private",
      origin: { kind: "root", parent: null, offset: null, via: null },
      depth: 0,
      info: null,
    },
    interpreting: false,
    info_error: null,
    image: IMAGE,
    identify: { state: "not_asked", value: null, error: null },
    die: { state: "not_asked", value: null, error: null },
    diagnostics: [],
    ...over,
  };
}

/** The studio over a fake core, an image selected, its files `f`. */
function rig(f: PhoneFiles, path = IMAGE) {
  const sent: Command[] = [];
  const store = createStudioStore(
    {
      send(command) {
        sent.push(command);
      },
    },
    { get: () => null, set: () => undefined },
    "?tab=contents",
  );
  const select = (p: string) => {
    act(() => {
      store.getState().apply({ type: "selection", selection: selection(p) });
    });
  };
  act(() => {
    store.getState().apply({
      type: "ready",
      protocol: 1,
      version: "0.1.0",
      host: "Web · 1 worker",
      capabilities: ["page_files", "downloads"],
      recent: [],
      about: [],
    });
    store.getState().apply({ type: "files", files: { state: "done", value: f, error: null } });
  });
  select(path);
  render(<StudioApp store={store} />);
  return { store, sent, select, of: (type: Command["type"]) => sent.filter((c) => c.type === type) };
}

/** The `i`-th of a list (from the end when negative); the test fails when there is none. */
function nth<T>(list: readonly T[], i: number): T {
  const v = list.at(i);
  if (v === undefined) throw new Error(`no element ${i} of ${list.length}`);
  return v;
}

const grid = (name = "Files") => screen.getByRole("grid", { name });

const classes = (e: Element | null) => (e?.getAttribute("class") ?? "").split(/\s+/);

describe("the files", () => {
  it("stand under their folders at once, with what is known of each", () => {
    rig(files());
    expect(screen.getByText("34 folders, 3 files (3.4 KiB)")).toBeInTheDocument();
    const rows = within(grid()).getAllByRole("row");
    expect(rows.map((r) => r.textContent)).toEqual([
      "Gallery › Graphics2",
      "Moon.gifMay be cut shortGIF picture1.5 KiB7 Dec 2004 18:03",
      "Sun.gifPre-builtGIF picture1.5 KiB7 Dec 2004 18:03",
      "Gallery › Tones1",
      "AlertMIDI tone500 B7 Dec 2004 18:03",
    ]);
    expect(screen.getByText("At rest")).toBeInTheDocument();
  });

  it("are filtered by name, folder and kind, and walked with the keys past the headings", async () => {
    const { sent } = rig(files(), SUN.path);
    grid().focus();
    await userEvent.keyboard("{ArrowDown}");
    expect(sent.at(-1)).toEqual({ type: "select", path: TONE.path, region: null });
    await userEvent.keyboard("{Home}");
    expect(sent.at(-1)).toEqual({ type: "select", path: MOON.path, region: null });
    await userEvent.type(screen.getByRole("searchbox", { name: "Filter the files" }), "midi");
    expect(within(grid()).getAllByRole("row")).toHaveLength(2);
    await userEvent.type(screen.getByRole("searchbox", { name: "Filter the files" }), "x");
    expect(screen.getByText("No file matches the filter.")).toBeInTheDocument();
  });

  it("mark the chosen one as the explorer does, without the accent, its words and marks as clear as the others'", () => {
    const { select } = rig(files(), SUN.path);
    const chosen = () => within(grid()).getByRole("row", { selected: true });
    const words = (row: HTMLElement) => classes(within(row).getByText("GIF picture"));
    expect(chosen()).toHaveTextContent(/^Sun\.gif/);
    expect(classes(chosen())).toContain("bg-nav-current");
    expect(chosen().className).not.toMatch(/selected|shadow/);
    expect(words(chosen())).toContain("text-foreground");
    expect(classes(within(chosen()).getByText("Pre-built").parentElement)).toContain("bg-background");
    // the others keep the secondary words, their marks as they are everywhere
    const moon = () => within(grid()).getByRole("row", { name: /^Moon\.gif/ });
    expect(classes(moon())).not.toContain("bg-nav-current");
    expect(words(moon())).toContain("text-muted-foreground");
    expect(classes(within(moon()).getByText("May be cut short").parentElement)).not.toContain("bg-background");
    select(MOON.path);
    expect(chosen()).toBe(moon());
    expect(classes(moon())).toContain("bg-nav-current");
  });

  it("one is saved by itself; all in one zip, with or without what came with the phone", async () => {
    const { sent, of } = rig(files(), SUN.path);
    await userEvent.click(screen.getByRole("button", { name: "Save all…" }));
    const dialog = within(screen.getByRole("dialog"));
    expect(dialog.getByText("3 files · 3.4 KiB")).toBeInTheDocument();
    const prebuilt = dialog.getByRole("switch", { name: "Include pre-built content" });
    expect(prebuilt).toBeChecked();
    await userEvent.click(prebuilt);
    expect(dialog.getByText("2 files · 2.0 KiB")).toBeInTheDocument();
    await userEvent.click(dialog.getByRole("button", { name: "Save…" }));
    expect(of("save_all")).toEqual([{ type: "save_all", prebuilt: false }]);
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    // Ctrl+E on a phone's file saves it as the phone named it
    fireEvent.keyDown(window, { key: "e", code: "KeyE", ctrlKey: true });
    expect(sent.at(-1)).toEqual({ type: "save_file", path: SUN.path });
  });

  it("an image that can't tell its pre-built files says so in place of the switch", async () => {
    rig(files({ prebuilt_known: false }));
    await userEvent.click(screen.getByRole("button", { name: "Save all…" }));
    expect(screen.queryByRole("switch")).toBeNull();
    expect(screen.getByText("Pre-built files can't be told apart in this image.")).toBeInTheDocument();
  });
});

describe("the chosen file", () => {
  it("is asked for once, shown, and let go with its image", async () => {
    const { store, of } = rig(files(), SUN.path);
    act(() => {
      store.getState().setTab("preview");
    });
    expect(of("file_bytes")).toEqual([{ type: "file_bytes", path: SUN.path }]);
    act(() => {
      store.getState().apply({ type: "file_bytes", path: SUN.path, problem: null }, new Blob(["GIF89a"]));
    });
    expect(store.getState().preview?.bytes?.size).toBe(6);
    // an answer for another file is not this one's
    act(() => {
      store.getState().apply({ type: "file_bytes", path: MOON.path, problem: null }, new Blob(["x"]));
    });
    expect(store.getState().preview?.path).toBe(SUN.path);
    act(() => {
      store.getState().apply({ type: "files", files: { state: "not_asked", value: null, error: null } });
    });
    expect(store.getState().preview).toBeNull();
    await waitFor(() => {
      expect(screen.queryByRole("region", { name: "Sun.gif" })).toBeNull();
    });
  });

  it("of a kind with no picture goes to the hex view, its lock a fact", async () => {
    const { store, of } = rig(files(), TONE.path);
    act(() => {
      store.getState().setTab("preview");
    });
    expect(of("file_bytes")).toEqual([]);
    const pane = within(screen.getByRole("region", { name: "Alert" }));
    expect(pane.getByText("01 00 01 00 (forward-locked on the phone)")).toBeInTheDocument();
    expect(pane.getByText("158/4")).toBeInTheDocument();
    expect(pane.getByRole("button", { name: "Save…" })).toBeEnabled();
    await userEvent.click(pane.getByRole("button", { name: "Show as hex" }));
    expect(store.getState().tab).toBe("hex");
  });

  it("of which nothing is left in the flash can't be saved", () => {
    const gone = { ...SUN, marks: ["no-data" as const], size: 0 };
    const { store, of } = rig(files({ files: [gone] }), gone.path);
    act(() => {
      store.getState().setTab("preview");
    });
    const pane = within(screen.getByRole("region", { name: "Sun.gif" }));
    expect(pane.getByText("Its bytes are not in this image.")).toBeInTheDocument();
    expect(pane.getByRole("button", { name: "Save…" })).toBeDisabled();
    expect(of("file_bytes")).toEqual([]);
  });
});

describe("the records", () => {
  it("are asked for once and listed; one opens in the hex view", async () => {
    const { store, of } = rig(files());
    await userEvent.click(screen.getByRole("radio", { name: "Records" }));
    expect(of("records")).toHaveLength(1);
    act(() => {
      store.getState().apply({ type: "records", records: { state: "done", value: RECORDS, error: null } });
    });
    const rows = within(grid("Records")).getAllByRole("row");
    expect(rows.map((r) => r.textContent)).toEqual([
      "157/4Files' names and folders232 B0x01A0000C03",
      "158/4Files' contents1500 B0x01A0010403",
    ]);
    await userEvent.dblClick(nth(rows, 1));
    expect(of("select").at(-1)).toEqual({ type: "select", path: `${IMAGE}!/@pmm/158/4`, region: null });
    expect(store.getState().tab).toBe("hex");
    act(() => {
      store.getState().setTab("contents");
    });
    // what is no longer live is asked for, and its node goes by its address
    await userEvent.click(screen.getByRole("button", { name: "Deleted 1" }));
    const gone = nth(within(grid("Records")).getAllByRole("row"), -1);
    expect(gone.textContent).toBe("158/9Files' contentsDeleted on the phone77 B0x01A0080003");
    await userEvent.click(gone);
    expect(of("select").at(-1)).toEqual({ type: "select", path: `${IMAGE}!/@pmm:history/0x01A00800`, region: null });
    expect(screen.queryByRole("button", { name: /^Not finished/ })).toBeNull();
  });

  it("mark the chosen one without the accent too, what it is used for and its state as clear as the others'", async () => {
    const { store, select } = rig(files());
    await userEvent.click(screen.getByRole("radio", { name: "Records" }));
    act(() => {
      store.getState().apply({ type: "records", records: { state: "done", value: RECORDS, error: null } });
    });
    await userEvent.click(screen.getByRole("button", { name: "Deleted 1" }));
    select(`${IMAGE}!/@pmm:history/0x01A00800`);
    const chosen = within(grid("Records")).getByRole("row", { selected: true });
    expect(chosen).toHaveTextContent(/^158\/9/);
    expect(classes(chosen)).toContain("bg-nav-current");
    expect(chosen.className).not.toMatch(/selected|shadow/);
    expect(classes(within(chosen).getByText("Files' contents"))).toContain("text-foreground");
    expect(classes(within(chosen).getByText("Deleted on the phone").parentElement)).toContain("bg-background");
    const other = nth(within(grid("Records")).getAllByRole("row"), 0);
    expect(classes(within(other).getByText("Files' names and folders"))).toContain("text-muted-foreground");
  });
});

describe("what the phone no longer has", () => {
  const all = (folder: string, name: string) => `${IMAGE}!/@fm:all/${folder}/${name}`;
  const GONE = file(["Gallery", "Graphics"], "Gone.gif", {
    marks: ["deleted"],
    path: all("Gallery/Graphics", "Gone.gif"),
  });
  const OLDER = file(["Gallery", "Graphics"], "Sun.gif", {
    marks: ["older-copy"],
    path: all("Gallery/Graphics", "Sun.gif (0x1A00104)"),
  });
  const with_ = files({ deleted: 1, older: 1, files: [MOON, SUN, TONE, GONE, OLDER] });

  it("is listed where it was, older copies once asked for, and never in Save all", async () => {
    rig(with_);
    const rows = () =>
      within(grid())
        .getAllByRole("row")
        .map((r) => r.textContent);
    expect(rows()).toHaveLength(6);
    expect(rows()).toContain("Gone.gifDeleted on the phoneGIF picture1.5 KiB7 Dec 2004 18:03");
    await userEvent.click(screen.getByRole("button", { name: "Older copies 1" }));
    expect(rows()).toHaveLength(7);
    await userEvent.click(screen.getByRole("button", { name: "Deleted 1" }));
    expect(rows()).toHaveLength(6);
    await userEvent.click(screen.getByRole("button", { name: "Save all…" }));
    expect(within(screen.getByRole("dialog")).getByText("3 files · 3.4 KiB")).toBeInTheDocument();
  });

  it("a deleted file is saved by itself; an older copy only looked at", async () => {
    const { store, sent, select } = rig(with_, GONE.path);
    act(() => {
      store.getState().setTab("preview");
    });
    const pane = within(screen.getByRole("region", { name: "Gone.gif" }));
    expect(pane.getByText("Its bytes stay in flash until the page is cleaned.")).toBeInTheDocument();
    await userEvent.click(pane.getByRole("button", { name: "Save…" }));
    expect(sent.at(-1)).toEqual({ type: "save_file", path: GONE.path });
    act(() => {
      store.getState().setTab("contents");
    });
    expect(within(grid()).getAllByRole("row")).toHaveLength(6);
    select(OLDER.path);
    // chosen in the tree, it shows in the list without being asked for
    expect(within(grid()).getAllByRole("row")).toHaveLength(7);
    act(() => {
      store.getState().setTab("preview");
    });
    const older = within(screen.getByRole("region", { name: "Sun.gif" }));
    expect(older.queryByRole("button", { name: "Save…" })).toBeNull();
    expect(older.getByRole("button", { name: "Show as hex" })).toBeInTheDocument();
  });
});

describe("a phone of two memories", () => {
  const NAND = "upp.nand";
  const BIG = file(["Gallery", "Images"], "big.jpg", {
    path: `${NAND}!/@cnt!/Gallery/Images/big.jpg`,
    store: "fat",
    kind: "jpeg",
  });
  const GONE = file(["Gallery", "Images"], "gone.jpg", {
    path: `${NAND}!/@cnt:all/Gallery/Images/gone.jpg`,
    store: "fat",
    kind: "jpeg",
    marks: ["deleted"],
  });

  it("lists the files of both under either, the deleted ones in their folders", () => {
    const f = files({ nand: NAND, files: [MOON, SUN, TONE, BIG, GONE], deleted: 1 });
    const shown = { deleted: true, older: false };
    expect(memoriesOf(f)).toEqual([IMAGE, NAND]);
    for (const whole of [IMAGE, NAND]) {
      expect(fileItems(f.files, whole, "", shown, null, memoriesOf(f)).filter((i) => "file" in i)).toHaveLength(5);
    }
    const gallery = fileItems(f.files, `${NAND}!/@cnt`, "", shown, null, memoriesOf(f));
    expect(gallery.map((i) => ("file" in i ? i.file.name : i.folder))).toEqual([
      "Gallery › Images",
      "big.jpg",
      "gone.jpg",
    ]);
    expect(fileItems(f.files, `${NAND}!/@cnt:all/Gallery`, "", shown, null, memoriesOf(f))).toHaveLength(3);
  });

  it("says what is missing where one is open alone, and offers no compare with its own other memory", async () => {
    const missing = "This phone keeps its Gallery in a second memory, its NAND, which is not open. Open upp.nand too.";
    rig(files({ missing }));
    expect(screen.getByText(missing)).toBeInTheDocument();
    cleanup();
    const { store } = rig(files({ nand: NAND }));
    expect(screen.queryByText(missing)).toBeNull();
    act(() => {
      store.getState().apply({
        type: "images",
        images: [
          { path: IMAGE, name: IMAGE },
          { path: NAND, name: NAND },
        ],
      });
    });
    expect(screen.queryByRole("button", { name: "Compare with…" })).toBeNull();
    act(() => {
      store.getState().apply({
        type: "images",
        images: [
          { path: IMAGE, name: IMAGE },
          { path: "other.nor", name: "other.nor" },
        ],
      });
    });
    await userEvent.click(screen.getByRole("button", { name: "Compare with…" }));
    const menu = within(screen.getByRole("menu"));
    expect(menu.getAllByRole("menuitem").map((m) => m.textContent)).toEqual(["other.nor"]);
  });
});

describe("the model", () => {
  it("keeps the folder chosen while files in it are, and leaves it for one outside", () => {
    const f = files();
    const tones = `${IMAGE}!/@fm/Gallery/Tones`;
    expect(scopeOf(null, selection(tones), f)).toBe(tones);
    expect(scopeOf(tones, selection(TONE.path), f)).toBe(tones);
    expect(scopeOf(tones, selection(SUN.path), f)).toBe(IMAGE);
    expect(scopeOf(tones, selection(`${IMAGE}!/@pmm/158/4`), f)).toBe(IMAGE);
    expect(fileItems(f.files, tones, "")).toHaveLength(2);
    // a member of a file's archive is the file's
    expect(scopeOf(IMAGE, selection(`${SUN.path}!/x`), f)).toBe(IMAGE);
  });

  it("finds a record by its reference, its address or its use", () => {
    expect(recordItems(RECORDS, "158")).toHaveLength(1);
    expect(recordItems(RECORDS, "157/4")).toHaveLength(1);
    expect(recordItems(RECORDS, "0x01a001")).toHaveLength(1);
    expect(recordItems(RECORDS, "folders")).toHaveLength(1);
    expect(recordItems(RECORDS, "9")).toHaveLength(0);
    expect(recordItems(RECORDS, "", new Set(["live", "deleted"]))).toHaveLength(3);
  });

  it("counts what an image holds, and leaves a file with no bytes out of a save", () => {
    expect(holdsWords(files({ stores: [{ store: "fat", folders: 1, files: 1, bytes: 10 }] }))).toBe(
      "1 folder, 1 file (10 B)",
    );
    expect(savedBy([SUN, { ...MOON, marks: ["no-data"] }], true)).toEqual({ files: 1, bytes: 1500 });
  });
});
