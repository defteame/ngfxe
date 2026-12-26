// SPDX-License-Identifier: MPL-2.0
// Home on the demo core: the models, the phone cards and their menus, the Configure sheet, the files no phone runs, the
// pickers, the snapshots, the question about a phone another ngfxe kept, the palette, and the switch to the running
// phone.

import type { EnvFile } from "@ngfxe/core";
import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { RUNS_IN_BROWSER } from "../../model/privacy/notice";
import { describe, expect, it, vi } from "vitest";

import { App } from "../../app/App";
import { createMockCore, type MockOptions } from "../../core/mock";
import type { Core } from "../../core/types";
import { LLE_NETWORK } from "../../model/options/dsp";
import {
  CONTENT,
  CONTENT_WORDS,
  INTERNET,
  INTERNET_SETTINGS_NOTE,
  NEEDS_NETWORK,
  NETWORK,
  NETWORK_NOTE,
  POC,
  RELAY,
  RELAY_LIMITS,
  RELAY_LIMITS_GATEWAY,
  RELAY_NOTE,
  THROUGH_COMPUTER,
  THROUGH_GATEWAY,
} from "../../model/options/internet";
import { resolveFlags, setPage } from "../../core/flags";
import { OFFER_WORDS } from "../../model/pwa/offer";
import { installStore } from "../../store/install";
import { itemOf } from "../../store/phones";
import { renderIn, running, started } from "../../test/harness";

type User = ReturnType<typeof userEvent.setup>;

/** What *Reset to factory state…* says is lost, before what stays. */
const RESET_LOSES =
  "This erases the phone's memory and puts in a new SIM card. Contacts, messages and settings are lost.";

/** What Start asks about a phone another ngfxe kept, with what a reset loses. */
const KEPT_ASKS =
  "It may not run as before. Keep it, or reset it? A reset erases the phone's memory and puts in a new SIM card: " +
  "contacts, messages and settings are lost.";

/** Home, its saved instances listed. */
async function home(opts: MockOptions = { tickMs: 20 }, core?: Core) {
  const h = await started(opts, core ?? createMockCore(opts));
  renderIn(h, <App />);
  await screen.findByRole("list", { name: "Phone instances" });
  return h;
}

/** A model's page, from Home's gallery. */
async function model(user: User, name: string) {
  await user.click(await screen.findByRole("button", { name }));
  return screen.findByRole("heading", { level: 2, name: name.replace(/ \(.*\)$/, "") });
}

/** A card's menu item chosen. */
async function menu(user: User, phone: string, item: RegExp | string) {
  await user.click(screen.getByRole("button", { name: `Actions for ${phone}` }));
  await user.click(await screen.findByRole("menuitem", { name: item }));
}

/** A phone's Configure sheet. */
async function configure(user: User, phone: string) {
  await menu(user, phone, /Configure/);
  return screen.findByRole("dialog", { name: `Configure ${phone}` });
}

/** A core whose host has other capabilities than the demo's. */
function hostWith(capabilities: (caps: readonly string[]) => string[]): Core {
  const core = createMockCore({ tickMs: 20 });
  const ready = core.ready.bind(core);
  core.ready = async () => {
    const r = await ready();
    return { ...r, capabilities: capabilities(r.capabilities) as typeof r.capabilities, unavailable: [] };
  };
  return core;
}

describe("Home", () => {
  it("keeps the keyboard's focus ring in view in its scrolling area, a model's page and the skin library likewise", async () => {
    // the kit's mark on each page's scrolling area (`@ngfxe/ui-kit/focus-room`): a control the keyboard focuses at its
    // edge is scrolled clear of it, its ring whole (the browser rows measure it)
    await home();
    const user = userEvent.setup();
    const marked = () => document.querySelector("main")?.hasAttribute("data-focus-room");
    expect(marked()).toBe(true);
    await model(user, "Demo Phone (AB-12)");
    expect(marked()).toBe(true);
    await user.click(screen.getByRole("button", { name: "Home" }));
    await user.click(await screen.findByRole("button", { name: "Skin editor" }));
    await screen.findByRole("heading", { level: 2, name: "Skin editor" });
    expect(marked()).toBe(true);
  });

  it("offers what the core's host can do: the web's pickers and Export", async () => {
    await home();
    const user = userEvent.setup();
    expect(screen.getByRole("button", { name: "Import phone instance…" })).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Actions for Everyday phone" }));
    expect(await screen.findByRole("menuitem", { name: "Export phone instance…" })).toBeInTheDocument();
    await user.keyboard("{Escape}");
    await model(user, "Demo Phone (AB-12)");
    expect(await screen.findByRole("button", { name: "Choose a file…" })).toBeInTheDocument();
  });

  it("shows no picker nor Export when the host says it takes none", async () => {
    await home(
      { tickMs: 20 },
      hostWith(() => ["host_audio", "host_files"]),
    );
    const user = userEvent.setup();
    expect(screen.queryByRole("button", { name: "Import phone instance…" })).toBeNull();
    expect(screen.getByRole("button", { name: "Start Everyday phone" })).toBeEnabled();
    await user.click(screen.getByRole("button", { name: "Actions for Everyday phone" }));
    expect(await screen.findByRole("menuitem", { name: "Open folder" })).toBeInTheDocument();
    expect(screen.queryByRole("menuitem", { name: "Export phone instance…" })).toBeNull();
    await user.keyboard("{Escape}");
    // the skin packages' pickers too, the look's choice kept
    const sheet = await configure(user, "Everyday phone");
    expect(within(sheet).getByLabelText("Look")).toBeInTheDocument();
    expect(within(sheet).queryByRole("button", { name: /install skin/i })).toBeNull();
    await user.keyboard("{Escape}");
    await model(user, "Demo Phone (AB-12)");
    await screen.findByRole("list", { name: "Flash images of the Demo Phone" });
    expect(screen.queryByRole("button", { name: "Choose a file…" })).toBeNull();
  });

  it("shows the models under Start new, each with its chips, and the saved instances in rows, the last used first", async () => {
    const h = await started({ tickMs: 20 });
    renderIn(h, <App />);
    const gallery = await screen.findByRole("list", { name: "Start new" });
    await waitFor(() => {
      expect(
        within(gallery)
          .getAllByRole("button")
          .map((b) => b.getAttribute("aria-label")),
      ).toEqual(["Demo Phone (AB-12)", "Photo Phone (CD-34)"]);
    });
    // each card's one chip (where its firmware comes from), its phone instances in words in its sub line, and every fact
    // in its description
    const chips = (name: string) =>
      [...within(gallery).getByRole("button", { name }).querySelectorAll("[data-chip]")].map((c) => c.textContent);
    await waitFor(() => {
      expect(chips("Demo Phone (AB-12)")).toEqual(["2 from the registry"]);
    });
    expect(chips("Photo Phone (CD-34)")).toEqual(["1 from the registry"]);
    expect(within(gallery).getByRole("button", { name: "Demo Phone (AB-12)" })).toHaveTextContent(
      "AB-12 · 3 phone instances",
    );
    expect(within(gallery).getByRole("button", { name: "Photo Phone (CD-34)" })).toHaveAccessibleDescription(
      "1 from the registry · 1 phone instance",
    );
    // Saved: a row each, the last used first (rows, not cards)
    const saved = await screen.findByRole("list", { name: "Phone instances" });
    expect(
      within(saved)
        .getAllByRole("listitem")
        .map((r) => r.getAttribute("aria-label")),
    ).toEqual(["Demo phone", "Everyday phone", "Fails on purpose", "Two keys more"]);
    const row = within(saved).getByRole("listitem", { name: "Everyday phone" });
    expect(row).toHaveTextContent("Photo Phone (CD-34) · V 02.00 · HLE DSP");
    expect(row).toHaveTextContent("2 snapshots · used yesterday");
    expect(within(row).getByRole("button", { name: "Start Everyday phone" })).toBeEnabled();
    expect(within(row).getByRole("button", { name: "Actions for Everyday phone" })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /Show all saved/ })).toBeNull();
    // no file no phone can run: an import takes none in, judging each first
    expect(screen.queryByRole("list", { name: "Files no phone can run" })).toBeNull();
    // nothing said in the status line: what is kept is Settings › Storage…'s
    expect(screen.getByRole("status")).toHaveTextContent(/^$/);
    // no word of the old places
    expect(document.body.textContent).not.toMatch(/die cache|phone folder|kept phones|My phones/i);
  });

  it("lists a die cache's die no phone can run, said why, by its build, with Delete… and no word of what it holds", async () => {
    // what an import never takes in but a die cache read where it lies can hold (the desktop's, shared with the
    // command line's factory)
    const h = await started({ tickMs: 20, unrunnable: true });
    renderIn(h, <App />);
    const odd = await screen.findByRole("list", { name: "Files no phone can run" });
    const row = within(odd).getByRole("listitem", { name: "zz99-0100" });
    expect(row).toHaveTextContent("No phone can run it: no board takes this flash image");
    expect(row).not.toHaveTextContent("the main firmware only");
    // read where it lies, never imported: no source's badge
    expect(row.querySelector("[data-source]")).toBeNull();
    expect(row).not.toHaveTextContent("Imported");
    expect(within(row).getByRole("button", { name: "Delete zz99-0100" })).toBeInTheDocument();
    expect(within(row).queryByRole("button", { name: /^Start/ })).toBeNull();
  });

  it("keeps each model card's description inside its card, none of it outside Home's scroller", async () => {
    // a card's description (its chips in words, for a screen reader) is placed absolutely, 1 px, as the kit's sr-only
    // places it; with no positioned box between it and the page, one below the window would make the whole page scroll
    const h = await started({ tickMs: 20 });
    renderIn(h, <App />);
    const gallery = await screen.findByRole("list", { name: "Start new" });
    const cards = within(gallery).getAllByRole("button");
    expect(cards.length).toBeGreaterThan(0);
    const positioned = /(^|\s)(relative|absolute|fixed|sticky)(\s|$)/;
    for (const card of cards) {
      const description = card.querySelector(".sr-only");
      if (!description) throw new Error(`${card.getAttribute("aria-label") ?? "a card"}: no description`);
      let box = description.parentElement;
      while (box && !positioned.test(box.className)) box = box.parentElement;
      expect(box).toBe(card);
    }
  });

  it("keeps a model card's chevron still on hover, only its colour rising", async () => {
    const h = await started({ tickMs: 20 });
    renderIn(h, <App />);
    const gallery = await screen.findByRole("list", { name: "Start new" });
    const card = within(gallery).getAllByRole("button")[0];
    if (!card) throw new Error("no model card");
    const chevron = card.querySelector("svg.lucide-chevron-right");
    expect(chevron?.getAttribute("class")).not.toMatch(/translate/);
    expect(chevron?.getAttribute("class")).toContain("group-hover:text-foreground");
  });

  it("holds Start new's placeholders until the core's firmware table comes, whatever the library names first", async () => {
    // the table is held back while the library is listed: placeholders stand for the models seen last, as many and as
    // tall as their cards, so cards drawn before and after the table never push the saved phones down while the page
    // opens
    localStorage.setItem("ngfxe.home.models", "2");
    try {
      const core = createMockCore({ tickMs: 20 });
      const table = core.firmware.bind(core);
      let release: () => void = () => undefined;
      core.firmware = () =>
        new Promise((ok) => {
          release = () => {
            ok(table());
          };
        });
      const h = await started({ tickMs: 20 }, core);
      renderIn(h, <App />);
      await screen.findByRole("list", { name: "Phone instances" });
      const run = screen.getByRole("region", { name: "Start new" });
      expect(within(run).queryByRole("list")).toBeNull();
      expect(run.querySelector('[aria-busy="true"]')?.children).toHaveLength(2);
      release();
      const gallery = await within(run).findByRole("list", { name: "Start new" });
      expect(within(gallery).getAllByRole("listitem")).toHaveLength(2);
      expect(run.querySelector('[aria-busy="true"]')).toBeNull();
    } finally {
      localStorage.removeItem("ngfxe.home.models");
    }
  });

  it("meets a first visit with the privacy notice, Start new and Saved, no tagline, and says none is saved yet", async () => {
    const h = await started({ tickMs: 20, noPhones: true });
    renderIn(h, <App />);
    const gallery = await screen.findByRole("list", { name: "Start new" });
    // no Import panel: Saved's own Import… brings an exported instance in
    expect(screen.getAllByRole("heading", { level: 2 }).map((x) => x.textContent)).toEqual([
      "Start new",
      "Phone instances",
    ]);
    // where what a person makes is kept: the privacy notice, first (no gateway on this page: none said)
    expect(screen.getByRole("region", { name: "Privacy" })).toHaveTextContent(RUNS_IN_BROWSER);
    // and Privacy among the bar's links too, as on every page's bar
    expect(within(screen.getByRole("banner")).getByRole("button", { name: "Privacy" })).toBeInTheDocument();
    expect(document.body.textContent).not.toContain("the phone emulator, in this page");
    // no line under Start new: the cards say what there is
    expect(document.body.textContent).not.toContain("Run a phone from a flash image");
    await waitFor(() => {
      expect(within(gallery).getByRole("button", { name: "Demo Phone (AB-12)" })).toHaveAccessibleDescription(
        "2 from the registry · Build your own",
      );
    });
    // Saved: no list yet, a line saying so and how to get one, and Import… in the head still
    const saved = await screen.findByRole("region", { name: "Phone instances" });
    const empty = saved.querySelector<HTMLElement>('[data-empty="saved"]');
    if (!empty) throw new Error("no empty line");
    expect(empty).toHaveTextContent("No phone instances yet. Choose a model under Start new, or import one.");
    const importIt = within(saved).getByRole("button", { name: "Import phone instance…" });
    // on a phone's page its short word, Import…, so it stays on the head's line beside the label
    expect([...importIt.querySelectorAll("span")].map((x) => [x.textContent, x.className])).toEqual([
      ["Import phone instance…", "@max-[27rem]/page:hidden"],
      ["Import…", "hidden @max-[27rem]/page:inline"],
    ]);
    expect(screen.queryByRole("list", { name: "Phone instances" })).toBeNull();
    expect(screen.queryByRole("region", { name: "Import" })).toBeNull();
  });

  it("lists the phones as the machine identifies them, and a model's flash images with the phones made from them", async () => {
    await home();
    const user = userEvent.setup();
    const cards = within(screen.getByRole("list", { name: "Phone instances" })).getAllByRole("listitem");
    expect(cards.map((c) => c.getAttribute("aria-label")).sort()).toEqual([
      "Demo phone",
      "Everyday phone",
      "Fails on purpose",
      "Two keys more",
    ]);
    const everyday = screen.getByRole("listitem", { name: "Everyday phone" });
    expect(everyday).toHaveTextContent("Photo Phone (CD-34) · V 02.00 · HLE DSP");
    // the revision in its tooltip
    expect(within(everyday).getByTitle(/HWID 0200 · V 02.00/)).toBeInTheDocument();
    expect(everyday).toHaveTextContent("2 snapshots");
    expect(screen.getByRole("listitem", { name: "Two keys more" })).toHaveTextContent("LLE DSP");
    const fresh = screen.getByRole("listitem", { name: "Demo phone" });
    expect(fresh).toHaveTextContent("not used yet");
    expect(fresh).toHaveTextContent("Fresh");
    // a model's images, one list: the Photo Phone's pre-built one, here
    await model(user, "Photo Phone (CD-34)");
    const images = await screen.findByRole("list", { name: "Flash images of the Photo Phone" });
    const photo = within(images).getByRole("listitem", { name: /^V 02\.00 \(01-02-26\)/ });
    expect(photo).toHaveAttribute("data-kind", "premade");
    expect(photo).toHaveAttribute("data-ready", "here");
    await user.click(screen.getByRole("button", { name: "Home" }));
    await model(user, "Demo Phone (AB-12)");
    const demo = await screen.findByRole("list", { name: "Flash images of the Demo Phone" });
    expect(
      within(demo)
        .getAllByRole("listitem")
        .map((li) => li.getAttribute("aria-label")),
    ).toEqual([
      "V 01.10 (01-03-26) · HWID 0100 · Registry",
      "V 01.00 (01-01-26) · HWID 0100 · Registry",
      "V 04.00 · HWID 0100 · Imported",
      "V 03.00 · HWID 0100 · Imported",
    ]);
  });

  it("says what is wrong with the options, in their words, and Save does not keep them", async () => {
    await home();
    const user = userEvent.setup();
    const sheet = await configure(user, "Everyday phone");
    // Cancel and Save a pair at the foot: one row on a phone too
    const foot = () => sheet.querySelector('[data-slot="sheet-footer"]');
    expect(foot()).toHaveClass("phone:flex-nowrap");
    await user.selectOptions(within(sheet).getByLabelText("SIM card"), "pin");
    const pin = within(sheet).getByLabelText("SIM PIN");
    await user.clear(pin);
    await user.type(pin, "12");
    expect(within(sheet).getByRole("alert")).toHaveTextContent("The SIM PIN is 4 to 8 digits.");
    expect(within(sheet).getByRole("button", { name: "Save" })).toBeDisabled();
    // while Save waits, its reason at the foot takes a row of its own: no pair
    expect(foot()?.querySelector("[data-save-why]")).not.toBeNull();
    expect(foot()).not.toHaveClass("phone:flex-nowrap");
    await user.type(pin, "34");
    expect(within(sheet).queryByRole("alert")).toBeNull();
    expect(within(sheet).getByRole("button", { name: "Save" })).toBeEnabled();
  });

  it("marks no option where no phone runs, its identity the facts under its name", async () => {
    await home();
    const user = userEvent.setup();
    const sheet = await configure(user, "Everyday phone");
    // nothing runs: no caption, no legend
    expect(sheet.querySelector('[data-slot="caption"]')).toBeNull();
    expect(sheet).not.toHaveTextContent(/: at once|: next start/);
    // the identity is said, not edited
    const fact = (id: string) => sheet.querySelector(`[data-config-fact="${id}"]`);
    expect(fact("model")).toHaveTextContent("Photo Phone (CD-34)");
    expect(fact("board")).not.toBeNull();
    expect(fact("firmware")).not.toBeNull();
    expect(within(sheet).queryByRole("combobox", { name: "Model" })).toBeNull();
    // a control the keyboard focuses at the body's edge is scrolled clear of it, its ring whole
    expect(sheet.querySelector('[data-slot="sheet-body"]')).toHaveAttribute("data-focus-room");
  });

  it("offers the scale that fits this window", async () => {
    await home();
    const user = userEvent.setup();
    const sheet = await configure(user, "Everyday phone");
    const scale = within(sheet).getByLabelText<HTMLSelectElement>("Screen size");
    expect(scale.options[0]?.textContent).toMatch(/^Fit \(\d×\)$/);
    expect(scale.options).toHaveLength(9);
  });

  it("opens the pickers from its buttons", async () => {
    const h = await home();
    const user = userEvent.setup();
    await user.click(screen.getByRole("button", { name: "Import phone instance…" }));
    const sheet = await configure(user, "Everyday phone");
    // the camera's and the microphone's file: no file yet, so the picker first
    await user.selectOptions(within(sheet).getByLabelText("Camera input"), "file");
    await user.selectOptions(within(sheet).getByLabelText("Microphone input"), "file");
    // the skin packages': the Look row's door is the Skins page, which imports them; the photo's note stands under the
    // look it explains, before the row's buttons (on a narrow form; under the row on a wide one)
    const manage = within(sheet).getByRole("button", { name: "Manage skins…" });
    const note = sheet.querySelector("[data-look-note]");
    expect(note).toHaveClass("basis-full", "@lg:order-last");
    expect(note?.nextElementSibling).toBe(manage);
    await user.click(manage);
    await user.click(await screen.findByRole("button", { name: "Import…" }));
    await user.click(screen.getByRole("button", { name: "Import folder…" }));
    await user.click(screen.getByRole("button", { name: "Home" }));
    await model(user, "Demo Phone (AB-12)");
    await user.click(await screen.findByRole("button", { name: "Choose a file…" }));
    // Import an instance… takes the zip Export instance saved
    expect(h.deps.picked).toEqual(["instance", "camera", "mic", "skin", "skin-folder", "images"]);
  });

  it("resets a kept phone after asking, and exports it", async () => {
    const h = await home();
    const user = userEvent.setup();
    const exported = vi.spyOn(h.core, "exportPhone");
    await menu(user, "Everyday phone", "Export phone instance…");
    const dialog = within(await screen.findByRole("dialog", { name: "Export phone instance" }));
    const recoverable = "Files deleted on the phone can still be recovered from its memory.";
    expect(dialog.getByText(`Snapshots and replays keep files deleted since. ${recoverable}`)).toBeInTheDocument();
    const without = "Leave out snapshots, replays, screenshots, captured sounds, sent multimedia messages and e-mails";
    await user.click(dialog.getByRole("checkbox", { name: without }));
    expect(dialog.getByText(recoverable)).toBeInTheDocument();
    await user.click(dialog.getByRole("button", { name: "Export" }));
    await waitFor(() => {
      expect(h.deps.saved).toHaveLength(1);
    });
    expect(exported).toHaveBeenLastCalledWith("phone:everyday", { history: false });
    // opened again, it takes everything along
    await menu(user, "Everyday phone", "Export phone instance…");
    await user.click(await screen.findByRole("button", { name: "Export" }));
    expect(exported).toHaveBeenLastCalledWith("phone:everyday", { history: true });
    await menu(user, "Everyday phone", /Reset to factory state/);
    const ask = await screen.findByRole("alertdialog", { name: "Reset this phone instance to its factory state?" });
    // asked as Delete asks: the instance named on a line of its own
    expect(ask.querySelector("[data-phone-asked]")).toHaveTextContent("Everyday phone");
    expect(ask).toHaveTextContent(`${RESET_LOSES} Snapshots and configuration stay.`);
    await user.click(within(ask).getByRole("button", { name: "Reset it" }));
    await waitFor(() => {
      expect(screen.getByRole("status")).toHaveTextContent("The phone will start afresh from its flash image.");
    });
  });

  it.each([
    ["songs", "The memory card, snapshots and configuration stay."],
    ["none", "Snapshots and configuration stay."],
  ] as const)("says what a reset leaves of a phone with a slot (%s)", async (card, stays) => {
    await home({ tickMs: 20, card });
    await menu(userEvent.setup(), "Everyday phone", /Reset to factory state/);
    expect(await screen.findByRole("alertdialog")).toHaveTextContent(`${RESET_LOSES} ${stays}`);
  });

  it("says a name's limit once the name reaches it", async () => {
    await home();
    const user = userEvent.setup();
    await menu(user, "Demo phone", /Rename/);
    const ask = await screen.findByRole("dialog", { name: "Rename Demo phone" });
    const name = within(ask).getByLabelText("Name");
    expect(within(ask).queryByText("80 characters at most.")).toBeNull();
    await user.clear(name);
    await user.type(name, "x".repeat(85));
    expect(name).toHaveValue("x".repeat(80));
    expect(within(ask).getByText("80 characters at most.")).toBeInTheDocument();
  });

  it("renames, duplicates and deletes a phone, each asked first", async () => {
    const h = await home();
    const user = userEvent.setup();
    await menu(user, "Demo phone", /Rename/);
    let ask = await screen.findByRole("dialog", { name: "Rename Demo phone" });
    const name = within(ask).getByLabelText("Name");
    await user.clear(name);
    await user.type(name, "Desk phone{Enter}");
    expect(await screen.findByRole("listitem", { name: "Desk phone" })).toBeInTheDocument();

    await menu(user, "Everyday phone", /Duplicate/);
    ask = await screen.findByRole("dialog", { name: "Duplicate Everyday phone" });
    expect(ask).toHaveTextContent("Copies its memory, configuration and snapshots.");
    expect(within(ask).getByLabelText("Name")).toHaveValue("Copy of Everyday phone");
    await user.click(within(ask).getByRole("button", { name: "Duplicate" }));
    const copy = await screen.findByRole("listitem", { name: "Copy of Everyday phone" });
    expect(copy).toHaveTextContent("2 snapshots");

    await menu(user, "Copy of Everyday phone", /Delete/);
    const del = await screen.findByRole("alertdialog", { name: "Delete this phone instance?" });
    expect(del.querySelector("[data-phone-asked]")).toHaveTextContent("Copy of Everyday phone");
    // the phone named whole, however long: no clamp that would cut it under a finger
    expect(del.querySelector("[data-phone-asked]")?.className).not.toMatch(/line-clamp|truncate/);
    expect(del).toHaveTextContent("Its memory, configuration and snapshots are deleted for good.");
    await user.click(within(del).getByRole("button", { name: "Cancel" }));
    expect(screen.getByRole("listitem", { name: "Copy of Everyday phone" })).toBeInTheDocument();
    await menu(user, "Copy of Everyday phone", /Delete/);
    await user.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: "Delete it" }));
    await waitFor(() => {
      expect(screen.queryByRole("listitem", { name: "Copy of Everyday phone" })).toBeNull();
    });
    expect(h.store.getState().message?.text).toBe("Copy of Everyday phone is deleted");
  });

  it("gives the keyboard back to a card's menu button when what its menu opened closes", async () => {
    await home();
    const user = userEvent.setup();
    const trigger = screen.getByRole("button", { name: "Actions for Everyday phone" });
    for (const [item, role, name] of [
      [/Configure/, "dialog", "Configure Everyday phone"],
      [/Snapshots/, "dialog", "Snapshots of Everyday phone"],
      [/Rename/, "dialog", "Rename Everyday phone"],
      [/Duplicate/, "dialog", "Duplicate Everyday phone"],
      [/Reset to factory state/, "alertdialog", "Reset this phone instance to its factory state?"],
      [/Delete/, "alertdialog", "Delete this phone instance?"],
    ] as const) {
      trigger.focus();
      await user.keyboard("{Enter}");
      await user.click(await screen.findByRole("menuitem", { name: item }));
      const asked = await screen.findByRole(role, { name });
      await user.keyboard("{Escape}");
      await waitFor(() => expect(asked).not.toBeInTheDocument());
      expect(trigger, name).toHaveFocus();
    }
    // a snapshot's row in the sheet: its Delete… given up, back on the row's menu button
    await menu(user, "Everyday phone", /Snapshots/);
    const sheet = await screen.findByRole("dialog", { name: "Snapshots of Everyday phone" });
    const row = within(sheet).getByRole("button", { name: "Actions for Before the update" });
    row.focus();
    await user.keyboard("{Enter}");
    await user.click(await screen.findByRole("menuitem", { name: /Delete/ }));
    const del = await screen.findByRole("alertdialog", { name: "Delete this snapshot?" });
    await user.keyboard("{Escape}");
    await waitFor(() => expect(del).not.toBeInTheDocument());
    expect(row).toHaveFocus();
  });

  it("names the phones a flash image's removal leaves unable to start, and only those", async () => {
    await home();
    const user = userEvent.setup();
    await model(user, "Demo Phone (AB-12)");
    // a pre-built image's removal: it can be downloaded again; the phone made from it that never ran is named
    await user.click(await screen.findByRole("button", { name: /^Remove V 01\.00 \(01-01-26\)/ }));
    const ask = await screen.findByRole("alertdialog", {
      name: "Remove the flash image V\u00a001.00 from this browser?",
    });
    expect(ask).toHaveTextContent("Download it again any time. 1 phone instance can't start without it: Demo phone.");
    await user.click(within(ask).getByRole("button", { name: "Cancel" }));
    // an imported image's: Delete, its file needed to add it again; the phones made from it ran, and keep their own
    // memory: nothing said of them
    await user.click(screen.getByRole("button", { name: /^Delete V 03\.00/ }));
    const own = await screen.findByRole("alertdialog", { name: "Delete the flash image V\u00a003.00?" });
    expect(own).toHaveTextContent("You'll need its file to add it again.");
    expect(own).not.toHaveTextContent(/can't start without it|again any time/);
    await user.click(within(own).getByRole("button", { name: "Cancel" }));
  });

  it("offers the DSP as the phone's own: its own DSP code first, the default, a kept stand-in standing", async () => {
    const h = await home();
    const user = userEvent.setup();
    // a phone kept with the stand-in keeps it (the page's default is the phone's own DSP code)
    const sheet = await configure(user, "Everyday phone");
    const group = within(sheet).getByRole("radiogroup", { name: "DSP" });
    const [lle, hle] = within(group).getAllByRole("radio");
    expect(hle).toBeChecked();
    // LLE first, HLE second: each its name, then — where it warns — what it lacks
    expect(lle).toHaveTextContent(/^LLE \(exact DSP code, slower\)$/);
    expect(hle).toHaveTextContent(/^HLE \(stand-in, fast\)silent calls and recordings$/);
    expect(within(sheet).queryByRole("list", { name: "About LLE" })).toBeNull();
    if (!lle) return;
    await user.click(lle);
    expect(lle).toBeChecked();
    const note = within(sheet).getByRole("list", { name: "About LLE" });
    expect(note).toHaveTextContent(LLE_NETWORK);
    expect(note).toHaveTextContent("Captured sounds keeps clean copies");
    // the network row: the phone's own choice (the DSP's own code is the radio)
    expect(within(sheet).getByRole("checkbox", { name: NETWORK })).toBeEnabled();
    await user.click(within(sheet).getByRole("button", { name: "Save" }));
    await waitFor(() => {
      expect(screen.getByRole("listitem", { name: "Everyday phone" })).toHaveTextContent("LLE DSP");
    });
    // the phone starts with its own DSP, the page's default: no other module to start
    await user.click(screen.getByRole("button", { name: "Start Everyday phone" }));
    await running(h);
    expect(h.store.getState().dsp).toBe("lle");
  });

  it("starts a phone kept with the stand-in on it: the core's other module, and the page's preference follows it", async () => {
    const h = await home();
    const user = userEvent.setup();
    expect(h.store.getState().dsp).toBe("lle");
    await user.click(screen.getByRole("button", { name: "Start Everyday phone" }));
    await running(h);
    expect(h.store.getState().dsp).toBe("hle");
    expect(h.deps.stored.get("ngfxe.dsp")).toBe("hle");
  });

  it("runs a phone kept with a DSP its program does not offer with the one it offers, and Configure shows that one", async () => {
    const h = await home();
    const user = userEvent.setup();
    const key = "phone:everyday";
    // kept with the stand-in, and its program runs its own DSP code alone (as the 1100's does)
    act(() => {
      const library = h.store.getState().library;
      if (!library) throw new Error("no library");
      const image = library.phones.find((p) => p.key === key)?.image;
      h.store.setState({
        library: {
          ...library,
          phones: library.phones.map((p) => (p.key === key ? { ...p, lle: false, dsp: ["lle"] } : p)),
          images: library.images.map((i) => (i.key === image ? { ...i, dsp: ["lle"] } : i)),
        },
      });
    });
    const sheet = await configure(user, "Everyday phone");
    const choices = within(within(sheet).getByRole("radiogroup", { name: "DSP" })).getAllByRole("radio");
    expect(choices).toHaveLength(1);
    expect(choices[0]).toHaveTextContent(/^LLE /);
    await waitFor(() => expect(choices[0]).toBeChecked());
    expect(within(sheet).getByRole("button", { name: "Save" })).toBeEnabled();
    await user.click(within(sheet).getByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(sheet).not.toBeInTheDocument());
    await user.click(screen.getByRole("button", { name: "Start Everyday phone" }));
    await running(h);
    expect(h.store.getState().dsp).toBe("lle");
  });

  it("has the operator's own services follow the network, and Enable internet only with it", async () => {
    // a host with the internet and the relay (the desktop's own fetcher and sockets)
    await home(
      { tickMs: 20 },
      hostWith((c) => [...c, "internet", "relay"]),
    );
    const user = userEvent.setup();
    const sheet = await configure(user, "Everyday phone");
    const network = within(sheet).getByRole("checkbox", { name: NETWORK });
    const internet = within(sheet).getByRole("checkbox", { name: INTERNET });
    expect(network).toBeChecked();
    expect(internet).toBeChecked();
    expect(internet).toBeEnabled();
    // a phone without the key has no push-to-talk to choose
    expect(within(sheet).queryByRole("checkbox", { name: POC })).toBeNull();
    // the operator's own internet is the network's: no option of its own
    expect(within(sheet).queryByRole("checkbox", { name: /operator's internet/i })).toBeNull();
    expect(sheet.querySelector('[data-option="internet"]')).toBeNull();
    expect(network).toHaveAccessibleDescription(NETWORK_NOTE);
    // the network off: the internet beyond it off with a short reason, and the operator's services with it
    await user.click(network);
    expect(internet).toBeDisabled();
    expect(sheet.querySelector('[data-reason="internet_host"]')).toHaveTextContent(NEEDS_NETWORK);
    expect(within(sheet).getByRole("textbox", { name: "Operator name" })).toBeDisabled();
    await user.click(network);
    expect(internet).toBeEnabled();
    expect(sheet.querySelector('[data-reason="internet_host"]')).toBeNull();
    expect(sheet.querySelector('[data-note="internet_host"]')).toHaveTextContent(THROUGH_COMPUTER);
    // on: what the phone needs before it browses, a line of its own; off, none
    expect(sheet.querySelector('[data-note="internet_settings"]')).toHaveTextContent(INTERNET_SETTINGS_NOTE);
    await user.click(internet);
    expect(internet).not.toBeChecked();
    expect(sheet.querySelector('[data-note="internet_settings"]')).toBeNull();
    expect(sheet.querySelector('[data-note="internet_host"]')).toHaveTextContent(THROUGH_COMPUTER);
  });

  it("offers Enable internet where the host has it, else says why", async () => {
    // the demo core has none: disabled, with its reason
    await home();
    const user = userEvent.setup();
    const sheet = await configure(user, "Everyday phone");
    expect(within(sheet).getByRole("checkbox", { name: INTERNET })).toBeDisabled();
    expect(within(sheet).getByText(/The demo core has no internet/)).toBeInTheDocument();
  });

  it("takes the direct connections under Enable internet, where the host has them", async () => {
    // a host with them (the desktop's own sockets): with the internet beyond the operator only
    await home(
      { tickMs: 20 },
      hostWith((c) => [...c, "internet", "relay"]),
    );
    const user = userEvent.setup();
    const sheet = await configure(user, "Everyday phone");
    // on by default where the host has them, what they are in a line, their limits behind the row's ⓘ
    const relay = within(sheet).getByRole("checkbox", { name: RELAY });
    expect(relay).toBeEnabled();
    expect(relay).toBeChecked();
    expect(relay).toHaveAccessibleDescription(RELAY_NOTE);
    expect(within(sheet).getByText(RELAY_LIMITS)).toBeInTheDocument();
    await user.click(within(sheet).getByRole("checkbox", { name: INTERNET }));
    expect(relay).toBeDisabled();
    await user.click(within(sheet).getByRole("checkbox", { name: INTERNET }));
    expect(relay).toBeEnabled();
    await user.click(relay);
    expect(relay).not.toBeChecked();
  });

  it("says this computer's own connection in the desktop app's words, where no gateway is named", async () => {
    await home(
      { tickMs: 20 },
      hostWith((c) => [...c, "internet", "relay"]),
    );
    const user = userEvent.setup();
    const sheet = await configure(user, "Everyday phone");
    const internet = within(sheet).getByRole("checkbox", { name: INTERNET });
    expect(internet).toBeChecked();
    expect(internet).toHaveAccessibleDescription(`${THROUGH_COMPUTER} ${INTERNET_SETTINGS_NOTE}`);
    expect(within(sheet).getByText(RELAY_LIMITS)).toBeInTheDocument();
    expect(within(sheet).queryByText(/ngfxe's gateway/)).toBeNull();
    expect(itemOf("internet_host")?.label).toBe(INTERNET);
    expect(itemOf("internet")).toBeUndefined();
  });

  it("says ngfxe's gateway, never this computer, in a browser whose page names a relay", async () => {
    const relayed: EnvFile = {
      schema: "ngfxe.env/1",
      env: "prod",
      public: false,
      overrides: "listed",
      internet: { relay: "https://gw.ngfxe.com/api/internet/v1", wire: 1, cookie: null },
    };
    setPage(relayed, resolveFlags("", relayed, null));
    try {
      await home(
        { tickMs: 20 },
        hostWith((c) => [...c, "internet", "relay"]),
      );
      const user = userEvent.setup();
      const sheet = await configure(user, "Everyday phone");
      // the one option, where its traffic goes in a line under it, the direct connections' limits: a browser's words
      const internet = within(sheet).getByRole("checkbox", { name: INTERNET });
      expect(internet).toBeChecked();
      expect(sheet.querySelector('[data-note="internet_host"]')).toHaveTextContent(new RegExp(`^${THROUGH_GATEWAY}$`));
      expect(within(sheet).getByText(RELAY_LIMITS_GATEWAY)).toBeInTheDocument();
      expect(within(sheet).queryByText(/through this computer/)).toBeNull();
      // the line alone: nothing behind it
      expect(within(sheet).queryByText("More info")).toBeNull();
      // the restart bar's name for the option: the same everywhere
      expect(itemOf("internet_host")?.label).toBe(INTERNET);
    } finally {
      setPage(null, resolveFlags("", null, null));
    }
  });

  it("says why a host without the relay has no direct connections, its box off (a browser's host)", async () => {
    await home(
      { tickMs: 20 },
      hostWith((c) => [...c, "internet"]),
    );
    const user = userEvent.setup();
    const sheet = await configure(user, "Everyday phone");
    expect(within(sheet).getByRole("checkbox", { name: INTERNET })).toBeChecked();
    expect(within(sheet).getByRole("checkbox", { name: RELAY })).toBeDisabled();
    expect(sheet.querySelector('[data-reason="relay"]')).not.toBeNull();
    expect(within(sheet).queryByText(RELAY_LIMITS)).toBeNull();
  });

  it("offers to convert pages with the operator network: Off (bypass) unless asked, or On", async () => {
    await home();
    const user = userEvent.setup();
    const sheet = await configure(user, "Everyday phone");
    const content = within(sheet).getByRole("radiogroup", { name: CONTENT });
    const on = within(content).getByRole("radio", { name: CONTENT_WORDS.adapted });
    const off = within(content).getByRole("radio", { name: CONTENT_WORDS.served });
    // the gateway's setting: as served unless asked; nothing to set without the operator network
    expect(off).toBeChecked();
    await user.click(within(sheet).getByRole("checkbox", { name: NETWORK }));
    expect(on).toBeDisabled();
    expect(off).toBeDisabled();
    await user.click(within(sheet).getByRole("checkbox", { name: NETWORK }));
    await user.click(on);
    expect(on).toBeChecked();
  });

  it("starts a phone from one of its snapshots, each by its name or its time", async () => {
    const h = await home();
    const user = userEvent.setup();
    await menu(user, "Everyday phone", /Snapshots/);
    const sheet = await screen.findByRole("dialog", { name: "Snapshots of Everyday phone" });
    const list = await within(sheet).findByRole("list", { name: "Snapshots" });
    const rows = within(list).getAllByRole("listitem");
    expect(rows[0]).toHaveAccessibleName("Before the update");
    expect(rows[1]?.getAttribute("aria-label")).toMatch(/^Snapshot of \d{4}-\d\d-\d\d \d\d:\d\d UTC$/);
    const [newest] = rows;
    if (!newest) throw new Error("no snapshot listed");
    await user.click(within(newest).getByRole("button", { name: /^Start from / }));
    await running(h);
    expect(h.store.getState().phone?.key).toBe("phone:everyday");
  });

  it("exports a snapshot's flash image, named after the phone and the snapshot", async () => {
    const h = await home();
    const files: string[] = [];
    h.core.on("download", (d) => files.push(d.name));
    const user = userEvent.setup();
    await menu(user, "Everyday phone", /Snapshots/);
    const sheet = await screen.findByRole("dialog", { name: "Snapshots of Everyday phone" });
    await user.click(await within(sheet).findByRole("button", { name: "Actions for Before the update" }));
    await user.click(await screen.findByRole("menuitem", { name: "Export flash image" }));
    await waitFor(() => {
      expect(files).toEqual(["Everyday phone Before the update.nor"]);
    });
  });

  it("asks at Start about a phone another ngfxe kept, and keeps it on the person's word", async () => {
    const h = await home({ tickMs: 20, olderKept: true });
    const user = userEvent.setup();
    await user.click(screen.getByRole("button", { name: "Start Everyday phone" }));
    const ask = await screen.findByRole("alertdialog", { name: "Another ngfxe version" });
    expect(ask).toHaveTextContent(KEPT_ASKS);
    expect(ask).not.toHaveTextContent("memory card");
    // the versions are not the person's to weigh: not said
    expect(ask).not.toHaveTextContent("machine behaviour");
    expect(h.store.getState().phone).toBeNull();
    await user.click(within(ask).getByRole("button", { name: "Keep it and start" }));
    expect(await screen.findByRole("menubar", { name: /the phone's menus/i })).toBeInTheDocument();
    expect(h.store.getState().phone?.key).toBe("phone:everyday");
  });

  it("says at that question that a memory card in the phone stays", async () => {
    await home({ tickMs: 20, olderKept: true, card: "songs" });
    await userEvent.setup().click(screen.getByRole("button", { name: "Start Everyday phone" }));
    const ask = await screen.findByRole("alertdialog", { name: "Another ngfxe version" });
    expect(ask).toHaveTextContent(`${KEPT_ASKS} The memory card stays.`);
  });

  it("opens the command palette with Ctrl K and starts a phone from it", async () => {
    const h = await home();
    const user = userEvent.setup();
    await user.keyboard("{Control>}k{/Control}");
    const palette = await screen.findByRole("dialog", { name: "Commands" });
    await user.type(within(palette).getByRole("combobox"), "two keys");
    await user.click(within(palette).getByRole("option", { name: /Start Two keys more/ }));
    await running(h);
    expect(h.store.getState().phone?.key).toBe("phone:extra-keys");
  });

  it("gives the keyboard back to the control that had it when the palette is closed with Escape", async () => {
    await home();
    const user = userEvent.setup();
    const start = screen.getByRole("button", { name: "Start Demo phone" });
    start.focus();
    await user.keyboard("{Control>}k{/Control}");
    const palette = await screen.findByRole("dialog", { name: "Commands" });
    await waitFor(() => expect(within(palette).getByRole("combobox")).toHaveFocus());
    await user.keyboard("{Escape}");
    await waitFor(() => expect(palette).not.toBeInTheDocument());
    expect(start).toHaveFocus();
  });

  it("starts the phone from its card, and the phone's view replaces Home", async () => {
    await home();
    const user = userEvent.setup();
    await user.click(screen.getByRole("button", { name: "Start Demo phone" }));
    expect(await screen.findByRole("menubar", { name: /the phone's menus/i })).toBeInTheDocument();
    expect(screen.getByRole("application", { name: /the phone/i })).toHaveFocus();
    expect(screen.queryByRole("list", { name: "Phone instances" })).toBeNull();
    expect(screen.getByRole("heading", { level: 1, name: /Demo phone/ })).toBeInTheDocument();
  });

  it("leaves the offer to install the page room at its scroller's foot while it shows, and none once it goes", async () => {
    // the boxes as a phone's window lays them out (the tests' page lays nothing out): Home's scroller down to 812 px,
    // the offer's card from 656 to 800 over it
    const boxes = vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(function (this: Element) {
      if (this.matches("main")) return new DOMRect(0, 56, 390, 756);
      if (this.matches("[data-install-offer]")) return new DOMRect(12, 656, 366, 144);
      return new DOMRect(0, 0, 0, 0);
    });
    // iOS Safari on a phone, a phone run here before: the offer's hint
    installStore.setState({ touch: true, ran: true, iosSafari: true, dismissed: false, installed: false });
    try {
      await home();
      const offer = await screen.findByRole("complementary", { name: OFFER_WORDS.iosTitle });
      const main = screen.getByRole("main");
      // the offer covers 156 px of the scroller (812 less 656): Home's content ends that far above the scroller's
      // foot, and a scroll into view stops that far above it
      expect(main.querySelector("[data-offer-room]")).toHaveStyle({ height: "156px" });
      expect(main.style.scrollPaddingBottom).toBe("156px");
      // dismissed: no room left for it
      await userEvent.setup().click(within(offer).getByRole("button", { name: OFFER_WORDS.dismiss }));
      expect(screen.queryByRole("complementary", { name: OFFER_WORDS.iosTitle })).toBeNull();
      expect(main.querySelector("[data-offer-room]")).toBeNull();
      expect(main.style.scrollPaddingBottom).toBe("");
    } finally {
      boxes.mockRestore();
      installStore.setState({ touch: false, ran: false, iosSafari: false, dismissed: false, offerBox: null });
    }
  });
});
