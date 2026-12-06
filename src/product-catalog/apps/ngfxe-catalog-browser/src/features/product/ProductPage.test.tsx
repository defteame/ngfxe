// SPDX-License-Identifier: MPL-2.0
// A product type's page over the test catalog: made from its two files, its specification and account with their
// markers, a variant's inherited sections, the gallery and the viewer, an original held outside the repository.
import { cleanup, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it } from "vitest";

import { FIXTURE, addHeldOriginals, addPhotos, catalogOf, copyOfFixture, tempDir } from "../../../test/support.ts";
import { address, forgetKept, renderAt } from "../../test/render.tsx";

let catalog = await catalogOf(FIXTURE);

/** A phone's layout: a finger alone, a phone-shaped window. */
const FINGER = { pointer: { fine: false, coarse: true, hover: false }, viewport: "phone" } as const;
/** The app at `path` over the current test catalog. */
const open = (path: string) => renderAt(path, catalog);
/** The page's title, its `h2`. */
const pageTitle = () => document.querySelector("main [data-page-title]")?.textContent;

afterEach(forgetKept);

describe("a product type's page", () => {
  it("a product type's page is made from its two files", async () => {
    const user = userEvent.setup();
    open("/products/ZA-2");
    expect(pageTitle()).toBe("Nokia A110");
    await waitFor(() => expect(document.querySelectorAll("[data-cell]").length).toBeGreaterThan(20));
    // a statement, its tag, its source; another product type named in it is a link
    const relations = document.querySelector<HTMLElement>("[data-cell='identity.relations']");
    expect(relations?.textContent).toContain("same engine as the A100 (ZA-1)");
    const named = relations === null ? [] : within(relations).getAllByRole("link", { name: "ZA-1" });
    expect(named.map((a) => a.getAttribute("href"))).toEqual(["/products/ZA-1", "/products/ZA-1"]);
    expect(document.querySelector("[data-cell='identity.released']")?.textContent).toMatch(/Released.*2004-Q1.*\[W\]/);
    // a cell's parts link to their inventory items
    const rf = document.querySelector<HTMLElement>("[data-cell='silicon.rf'] [data-parts]");
    expect([...(rf?.querySelectorAll("a") ?? [])].map((x) => [x.textContent, x.getAttribute("href")])).toEqual([
      ["ALPHA618", "/hardware/rf-alpha"],
      ["BETA73", "/hardware/rf-beta"],
    ]);
    // the summary's dates at their precision
    expect(screen.getAllByText("Q4 2003").length).toBeGreaterThan(0);
    expect(screen.getAllByText("Q1 2004").length).toBeGreaterThan(0);
    await user.click(screen.getByRole("tab", { name: /Hardware/ }));
    expect(address()).toBe("/products/ZA-2?tab=hardware");
    expect([...document.querySelectorAll<HTMLElement>("[data-item]")].map((i) => i.dataset.item)).toContain("rf-beta");
    await user.click(screen.getByRole("tab", { name: /Builds/ }));
    expect(screen.getByTestId("builds").querySelectorAll("tbody tr")).toHaveLength(3);
    await user.click(screen.getByRole("tab", { name: /Questions/ }));
    expect(screen.getByText("the parts list names ALPHA618, a bulletin BETA73")).toBeDefined();
    expect(screen.getByText("which radio chip a given hardware id carries")).toBeDefined();
    await user.click(screen.getByRole("tab", { name: /Relations/ }));
    // its builds also serve another type; the nearest types by hardware, with their share
    expect(screen.getByText(/Its builds also serve/)).toBeDefined();
    const nearest = [...(screen.getByTestId("nearest").querySelector("tbody tr")?.children ?? [])];
    expect(nearest.slice(0, 2).map((td) => td.textContent)).toEqual(["A100 ZA-1ZED8 v2.2", "82%"]);
  });

  it("a designator no product type has says so, as every page that names nothing does", () => {
    open("/products/NOPE-1");
    expect(screen.getByText("No product type is called NOPE-1")).toBeDefined();
    // the one pattern: its sign, why, and one way on (an outline button)
    const empty = screen.getByText("No product type is called NOPE-1").closest("[data-empty]");
    expect(empty?.querySelector("[data-slot=empty-media]")).not.toBeNull();
    expect(empty?.textContent).toContain("It may have been renamed or removed since this link was made.");
    expect(screen.getByRole("link", { name: "Search for it" })).toBeDefined();
  });

  it("counts the Relations tab as the others: what is stated and the types its files tie it to", async () => {
    open("/products/ZA-1");
    const tab = await screen.findByRole("tab", { name: /Relations/ });
    await waitFor(() => expect(tab.textContent).toMatch(/^Relations\d+$/));
  });
});

describe("a phone's page", () => {
  const spec = (key: string) => document.querySelector<HTMLElement>(`[data-spec='${key}']`);

  it("leads with the specification and the account, every statement with its source's marker", async () => {
    const user = userEvent.setup();
    open("/products/ZA-1");
    await waitFor(() => expect(screen.getByTestId("spec")).toBeDefined());
    // the summary line: the overview's first sentence and its source marker
    expect(screen.getByTestId("summary-line").textContent).toBe(
      "The A100 was an invented bar phone for people on the move, announced on 17 June 2003 by a made-up maker.\u20601",
    );
    expect(screen.getByTestId("dates").textContent).toMatch(/Announced 17 Jun 2003.*released Nov 2003.*2 builds read/);
    // the specification's 18 cells: a value with its marker, an unknown shown plainly
    expect(document.querySelectorAll("[data-spec]")).toHaveLength(18);
    expect(spec("weight")?.textContent).toBe("Weight92 g\u20601");
    expect(spec("weight")?.querySelector("a[data-marker]")?.getAttribute("href")).toBe(
      "/products/ZA-1?tab=sources#source-maker-2003-06-17",
    );
    expect(spec("price")?.textContent).toBe("Priceunknown [U]not in the source read");
    // the account: the written paragraphs, the unwritten ones named; the notable facts with their tags
    expect([...document.querySelectorAll<HTMLElement>("[data-about]")].map((p) => p.dataset.about)).toEqual([
      "overview",
      "lineup",
      "design",
      "inside",
    ]);
    expect(screen.getByTestId("account-unwritten").textContent).toMatch(/Not written yet: Reception, After it/);
    expect(screen.getByTestId("notable").querySelector("[data-notable]")?.textContent).toMatch(
      /^\[D\]The first of the fixture's phones with a torch on a spare line\u2060C$/,
    );
    // a numbered marker leads to its source in the Sources tab; C to the catalog's cell in the Facts tab, unfolded
    await user.click(spec("weight")?.querySelector("a[data-marker]") ?? document.body);
    expect(address()).toBe("/products/ZA-1?tab=sources");
    await waitFor(() => expect(document.activeElement?.id).toBe("source-maker-2003-06-17"));
    expect(screen.getByTestId("web-sources").textContent).toMatch(/1A made-up maker — The A100 is announced/);
    const design = document.querySelector("[data-about='design'] a[data-marker='C']");
    await user.click(design ?? document.body);
    expect(address()).toBe("/products/ZA-1");
    expect(window.location.hash).toBe("#cell-parts.keypad");
    await waitFor(() => expect(document.activeElement?.id).toBe("cell-parts.keypad"));
    expect(document.querySelector<HTMLDetailsElement>("details[data-section='parts']")?.open).toBe(true);
    expect(document.querySelector<HTMLDetailsElement>("details[data-section='silicon']")?.open).toBe(false);
    // the tabs: the arrows move along them; prev and next go by designator
    const facts = screen.getByRole("tab", { name: /Facts/ });
    facts.focus();
    await user.keyboard("{ArrowRight}");
    expect(address()).toBe("/products/ZA-1?tab=photos");
    expect(screen.getByRole("tab", { name: /Photos/ }).getAttribute("aria-selected")).toBe("true");
    await user.keyboard("{End}");
    expect(address()).toBe("/products/ZA-1?tab=sources");
    expect(screen.getByTestId("prev").textContent).toBe("YB-200");
    expect(screen.getByTestId("next").textContent).toBe("ZA-2");
  });

  it("under a finger, markers side by side are one target, a menu of their sources", async () => {
    const user = userEvent.setup();
    renderAt("/products/ZA-1", catalog, FINGER);
    await waitFor(() => expect(screen.getByTestId("spec")).toBeDefined());
    const group = document.querySelector<HTMLElement>("button[data-markers]");
    expect(group?.textContent).toBe("1,C");
    expect(group?.closest("sup")?.querySelectorAll("a[data-marker]")).toHaveLength(0);
    await user.click(group ?? document.body);
    const menu = await screen.findByRole("menu", { name: "Sources" });
    const items = within(menu).getAllByRole("menuitem");
    expect(items.map((i) => i.dataset.item)).toEqual(["1", "C"]);
    expect(items[1]?.textContent).toMatch(/^Cthe catalog: /);
    await user.click(items[0] ?? document.body);
    expect(address()).toBe("/products/ZA-1?tab=sources");
  });

  it("a variant shows its model's account and specification, said so, its own cells first and marked", async () => {
    open("/products/ZA-2");
    await waitFor(() => expect(document.querySelectorAll("[data-about]").length).toBeGreaterThan(2));
    const paragraphs = [...document.querySelectorAll<HTMLElement>("[data-about]")];
    expect(paragraphs.map((p) => [p.dataset.about, p.dataset.from ?? null])).toEqual([
      ["variant", null],
      ["overview", "ZA-1"],
      ["lineup", "ZA-1"],
      ["design", "ZA-1"],
      ["inside", "ZA-1"],
    ]);
    expect(screen.getByTestId("inherited").textContent).toMatch(/then the account of the A100 ZA-1, which it inherits/);
    expect(screen.getByTestId("summary-line").textContent).toMatch(/^The A100 for the 850 and 1900 MHz bands\./);
    // the specification: the model's, with the variant's own cell in its place
    expect(spec("market")?.dataset.from).toBeUndefined();
    // a marker joined to its words (a word joiner): never alone at a line's start
    expect(spec("market")?.textContent).toMatch(/the Americas\u2060CIts own/);
    expect(spec("weight")?.dataset.from).toBe("ZA-1");
    expect(screen.getByTestId("spec").textContent).toMatch(/Inherited from the A100 ZA-1 · 1 cell its own/);
    expect(screen.getByTestId("notable").textContent).toMatch(/Inherited from the A100 ZA-1/);
    // an inherited statement's C is its model's cell: the marker leads to the model's page
    expect(document.querySelector("[data-about='design'] a[data-marker='C']")?.getAttribute("href")).toBe(
      "/products/ZA-1#cell-parts.keypad",
    );
    // the Facts tab lists the inherited cells, each with the type it comes from
    expect(document.querySelector("[data-cell='spec.weight']")?.textContent).toMatch(/inherited from ZA-1/);
    expect(document.querySelector("[data-cell='spec.market']")?.getAttribute("data-from")).toBeNull();
  });

  it("a phone whose account is not written says so, and what the page shows", async () => {
    open("/products/ZC-5");
    await waitFor(() => expect(screen.getByTestId("unwritten")).toBeDefined());
    expect(screen.getByTestId("unwritten").textContent).toMatch(
      /The account and the specification are not written yet.*the facts read in Nokia.s documents and the firmware/,
    );
    expect(screen.queryByTestId("spec")).toBeNull();
    expect(screen.queryByTestId("account")).toBeNull();
    expect(screen.queryByTestId("summary-line")).toBeNull();
    expect(screen.getByTestId("gallery").textContent).toContain("No pictures yet");
    // the short readings, unfolded below
    expect(document.querySelector<HTMLDetailsElement>("details[data-section='readings']")?.open).toBe(true);
  });

  it("the gallery: its filters, the viewer moved by the keys, every picture drawn (no placeholder)", async () => {
    const user = userEvent.setup();
    const root = copyOfFixture();
    addPhotos(root, "dct4/a100-za1");
    const before = catalog;
    catalog = await catalogOf(root);
    try {
      open("/products/ZA-1");
      await waitFor(() => expect(screen.getByTestId("strip").querySelectorAll("button")).toHaveLength(2));
      expect(screen.getByTestId("gallery-count").textContent).toBe("2 pictures · Nokia press photos");
      // the lead fetched first
      const lead = screen.getByTestId("gallery-lead").querySelector("img");
      expect([lead?.getAttribute("loading"), lead?.getAttribute("fetchpriority")]).toEqual(["eager", "high"]);
      // a missing side: a quiet cell
      expect(screen.getByTestId("strip").textContent).toContain("No side");
      // filtered to the back: its display copy, with no placeholder
      await user.click(document.querySelector("[data-filter='view:back']") ?? document.body);
      expect(screen.getByTestId("strip").querySelectorAll("button")).toHaveLength(1);
      expect(screen.getByTestId("gallery-lead").querySelector("img")?.getAttribute("src")).toMatch(
        /^\/photo\/dct4\/a100-za1\/back\.webp\?v=[0-9a-f]{12}$/,
      );
      expect(document.querySelector("[data-unfetched]")).toBeNull();
      await user.click(document.querySelector("[data-filter='all']") ?? document.body);
      // the viewer: the picture large with its record; the arrows move it; Esc closes it
      await user.click(screen.getByTestId("gallery-lead"));
      const viewer = await screen.findByTestId("viewer");
      expect(within(viewer).getByTestId("viewer-place").textContent).toMatch(/^Picture 1 of 2/);
      expect(within(viewer).getByTestId("viewer-record").textContent).toMatch(
        /Shows\s*front.*Kind\s*Nokia press photo/,
      );
      await user.keyboard("{ArrowRight}");
      expect(within(viewer).getByTestId("viewer-place").textContent).toMatch(/^Picture 2 of 2/);
      expect(within(viewer).getByTestId("viewer-picture").querySelector("img")?.getAttribute("src")).toContain(
        "dct4/a100-za1/back.webp",
      );
      await user.keyboard("{ArrowRight}");
      expect(within(viewer).getByTestId("viewer-place").textContent).toMatch(/^Picture 1 of 2/);
      await user.keyboard("{Escape}");
      await waitFor(() => expect(screen.queryByTestId("viewer")).toBeNull());
      // the Photos tab: every picture by view and colour, a quiet cell where none was found
      await user.click(screen.getByRole("tab", { name: /Photos/ }));
      const grid = screen.getByTestId("photo-grid");
      expect([...grid.querySelectorAll("th[scope=col]")].map((h) => h.textContent)).toEqual([
        "front",
        "back",
        "left",
        "right",
        "top",
        "bottom",
      ]);
      expect(grid.querySelector("[data-grid-cell='|back'] img")).not.toBeNull();
      expect(grid.querySelector("[data-grid-cell='|left']")?.textContent).toBe("none");
    } finally {
      catalog = before;
    }
  });

  it("an original held outside the repository: said with its SHA-256, opened where the server serves it", async () => {
    const user = userEvent.setup();
    const root = copyOfFixture();
    const originals = tempDir();
    addHeldOriginals(root, "dct4/a100-za1", originals);
    const before = catalog;
    const record = async (picture: number) => {
      open("/products/ZA-1");
      await waitFor(() => expect(screen.getByTestId("strip").querySelectorAll("button")).toHaveLength(4));
      await user.click(screen.getByTestId("gallery-lead"));
      const viewer = await screen.findByTestId("viewer");
      for (let i = 1; i < picture; i++) await user.keyboard("{ArrowRight}");
      return within(viewer).getByTestId("viewer-record");
    };
    try {
      // no originals folder: the record gives the original's digest and how to serve it
      catalog = await catalogOf(root);
      let held = await record(2);
      expect(held.textContent).toMatch(
        // the hash's name kept whole (a no-break hyphen)
        /The original2000 × 4000 px, TIFF, .*original held outside the repository \(SHA\u2011256 [0-9a-f]{64}/,
      );
      expect(within(held).getByTestId("original-held").textContent).toContain("start the server with --originals");
      // the folder's path breaks after a "/" only, each part whole: the file's name never at its hyphen
      expect(
        [...within(held).getByTestId("original-held").querySelectorAll("[data-path-part]")].map((p) => p.textContent),
      ).toEqual(["dct4/", "a100-za1/", "back-original.tif"]);
      expect(held.querySelector("[data-testid=original-open]")).toBeNull();
      cleanup();
      // with an originals folder: the back's opens from it; the left's is missing, and the record says so
      catalog = await catalogOf(root, originals);
      held = await record(2);
      expect(within(held).getByTestId("original-open").getAttribute("href")).toBe(
        "/original/dct4/a100-za1/back-original.tif",
      );
      cleanup();
      held = await record(3);
      expect(within(held).getByTestId("original-held").textContent).toContain(
        "not in this server’s originals folder: left-original.tif",
      );
      // the lead's original is held outside too, and missing from the folder
      cleanup();
      held = await record(1);
      expect(within(held).getByTestId("original-held").textContent).toContain(
        "not in this server’s originals folder: lead-original.tif",
      );
      expect(held.textContent).not.toContain("Git LFS");
    } finally {
      catalog = before;
    }
  });
});
