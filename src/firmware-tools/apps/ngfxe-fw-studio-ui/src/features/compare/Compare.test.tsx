// SPDX-License-Identifier: MPL-2.0
// Two images held against each other on the page, over a fake core: the way to it, what differs in a line and in tables,
// the start's own records folded, a record's bytes asked for and shown side by side, why where an image gives none, and
// the bytes asked for again when the images' answer changes.

import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import type { Command, PhoneCompare } from "@ngfxe/fw-studio-client";

import { StudioApp } from "../../app/App";
import { changesWords, differing } from "../../model/compare";
import { createStudioStore } from "../../store/store";

const A = "factory.nor";
const B = "upp.nor";

function compared(over: Partial<PhoneCompare> = {}): PhoneCompare {
  return {
    a: A,
    b: B,
    same_firmware: true,
    blocks: [160, 161, 200, 255],
    of_blocks: 256,
    base: 0x0100_0000,
    pages_afresh: 0,
    records: [
      {
        name: "157/4",
        record: 157,
        change: "changed",
        len_a: 340,
        len_b: 352,
        a: `${A}!/@pmm/157/4`,
        b: `${B}!/@pmm/157/4`,
        start_up: false,
      },
      {
        name: "158/73",
        record: 158,
        change: "added",
        len_a: null,
        len_b: 4251,
        a: null,
        b: `${B}!/@pmm/158/73`,
        start_up: false,
      },
      {
        name: "53/1",
        record: 53,
        change: "changed",
        len_a: 48,
        len_b: 48,
        a: `${A}!/@pmm/53/1`,
        b: `${B}!/@pmm/53/1`,
        start_up: true,
      },
    ],
    moved: 39,
    files: [
      {
        change: "added",
        store: "file-manager",
        name: "Gallery › Images › Image001.jpg",
        size_a: null,
        size_b: 4251,
        a: null,
        b: `${B}!/@fm/Gallery/Images/Image001.jpg`,
      },
    ],
    uses: [{ record: 158, words: "Files' contents", measured: true }],
    ...over,
  };
}

function rig() {
  const sent: Command[] = [];
  const store = createStudioStore(
    {
      send(command) {
        sent.push(command);
      },
    },
    { get: () => null, set: () => undefined },
  );
  const apply = (...events: Parameters<ReturnType<typeof store.getState>["apply"]>[0][]) => {
    act(() => {
      for (const e of events) store.getState().apply(e);
    });
  };
  const bytes = (path: string, b: number[] | null, problem: string | null = null) => {
    act(() => {
      store
        .getState()
        .apply({ type: "file_bytes", path, problem }, b === null ? undefined : new Blob([new Uint8Array(b)]));
    });
  };
  render(<StudioApp store={store} />);
  return { store, sent, apply, bytes, of: (type: Command["type"]) => sent.filter((c) => c.type === type) };
}

const answer = (c: PhoneCompare) => ({ type: "compare", compare: { state: "done", value: c, error: null } }) as const;

describe("the comparison", () => {
  it("shows once there is one, and says what differs", async () => {
    const { store, sent, apply } = rig();
    expect(screen.queryByRole("tab", { name: "Compare" })).toBeNull();
    act(() => {
      store.getState().startCompare(A, B);
    });
    expect(sent.at(-1)).toEqual({ type: "compare", a: A, b: B });
    apply(answer(compared()));
    expect(screen.getByRole("tab", { name: "Compare" })).toHaveAttribute("aria-selected", "true");
    expect(
      screen.getByText("1 file added · 1 record added, 2 changed · 39 rewritten unchanged · 4 of 256 blocks"),
    ).toBeInTheDocument();
    const files = within(screen.getByRole("table", { name: "Files that differ" })).getAllByRole("row");
    expect(files.map((r) => r.textContent)).toEqual(["ChangeFileSize", "AddedGallery › Images › Image001.jpg4.2 KiB"]);
    const records = within(screen.getByRole("table", { name: "Records that differ" })).getAllByRole("row");
    expect(records.map((r) => r.textContent).slice(1)).toEqual([
      "Changed157/4340 B → 352 B",
      "Added158/73Files' contents4251 B",
    ]);
    expect(screen.getByText("1 record the phone writes again at each start")).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Compare the other way round" }));
    expect(sent.at(-1)).toEqual({ type: "compare", a: B, b: A });
    // a block that differs opens in the second image's bytes
    await userEvent.click(screen.getByRole("button", { name: "The block at 0x01A00000" }));
    expect(sent.at(-1)?.type).not.toBe("compare");
    expect(store.getState().tab).toBe("hex");
  });

  it("holds a phone's NAND against the other's under its NOR, a few blocks to a cell", async () => {
    const { store, sent, apply } = rig();
    act(() => {
      store.getState().startCompare("a.nor", "b.nor");
    });
    const nand = { a: "a.nand", b: "b.nand", block: 8448, blocks: [3, 900], of_blocks: 1024 };
    apply(answer(compared({ a: "a.nor", b: "b.nor", base: 0, nand })));
    expect(screen.getByRole("group", { name: "4 of 256 NOR blocks differ" })).toBeInTheDocument();
    const strip = screen.getByRole("group", { name: "2 of 1024 NAND blocks differ" });
    expect(within(strip).getAllByRole("button")).toHaveLength(2);
    await userEvent.click(within(strip).getByRole("button", { name: "The block at 0x00740400" }));
    expect(sent.slice(-2)).toEqual([
      { type: "select", path: "b.nand", region: null },
      { type: "hex_goto", text: "0x00740400" },
    ]);
    act(() => {
      store.getState().setTab("compare");
    });
    await userEvent.click(screen.getByRole("button", { name: "The block at 0x00A00000" }));
    expect(sent.slice(-2)).toEqual([
      { type: "select", path: "b.nor", region: null },
      { type: "hex_goto", text: "0x00A00000" },
    ]);
  });

  it("says when the firmware differs", () => {
    const { store, apply } = rig();
    act(() => {
      store.getState().setTab("compare");
    });
    apply(answer(compared({ same_firmware: false })));
    expect(screen.getByText(/The images hold different firmware/)).toBeInTheDocument();
  });
});

describe("a thing both images have", () => {
  it("opens side by side, the bytes that differ marked, or says why an image gives none", async () => {
    const { store, of, apply, bytes } = rig();
    act(() => {
      store.getState().setTab("compare");
    });
    apply(answer(compared()));
    await userEvent.click(screen.getByRole("button", { name: "157/4" }));
    const [a, b] = [`${A}!/@pmm/157/4`, `${B}!/@pmm/157/4`];
    expect(of("file_bytes")).toEqual([
      { type: "file_bytes", path: a },
      { type: "file_bytes", path: b },
    ]);
    bytes(a, null, "Too large to show here (2.0 MiB). Save it to open it.");
    bytes(b, [1, 2, 3]);
    const pair = within(screen.getByRole("region", { name: "Record 157/4" }));
    expect(pair.queryByRole("table")).toBeNull();
    expect(pair.getByText(/^factory\.nor: Too large to show here/)).toBeInTheDocument();
    // the images answer again, and the bytes are asked for again
    apply(answer(compared()));
    expect(of("file_bytes")).toHaveLength(4);
    bytes(a, [1, 9]);
    bytes(b, [1, 2, 3]);
    const left = await screen.findByRole("table", { name: "Record 157/4 in factory.nor" });
    const marked = [...left.querySelectorAll(".bg-warning-tint")].map((e) => e.textContent.trim());
    expect(marked).toEqual(["09"]);
    const right = screen.getByRole("table", { name: "Record 157/4 in upp.nor" });
    expect([...right.querySelectorAll(".bg-warning-tint")].map((e) => e.textContent.trim())).toEqual(["02", "03"]);
    await userEvent.click(screen.getByRole("button", { name: "157/4" }));
    await waitFor(() => {
      expect(store.getState().pair).toBeNull();
    });
  });
});

describe("the model", () => {
  it("says when nothing differs, and leaves out what does not", () => {
    expect(changesWords(compared({ blocks: [] }))).toBe("The images are the same, byte for byte.");
    const moved = compared({ files: [], records: [], moved: 2281, pages_afresh: 39 });
    expect(changesWords(moved)).toBe("2281 rewritten unchanged · 39 pages started afresh · 4 of 256 blocks");
    const nand = { a: "a.nand", b: "b.nand", block: 8448, blocks: [3, 900], of_blocks: 1024 };
    expect(changesWords(compared({ files: [], records: [], moved: 0, nand }))).toBe(
      "4 of 256 blocks · 2 of 1024 NAND blocks",
    );
    expect(changesWords(compared({ blocks: [], nand: { ...nand, blocks: [] } }))).toBe(
      "The images are the same, byte for byte.",
    );
    expect(changesWords(compared({ blocks: [], files: [], records: [], moved: 0, nand }))).toBe(
      "0 of 256 blocks · 2 of 1024 NAND blocks",
    );
  });

  it("keeps the rows that differ with one around them, and every row of what only one side has", () => {
    const a = new Uint8Array(16 * 10);
    const b = new Uint8Array(16 * 10 + 1);
    b[16 * 4 + 3] = 7;
    expect(differing(a, b, 16).map((r) => r.at / 16)).toEqual([3, 4, 5, 9, 10]);
    expect(differing(a, b, 16).at(-1)?.cells[0]).toEqual({ a: null, b: 0 });
    expect(differing(null, a, 16)).toHaveLength(10);
    expect(differing(a, a, 16)).toEqual([]);
  });
});
