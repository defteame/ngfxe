// SPDX-License-Identifier: MPL-2.0
// A model's page › *New from flash image* on the demo core: the *Flash images* list (the rule:
// `../../model/library/images.test.ts`), its rows' Start, download, icon buttons and removal asks, and what an import
// brings, listed as Imported and lit a moment.

import { act, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { App } from "../../app/App";
import { createMockCore, type MockOptions } from "../../core/mock";
import type { Core } from "../../core/types";
import { renderIn, running, started, toastSaid, wordsAre } from "../../test/harness";
import { modelPage as openModelPage } from "../../test/app";

/** Home, then the Demo Phone's page from *Start new*, on `core` (the demo's, else one made of `opts`). */
const modelPage = (opts: MockOptions = {}, core?: Core) =>
  openModelPage(undefined, { mock: { tickMs: 20, ...opts }, core });

/** The list's rows: each one's name, kind, registry state, and its buttons (the icon buttons by their names' first
 *  word). */
function rows(): [string | null, string | null, string | null, string[]][] {
  const list = screen.getByRole("list", { name: "Flash images of the Demo Phone" });
  return within(list)
    .getAllByRole("listitem")
    .map((r) => [
      r.getAttribute("aria-label"),
      r.getAttribute("data-kind"),
      r.getAttribute("data-ready"),
      within(r)
        .getAllByRole("button")
        .map((b) =>
          b.textContent.trim() !== ""
            ? b.textContent.trim()
            : ((b.getAttribute("aria-label") ?? "").split(" ")[0] ?? ""),
        ),
    ]);
}

/** A row by the start of its name. */
function row(name: string): HTMLElement {
  const r = screen
    .getByRole("list", { name: "Flash images of the Demo Phone" })
    .querySelector<HTMLElement>(`li[aria-label^="${name}"]`);
  if (!r) throw new Error(`no row ${name}`);
  return r;
}

const HERE = ["Start", "Export", "Remove"];
const OWN = ["Start", "Export", "Delete"];
const NOT_HERE = ["Download and start"];

describe("Images: one list", () => {
  it("the registry's first, then imported, newest first in each; the kind on a badge; Download and start the one mark", async () => {
    await modelPage();
    expect(rows()).toEqual([
      ["V 01.10 (01-03-26) · HWID 0100 · Registry", "premade", "download", NOT_HERE],
      ["V 01.00 (01-01-26) · HWID 0100 · Registry", "premade", "here", HERE],
      ["V 04.00 · HWID 0100 · Imported", "imported", null, OWN],
      ["V 03.00 · HWID 0100 · Imported", "imported", null, OWN],
    ]);
    const fresh = row("V 01.10");
    expect(fresh.querySelector("[data-kind-badge]")).toHaveTextContent("Registry");
    // the button says it downloads; the line, what comes down
    expect(fresh.querySelector("[data-not-here]")).toHaveTextContent("· 6.1 MB to download");
    expect(fresh.querySelector("button[data-start-new]")).toHaveAttribute("data-download");
    expect(row("V 01.00").querySelector("button[data-start-new]")).not.toHaveAttribute("data-download");
    expect(fresh).toHaveTextContent("HWID 0100 · 16.8 MB");
    // an image here has no word of its own for it, and no line of who made what of it
    const here = row("V 01.00");
    expect(here.querySelector("[data-not-here]")).toBeNull();
    expect(here).not.toHaveTextContent(/instance|In use/);
    expect(row("V 04.00").querySelector("[data-kind-badge]")).toHaveTextContent("Imported");
    // the icon buttons' words in their tooltips' words, a pre-built one removed, an imported one deleted
    expect(within(here).getByRole("button", { name: /^Export flash image V 01\.00/ })).toBeInTheDocument();
    expect(within(row("V 04.00")).getByRole("button", { name: /^Delete V 04\.00/ })).toBeInTheDocument();
  });

  it("lists an image built from firmware after the registry's, before the imported", async () => {
    const { h } = await modelPage();
    const built = h.store.getState().library?.images.find((i) => i.key === "images/crash.nor");
    if (!built) throw new Error("no image");
    h.store.setState({
      library: {
        ...(h.store.getState().library ?? {
          phones: [],
          images: [],
          options: [],
          defaults: built as never,
          busy: false,
        }),
        images: (h.store.getState().library?.images ?? []).map((i) =>
          i.key === built.key ? { ...i, source: "built" as const } : i,
        ),
      } as never,
    });
    await waitFor(() => {
      expect(rows().map((r) => r[1])).toEqual(["premade", "premade", "built", "imported"]);
    });
    expect(row("V 04.00").querySelector("[data-kind-badge]")).toHaveTextContent("Built from firmware");
    expect(row("V 04.00")).toHaveAttribute("aria-label", "V 04.00 · HWID 0100 · Built from firmware");
  });

  it("says so where there is no image at all, and where to make one", async () => {
    const core = createMockCore({ tickMs: 20, noFiles: true, ready: "none" });
    const ready = core.ready.bind(core);
    core.ready = async () => {
      const r = await ready();
      return { ...r, capabilities: r.capabilities.filter((c) => c !== "premade") };
    };
    await modelPage({}, core);
    const part = screen.getByRole("tabpanel");
    expect(await within(part).findByText("No registry.")).toBeVisible();
    expect(part.querySelector('[data-empty="images"]')).toHaveTextContent(/^No flash images yet\. Import one below\.$/);
  });
});

describe("Start on an image of the registry not here", () => {
  it("gets it first, in its row, then the new phone's dialog; its Start makes and starts a phone of it", async () => {
    const { h, user } = await modelPage({ noFiles: true });
    const fetch = vi.spyOn(h.core, "fetchImage");
    await user.click(
      within(row("V 01.10")).getByRole("button", { name: /^Download and start a new phone instance from V 01\.10/ }),
    );
    expect(fetch).toHaveBeenCalledWith("ab12-0110-r3-m4", false);
    const dialog = await screen.findByRole("dialog", { name: "New phone instance" }, { timeout: 5000 });
    expect(h.store.getState().phone).toBeNull();
    await user.click(within(dialog).getByRole("button", { name: "Start" }));
    await running(h);
    const key = h.store.getState().images.transfers["ab12-0110-r3-m4"];
    expect(key).toMatchObject({ kind: "done" });
    const made = h.store.getState().library?.phones.find((p) => p.key === h.store.getState().phone?.key);
    expect(made?.image).toBe("dies/ab12-0110/r3/final.nor");
  });

  it("gets it first, then opens the new phone's dialog of it; given up, the image is here", async () => {
    const { h, user } = await modelPage({ noFiles: true });
    await user.click(
      within(row("V 01.10")).getByRole("button", { name: /^Download and start a new phone instance from V 01\.10/ }),
    );
    const dialog = await screen.findByRole("dialog", { name: "New phone instance" }, { timeout: 5000 });
    expect(dialog.querySelector("[data-made-from]")).toHaveTextContent(/^V 01\.10 · /);
    expect(h.store.getState().phone).toBeNull();
    // here now: the cloud's mark gone, the icon buttons there
    await user.keyboard("{Escape}");
    await waitFor(() => {
      expect(rows()[0]).toEqual(["V 01.10 (01-03-26) · HWID 0100 · Registry", "premade", "here", HERE]);
    });
    expect(row("V 01.10").querySelector("[data-not-here]")).toBeNull();
  });

  it("shows its share in the Start button and along the row; Cancel puts the row back as it was", async () => {
    const { h, user } = await modelPage({ noFiles: true, fetch: "slow" });
    await user.click(
      within(row("V 01.10")).getByRole("button", { name: /^Download and start a new phone instance from V 01\.10/ }),
    );
    await waitFor(() => {
      expect(row("V 01.10").querySelector('[role="progressbar"]')).not.toBeNull();
    });
    const r = row("V 01.10");
    const start = r.querySelector<HTMLButtonElement>("button[data-start-new]");
    expect(start?.textContent.trim()).toMatch(/^\d+ %$/);
    expect(start).toHaveAccessibleName(/^Downloading… \d+ %$/);
    expect(r.querySelectorAll("button[data-start-new]")).toHaveLength(1);
    expect(within(r).getByText(/^Downloading… \d+ %$/)).toHaveAttribute("aria-live", "polite");
    // the others are free meanwhile
    expect(row("V 01.00").querySelector("button[data-start-new]")).toBeEnabled();
    await user.click(within(r).getByRole("button", { name: "Cancel" }));
    await waitFor(() => {
      expect(row("V 01.10").querySelector('[role="progressbar"]')).toBeNull();
    });
    expect(rows()[0]).toEqual(["V 01.10 (01-03-26) · HWID 0100 · Registry", "premade", "download", NOT_HERE]);
    expect(row("V 01.10").querySelector("[data-failed]")).toBeNull();
    expect(h.store.getState().phone).toBeNull();
  });

  it("says a failure in one line in its row, and gives the Start button back", async () => {
    const { h, user } = await modelPage({ noFiles: true, fetch: "fail" });
    await user.click(
      within(row("V 01.10")).getByRole("button", { name: /^Download and start a new phone instance from V 01\.10/ }),
    );
    await waitFor(() => {
      expect(row("V 01.10").querySelector("[data-failed]")).toHaveTextContent(
        "Couldn't download: the server answered 503",
      );
    });
    // it may name an address, which breaks where the card ends
    expect(row("V 01.10").querySelector("[data-failed]")).toHaveClass("wrap-anywhere");
    expect(row("V 01.10").querySelector("button[data-start-new]")).toBeEnabled();
    expect(row("V 01.10").querySelector("button[data-start-new]")).toHaveAccessibleName(
      /^Download and start a new phone instance from V 01\.10/,
    );
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(h.store.getState().phone).toBeNull();
  });
});

describe("an image here: Export flash image, Remove and Delete", () => {
  it("exports the image's file, named after its model and firmware", async () => {
    const { h, user } = await modelPage();
    await user.click(within(row("V 01.00")).getByRole("button", { name: /^Export flash image V 01\.00/ }));
    await waitFor(() => {
      expect(h.deps.saved.map((d) => d.name)).toEqual(["AB-12 V 01.00.nor"]);
    });
  });

  it("removes an image of the registry after asking — it can be downloaded again — and its row is to download again", async () => {
    const { h, user } = await modelPage({ noFiles: true });
    await user.click(within(row("V 01.00")).getByRole("button", { name: /^Remove V 01\.00/ }));
    const ask = await screen.findByRole("alertdialog", {
      name: "Remove the flash image V\u00a001.00 from this browser?",
    });
    expect(ask).toHaveTextContent("Download it again any time.");
    expect(
      within(ask)
        .getAllByRole("button")
        .map((b) => b.textContent),
    ).toEqual(["Cancel", "Remove"]);
    await user.click(within(ask).getByRole("button", { name: "Remove" }));
    await waitFor(() => {
      expect(screen.queryByRole("alertdialog")).toBeNull();
    });
    expect(h.store.getState().library?.images.some((i) => i.key === "dies/ab12-0100/r3/final.nor")).toBe(false);
    expect(rows()[1]).toEqual(["V 01.00 (01-01-26) · HWID 0100 · Registry", "premade", "download", NOT_HERE]);
    // said in a toast: the one the page asked for, as sonner keeps it — not the page at a moment (the toast stands 4 s,
    // and the wait for the dialog to close can take that on a loaded host)
    expect(toastSaid("Demo Phone (AB-12) V 01.00 removed from this browser")?.type).toBe("success");
  });

  it("gives the keyboard back to the row's Remove when its question is given up, by Cancel or by Escape", async () => {
    const { user } = await modelPage();
    const remove = within(row("V 01.00")).getByRole("button", { name: /^Remove V 01\.00/ });
    // the keyboard on Remove, Enter: the question; Cancel
    remove.focus();
    await user.keyboard("{Enter}");
    const ask = await screen.findByRole("alertdialog");
    await user.click(within(ask).getByRole("button", { name: "Cancel" }));
    await waitFor(() => {
      expect(screen.queryByRole("alertdialog")).toBeNull();
    });
    expect(remove).toHaveFocus();
    // again, given up by Escape
    await user.keyboard("{Enter}");
    await screen.findByRole("alertdialog");
    await user.keyboard("{Escape}");
    await waitFor(() => {
      expect(screen.queryByRole("alertdialog")).toBeNull();
    });
    expect(remove).toHaveFocus();
  });

  it("keeps a removal's question open, busy, until the core answers; nothing given up meanwhile", async () => {
    const core = createMockCore({ tickMs: 20, noFiles: true });
    const remove = core.remove.bind(core);
    core.remove = (key) => {
      setTimeout(() => {
        remove(key);
      }, 500);
    };
    const { user } = await modelPage({}, core);
    await user.click(within(row("V 01.00")).getByRole("button", { name: /^Remove V 01\.00/ }));
    const ask = await screen.findByRole("alertdialog");
    await user.click(within(ask).getByRole("button", { name: "Remove" }));
    const busy = within(ask).getByRole("button", { name: "Removing…" });
    expect(busy).toHaveAttribute("aria-busy", "true");
    expect(within(ask).getByRole("button", { name: "Cancel" })).toBeDisabled();
    await user.keyboard("{Escape}");
    expect(screen.getByRole("alertdialog")).toBe(ask);
    await waitFor(
      () => {
        expect(screen.queryByRole("alertdialog")).toBeNull();
      },
      { timeout: 5000 },
    );
    expect(rows()[1]?.[2]).toBe("download");
  });

  it("says why a flash image was not removed, in the core's words, and keeps its row as it was", async () => {
    const { h, user } = await modelPage({ noFiles: true, fail: "remove" });
    await user.click(within(row("V 01.00")).getByRole("button", { name: /^Remove V 01\.00/ }));
    await user.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: "Remove" }));
    await waitFor(() => {
      expect(screen.queryByRole("alertdialog")).toBeNull();
    });
    expect(h.store.getState().message).toEqual({
      text: "The flash image was not deleted: dies/ab12-0100/r3: in use (a file of it is open)",
      error: true,
    });
    expect(rows()[1]).toEqual(["V 01.00 (01-01-26) · HWID 0100 · Registry", "premade", "here", HERE]);
  });

  it("deletes an imported image after asking — its file is needed to add it again — its row gone, said", async () => {
    const { user } = await modelPage();
    await user.click(within(row("V 03.00")).getByRole("button", { name: /^Delete V 03\.00/ }));
    const ask = await screen.findByRole("alertdialog", { name: "Delete the flash image V\u00a003.00?" });
    expect(ask).toHaveTextContent("You'll need its file to add it again.");
    await user.click(within(ask).getByRole("button", { name: "Delete" }));
    await waitFor(() => {
      expect(screen.queryByRole("alertdialog")).toBeNull();
    });
    expect(rows().map((r) => r[0])).not.toContain("V 03.00 · HWID 0100 · Imported");
    expect(
      await screen.findByText(wordsAre("Demo Phone (AB-12) V 03.00 is deleted from this browser")),
    ).toBeInTheDocument();
  });
});

describe("Update and Replace", () => {
  it("an older copy here, a newer offered: Start uses the copy here; Update gets the newer over it", async () => {
    const { h, user } = await modelPage({ ready: "older", noFiles: true });
    const r = row("V 01.00");
    expect(r).toHaveAttribute("data-ready", "update");
    expect(r.querySelector("[data-update]")).toHaveTextContent("update available");
    const update = within(r).getByRole("button", { name: "Update V 01.00" });
    expect(update).toHaveAttribute(
      "title",
      "Replaces it with the newer one; phone instances that ran keep their memory.",
    );
    const fetch = vi.spyOn(h.core, "fetchImage");
    await user.click(update);
    expect(fetch).toHaveBeenCalledWith("ab12-0100-r3-m4", true);
    await waitFor(
      () => {
        expect(row("V 01.00")).toHaveAttribute("data-ready", "here");
      },
      { timeout: 5000 },
    );
  });

  it("the person's own image where a download would go: Start asks before it replaces it, then the dialog starts it", async () => {
    const { h, user } = await modelPage({ ready: "own", noFiles: true });
    expect(rows().map((r) => [r[1], r[2]])).toEqual([
      ["premade", "download"],
      ["premade", "replace"],
      ["imported", null],
    ]);
    const fetch = vi.spyOn(h.core, "fetchImage");
    const start = () =>
      user.click(
        within(row("V 01.00 (01-01-26)")).getByRole("button", {
          name: /^Download and start a new phone instance from V 01\.00/,
        }),
      );
    await start();
    const ask = await screen.findByRole("alertdialog", {
      name: "Replace your flash image of Demo Phone (AB-12) V\u00a001.00?",
    });
    expect(ask).toHaveTextContent("This can't be undone");
    await user.click(within(ask).getByRole("button", { name: "Cancel" }));
    expect(fetch).not.toHaveBeenCalled();
    await start();
    await user.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: "Replace it" }));
    expect(fetch).toHaveBeenCalledWith("ab12-0100-r3-m4", true);
    const dialog = await screen.findByRole("dialog", { name: "New phone instance" }, { timeout: 5000 });
    await user.click(within(dialog).getByRole("button", { name: "Start" }));
    await running(h);
  });
});

describe("Upload image", () => {
  it("is one dashed row and a line; what comes in is listed as Imported, lit a moment", async () => {
    const { h, user } = await modelPage();
    const part = screen.getByRole("tabpanel");
    const upload = part.querySelector<HTMLElement>("[data-upload]");
    if (!upload) throw new Error("no uploader");
    expect(upload.querySelector("[data-drop-zone]")).toHaveTextContent("Drop a flash image here, or");
    expect(upload).toHaveTextContent("The phone's whole flash memory, in one file.");
    expect(upload).not.toHaveTextContent("New from firmware files");
    await user.click(within(upload).getByRole("button", { name: "Choose a file…" }));
    expect(h.deps.picked).toEqual(["images"]);
    // a file taken in: in the list, Imported, lit
    h.store.getState().importFiles([{ file: new File(["x"], "mine.nor"), path: "mine.nor" }], "images");
    await waitFor(() => {
      expect(document.querySelector('li[data-key="images/mine.nor"]')).toHaveAttribute("data-highlight");
    });
    expect(document.querySelector('li[data-key="images/mine.nor"]')).toHaveAttribute("data-kind", "imported");
  });

  it("shows a ring in its icon's place while files are read, its button as it is", async () => {
    const { h } = await modelPage();
    const zone = document.querySelector<HTMLElement>("[data-drop-zone]");
    if (!zone) throw new Error("no uploader");
    const button = within(zone).getByRole("button", { name: "Choose a file…" });
    const drawn = () => [zone.querySelectorAll("svg").length, zone.querySelectorAll("svg.animate-spin").length];
    act(() => {
      h.store.setState({ scanning: false });
    });
    expect(drawn()).toEqual([1, 0]);
    act(() => {
      h.store.setState({ scanning: true });
    });
    expect(drawn()).toEqual([1, 1]);
    expect(button).toHaveAttribute("aria-busy", "true");
    expect(button.querySelector("svg")).toBeNull();
  });

  it("says the next import where the last one's words were, never two of them", async () => {
    const { h } = await modelPage();
    h.store.getState().importFiles([{ file: new File(["x"], "mine.nor"), path: "mine.nor" }], "images");
    await screen.findByText("1 flash image imported");
    h.store.getState().importFiles([{ file: new File(["x"], "notes.txt"), path: "notes.txt" }], "images");
    // the imports' toasts: one, the second's words in it
    const said = () =>
      [...document.querySelectorAll("[data-sonner-toast]")]
        .map((t) => t.textContent)
        .filter((t) => t.includes("imported"));
    await waitFor(() => {
      expect(said().some((t) => t.includes("notes.txt not imported"))).toBe(true);
    });
    // as soon as the second's words show, the first's are gone (not left to time out beside them)
    expect(said()).toEqual([expect.stringContaining("notes.txt not imported")]);
    expect(screen.queryByText("1 flash image imported")).toBeNull();
  });
});

describe("an image an import on Home brought", () => {
  it("is lit on its model's page, as one imported there is", async () => {
    const h = await started({ tickMs: 20 });
    renderIn(h, <App />);
    h.store.getState().importFiles([{ file: new File(["x"], "mine.nor"), path: "mine.nor" }], "images");
    await waitFor(() => {
      expect(h.store.getState().lastImport?.added).toContain("images/mine.nor");
    });
    h.store.getState().openModel("AB-12");
    await waitFor(() => {
      expect(document.querySelector('li[data-key="images/mine.nor"]')).toHaveAttribute("data-highlight");
    });
    // another model's page is not its: Home's import is not carried there
    h.store.getState().goHome();
    expect(h.store.getState().lastImport).toBeNull();
  });
});

describe("a model's card", () => {
  it("counts a model's firmware in the registry, not the registry's images of it", async () => {
    const h = await started({ tickMs: 20 });
    renderIn(h, <App />);
    const card = await screen.findByRole("button", { name: "Demo Phone (AB-12)" });
    await waitFor(() => {
      expect(card).toHaveTextContent("2 from the registry");
    });
    expect(h.store.getState().images.catalog?.groups[0]?.rows).toHaveLength(4);
  });
});
