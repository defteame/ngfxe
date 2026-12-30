// SPDX-License-Identifier: MPL-2.0
// Full screen's quiet notices: on a quiet page (the kit's room, `quiet`) a notice that is no error is held and
// counted unseen, not toasted; the menu lists, sees and clears them.

import { act, fireEvent, render, screen } from "@testing-library/react";
import { toast as sonner } from "sonner";
import { afterEach, describe, expect, it, vi } from "vitest";

import { notify, seeHeldNotices, setToastRoom, Toaster, useHeldNotices } from "@ngfxe/ui-kit/components/sonner";
import { HeldNotices } from "./HeldNotices";

const room = (quiet: boolean) => ({
  stage: { left: 0, top: 0, width: 390, height: 844 },
  clear: () => true,
  bar: { left: 0, top: 0, width: 390, height: 48 },
  beside: null,
  quiet,
});

function Count() {
  return <output data-testid="unseen">{useHeldNotices().unseen}</output>;
}

afterEach(() => {
  setToastRoom(null);
  seeHeldNotices(true);
  sonner.dismiss();
});

describe("the quiet notices", () => {
  it("are held on a quiet page, an error not; the menu's list sees them and Clear lets them go", () => {
    const shown = vi.fn();
    setToastRoom(room(true));
    render(<Count />);
    act(() => {
      notify.success("Sent to your downloads", { description: "screen-000001.png · 2.8 KB" });
      notify.info("The phone sent multimedia message 3", { action: { label: "Show", onClick: shown } });
    });
    expect(screen.getByTestId("unseen").textContent).toBe("2");
    // an error: a toast (its id sonner's, no held one's)
    const ids: (string | number)[] = [];
    act(() => {
      ids.push(notify.error("The storage is full: nothing was written"));
    });
    expect(ids.some((x) => typeof x === "string" && x.startsWith("held-"))).toBe(false);
    expect(screen.getByTestId("unseen").textContent).toBe("2");
    // the menu's list: the last first, seen as it shows
    render(<HeldNotices />);
    const items = screen.getAllByRole("listitem").map((li) => li.textContent);
    expect(items[0]).toContain("multimedia message 3");
    expect(items[1]).toContain("screen-000001.png · 2.8 KB");
    expect(screen.getByTestId("unseen").textContent).toBe("0");
    fireEvent.click(screen.getByRole("button", { name: "Show" }));
    expect(shown).toHaveBeenCalledOnce();
    expect(screen.getAllByRole("listitem")).toHaveLength(1);
    fireEvent.click(screen.getByRole("button", { name: "Clear" }));
    expect(screen.queryByRole("listitem")).toBeNull();
  });

  it("are let go by an error said in their place", () => {
    setToastRoom(room(true));
    render(<Count />);
    act(() => {
      notify.success("Sent to your downloads", { id: "snapshot", description: "snap-000001.snap · 900 B" });
      notify.success("Sent to your downloads", { description: "screen-000001.png · 2.8 KB" });
    });
    expect(screen.getByTestId("unseen").textContent).toBe("2");
    act(() => {
      notify.error("The snapshot went only to your downloads", { id: "snapshot" });
    });
    expect(screen.getByTestId("unseen").textContent).toBe("1");
    render(<HeldNotices />);
    expect(screen.getAllByRole("listitem").map((li) => li.textContent)).toEqual([
      expect.stringContaining("screen-000001.png · 2.8 KB"),
    ]);
  });

  it("have those with them that were on the page as it became quiet, an error not", () => {
    setToastRoom(room(false));
    render(<Toaster theme="dark" />);
    render(<Count />);
    const [show, id] = [vi.fn(), "snapshot"];
    let gone: string | number = "";
    act(() => {
      gone = notify.info("Gone again");
      notify.success("Snapshot saved", { id, action: { label: "Show", onClick: show } });
      notify.error("The storage is full: nothing was written");
    });
    const toasts = () => sonner.getToasts().map((t) => ("title" in t ? t.title : ""));
    expect(toasts()).toHaveLength(3);
    act(() => {
      notify.dismiss(gone);
    });
    // as a phone's page is turned: another room, its stage quiet
    act(() => {
      setToastRoom(null);
      setToastRoom(room(true));
    });
    expect(toasts()).toEqual(["The storage is full: nothing was written"]);
    expect(screen.getByTestId("unseen").textContent).toBe("1");
    render(<HeldNotices />);
    fireEvent.click(screen.getByRole("button", { name: "Show" }));
    expect(show).toHaveBeenCalledOnce();
  });

  it("are toasts where the page is not quiet", () => {
    setToastRoom(room(false));
    render(<Count />);
    act(() => {
      notify.success("Sent to your downloads", { description: "screen-000002.png · 2.8 KB" });
    });
    expect(screen.getByTestId("unseen").textContent).toBe("0");
  });
});
