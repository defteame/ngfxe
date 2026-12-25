// SPDX-License-Identifier: MPL-2.0
// The install queue's slice and panel over `@ngfxe/core`'s mock, whose install sends each file in four steps over a
// pretend cable; drops routed by what they hold; and the demo core, which installs nothing.

import { act, fireEvent, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import { App } from "../app/App";
import { ngMock, renderIn, started, until } from "../test/harness";
import { stageWords } from "../model/content/says";
import { CONTENT_INSTALLABLE, ended, INSTALLABLE, ON_THE_PHONE } from "./content";

const jar = () => new File([new Uint8Array([0x50, 0x4b, 3, 4])], "Game.jar");
const nor = () => new File([new Uint8Array([0xff, 0xff, 0xff, 0xff])], "phone.nor");

/** A drag of `files` as the browser describes it: their items' types (before the drop the only word it gives). */
const dragOf = (files: File[], types: string[] = files.map(() => "")) => ({
  types: ["Files"],
  files,
  items: types.map((type) => ({ kind: "file", type, webkitGetAsEntry: () => null })),
  dropEffect: "none",
});

/** The library's firmware images' keys (`images/<name>` for a file taken in). */
const keys = (h: { store: { getState(): { library: { images: { key: string }[] } | null } } }) =>
  h.store.getState().library?.images.map((i) => i.key) ?? [];

describe("the install queue", () => {
  it("installs on the running phone: the panel opens, the queue follows the core to installed", async () => {
    const h = await started(undefined, ngMock());
    expect(h.store.getState().content.available).toBe(true);
    await h.store.getState().powerOn();
    h.store.getState().installFiles([jar()]);
    expect(h.store.getState().content.open).toBe(true);
    await until(() => h.store.getState().content.view?.items[0]?.stage.stage === "installed");
    const item = h.store.getState().content.view?.items[0];
    expect(item && stageWords(item)).toBe("Installed: Game.jar: in the mock's memory");
    expect(item && ended(item)).toBe(true);
    h.store.getState().contentCommand({ op: "clear" });
    await until(() => h.store.getState().content.view?.items.length === 0);
  });

  it("is not covered: a menu that is a sheet over the page goes as the queue opens", async () => {
    const h = await started(undefined, ngMock());
    await h.store.getState().powerOn();
    const { menu } = h.store.getState();
    for (const open of [
      () => {
        h.store.getState().installFiles([jar()]);
      },
      () => {
        h.store.getState().showContent(true);
      },
    ]) {
      h.store.getState().showContent(false);
      h.store.setState({ menu: { ...menu, at: "sheet", sheetOpen: true } });
      open();
      expect(h.store.getState().menu.sheetOpen).toBe(false);
      expect(h.store.getState().content.open).toBe(true);
    }
  });

  it("sends nothing without a running phone, and says why", async () => {
    const h = await started(undefined, ngMock());
    h.store.getState().installFiles([jar()]);
    expect(h.store.getState().content.view).toBeNull();
    expect(h.store.getState().message?.error).toBe(true);
    expect(h.store.getState().message?.text).toBe("Start a phone first");
  });

  it("draws the queue in its panel: the route, where it stands, Install again", async () => {
    const h = await started(undefined, ngMock());
    await h.store.getState().powerOn();
    renderIn(h, <App />);
    act(() => {
      h.store.getState().installFiles([jar()]);
    });
    const panel = await screen.findByRole("complementary", { name: "Install queue" });
    await until(() => within(panel).queryByText("Installed: Game.jar: in the mock's memory") !== null);
    // the mock offers two routes: the item's choice is shown once it ended
    expect(within(panel).getByRole("combobox", { name: "How Game.jar goes to the phone" })).toBeTruthy();
    await userEvent.click(within(panel).getByRole("button", { name: /Install again/ }));
    await until(() => h.store.getState().content.view?.items[0]?.stage.stage !== "installed");
    await until(() => h.store.getState().content.view?.items[0]?.stage.stage === "installed");
    await userEvent.click(within(panel).getByRole("button", { name: "Close" }));
    expect(h.store.getState().content.open).toBe(false);
  });

  it("says that the files are read until the queue has them, and over the phone's content that they go", async () => {
    const h = await started(undefined, ngMock());
    await h.store.getState().powerOn();
    renderIn(h, <App />);
    // a core that takes its time: its virtual PC loads first
    const install = vi.spyOn(h.core, "install").mockImplementation(() => undefined);
    act(() => {
      h.store.getState().installFiles([jar()]);
    });
    const panel = await screen.findByRole("complementary", { name: "Install queue" });
    expect(within(panel).getByRole("status")).toHaveTextContent("Reading Game.jar…");
    expect(h.store.getState().notice).toBeNull();
    act(() => {
      h.store.getState().installFiles([jar(), jar()]);
    });
    expect(within(panel).getByRole("status")).toHaveTextContent("Reading 2 files…");
    install.mockRestore();
    act(() => {
      h.store.setState({ filesOpen: "" });
      h.store.getState().installFiles([jar()]);
    });
    await until(() => h.store.getState().content.view !== null);
    expect(h.store.getState().notice).toMatchObject({ text: "Sending Game.jar to the phone…", error: false });
  });

  it("reads no more once the core said why it can't take the files", async () => {
    const h = await started({ queue: true });
    await h.store.getState().powerOn();
    h.store.getState().installFiles([jar()]);
    expect(h.store.getState().content).toMatchObject({ open: true, reading: null });
    expect(h.store.getState().notice?.error).toBe(true);
  });

  it("offers no install where the core has none (the demo)", async () => {
    const h = await started();
    expect(h.store.getState().content.available).toBe(false);
    await h.store.getState().powerOn();
    h.store.getState().installFiles([jar()]);
    expect(h.store.getState().content.open).toBe(false);
  });
});

describe("a phone that takes no content", () => {
  /** The running demo phone, its face's. */
  async function running() {
    const h = await started(undefined, ngMock());
    await h.store.getState().powerOn();
    const p = h.store.getState().phone;
    if (p === null) throw new Error("no phone");
    h.store.setState({ phone: { ...p, face: { ...p.face, abilities: { ...p.face.abilities, content: false } } } });
    renderIn(h, <App />);
    return h;
  }

  it("is offered no install: its Actions have neither the files to choose nor the queue", async () => {
    const h = await running();
    act(() => {
      h.store.getState().setMenu(true, "actions");
    });
    expect(await screen.findByRole("button", { name: "Incoming text message…" })).toBeInTheDocument();
    for (const name of ["Install content…", "Install queue"]) expect(screen.queryByRole("button", { name })).toBeNull();
    expect(document.querySelector("[data-installable]")).toBeNull();
  });

  it("says so over the page before a drop and after it, and the drop's firmware is added all the same", async () => {
    const h = await running();
    const typed = dragOf([jar()], ["application/java-archive"]);
    fireEvent.dragEnter(document.body, { dataTransfer: typed });
    expect(screen.getByText("Nothing installs on this phone")).toBeTruthy();
    expect(document.querySelector("[data-drop-overlay]")?.getAttribute("data-drop-overlay")).toBe("power-on");
    fireEvent.dragLeave(document.body, { dataTransfer: typed });
    const d = dragOf([jar(), nor()]);
    fireEvent.dragEnter(document.body, { dataTransfer: d });
    expect(screen.getByText("Content: nothing installs on this phone")).toBeTruthy();
    fireEvent.drop(document.body, { dataTransfer: d });
    await until(() => keys(h).includes("images/phone.nor"));
    expect(h.store.getState().content.view).toBeNull();
    expect(h.store.getState().content.open).toBe(false);
    expect(h.store.getState().notice).toMatchObject({
      text: "Game.jar not installed: nothing installs on this phone; phone.nor added",
      error: true,
    });
  });
});

describe("what installs on a phone", () => {
  it("is said in the running phone's Actions, skins aside, and in the drop's overlay, skins with it", async () => {
    const h = await started(undefined, ngMock());
    await h.store.getState().powerOn();
    renderIn(h, <App />);
    act(() => {
      h.store.getState().setMenu(true, "actions");
    });
    const group = await screen.findByText((_, el) => el?.hasAttribute("data-installable") === true);
    expect(group).toHaveTextContent(`${CONTENT_INSTALLABLE}. Drop them on the page or choose them here.`);
    for (const kind of [
      "Java apps",
      "music",
      "video clips",
      "ringtones",
      "recordings",
      "pictures",
      "business cards",
      "calendar entries",
    ]) {
      expect(CONTENT_INSTALLABLE).toContain(kind);
      expect(INSTALLABLE).toContain(kind);
    }
    expect(CONTENT_INSTALLABLE).not.toContain("skins");
    expect(INSTALLABLE).toContain("skins");
    expect(INSTALLABLE).not.toMatch(/amr/i);
    expect(screen.getByRole("button", { name: "Install content…" })).toBeInTheDocument();
    // a phone that installs Symbian apps says so
    const { phone } = h.store.getState();
    if (phone === null) throw new Error("no phone");
    act(() => {
      h.store.setState({ phone: { ...phone, face: { ...phone.face, symbian_apps: true } } });
    });
    expect(group).toHaveTextContent(/^Java and Symbian apps, music, video clips/);
    // a skin installs from Look and feel and the Skins page: not among the phone's content
    expect(screen.queryByRole("button", { name: "Install a skin…" })).toBeNull();
    // on the running phone's view the overlay says the rule, not the kinds: what the phone takes it says itself
    const d = dragOf([jar()]);
    fireEvent.dragEnter(document.body, { dataTransfer: d });
    expect(document.querySelector("[data-drop-overlay]")).toHaveTextContent(ON_THE_PHONE);
  });
});

describe("a drop goes by what it holds", () => {
  it("installs a JAR dropped anywhere on the page, the overlay saying so before the drop", async () => {
    const h = await started(undefined, ngMock());
    await h.store.getState().powerOn();
    renderIn(h, <App />);
    for (const target of [await screen.findByRole("application"), screen.getByRole("heading", { level: 1 })]) {
      const d = dragOf([jar()]);
      fireEvent.dragEnter(target, { dataTransfer: d });
      fireEvent.dragOver(target, { dataTransfer: d });
      // the browser types nothing here: the overlay says the rule
      expect(screen.getByText("Drop to put on the phone")).toBeTruthy();
      const n = h.store.getState().content.view?.items.length ?? 0;
      fireEvent.drop(target, { dataTransfer: d });
      await until(() => (h.store.getState().content.view?.items.length ?? 0) === n + 1);
    }
    expect(h.store.getState().content.view?.items.map((i) => i.title)).toEqual(["Game.jar", "Game.jar"]);
    expect(keys(h).some((k) => k.endsWith("Game.jar"))).toBe(false);
  });

  it("on a running phone's view takes a flash image for the phone's content too, never for firmware", async () => {
    const h = await started(undefined, ngMock());
    await h.store.getState().powerOn();
    renderIn(h, <App />);
    const d = dragOf([jar(), nor()]);
    fireEvent.dragEnter(document.body, { dataTransfer: d });
    fireEvent.drop(document.body, { dataTransfer: d });
    await until(() => (h.store.getState().content.view?.items.length ?? 0) === 2);
    expect(h.store.getState().content.view?.items.map((i) => i.title)).toEqual(["Game.jar", "phone.nor"]);
    expect(keys(h)).not.toContain("images/phone.nor");
  });

  it("with no phone, refuses the content with a line and still takes the firmware in", async () => {
    const h = await started(undefined, ngMock());
    renderIn(h, <App />);
    const d = dragOf([jar(), nor()]);
    fireEvent.dragEnter(document.body, { dataTransfer: d });
    expect(screen.getByText("Drop to add them")).toBeTruthy();
    fireEvent.drop(document.body, { dataTransfer: d });
    await until(() => keys(h).includes("images/phone.nor"));
    expect(keys(h).some((k) => k.endsWith("Game.jar"))).toBe(false);
    expect(h.store.getState().content.view).toBeNull();
    expect(h.store.getState().message).toEqual({
      text: "Game.jar not installed: start a phone first; phone.nor added",
      error: true,
    });
  });

  it("says before the drop what it will do, by what the browser tells of the files", async () => {
    const h = await started(undefined, ngMock());
    renderIn(h, <App />);
    const typed = dragOf([jar()], ["application/java-archive"]);
    fireEvent.dragEnter(document.body, { dataTransfer: typed });
    expect(screen.getByText("No running phone")).toBeTruthy();
    fireEvent.dragLeave(document.body, { dataTransfer: typed });
    await act(() => h.store.getState().powerOn());
    fireEvent.dragEnter(document.body, { dataTransfer: typed });
    expect(screen.getByText("Drop to put on the phone")).toBeTruthy();
    expect(document.querySelector("[data-drop-overlay]")?.getAttribute("data-drop-overlay")).toBe("install");
  });
});
