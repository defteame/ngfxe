// SPDX-License-Identifier: MPL-2.0
// The desktop programs' update notice: what it shows of each state for each program (a newer version with Update and
// Later, the page alone for a copy that cannot update itself, the progress with Cancel, Restart now, a failure and why,
// the update reported once after the restart), and the card itself: its buttons ask the store, a refusal is shown.

import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";

import {
  ANDROID,
  askOf,
  NGFXE,
  STUDIO,
  UPDATE_WORDS,
  UpdateNotice,
  noticeOf,
  type UpdateAskView,
  type UpdateView,
} from "./update";

afterEach(cleanup);

const PAGE = "https://github.com/defteame/ngfxe/releases/tag/v0.1.3";
const idle: UpdateView = {
  current: "0.1.2",
  check: true,
  dismissed: null,
  updated: null,
  failed: null,
  answer: null,
  phase: { state: "idle" },
};
const at = (phase: UpdateView["phase"], more: Partial<UpdateView> = {}): UpdateView => ({ ...idle, ...more, phase });
const available = at({ state: "available", version: "0.1.3", page: PAGE, size: 31_200_000, manual: null });

describe("the notice's states", () => {
  it("says nothing while nothing is newer, or the check is off, or for a build that never asks", () => {
    expect(noticeOf(idle, NGFXE)).toBeNull();
    expect(noticeOf(at({ state: "checking" }), NGFXE)).toBeNull();
    expect(noticeOf(at({ state: "off" }, { current: null }), NGFXE)).toBeNull();
  });

  it("offers a newer version with its notes, Update and Later — Later puts that version off", () => {
    const n = noticeOf(available, NGFXE);
    expect(n?.title).toBe("ngfxe 0.1.3 is available");
    expect(n?.body).toBe("A 31.2 MB download.");
    expect(n?.notes).toBe(true);
    expect(n?.actions).toEqual([
      { label: "Update", ask: { do: "download" }, primary: true },
      { label: "Later", ask: { do: "dismiss", version: "0.1.3" } },
    ]);
    expect(noticeOf({ ...available, dismissed: "0.1.3" }, NGFXE)).toBeNull();
    // a newer one than the one put off is offered again
    expect(noticeOf({ ...available, dismissed: "0.1.2" }, NGFXE)?.kind).toBe("available");
    expect(noticeOf(available, STUDIO)?.title).toBe("The firmware studio 0.1.3 is available");
  });

  it("offers the release's page alone to a copy that cannot update itself, saying why", () => {
    for (const [manual, why] of [
      ["installed", "Installed copy: update from the download page."],
      ["read_only", "Folder is read-only: update from the download page."],
      ["unchecked", "No checksum published: update from the download page."],
    ] as const) {
      const n = noticeOf(at({ state: "available", version: "0.1.3", page: PAGE, size: 0, manual }), NGFXE);
      expect(n?.kind).toBe("manual");
      expect(n?.body).toBe(why);
      expect(n?.actions[0]).toEqual({ label: "Download page", ask: { do: "page" }, primary: true });
    }
  });

  it("offers the file of an app the system installs, which the browser downloads", () => {
    const app = at({ state: "available", version: "0.5.1", page: PAGE, size: 58_000_000, manual: "browser" });
    const n = noticeOf(app, ANDROID);
    expect(n?.title).toBe("ngfxe 0.5.1 for Android is available");
    expect(n?.body).toBe("Your browser downloads it. Open the file to install it: your phones stay.");
    expect(n?.notes).toBe(true);
    expect(n?.actions).toEqual([
      { label: "Download", ask: { do: "download" }, primary: true },
      { label: "Later", ask: { do: "dismiss", version: "0.5.1" } },
    ]);
    expect(noticeOf({ ...app, dismissed: "0.5.1" }, ANDROID)).toBeNull();
    expect([askOf(null), askOf("browser"), askOf("installed")].map((a) => a.do)).toEqual([
      "download",
      "download",
      "page",
    ]);
  });

  it("shows the download's progress with Cancel, then its check, then Restart now", () => {
    const d = noticeOf(
      at({ state: "downloading", version: "0.1.3", page: PAGE, done: 5_000_000, total: 31_200_000 }),
      NGFXE,
    );
    expect(d?.title).toBe("Downloading ngfxe 0.1.3…");
    expect(d?.progress).toEqual({ done: 5_000_000, total: 31_200_000 });
    expect(d?.actions).toEqual([{ label: "Cancel", ask: { do: "cancel" } }]);
    // shown even for a version put off: the person asked for it
    const put = at({ state: "downloading", version: "0.1.3", page: PAGE, done: 1, total: 2 }, { dismissed: "0.1.3" });
    expect(noticeOf(put, NGFXE)?.kind).toBe("downloading");
    expect(noticeOf(at({ state: "verifying", version: "0.1.3", page: PAGE }), STUDIO)?.title).toBe(
      "Checking and unpacking the firmware studio 0.1.3…",
    );
    const r = noticeOf(
      at({ state: "ready", version: "0.1.3", page: PAGE }),
      NGFXE,
      null,
      "The running phone is stopped first, its state kept.",
    );
    expect(r?.title).toBe("ngfxe 0.1.3 is ready");
    expect(r?.body).toBe(
      "Applied at the next start, or restart now. The running phone is stopped first, its state kept.",
    );
    expect(r?.actions[0]).toEqual({ label: "Restart now", ask: { do: "restart" }, primary: true });
    // Later: hidden here; the next start puts it in place
    expect(r?.actions[1]).toEqual({ label: "Later", ask: null });
    expect(noticeOf(at({ state: "ready", version: "0.1.3", page: PAGE }), NGFXE, "0.1.3")).toBeNull();
  });

  it("says why an update failed, with Try again and the page", () => {
    const f = noticeOf(
      at({
        state: "failed",
        version: "0.1.3",
        page: PAGE,
        why: "the download did not match its checksum and was deleted",
      }),
      NGFXE,
    );
    expect(f?.title).toBe("The update to 0.1.3 failed");
    expect(f?.body).toBe("the download did not match its checksum and was deleted.");
    expect(f?.actions.map((a) => a.ask?.do)).toEqual(["download", "page"]);
    const placed = noticeOf({ ...idle, failed: "C:\\ngfxe\\README.txt could not be renamed: in use." }, STUDIO);
    expect(placed?.kind).toBe("not_placed");
    expect(placed?.title).toBe("Update not installed");
    expect(placed?.body).toBe("C:\\ngfxe\\README.txt could not be renamed: in use.");
    expect(placed?.actions).toEqual([{ label: "OK", ask: { do: "seen" }, primary: true }]);
  });

  it("says once, after the restart, that the program was updated", () => {
    const u = noticeOf({ ...idle, current: "0.1.3", updated: "0.1.3" }, NGFXE);
    expect(u?.title).toBe("ngfxe was updated to 0.1.3");
    expect(u?.body).toBeNull();
    expect(u?.actions[0]?.ask).toEqual({ do: "seen" });
  });
});

describe("the notice on screen", () => {
  it("asks the store from its buttons and shows a refusal", async () => {
    const asked: UpdateAskView[] = [];
    const { rerender } = render(
      <UpdateNotice
        status={available}
        name={NGFXE}
        onAsk={(a) => {
          asked.push(a);
          return Promise.resolve(a.do === "page" ? "no browser" : null);
        }}
      />,
    );
    expect(screen.getByRole("status").getAttribute("data-update")).toBe("available");
    expect(screen.getByText("ngfxe 0.1.3 is available")).toBeTruthy();
    fireEvent.click(screen.getByText(UPDATE_WORDS.update));
    fireEvent.click(screen.getByText(UPDATE_WORDS.notes));
    expect(asked).toEqual([{ do: "download" }, { do: "page" }]);
    expect(await screen.findByText("no browser")).toBeTruthy();
    rerender(
      <UpdateNotice
        status={at({ state: "downloading", version: "0.1.3", page: PAGE, done: 10, total: 40 })}
        name={NGFXE}
        onAsk={() => Promise.resolve(null)}
      />,
    );
    // the kit's progress bar, in hundredths, its words the bytes
    const bar = screen.getByRole("progressbar");
    expect(bar.getAttribute("aria-valuenow")).toBe("25");
    expect(bar.getAttribute("aria-valuetext")).toBe("10 B of 40 B (25 %)");
    expect(screen.getByText("10 B of 40 B (25 %)")).toBeTruthy();
  });

  it("hides a ready notice closed here, and shows nothing without a state", () => {
    const ready = at({ state: "ready", version: "0.1.3", page: PAGE });
    const { container, rerender } = render(
      <UpdateNotice status={ready} name={NGFXE} onAsk={() => Promise.resolve(null)} />,
    );
    fireEvent.click(screen.getByText(UPDATE_WORDS.later));
    expect(container.querySelector("[data-update]")).toBeNull();
    rerender(<UpdateNotice status={null} name={NGFXE} onAsk={() => Promise.resolve(null)} />);
    expect(container.querySelector("[data-update]")).toBeNull();
  });
});
