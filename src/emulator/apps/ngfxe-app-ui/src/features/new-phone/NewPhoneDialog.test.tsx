// SPDX-License-Identifier: MPL-2.0
// A phone made of a firmware image on the demo core, the same way wherever one is made: *Start* opens one dialog (its
// name, what it is made from, every setting in closed sections, the hardware revision where its firmware runs on more
// than one), then Start (Enter in the name) or Cancel (Escape).

import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import { App } from "../../app/App";
import type { Face } from "../../core/types";
import { defaultOptions } from "../../model/options/options";
import { type Harness, renderIn, running, started } from "../../test/harness";
import { modelPage as openModelPage } from "../../test/app";
import { RESET_WHY } from "./NewPhoneDialog";

const IMAGE = "dies/ab12-0100/r3/final.nor";
const FIRMWARE = "V 01.00 (01-01-26)";
/** Its row's name: the version and date, the revision, where it came from. */
const LABEL = `${FIRMWARE} · HWID 0100 · Registry`;

type User = ReturnType<typeof userEvent.setup>;

/** Home, then the Demo Phone's page from *Start new*: its registry row that is here. */
async function modelPage() {
  const { h, user } = await openModelPage();
  const images = await screen.findByRole("list", { name: "Flash images of the Demo Phone" });
  const row = within(images).getByRole("listitem", { name: LABEL });
  return { h, user, row };
}

/** Options a phone last used that are none of a new phone's defaults (the launcher's memory, `gui.toml`). */
function lastUsed(h: Harness) {
  const lib = h.store.getState().library;
  if (!lib) throw new Error("no library");
  act(() => {
    h.store.setState({
      library: {
        ...lib,
        defaults: { ...lib.defaults, sound: false, scale: 3, sim: "none", look: "drawn", keep_state: false },
      },
    });
  });
}

/** What a new phone's options hold of those: the defaults'. */
function asNew() {
  const d = defaultOptions();
  return { sound: d.sound, scale: d.scale, sim: d.sim, look: d.look, keep_state: d.keep_state };
}

/** The listed image's phone with a browser that differs so from one that reads HTML and stays open (its face's
 *  `abilities`). */
function browser(h: Harness, differs: Partial<Face["abilities"]>) {
  const lib = h.store.getState().library;
  if (!lib) throw new Error("no library");
  const panels = lib.panels.map(([k, p]): (typeof lib.panels)[number] =>
    k === IMAGE && p.face ? [k, { ...p, face: { ...p.face, abilities: { ...p.face.abilities, ...differs } } }] : [k, p],
  );
  act(() => {
    h.store.setState({ library: { ...lib, panels } });
  });
}

/** The row's Start: the new phone's dialog. */
async function configure(user: User, row: HTMLElement) {
  await user.click(within(row).getByRole("button", { name: `Start a new phone instance from ${LABEL}` }));
  return screen.findByRole("dialog", { name: "New phone instance" });
}

/** The dialog's section `title` (its heading's button) and the section. */
function section(dialog: HTMLElement, title: string) {
  const head = within(dialog).getByRole("button", { name: title });
  const s = head.closest("[data-config-section]");
  if (!(s instanceof HTMLElement)) throw new Error(`no section ${title}`);
  return { head, s };
}

describe("a flash image's one action", () => {
  it("Start, the row's outline action, then Export flash image and Remove; no Configure and start", async () => {
    const { row } = await modelPage();
    const buttons = within(row).getAllByRole("button");
    expect(buttons.map((b) => b.textContent.trim() || b.getAttribute("aria-label"))).toEqual([
      "Start",
      `Export flash image ${LABEL}`,
      `Remove ${LABEL}`,
    ]);
    const [start] = buttons;
    expect(start).toHaveAttribute("data-variant", "outline");
    expect(start).toHaveAttribute("data-size", "sm");
    // its name says it all: no tooltip
    expect(start).not.toHaveAttribute("title");
    expect(within(row).queryByRole("button", { name: /Configure and start/ })).toBeNull();
    expect(row.querySelector("[data-configure-new]")).toBeNull();
  });

  it("Start opens the new phone's dialog; its Start makes a phone with the defaults and its name, and starts it", async () => {
    const { h, user, row } = await modelPage();
    lastUsed(h);
    const dialog = await configure(user, row);
    expect(h.store.getState().phone).toBeNull();
    await user.click(within(dialog).getByRole("button", { name: "Start" }));
    await running(h);
    expect(screen.queryByRole("dialog")).toBeNull();
    const phone = h.store.getState().phone;
    expect(phone?.key).toBe("phone:demo-phone-v-01-00");
    expect(h.store.getState().library?.phones.find((p) => p.key === phone?.key)?.image).toBe(IMAGE);
    // a new phone's defaults, not the last phone's options
    expect(phone?.options).toMatchObject(asNew());
  });
});

describe("Start's dialog", () => {
  it("has pages converted at first for a phone whose browser reads WML alone, and as served for any other", async () => {
    const { h, user, row } = await modelPage();
    const content = () => h.store.getState().draft.internet_content;
    let dialog = await configure(user, row);
    expect(content()).toBe("served");
    await user.click(within(dialog).getByRole("button", { name: "Cancel" }));
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    browser(h, { html: false });
    dialog = await configure(user, row);
    expect(content()).toBe("adapted");
    // its default: no section is marked and nothing is to reset, and the closed section says it
    expect(dialog.querySelectorAll("[data-config-section][data-changed]")).toHaveLength(0);
    expect(within(dialog).getByText(RESET_WHY)).toBeInTheDocument();
    const network = dialog.querySelector('[data-config-section="network"]');
    expect(network?.querySelector("[data-summary]")).toHaveTextContent(/pages converted/);
    // turned off by the person it counts as changed, and Reset to defaults turns it on again
    act(() => {
      h.store.getState().setDraft({ internet_content: "served" });
    });
    expect(network).toHaveAttribute("data-changed");
    await user.click(within(dialog).getByRole("button", { name: "Reset to defaults" }));
    expect(content()).toBe("adapted");
    await user.click(within(dialog).getByRole("button", { name: "Start" }));
    await running(h);
    expect(h.store.getState().phone?.options.internet_content).toBe("adapted");
  });

  it.each([
    ["whose browser some pages end", { pages_end_browser: true }],
    ["on which an article shows no text for a minute", { pages_slow: true }],
  ])("has pages converted at first for a phone %s", async (_, can) => {
    const { h, user, row } = await modelPage();
    browser(h, can);
    const dialog = await configure(user, row);
    expect(h.store.getState().draft.internet_content).toBe("adapted");
    expect(dialog.querySelectorAll("[data-config-section][data-changed]")).toHaveLength(0);
    // turned off by the person, the phone starts with it off
    act(() => {
      h.store.getState().setDraft({ internet_content: "served" });
    });
    await user.click(within(dialog).getByRole("button", { name: "Start" }));
    await running(h);
    expect(h.store.getState().phone?.options.internet_content).toBe("served");
  });

  it("gives the keyboard back to the row's Start when it closes with no phone made, by Cancel or by Escape", async () => {
    const { h, user, row } = await modelPage();
    const start = within(row).getByRole("button", { name: `Start a new phone instance from ${LABEL}` });
    // the keyboard on Start, Enter: the dialog; Cancel
    start.focus();
    await user.keyboard("{Enter}");
    let dialog = await screen.findByRole("dialog", { name: "New phone instance" });
    await user.click(within(dialog).getByRole("button", { name: "Cancel" }));
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    expect(start).toHaveFocus();
    // again, closed by Escape
    await user.keyboard("{Enter}");
    dialog = await screen.findByRole("dialog", { name: "New phone instance" });
    expect(within(dialog).getByLabelText("Name")).toHaveFocus();
    await user.keyboard("{Escape}");
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    expect(start).toHaveFocus();
    expect(h.store.getState().phone).toBeNull();
  });

  it("holds the name, then every setting in sections, closed, each with its line; Start and Cancel; no other page", async () => {
    const { h, user, row } = await modelPage();
    const phones = h.store.getState().library?.phones.length;
    const dialog = await configure(user, row);
    expect(h.store.getState().route).toBe("model");
    expect(within(dialog).getByLabelText("Name")).toHaveValue("Demo Phone V 01.00");
    expect(within(dialog).getByLabelText("Name")).toHaveFocus();
    expect(dialog.querySelector("[data-made-from]")).toHaveTextContent(/^V 01\.00 · HWID 0100 · 16\.8 MB$/);
    // its body keeps a focused control's ring in view at its edges
    expect(dialog.querySelector("[data-new-phone-body]")).toHaveAttribute("data-focus-room");
    // six sections, every one closed, its values in a line; nothing changed yet, nothing to reset
    const sections = [...dialog.querySelectorAll<HTMLElement>("[data-config-section]")];
    expect(sections.map((s) => s.dataset.configSection)).toEqual(["phone", "network", "sim", "media", "looks", "pc"]);
    for (const s of sections) {
      expect(s.querySelector('[role="region"]')).toHaveAttribute("hidden");
      expect(s).not.toHaveAttribute("data-changed");
      expect(s.querySelector("[data-summary]")?.textContent).not.toBe("");
    }
    const reset = within(dialog).getByRole("button", { name: "Reset to defaults" });
    expect(reset).toBeDisabled();
    // its reason beside it, in sight (a finger raises no tooltip), and read with it
    expect(dialog.querySelector("[data-reset-why]")).toHaveTextContent(RESET_WHY);
    expect(reset).toHaveAccessibleDescription(RESET_WHY);
    // no summary sentence of its own, no link to a second form, no Create without a start
    expect(dialog.querySelector("[data-ready]")).toBeNull();
    expect(within(dialog).queryByRole("button", { name: /Customize/ })).toBeNull();
    expect(within(dialog).queryByRole("button", { name: /^Create/ })).toBeNull();
    // its buttons last (before the dialog's own close): Cancel, then Start, the primary
    const footer = within(dialog)
      .getAllByRole("button")
      .map((b) => b.textContent.trim())
      .filter((t) => t !== "")
      .slice(-2);
    expect(footer).toEqual(["Cancel", "Start"]);
    // none without a name, said beside the buttons
    await user.clear(within(dialog).getByLabelText("Name"));
    expect(within(dialog).getByRole("button", { name: "Start" })).toHaveAttribute("title", "Name needed");
    expect(within(dialog).getByRole("button", { name: "Start" })).toBeDisabled();
    expect(dialog.querySelector('[data-slot="dialog-footer-start"]')).toHaveTextContent("Name needed");
    // Cancel: nothing made, the model's page as it was
    await user.click(within(dialog).getByRole("button", { name: "Cancel" }));
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    expect(h.store.getState().flow.configuring).toBe(false);
    expect(h.store.getState().library?.phones.length).toBe(phones);
  });

  it("is given up by Escape, nothing made", async () => {
    const { h, user, row } = await modelPage();
    const phones = h.store.getState().library?.phones.length;
    await configure(user, row);
    await user.keyboard("{Escape}");
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    expect(h.store.getState().flow.configuring).toBe(false);
    expect(h.store.getState().library?.phones.length).toBe(phones);
  });

  it("keeps its answers as it closes, by Cancel and by Start, and Start there makes no second phone", async () => {
    const { h, user, row } = await modelPage();
    const flow = () => h.store.getState().flow;
    let dialog = await configure(user, row);
    const { image } = flow();
    expect(image).not.toBeNull();
    await user.click(within(dialog).getByRole("button", { name: "Cancel" }));
    expect(flow()).toMatchObject({ configuring: false, image });
    expect(flow().name).not.toBe("");
    // the next opening starts anew
    dialog = await configure(user, row);
    const name = within(dialog).getByLabelText("Name");
    await user.clear(name);
    await user.type(name, "Pocket phone");
    const phones = h.store.getState().library?.phones.length ?? 0;
    const form = dialog.querySelector("form");
    if (!form) throw new Error("no form");
    // what the dialog shows at each change of the store from Start on, while it is still drawn
    const shown: string[] = [];
    const off = h.store.subscribe((s) => shown.push(s.flow.name));
    fireEvent.submit(form);
    await running(h);
    off();
    expect(new Set(shown)).toEqual(new Set(["Pocket phone"]));
    expect(flow()).toMatchObject({ configuring: false, busy: false, image });
    fireEvent.submit(form);
    expect(flow().busy).toBe(false);
    expect(h.store.getState().library?.phones.length).toBe(phones + 1);
  });

  it("closes at Start, before its phone is made; the row's Start waits until then", async () => {
    const { h, user, row } = await modelPage();
    const make = h.core.makePhone.bind(h.core);
    let go: () => void = () => undefined;
    const held = new Promise<void>((ok) => {
      go = ok;
    });
    h.core.makePhone = async (...a) => {
      await held;
      return make(...a);
    };
    const phones = h.store.getState().library?.phones.length ?? 0;
    const dialog = await configure(user, row);
    await user.click(within(dialog).getByRole("button", { name: "Start" }));
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    expect(h.store.getState().flow).toMatchObject({ configuring: false, busy: true });
    expect(h.store.getState().library?.phones.length).toBe(phones);
    const start = within(row).getByRole("button", { name: `Start a new phone instance from ${LABEL}` });
    expect(start).toBeDisabled();
    expect(start).toHaveAttribute("aria-busy", "true");
    go();
    await running(h);
    expect(h.store.getState().library?.phones.length).toBe(phones + 1);
  });

  it("comes back with its answers and the reason where its phone can't be made", async () => {
    const { h, user, row } = await modelPage();
    const make = h.core.makePhone.bind(h.core);
    h.core.makePhone = () => Promise.reject(new Error("No room for the phone's files"));
    let dialog = await configure(user, row);
    const name = within(dialog).getByLabelText("Name");
    await user.clear(name);
    await user.type(name, "Pocket phone");
    act(() => {
      h.store.getState().setDraft({ sound: false });
    });
    await user.click(within(dialog).getByRole("button", { name: "Start" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("No room for the phone's files");
    dialog = screen.getByRole("dialog", { name: "New phone instance" });
    expect(within(dialog).getByLabelText("Name")).toHaveValue("Pocket phone");
    expect(h.store.getState().draft.sound).toBe(false);
    expect(h.store.getState().flow).toMatchObject({ configuring: true, busy: false });
    // pressed again, it makes the phone
    h.core.makePhone = make;
    await user.click(within(dialog).getByRole("button", { name: "Start" }));
    await running(h);
    expect(h.store.getState().library?.phones.some((p) => p.name === "Pocket phone")).toBe(true);
  });

  it("stays closed where the person has gone Home before its phone fails to be made: the reason is said there", async () => {
    const { h, user, row } = await modelPage();
    let fail: () => void = () => undefined;
    const held = new Promise<string>((_, no) => {
      fail = () => {
        no(new Error("No room for the phone's files"));
      };
    });
    h.core.makePhone = () => held;
    const dialog = await configure(user, row);
    await user.click(within(dialog).getByRole("button", { name: "Start" }));
    act(() => {
      h.store.getState().goHome();
    });
    fail();
    await waitFor(() => {
      expect(h.store.getState().message).toEqual({ text: "No room for the phone's files", error: true });
    });
    expect(h.store.getState()).toMatchObject({ route: "home", flow: { configuring: false, busy: false } });
  });

  it("starts from a new phone's defaults whatever the last phone used: no section marked, nothing to reset", async () => {
    const { h, user, row } = await modelPage();
    lastUsed(h);
    const dialog = await configure(user, row);
    expect(h.store.getState().draft).toMatchObject(asNew());
    expect(dialog.querySelectorAll("[data-config-section][data-changed]")).toHaveLength(0);
    expect(within(dialog).getByRole("button", { name: "Reset to defaults" })).toBeDisabled();
  });

  it("makes and starts the phone by Enter in its name", async () => {
    const { h, user, row } = await modelPage();
    const dialog = await configure(user, row);
    const name = within(dialog).getByLabelText("Name");
    await user.clear(name);
    await user.type(name, "Pocket phone{Enter}");
    await running(h);
    expect(h.store.getState().phone?.key).toBe("phone:pocket-phone");
    expect(h.store.getState().flow.configuring).toBe(false);
  });

  it("a setting changed in a closed section: marked, said in its line, reset; changed again, the phone runs with it", async () => {
    const { h, user, row } = await modelPage();
    const dialog = await configure(user, row);
    const name = within(dialog).getByLabelText("Name");
    await user.clear(name);
    await user.type(name, "Desk phone");
    const media = section(dialog, "Sound and media");
    expect(media.head).toHaveAttribute("aria-expanded", "false");
    expect(media.s.querySelector("[data-summary]")?.textContent).toMatch(/^Sound on · microphone: /);
    // opened, the sound turned off: marked as changed, its line saying so once closed
    await user.click(media.head);
    expect(media.head).toHaveAttribute("aria-expanded", "true");
    await user.click(within(media.s).getByRole("checkbox", { name: "Enable phone sound" }));
    expect(media.s).toHaveAttribute("data-changed");
    await user.click(media.head);
    expect(media.s.querySelector("[data-summary]")?.textContent).toMatch(/^Sound off · /);
    expect(media.head).toHaveAccessibleDescription(/^Changed Sound off · /);
    // reset: the defaults back, nothing marked
    const reset = within(dialog).getByRole("button", { name: "Reset to defaults" });
    expect(reset).toBeEnabled();
    expect(dialog.querySelector("[data-reset-why]")).toBeNull();
    await user.click(reset);
    expect(h.store.getState().draft.sound).toBe(true);
    expect(media.s).not.toHaveAttribute("data-changed");
    expect(reset).toBeDisabled();
    expect(reset).toHaveAccessibleDescription(RESET_WHY);
    // changed again, then Start: the phone made with it, named as typed, and running
    await user.click(media.head);
    await user.click(within(media.s).getByRole("checkbox", { name: "Enable phone sound" }));
    await user.click(within(dialog).getByRole("button", { name: "Start" }));
    await running(h);
    const phone = h.store.getState().phone;
    expect(phone?.key).toBe("phone:desk-phone");
    expect(phone?.options.sound).toBe(false);
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("marks no kind but what is fixed once made, and keeps a row's long help behind its own ⓘ", async () => {
    const { user, row } = await modelPage();
    const dialog = await configure(user, row);
    // no legend, no ⓘ of its own: the configuration's head and its reset alone
    expect(within(dialog).queryByRole("button", { name: /marks/ })).toBeNull();
    expect(dialog).not.toHaveTextContent(/: at once|: next start/);
    expect(within(dialog).getByRole("heading", { name: "Configuration" })).toBeInTheDocument();
    const net = section(dialog, "Network and internet");
    await user.click(net.head);
    expect(net.s.querySelector('[data-slot="caption"]')).toBeNull();
    expect(net.s.querySelector('[data-note="far_end"]')).not.toBeVisible();
    // the reasons the internet beyond the operator and the direct connections are off: in sight (the demo's host has
    // neither)
    expect(net.s.querySelector('[data-reason="internet_host"]')).not.toHaveAttribute("hidden");
    expect(net.s.querySelector('[data-reason="relay"]')).not.toHaveAttribute("hidden");
    await user.click(within(net.s).getByRole("button", { name: "About Other side of a call" }));
    expect(net.s.querySelector('[data-note="far_end"]')).toBeVisible();
    // the demo's phone has no push-to-talk key: nothing of the operator's service
    expect(net.s.querySelector('[data-option="poc"]')).toBeNull();
  });

  it("offers the hardware revision where the firmware runs on more than one: the Phone section's first row", async () => {
    const { h, user, row } = await modelPage();
    const dialog = await configure(user, row);
    const phone = section(dialog, "Phone");
    // closed, its line names the revision first
    expect(phone.s.querySelector("[data-summary]")?.textContent).toMatch(/^HWID 0100 · /);
    await user.click(phone.head);
    const revisions = within(phone.s).getByRole("radiogroup", { name: "Hardware revision (HWID)" });
    // fixed once the phone is made: said, and the chosen one's title under it
    expect(revisions).toHaveAccessibleDescription("Can't change later");
    expect(phone.s.querySelector("[data-revision-note]")).toHaveTextContent("Demo Phone (AB-12), HWID 0100");
    expect(within(revisions).getAllByRole("radio")).toHaveLength(2);
    expect(within(revisions).getByRole("radio", { name: "0100" })).toHaveAttribute("aria-checked", "true");
    await user.click(within(revisions).getByRole("radio", { name: "0200" }));
    await user.click(phone.head);
    expect(phone.s.querySelector("[data-summary]")?.textContent).toMatch(/^HWID 0200 · /);
    await user.click(within(dialog).getByRole("button", { name: "Start" }));
    await running(h);
    // made as the revision chosen
    const made = h.store.getState().library?.phones.find((p) => p.key === h.store.getState().phone?.key);
    expect(made?.revision).toBe("HWID 0200");
  });
});

describe("a new phone's DSP", () => {
  it("is LLE, the phone's own DSP code, whatever the page runs; the offer's first where its build has no LLE", async () => {
    // the page on the stand-in (the last phone ran HLE)
    const h = await started({ tickMs: 20 });
    await h.store.getState().setDsp("hle");
    expect(h.store.getState().dsp).toBe("hle");
    renderIn(h, <App />);
    const offered = (dsp: string[]) => {
      const lib = h.store.getState().library;
      if (!lib) throw new Error("no library");
      act(() => {
        h.store.setState({
          library: { ...lib, images: lib.images.map((i) => (i.key === IMAGE ? { ...i, dsp } : i)) },
        });
      });
    };
    const open = async () => {
      act(() => {
        h.store.getState().configureNew(IMAGE);
      });
      return screen.findByRole("dialog", { name: "New phone instance" });
    };
    const closed = () => {
      act(() => {
        h.store.getState().closeNew();
      });
    };
    // a build offering LLE alone: LLE
    offered(["lle"]);
    await open();
    expect(h.store.getState().flow.dsp).toBe("lle");
    closed();
    // a build offering the stand-in alone: its first, and nothing marked against it
    offered(["hle"]);
    let dialog = await open();
    expect(h.store.getState().flow.dsp).toBe("hle");
    expect(dialog.querySelectorAll("[data-config-section][data-changed]")).toHaveLength(0);
    closed();
    // a build offering both: LLE chosen, its line says so, nothing marked, nothing to reset
    offered(["lle", "hle"]);
    dialog = await open();
    expect(h.store.getState().flow.dsp).toBe("lle");
    expect(dialog.querySelector('[data-config-section="phone"] [data-summary]')).toHaveTextContent(/LLE DSP/);
    expect(dialog.querySelectorAll("[data-config-section][data-changed]")).toHaveLength(0);
    expect(within(dialog).getByRole("button", { name: "Reset to defaults" })).toBeDisabled();
    // started: the core's other module loaded first, said, then the phone runs on LLE
    const said: string[] = [];
    const off = h.store.subscribe((st) => {
      const t = st.message?.text;
      if (t !== undefined && said.at(-1) !== t) said.push(t);
    });
    const user = userEvent.setup();
    await user.click(within(dialog).getByRole("button", { name: "Start" }));
    await running(h);
    off();
    expect(said).toContain("Loading LLE (about 1.8 MB the first time)…");
    expect(h.store.getState().dsp).toBe("lle");
    expect(h.deps.stored.get("ngfxe.dsp")).toBe("lle");
  });
});

describe("a new phone's memory card", () => {
  /** The Demo Phone's image with a slot for a card, as the 6230's face has one. */
  const slotted = (h: Harness) => {
    const lib = h.store.getState().library;
    if (!lib) throw new Error("no library");
    const panels = lib.panels.map(([k, p]): [string, typeof p] =>
      k === IMAGE && p.face ? [k, { ...p, face: { ...p.face, card_slot: true } }] : [k, p],
    );
    act(() => {
      h.store.setState({ library: { ...lib, panels } });
    });
  };

  it("is an empty card of 32 MB where the phone has a slot, made and put in before the phone first starts", async () => {
    const { h, user, row } = await modelPage();
    slotted(h);
    const order: string[] = [];
    h.core.makeCard = (card) => {
      order.push(`make ${card.from} ${String(card.mb)}`);
      return Promise.resolve({ from: card.from });
    };
    h.core.insertCard = (key, made, replace) => {
      order.push(`insert ${key} ${made.from} ${String(replace)}`);
      return Promise.resolve();
    };
    const dialog = await configure(user, row);
    await user.click(section(dialog, "SIM and power").head);
    const card = within(dialog).getByLabelText("Memory card");
    expect(card).toHaveValue("empty-32");
    expect(
      within(card)
        .getAllByRole("option")
        .map((o) => o.textContent),
    ).toEqual([
      "Empty card, 32 MB",
      "Empty card, 64 MB",
      "Empty card, 128 MB",
      "Card with files",
      "Card image",
      "None",
    ]);
    await user.click(within(dialog).getByRole("button", { name: "Start" }));
    await running(h);
    expect(order).toEqual(["make empty 32", "insert phone:demo-phone-v-01-00 empty false"]);
  });

  it("is a card of the files chosen, said under it by how many and how large, the core sizing it", async () => {
    const { h, user, row } = await modelPage();
    slotted(h);
    const order: string[] = [];
    h.core.makeCard = (card) => {
      order.push(`make ${card.from} ${String(card.mb)} ${String(card.files?.length)}`);
      return Promise.resolve({ from: card.from });
    };
    h.core.insertCard = (_key, made) => {
      order.push(`insert ${made.from}`);
      return Promise.resolve();
    };
    const chosen = [new File([new Uint8Array(1_500_000)], "Song.mp3"), new File([new Uint8Array(700_000)], "Tone.mp3")];
    const dialog = await configure(user, row);
    await user.click(section(dialog, "SIM and power").head);
    fireEvent.change(within(dialog).getByLabelText("Files for the new phone's card"), { target: { files: chosen } });
    expect(within(dialog).getByLabelText("Memory card")).toHaveValue("files");
    // how many, and how large: the card is the smallest that holds them
    expect(dialog.querySelector("[data-card-files]")).toHaveTextContent(/^2 files · 2\.2 MB$/);
    await user.click(within(dialog).getByRole("button", { name: "Start" }));
    await running(h);
    expect(order).toEqual(["make files undefined 2", "insert files"]);
  });

  it("is a change from the defaults where another is chosen, which Reset to defaults takes back", async () => {
    const { h, user, row } = await modelPage();
    slotted(h);
    const dialog = await configure(user, row);
    await user.click(section(dialog, "SIM and power").head);
    expect(within(dialog).getByText(RESET_WHY)).toBeInTheDocument();
    await user.selectOptions(within(dialog).getByLabelText("Memory card"), "Empty card, 128 MB");
    expect(within(dialog).queryByText(RESET_WHY)).toBeNull();
    await user.click(within(dialog).getByRole("button", { name: "Reset to defaults" }));
    expect(within(dialog).getByLabelText("Memory card")).toHaveValue("empty-32");
    expect(within(dialog).getByText(RESET_WHY)).toBeInTheDocument();
  });

  it("is said where it cannot be made, its numbers whole, and the phone is made all the same", async () => {
    const { h, user, row } = await modelPage();
    slotted(h);
    let inserted = 0;
    h.core.makeCard = () =>
      Promise.reject(new Error("The files need 140.1 MB and the memory card has room for 128.2 MB."));
    h.core.insertCard = () => {
      inserted++;
      return Promise.resolve();
    };
    const chosen = [new File([new Uint8Array(1_000)], "Film.3gp")];
    const dialog = await configure(user, row);
    await user.click(section(dialog, "SIM and power").head);
    fireEvent.change(within(dialog).getByLabelText("Files for the new phone's card"), { target: { files: chosen } });
    await user.click(within(dialog).getByRole("button", { name: "Start" }));
    await running(h);
    expect(inserted).toBe(0);
    expect(
      await screen.findByText(
        "The memory card was not put\u00a0in: the files need 140.1\u00a0MB and the memory card has room for 128.2\u00a0MB.",
        { normalizer: (t) => t },
      ),
    ).toBeInTheDocument();
  });

  it("is none where chosen, and no row of a phone without a slot", async () => {
    const { h, user, row } = await modelPage();
    let dialog = await configure(user, row);
    await user.click(section(dialog, "SIM and power").head);
    expect(within(dialog).queryByLabelText("Memory card")).toBeNull();
    await user.click(within(dialog).getByRole("button", { name: "Cancel" }));
    slotted(h);
    let made = 0;
    h.core.makeCard = () => {
      made++;
      return Promise.resolve(null);
    };
    dialog = await configure(user, row);
    await user.click(section(dialog, "SIM and power").head);
    await user.selectOptions(within(dialog).getByLabelText("Memory card"), "None");
    await user.click(within(dialog).getByRole("button", { name: "Start" }));
    await running(h);
    expect(made).toBe(0);
  });
});
