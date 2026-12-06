// SPDX-License-Identifier: MPL-2.0
// The running phone's Logs section on the demo core: *Developer lines* (the hardware model's repeated checks hidden or
// grouped), identical lines counted, and Copy and Save taking every line as printed.

import { act, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import { DEV_DETAILS_KEY } from "../../../store/log";
import { type Harness } from "../../../test/harness";
import { runningPhone } from "../../../test/app";

const L1C = (v: string, bits: string) =>
  `[L1c] fake.FAKEWAKE (+0x042): wrote 0x${v}, bits 0x${bits} are outside the declared contract 0x0000000F  (pc=0x0001F491)`;

async function phone(kept: Record<string, string> = {}): Promise<Harness> {
  const h = await runningPhone("dies/ab12-0100/r3/final.nor", { kept });
  act(() => {
    h.store.getState().setMenu(true, "logs");
  });
  return h;
}

/** Lines into the phone's log, as the store takes them (a line each, the view told at the frame). */
function print(h: Harness, lines: string[]) {
  act(() => {
    const book = h.store.getState().logBook;
    for (const l of lines) book.add(l, Date.now());
    book.flush();
  });
}

/** The wake-up's line as the firmware writes it: the whole time into a register whose model keeps four bits. */
function wakeUps(n: number): string[] {
  const values: [string, string][] = [
    ["0000FFFF", "0000FFF0"],
    ["000003C2", "000003C0"],
    ["0000387E", "00003870"],
  ];
  return Array.from({ length: n }, (_, i) => {
    const [v, b] = values[i % 3] ?? ["0", "0"];
    return L1C(v, b);
  });
}

const log = () => screen.getByRole("log");
const lines = () => [...log().querySelectorAll("[data-log-line]")];

describe("the Logs section", () => {
  it("hides the developer's lines, saying how many, and keeps a person's lines with their counts", async () => {
    const h = await phone();
    print(h, [
      "NET  the phone is not registered: call failed",
      ...wakeUps(1284),
      "NET  the phone is not registered: call failed",
    ]);
    const switchEl = screen.getByRole("switch", { name: "Developer lines" });
    expect(switchEl).not.toBeChecked();
    // in the Log group, before the log; the count is its note
    expect(within(screen.getByRole("region", { name: "Log" })).getByRole("switch")).toBe(switchEl);
    expect(switchEl.compareDocumentPosition(log()) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(log().textContent).not.toContain("[L1c]");
    const net = lines().find((l) => l.textContent.startsWith("NET  the phone is not registered"));
    expect(net).toBeDefined();
    expect(within(net as HTMLElement).getByText("×2")).toBeInTheDocument();
    expect(screen.getByText(/^1,284 developer lines hidden$/)).toBeInTheDocument();
    expect(switchEl).toHaveAccessibleDescription("1,284 developer lines hidden");
    expect(h.store.getState().devDetails).toBe(false);
  });

  it("shows them collapsed with a count once switched on, their values on demand, and remembers the switch", async () => {
    const h = await phone();
    const user = userEvent.setup();
    print(h, wakeUps(1284));
    // the switch shows them
    await user.click(screen.getByRole("switch", { name: "Developer lines" }));
    expect(screen.getByRole("switch", { name: "Developer lines" })).toBeChecked();
    expect(h.deps.stored.get(DEV_DETAILS_KEY)).toBe("on");
    expect(screen.queryByText(/developer lines? hidden/)).not.toBeInTheDocument();
    const shown = lines().filter((l) => l.textContent.includes("[L1c]"));
    expect(shown).toHaveLength(1);
    expect(shown[0]?.textContent).toContain(L1C("0000FFFF", "0000FFF0"));
    const more = screen.getByRole("button", { name: "and 1,283 more like it" });
    expect(more).toHaveAttribute("aria-expanded", "false");
    await user.click(more);
    expect(more).toHaveAttribute("aria-expanded", "true");
    const values = within(log()).getByRole("list");
    expect(
      within(values)
        .getAllByRole("listitem")
        .map((li) => li.textContent),
    ).toEqual(["0x0000FFFF ×428", "0x000003C2 ×428", "0x0000387E ×428"]);
    // more of them: the count moves, still one line
    print(h, wakeUps(3));
    expect(screen.getByRole("button", { name: "and 1,286 more like it" })).toBeInTheDocument();
    expect(lines().filter((l) => l.textContent.includes("[L1c]"))).toHaveLength(1);
    // switched off again: hidden, and said
    await user.click(screen.getByRole("switch", { name: "Developer lines" }));
    expect(h.deps.stored.get(DEV_DETAILS_KEY)).toBe("off");
    expect(log().textContent).not.toContain("[L1c]");
    expect(screen.getByText(/^1,287 developer lines hidden/)).toBeInTheDocument();
  });

  it("starts with the switch as this browser kept it", async () => {
    await phone({ [DEV_DETAILS_KEY]: "on" });
    expect(screen.getByRole("switch", { name: "Developer lines" })).toBeChecked();
  });

  it("copies and saves every line as printed, developer lines among them, and says so", async () => {
    const h = await phone();
    const user = userEvent.setup();
    print(h, wakeUps(4));
    // no line restates what Copy and Save do
    expect(screen.queryByText(/every line as printed/)).toBeNull();
    const written = vi.fn((_: string) => Promise.resolve());
    Object.defineProperty(navigator, "clipboard", { configurable: true, value: { writeText: written } });
    await user.click(screen.getByRole("button", { name: "Copy" }));
    const text = written.mock.calls[0]?.[0] ?? "";
    expect(text.split("\n").filter((l) => l.startsWith("[L1c]"))).toHaveLength(4);
    expect(text).toBe(h.store.getState().logText());
    await vi.waitFor(() => {
      expect(h.store.getState().notice?.text).toBe("Log copied");
    });
    await user.click(screen.getByRole("button", { name: "Save" }));
    const saved = h.deps.saved.at(-1);
    expect(saved?.name).toMatch(/-log-\d{8}-\d{6}\.txt$/);
    expect(await saved?.blob.text()).toBe(text);
  });
});
