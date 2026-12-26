// SPDX-License-Identifier: MPL-2.0
// Home while a phone starts: the phone before is closed first (its files written) and the phone's module loaded where
// it is another, which takes seconds. The row pressed says so at once, one start is under way at a time, and what the
// core would be asked for meanwhile is offered again after it.

import { screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";

import { App } from "../../app/App";
import { createMockCore } from "../../core/mock";
import { renderIn, started, until } from "../../test/harness";

const KEY = "phone:everyday";

/** A browser with Web Locks: whether another tab runs the phone is asked at its Start. */
function withLocks() {
  Object.defineProperty(navigator, "locks", {
    configurable: true,
    value: { query: () => Promise.resolve({ held: [] }) },
  });
}

afterEach(() => {
  Reflect.deleteProperty(navigator, "locks");
});

/** Home of the demo core, the phone before still being closed. */
async function closing() {
  const core = createMockCore({ tickMs: 20 });
  const open = vi.spyOn(core, "open");
  const reset = vi.spyOn(core, "reset");
  const h = await started({ tickMs: 20 }, core);
  const s = h.store.getState();
  const phones = (s.library?.phones ?? []).filter((p) => p.why === null);
  const mine = phones.find((p) => p.key === KEY);
  const other = phones.find((p) => p.key !== KEY && p.memory);
  if (!mine || !other) throw new Error("the demo core lists two phones with a memory that start");
  renderIn(h, <App />);
  await screen.findByRole("list", { name: "Phone instances" });
  h.store.setState({ closing: true });
  const button = (name: string) => screen.getByRole("button", { name });
  return { h, core, open, reset, mine, other, button, user: userEvent.setup() };
}

describe("a phone's Stop", () => {
  it("is named in Home's bottom line, so a Start pressed meanwhile doesn't contradict it", async () => {
    const h = await started({ tickMs: 20 });
    const mine = h.store.getState().library?.phones.find((p) => p.key === KEY);
    if (!mine) throw new Error("the demo core lists the phone");
    await h.store.getState().startPhone(KEY);
    await until(() => h.store.getState().phone?.state === "running");
    h.store.getState().stop(true);
    expect(h.store.getState().message?.text).toBe(`Closing ${mine.name}…`);
    await until(() => !h.store.getState().closing);
    expect(h.store.getState().message?.text).toBe(`Stopped: ${mine.name} is saved`);
  });
});

describe("a phone's Start", () => {
  it("says so at once on the row pressed, and starts once however often it is pressed", async () => {
    withLocks();
    const { h, open, mine, other, button, user } = await closing();
    const start = button(`Start ${mine.name}`);
    const second = button(`Start ${other.name}`);
    await user.click(start);
    expect(button(`Starting ${mine.name}…`)).toHaveTextContent("Starting…");
    expect(button(`Starting ${mine.name}…`)).toHaveAttribute("aria-busy", "true");
    expect(second).toBeDisabled();
    await user.click(start);
    // from the palette, or a press the page had not drawn yet
    void h.store.getState().startPhone(mine.key);
    expect(h.store.getState().message).toBeNull();
    void h.store.getState().startPhone(other.key);
    expect(h.store.getState().message?.text).toBe(`${mine.name} is starting. Wait a moment.`);
    expect(open).not.toHaveBeenCalled();
    h.store.setState({ closing: false });
    await until(() => h.store.getState().phone !== null);
    await new Promise((ok) => setTimeout(ok, 100));
    expect(open.mock.calls.map(([key]) => key)).toEqual([mine.key]);
    expect(h.store.getState().phone?.key).toBe(mine.key);
    expect(h.store.getState().starting).toBeNull();
  });

  it("offers no reset meanwhile, and says why", async () => {
    const { h, reset, mine, other, button, user } = await closing();
    await user.click(button(`Start ${mine.name}`));
    await user.click(button(`Actions for ${other.name}`));
    const menu = await screen.findByRole("menu");
    expect(menu).toHaveTextContent(`${mine.name} is starting. Wait a moment.`);
    for (const item of within(menu).getAllByRole("menuitem"))
      expect(item, item.textContent).toHaveAttribute("aria-disabled", "true");
    // a phone that has a memory has the item, greyed with the others
    expect(other.memory).toBe(true);
    expect(within(menu).getByRole("menuitem", { name: "Reset to factory state…" })).toBeInTheDocument();
    // asked all the same, it is refused in words
    expect(await h.store.getState().reset(other.key)).toBe(false);
    expect(reset).not.toHaveBeenCalled();
    expect(h.store.getState().message?.text).toBe(`${other.name} was not reset: ${mine.name} is starting`);
  });

  // the phone's module may take the place of the one that would have been given the files
  it("holds an import until it is through, and says so in one line", async () => {
    const { h, core, open, mine, button, user } = await closing();
    const taken = vi.spyOn(core, "importFiles");
    await user.click(button(`Start ${mine.name}`));
    const zip = { file: new File(["x"], "mine.zip"), path: "mine.zip" };
    h.store.getState().importFiles([zip], "images");
    expect(h.store.getState().message?.text).toBe(`The import begins once ${mine.name} has started`);
    await new Promise((ok) => setTimeout(ok, 200));
    expect(taken).not.toHaveBeenCalled();
    h.store.setState({ closing: false });
    await until(() => taken.mock.calls.length > 0);
    expect(taken.mock.calls).toEqual([[[zip], "images"]]);
    expect(open.mock.calls.map(([key]) => key)).toEqual([mine.key]);
  });

  it("opens no Configure meanwhile, and says why", async () => {
    const { h, mine, other, button, user } = await closing();
    await user.click(button(`Start ${mine.name}`));
    const said = `${mine.name} is starting. Wait a moment.`;
    h.store.getState().openSheet({ kind: "configure", key: other.key });
    expect(h.store.getState().sheet).toBeNull();
    expect(h.store.getState().message?.text).toBe(said);
    h.store.getState().say("Something else");
    h.store.getState().configureNew(other.image ?? "");
    expect(h.store.getState().flow.configuring).toBe(false);
    expect(h.store.getState().message?.text).toBe(said);
  });

  // a start that fails is over: the next Start, the same phone's or another's, is taken
  it("is taken again after a start whose image the core refused", async () => {
    const { h, open, mine, other, button, user } = await closing();
    open.mockImplementationOnce(() => Promise.reject(new Error("the flash image is damaged")));
    await user.click(button(`Start ${mine.name}`));
    h.store.setState({ closing: false });
    await until(() => open.mock.calls.length === 1 && h.store.getState().starting === null);
    expect(h.store.getState().phone?.state).toEqual({ refused: ["the flash image is damaged"] });
    h.store.getState().stop(true);
    await until(() => h.store.getState().phone === null && !h.store.getState().closing);
    await user.click(await screen.findByRole("button", { name: `Start ${other.name}` }));
    await until(() => h.store.getState().phone?.key === other.key);
    expect(open.mock.calls.map(([key]) => key)).toEqual([mine.key, other.key]);
  });

  it("is taken again after a start whose image is gone", async () => {
    const { h, open, mine, other, button, user } = await closing();
    const lib = h.store.getState().library;
    if (!lib) throw new Error("no library");
    await user.click(button(`Start ${mine.name}`));
    // gone while the phone before was being closed: the library listed after it says so
    const why = "its flash image is gone";
    h.store.setState({
      library: { ...lib, phones: lib.phones.map((p) => (p.key === mine.key ? { ...p, image: null, why } : p)) },
      closing: false,
    });
    await until(() => h.store.getState().starting === null);
    expect(h.store.getState().message?.text).toBe(`${mine.name} cannot start: ${why}`);
    expect(open).not.toHaveBeenCalled();
    await user.click(button(`Start ${other.name}`));
    await until(() => h.store.getState().phone?.key === other.key);
    expect(open.mock.calls.map(([key]) => key)).toEqual([other.key]);
  });
});
