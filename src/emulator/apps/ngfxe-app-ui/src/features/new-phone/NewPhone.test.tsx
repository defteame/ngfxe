// SPDX-License-Identifier: MPL-2.0
// A model's page and a new phone of it, on the demo core: opened from Home's *Start new*, two tabs (*New from flash
// image*, the default, and *New from firmware files*), the choice kept per model and only the chosen part shown. No
// saved phones here: Home lists them. *Start* opens the new phone's dialog.

import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import { App } from "../../app/App";
import { createMockCore } from "../../core/mock";
import type { Core } from "../../core/types";
import { dropWords } from "../../store/content";
import { renderIn, running, runningStore, started, wordsAre } from "../../test/harness";
import { modelPage as openModelPage } from "../../test/app";

type User = ReturnType<typeof userEvent.setup>;

/** Home, then the model's page `name` from *Start new*. */
const modelPage = (name?: string, core?: Core) => openModelPage(name, { core });

const IMAGE = "New from flash image";
const PACKAGE = "New from firmware files";

/** The chooser's option `name` chosen; its part (the tab panel shown). */
async function view(user: User, name: string | RegExp): Promise<HTMLElement> {
  await user.click(screen.getByRole("tab", { name }));
  return screen.getByRole("tabpanel");
}

/** A core whose host lacks a capability. */
function without(capability: string): Core {
  const core = createMockCore({ tickMs: 20 });
  const ready = core.ready.bind(core);
  core.ready = async () => {
    const r = await ready();
    return { ...r, capabilities: r.capabilities.filter((c) => c !== capability) };
  };
  return core;
}

describe("a model's page", () => {
  it("offers two tabs, New from flash image the default, and makes a phone of an image downloaded from the registry first", async () => {
    const { h, user } = await modelPage();
    // the revisions it runs, each kept whole on a narrow window
    const revisions = screen.getByText(wordsAre("HWID 0100, HWID 0200"));
    expect([...revisions.querySelectorAll("[data-designator]")].map((r) => r.textContent)).toEqual([
      "HWID 0100",
      "HWID 0200",
    ]);
    expect(screen.queryByText(/not yet: HWID 0300/)).toBeNull();
    // the tabs: two, both in sight, New from image chosen — no saved instances here
    const chooser = screen.getByRole("tablist", { name: "What to do with the Demo Phone" });
    expect(
      within(chooser)
        .getAllByRole("tab")
        .map((t) => t.getAttribute("aria-label")),
    ).toEqual([IMAGE, PACKAGE]);
    expect(within(chooser).getByRole("tab", { name: IMAGE })).toHaveAttribute("aria-selected", "true");
    // only its part: Images, then Upload image
    const part = screen.getByRole("tabpanel");
    expect(screen.getAllByRole("tabpanel")).toHaveLength(1);
    expect(
      within(part)
        .getAllByRole("heading", { level: 3 })
        .map((x) => x.textContent),
    ).toEqual(["Flash images", "Import flash image"]);
    expect(within(part).queryByText(/Drop the firmware files here/)).toBeNull();
    expect(screen.queryByRole("list", { name: /Saved instances/ })).toBeNull();
    // one row a firmware: the demo's service offers each as two machine behaviours made it
    const images = await within(part).findByRole("list", { name: "Flash images of the Demo Phone" });
    expect(
      within(images)
        .getAllByRole("listitem")
        .map((r) => [r.getAttribute("data-kind"), r.getAttribute("data-ready")]),
    ).toEqual([
      ["premade", "download"],
      ["premade", "here"],
      ["imported", null],
      ["imported", null],
    ]);
    expect(h.store.getState().images.catalog?.groups[0]?.rows).toHaveLength(4);
    // Start on V 01.10, not here: got first, then the new phone's dialog
    const row = within(images).getByRole("listitem", { name: /^V 01\.10/ });
    await user.click(
      within(row).getByRole("button", { name: /^Download and start a new phone instance from V 01\.10/ }),
    );
    const dialog = await screen.findByRole("dialog", { name: "New phone instance" }, { timeout: 5000 });
    expect(dialog.querySelector("[data-made-from]")).toHaveTextContent(/^V 01\.10 · HWID 0100 · /);
    expect(dialog.querySelectorAll("[data-config-section]:not([data-open])")).toHaveLength(6);
    const name = within(dialog).getByLabelText("Name");
    expect(name).toHaveValue("Demo Phone V 01.10");
    await user.clear(name);
    await user.type(name, "Travel phone");
    await user.click(within(dialog).getByRole("button", { name: "Start" }));
    await running(h);
    expect(h.store.getState().phone?.key).toBe("phone:travel-phone");
    expect(h.store.getState().phone?.options.board).toBe("ab12-0100");
    expect(screen.getByRole("heading", { level: 1, name: /Travel phone/ })).toBeInTheDocument();
    // stopped: Home (whichever page it was started from), its Saved listing the instance
    act(() => {
      h.store.getState().stop(true);
    });
    const home = await screen.findByRole("list", { name: "Phone instances" });
    expect(within(home).getByRole("listitem", { name: "Travel phone" })).toBeInTheDocument();
    expect(screen.getByRole("list", { name: "Start new" })).toBeInTheDocument();
    expect(h.store.getState().route).toBe("home");
    // the model's page a click away, as it was: its image here now
    await user.click(screen.getByRole("button", { name: "Demo Phone (AB-12)" }));
    const again = await screen.findByRole("list", { name: "Flash images of the Demo Phone" });
    expect(within(again).getByRole("listitem", { name: /^V 01\.10/ })).toHaveAttribute("data-ready", "here");
    expect(screen.getByRole("tab", { name: IMAGE })).toHaveAttribute("aria-selected", "true");
  });

  it("shows each tab's own empty state, never hides one, and Home comes back", async () => {
    const h = await started({ tickMs: 20 });
    renderIn(h, <App />);
    await screen.findByRole("list", { name: "Phone instances" });
    const user = userEvent.setup();
    await user.click(await screen.findByRole("button", { name: "Photo Phone (CD-34)" }));
    await screen.findByRole("heading", { level: 2, name: "Photo Phone" });
    // no build of the Photo Phone: the tab still there, its part says so
    expect(screen.getAllByRole("tab").map((t) => [t.getAttribute("aria-label"), t.hasAttribute("disabled")])).toEqual([
      [IMAGE, false],
      [PACKAGE, false],
    ]);
    expect(await view(user, PACKAGE)).toHaveTextContent(
      "ngfxe can't build the Photo Phone's firmware yet. Use New from flash image instead.",
    );
    await user.click(screen.getByRole("button", { name: "All phones" }));
    expect(await screen.findByRole("list", { name: "Start new" })).toBeInTheDocument();
  });

  it("builds a flash image from the person's own package: the zone first, the cards once files are given", async () => {
    const { h, user } = await modelPage();
    const part = await view(user, PACKAGE);
    // the drop first, then what builds here in a line — no card before a file is given; the rest behind
    // What files can I use?
    expect(within(part).getByText("Drop the firmware files here, or")).toBeInTheDocument();
    await user.click(within(part).getByText("What files can I use?"));
    const supported = within(part).getByRole("list", { name: "Firmware ngfxe builds" });
    const line = within(supported).getByRole("listitem", { name: "V 01.00" });
    // the package's usual name as an example; no line under the versions, and no tooltip of the package's format
    expect(line).toHaveTextContent("V 01.00 — for example ab12_100.exe · runs on HWID 0100, HWID 0200");
    expect(part).not.toHaveTextContent("A package is known by what is in it, not by its name");
    expect(line.querySelector("[title]")).toBeNull();
    expect(within(part).queryByRole("button", { name: /Build V 01.00/ })).toBeNull();

    const input = document.getElementById("ngfxe_firmware") as HTMLInputElement;
    // the page picker takes any file (a drop does): one not of a package said so; one of the two files: the card
    // names the other
    await userEvent
      .setup({ applyAccept: false })
      .upload(input, [new File(["x"], "ab12_100.exe"), new File(["y"], "notes.txt")]);
    const yours = await screen.findByRole("list", { name: "Your files" });
    expect(within(yours).getAllByRole("listitem")).toHaveLength(2);
    expect(yours).toHaveTextContent("not a file of a firmware ngfxe builds");
    const build = await within(part).findByRole("listitem", { name: "V 01.00 from your files" });
    // the installer names its version: no card for the other version of the model
    expect(within(part).queryByRole("listitem", { name: "V 01.10 from your files" })).toBeNull();
    expect(build).toHaveTextContent("ab12_100.exe — installer");
    // no tooltip of a file's format on its name
    expect(within(build).queryByTitle(/Phoenix product file/)).toBeNull();
    // the product file's row says it is needed and where it comes from, and has Add a product file…; nothing else
    // asks: no Build greyed, no note, nothing to add on the installer's row
    const product = within(build).getByRole("listitem", { name: "ab12.pm" });
    expect(product).toHaveAttribute("data-file-state", "needed");
    expect(product).toHaveTextContent("Needed to build: saved from a phone by service software.");
    expect(within(product).getByRole("button", { name: "Add a product file: ab12.pm" })).toHaveTextContent(
      "Add a product file…",
    );
    const installer = within(build).getByRole("listitem", { name: "ab12_100.exe" });
    expect(installer).toHaveAttribute("data-file-state", "added");
    expect(within(installer).queryByRole("button")).toBeNull();
    expect(within(build).queryByRole("button", { name: /Build V 01.00/ })).toBeNull();
    expect(within(build).queryByRole("note")).toBeNull();
    expect(build).not.toHaveTextContent(/Missing|optional|Add this file/i);
    // its picker shows product files; the zone's, a package's files again
    await user.click(within(product).getByRole("button", { name: "Add a product file: ab12.pm" }));
    expect(input.accept).toBe(".pm");
    await user.click(within(part).getByRole("button", { name: "Choose files…" }));
    // every file: a package's flash files go by no one name
    expect(input.accept).toBe("");
    await user.click(within(yours).getByRole("button", { name: "Remove notes.txt" }));
    expect(within(yours).getAllByRole("listitem")).toHaveLength(1);
    await userEvent.setup({ applyAccept: false }).upload(input, [new File(["z"], "ab12.pm")]);
    // with it, the build writes the pre-built V 01.00's image, here already: Rebuild…
    await waitFor(() => {
      expect(within(build).getByRole("button", { name: "Rebuild…" })).toBeEnabled();
    });
    expect(within(build).queryByRole("note")).toBeNull();
    expect(within(build).getByRole("listitem", { name: "ab12.pm" })).toHaveTextContent(
      "Your product file: the phone starts from it.",
    );
    expect(within(build).queryByRole("button", { name: /Add/ })).toBeNull();
    // the product file serves both versions; the installer given still names the one shown
    expect(within(part).queryByRole("listitem", { name: "V 01.10 from your files" })).toBeNull();

    // the pre-built V 01.00 is here already, the image this build writes: Start before it, and Rebuild…, asked first
    const row = build.querySelector<HTMLElement>("[data-build-actions]");
    if (!row) throw new Error("no actions");
    expect(
      within(row)
        .getAllByRole("button")
        .map((b) => b.textContent.trim()),
    ).toEqual(["Start", "Rebuild…"]);
    await user.click(within(build).getByRole("button", { name: "Rebuild…" }));
    const ask = await screen.findByRole("alertdialog", { name: "Rebuild the flash image V 01.00?" });
    expect(ask).toHaveTextContent("Rebuilding replaces the one here; phone instances keep their memory.");
    await user.click(within(ask).getByRole("button", { name: "Rebuild and replace" }));
    expect(await within(build).findByRole("progressbar", { name: "The build" })).toBeInTheDocument();
    expect(
      await within(build).findByText("Built: identical to the tested image.", {}, { timeout: 3000 }),
    ).toBeInTheDocument();
    expect(build).toHaveTextContent("Its permanent memory is your product file's.");
    // kept, as built: in New from image's list, not here
    await waitFor(() => {
      expect(h.store.getState().library?.images.some((i) => i.source === "built")).toBe(true);
    });
    expect(within(part).queryByRole("list", { name: /Images of/ })).toBeNull();
    // the build's end: the same one way a phone is made as a firmware image's row — Start, an outline one, first;
    // then Rebuild…, as quiet
    const end = build.querySelector<HTMLElement>("[data-build-actions]");
    if (!end) throw new Error("no actions at the build's end");
    const actions = within(end).getAllByRole("button");
    expect(actions.map((b) => b.textContent.trim())).toEqual(["Start", "Rebuild…"]);
    expect(actions.map((b) => b.getAttribute("data-variant"))).toEqual(["outline", "outline"]);
    await user.click(within(end).getByRole("button", { name: /^Start a new phone instance from/ }));
    const dialog = await screen.findByRole("dialog", { name: "New phone instance" });
    expect(dialog.querySelector("[data-made-from]")).toHaveTextContent(/^V 01\.00 · /);
    await user.click(within(dialog).getByRole("button", { name: "Start" }));
    await running(h);
    const made = h.store.getState().library?.phones.find((p) => p.key === h.store.getState().phone?.key);
    expect(made?.image).toMatch(/^dies\//);
  });

  it("shows the build when files are given while another option shows, and keeps each model's choice", async () => {
    const { h, user } = await modelPage();
    expect(screen.getByRole("tab", { name: IMAGE })).toHaveAttribute("aria-selected", "true");
    // a package's file given (a drop on the page goes here): the chooser turns to the firmware package
    await act(async () => {
      await h.store.getState().offerFiles([new File(["x"], "ab12_100.exe")]);
    });
    await waitFor(() => {
      expect(screen.getByRole("tab", { name: PACKAGE })).toHaveAttribute("aria-selected", "true");
    });
    expect(await screen.findByRole("listitem", { name: "V 01.00 from your files" })).toBeInTheDocument();
    // another model's page, then this one again: its choice kept for the session
    await user.click(screen.getByRole("button", { name: "All phones" }));
    await user.click(await screen.findByRole("button", { name: "Photo Phone (CD-34)" }));
    expect(await screen.findByRole("tab", { name: IMAGE })).toHaveAttribute("aria-selected", "true");
    await user.click(screen.getByRole("button", { name: "All phones" }));
    await user.click(await screen.findByRole("button", { name: "Demo Phone (AB-12)" }));
    expect(await screen.findByRole("tab", { name: PACKAGE })).toHaveAttribute("aria-selected", "true");
  });

  it("takes a package's file given on Home to its model's page, its build shown; says so of one no build takes", async () => {
    const h = await started({ tickMs: 20 });
    renderIn(h, <App />);
    await screen.findByRole("list", { name: "Start new" });
    // the drop overlay says where a package's files go, on Home and on a model's page alike
    expect(dropWords(h.store.getState(), "unknown").lines[0]).toBe("Firmware files (.exe, .pm): to the build");
    // a drop goes by what it holds: an installer given on Home (a page's drop, the desktop's window's) opens its
    // model's page, its build shown
    await act(async () => {
      await h.store.getState().offerFiles([new File(["x"], "ab12_100.exe")]);
    });
    await screen.findByRole("heading", { level: 2, name: "Demo Phone" });
    expect(screen.getByRole("tab", { name: PACKAGE })).toHaveAttribute("aria-selected", "true");
    expect(await screen.findByRole("listitem", { name: "V 01.00 from your files" })).toBeInTheDocument();
    // (no "or a zip of them": a .zip is an exported instance too, which goes by its route — on the desktop to the
    // saved instances —, and the overlay promises nothing a drop does not do)
    expect(dropWords(h.store.getState(), "unknown").lines[0]).toBe("Firmware files (.exe, .pm): to the build");
    // a file no build takes, given on Home: said, and Home stays
    await userEvent.setup().click(screen.getByRole("button", { name: "All phones" }));
    await screen.findByRole("list", { name: "Start new" });
    await act(async () => {
      await h.store.getState().offerFiles([new File(["y"], "setup.exe")]);
    });
    expect(h.store.getState().route).toBe("home");
    expect(h.store.getState().message?.text).toBe("setup.exe: not buildable firmware");
  });

  it("leaves a running phone be for a package's files, saying where to build it, or them", async () => {
    const h = await runningStore();
    // the models known, as Home asks for them
    await h.store.getState().loadSupport();
    await act(async () => {
      await h.store.getState().offerFiles([new File(["x"], "ab12_100.exe")]);
    });
    expect(h.store.getState().route).not.toBe("model");
    expect(h.store.getState().message?.text).toBe("ab12_100.exe: build it on the Demo Phone's page");
    await act(async () => {
      await h.store.getState().offerFiles([new File(["x"], "ab12_100.exe"), new File(["y"], "ab12.pm")]);
    });
    expect(h.store.getState().message?.text).toBe("ab12_100.exe, ab12.pm: build them on the Demo Phone's page");
  });

  it("defaults to New from flash image where the registry has none, saying why, the uploader there", async () => {
    // no image service: New from image still the default, saying why there is none, Choose a file… there
    await modelPage("Demo Phone (AB-12)", without("premade"));
    expect(screen.getByRole("tab", { name: IMAGE })).toHaveAttribute("aria-selected", "true");
    const part = screen.getByRole("tabpanel");
    expect(part).toHaveTextContent("No registry.");
    expect(within(part).getByRole("button", { name: "Choose a file…" })).toBeInTheDocument();
  });

  it("says where the host builds nothing, and still lists what a build needs", async () => {
    const { user } = await modelPage("Demo Phone (AB-12)", without("build_images"));
    const part = await view(user, PACKAGE);
    expect(within(part).getByText("Building needs the desktop app or the web app.")).toBeInTheDocument();
    await user.click(within(part).getByText("What files can I use?"));
    expect(within(part).getByRole("listitem", { name: "V 01.00" })).toHaveTextContent("ab12_100.exe");
    expect(within(part).getByRole("list", { name: "Accepted files" })).toHaveTextContent("product file (.pm)");
    expect(screen.queryByText("Drop the firmware files here, or")).toBeNull();
    expect(screen.queryByRole("button", { name: /Build V 01.00/ })).toBeNull();
  });
});
