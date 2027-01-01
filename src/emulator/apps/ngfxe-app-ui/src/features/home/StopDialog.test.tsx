// SPDX-License-Identifier: MPL-2.0
// Stop's dialog on the demo core (every path that stops a running phone asks): its rows and their order, each choice
// done as it says, what is said when one fails, and the rows standing still while the phone changes under the dialog.
// Each phone runs on the tests' clock (`../../test/clock.ts`), so ticks, the power key's second, a snapshot's listing
// and a stop's files come as the waits move the clock, never by the host's speed.

import { act, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { App } from "../../app/App";
import { createMockCore, type MockOptions } from "../../core/mock";
import type { Core, CoreEvents } from "../../core/types";
import { freeze, onTestsClock, person, runningOn, settle, settled } from "../../test/clock";
import { renderIn, started, type Harness } from "../../test/harness";
import { STOP_ARM_MS } from "./stopChoices";

onTestsClock();

/** The demo's phone `key` running, the page on it, on the tests' clock. */
async function phone(
  key = "phone:everyday",
  opts: MockOptions = { tickMs: 20 },
  core: Core = createMockCore(opts),
): Promise<Harness> {
  const h = await started(opts, core);
  renderIn(h, <App />);
  freeze();
  await settled(() => h.store.getState().powerOn(key));
  await runningOn(h);
  return h;
}

/** The dialog, asked by the top bar's way Home. */
async function asked(user: ReturnType<typeof person>): Promise<HTMLElement> {
  await user.click(screen.getByRole("button", { name: "All phones" }));
  return screen.findByRole("alertdialog", { name: "Stop this phone?" });
}

/** The dialog's choices, in the page's order: each row's name (its title). */
function choices(dialog: HTMLElement): string[] {
  return [...dialog.querySelectorAll<HTMLElement>("[data-stop-choice]")].map(
    (b) => document.getElementById(b.getAttribute("aria-labelledby") ?? "")?.textContent ?? "",
  );
}

/** What a browser's core says of a snapshot its storage refused, the download being there. */
const ONLY_DOWNLOADED = "The snapshot went only to your downloads: this browser's storage is full";

/** A demo core whose phone isn't being saved for `why` while that says something, and whose storage refuses its
 *  snapshots; as in a browser, each comes as a download first where `downloads`, and is said to be there alone. */
function refusing(opts: MockOptions, downloads: boolean) {
  const core = createMockCore({ ...opts, fail: "snapshot" });
  const refusal = { why: "this browser's storage is full", gone: false };
  const files: ((d: CoreEvents["download"]) => void)[] = [];
  const lists: ((l: CoreEvents["library"]) => void)[] = [];
  const on = core.on.bind(core);
  const command = core.command.bind(core);
  const taught: Core = Object.assign(core, {
    on<K extends keyof CoreEvents>(event: K, cb: (e: CoreEvents[K]) => void) {
      if (event === "status") {
        return on("status", (s) => {
          cb({ ...s, not_kept: refusal.why, files_gone: refusal.gone } as CoreEvents[K]);
        });
      }
      if (event === "notice" && downloads) {
        return on("notice", (n) => {
          cb({ ...n, text: n.error ? ONLY_DOWNLOADED : n.text } as CoreEvents[K]);
        });
      }
      if (event === "download") files.push(cb as (d: CoreEvents["download"]) => void);
      if (event === "library") lists.push(cb as (l: CoreEvents["library"]) => void);
      return on(event, cb);
    },
    command(c: Parameters<Core["command"]>[0]) {
      if (downloads && c.cmd === "save_snapshot")
        for (const f of files) f({ name: "snap-lle-20261226-100000.snap", blob: new Blob(["s"]) });
      command(c);
    },
  });
  /** The core lists the library as `listing`. */
  const list = (listing: CoreEvents["library"]) => {
    for (const f of lists) f(listing);
  };
  return { core: taught, refusal, list };
}

describe("Stop's dialog", () => {
  it("asks first, always: each choice a row that says what is kept, the recommended one first and focused", async () => {
    const h = await phone();
    const user = person();
    const ask = await asked(user);
    // no line under the title: each row says what is kept
    expect(ask).not.toHaveTextContent("Each choice says what is kept");
    expect(choices(ask)).toEqual([
      "Switch off and stop",
      "Stop now",
      "Save snapshot and stop",
      "Stop and delete this phone instance",
    ]);
    // real buttons, each named by its title and described by its line
    const off = within(ask).getByRole("button", { name: "Switch off and stop" });
    expect(off).toHaveAccessibleDescription("Shuts down first; everything saved is kept.");
    expect(within(ask).getByRole("button", { name: "Stop now" })).toHaveAccessibleDescription(
      "What it saved stays; anything open is lost.",
    );
    // its sign the one every Stop has: the filled square
    expect(within(ask).getByRole("button", { name: "Stop now" }).querySelector('[data-slot="stop-icon"]')).toHaveClass(
      "fill-current",
    );
    expect(within(ask).getByRole("button", { name: "Save snapshot and stop" })).toHaveAccessibleDescription(
      "Saves this moment, then stops.",
    );
    const gone = within(ask).getByRole("button", { name: "Stop and delete this phone instance" });
    expect(gone).toHaveAccessibleDescription(
      "Deletes it and everything in it; can't be undone. Its flash image stays.",
    );
    // the recommended one: first, marked, with the focus — never the destructive one, which stands apart
    expect(off).toHaveAttribute("data-default");
    expect(within(off).getByText("Recommended")).toBeInTheDocument();
    expect(ask.querySelectorAll("[data-default]")).toHaveLength(1);
    expect(document.activeElement).toBe(off);
    expect(gone.closest('[role="group"]')).toHaveAccessibleName("Stop and keep nothing");
    expect(off.closest('[role="group"]')).toHaveAccessibleName("Stop and keep this phone instance");
    // Escape cancels; so does Cancel
    await user.keyboard("{Escape}");
    await waitFor(() => {
      expect(screen.queryByRole("alertdialog")).toBeNull();
    });
    expect(h.store.getState().phone?.state).toBe("running");
    await user.click(within(await asked(user)).getByRole("button", { name: "Cancel" }));
    await waitFor(() => {
      expect(screen.queryByRole("alertdialog")).toBeNull();
    });
    expect(h.store.getState().phone?.state).toBe("running");
    // the palette's command, the Phone menu's and the window's shortcut ask the same
    act(() => {
      h.store.getState().runCommand("close");
    });
    const again = await screen.findByRole("alertdialog", { name: "Stop this phone?" });
    await user.click(within(again).getByRole("button", { name: "Stop now" }));
    expect(await screen.findByRole("list", { name: "Phone instances" })).toBeInTheDocument();
    expect(h.store.getState().phone).toBeNull();
    await waitFor(() => {
      expect(h.store.getState().message?.text).toBe("Stopped: Everyday phone is saved");
    });
  });

  it("given up, gives the keyboard to the phone where a pointer asked, to its button where a key did", async () => {
    await phone();
    const user = person();
    const keys = screen.getByRole("application");
    const gone = async (to: HTMLElement) => {
      await waitFor(() => {
        expect(screen.queryByRole("alertdialog")).toBeNull();
      });
      await waitFor(() => {
        expect(to).toHaveFocus();
      });
    };
    await user.click(within(await asked(user)).getByRole("button", { name: "Cancel" }));
    await gone(keys);
    await asked(user);
    await user.keyboard("{Escape}");
    await gone(keys);
    const home = screen.getByRole("button", { name: "All phones" });
    home.focus();
    await user.keyboard("{Enter}");
    const again = await screen.findByRole("alertdialog", { name: "Stop this phone?" });
    await user.click(within(again).getByRole("button", { name: "Cancel" }));
    await gone(home);
  });

  it("goes Home, from a phone started on its model's page too", async () => {
    const h = await started({ tickMs: 20 }, createMockCore({ tickMs: 20 }));
    renderIn(h, <App />);
    freeze();
    const user = person();
    // its model's page: its image's Start, then the new phone's dialog's
    await user.click(await screen.findByRole("button", { name: "Photo Phone (CD-34)" }));
    await user.click(await screen.findByRole("button", { name: /^Start a new phone instance from V 02\.00/ }));
    const dialog = await screen.findByRole("dialog", { name: "New phone instance" });
    await user.click(within(dialog).getByRole("button", { name: "Start" }));
    await runningOn(h);
    expect(h.store.getState().route).toBe("model");
    await user.click(within(await asked(user)).getByRole("button", { name: "Stop now" }));
    // Home: Start new and Saved, the phone among the saved, the stopped line said there
    const saved = await screen.findByRole("list", { name: "Phone instances" });
    expect(screen.getByRole("list", { name: "Start new" })).toBeInTheDocument();
    expect(within(saved).getByRole("listitem", { name: "Photo Phone V 02.00" })).toBeInTheDocument();
    expect(h.store.getState().route).toBe("home");
    await waitFor(() => {
      expect(h.store.getState().message?.text).toBe("Stopped: Photo Phone V 02.00 is saved");
    });
  });

  it("walks the choices by the keyboard in their order, the one that keeps nothing after the safe ones, then Cancel", async () => {
    const h = await phone();
    const user = person();
    const ask = await asked(user);
    const order = ["off"];
    for (let i = 0; i < 4; i++) {
      await user.tab();
      const el = document.activeElement as HTMLElement;
      order.push(el.dataset.stopChoice ?? el.textContent);
    }
    expect(order).toEqual(["off", "now", "snapshot", "delete", "Cancel"]);
    // and round again to the default: the dialog holds the focus
    await user.tab();
    expect(document.activeElement).toBe(within(ask).getByRole("button", { name: "Switch off and stop" }));
    // Enter alone takes the safe default: the phone's own switching off
    const cmd = vi.spyOn(h.core, "command");
    await user.keyboard("{Enter}");
    expect(cmd).toHaveBeenCalledWith({ cmd: "power" });
    expect(await within(ask).findByRole("status")).toHaveTextContent("Shutting down…");
    // while it switches off the choices wait, where they stood
    for (const b of ask.querySelectorAll<HTMLButtonElement>("[data-stop-choice]")) expect(b).toBeDisabled();
    expect(await screen.findByRole("list", { name: "Phone instances" }, { timeout: 8000 })).toBeInTheDocument();
    expect(h.store.getState().phone).toBeNull();
    expect(h.store.getState().library?.phones.some((p) => p.key === "phone:everyday")).toBe(true);
  });

  it("offers no switching off where the power key switches the phone's telephone alone", async () => {
    await phone("phone:communicator", { tickMs: 20, skins: "communicator" });
    expect(choices(await asked(person()))).toEqual([
      "Stop now",
      "Save snapshot and stop",
      "Stop and delete this phone instance",
    ]);
  });

  it("Save snapshot and stop names the snapshot by the time, then stops", async () => {
    const h = await phone();
    const user = person();
    await user.click(within(await asked(user)).getByRole("button", { name: "Save snapshot and stop" }));
    expect(await screen.findByRole("list", { name: "Phone instances" })).toBeInTheDocument();
    await act(async () => {
      await h.store.getState().listSnapshots("phone:everyday");
    });
    expect(
      (h.store.getState().snapshotsOf["phone:everyday"] ?? []).some((x) =>
        /^Before it stopped \(\d{4}-\d\d-\d\d \d\d:\d\d\)$/.test(x.name),
      ),
    ).toBe(true);
  });

  it("reads for a phone already switched off: Stop now first, losing nothing; no switching off to offer", async () => {
    const h = await phone();
    act(() => {
      h.store.getState().runCommand("power");
    });
    await waitFor(
      () => {
        expect(h.store.getState().phone?.status.powered).toBe(false);
      },
      { timeout: 8000 },
    );
    const user = person();
    const ask = await asked(user);
    expect(ask).not.toHaveTextContent("is switched off");
    expect(choices(ask)).toEqual(["Stop now", "Save snapshot and stop", "Stop and delete this phone instance"]);
    const now = within(ask).getByRole("button", { name: "Stop now" });
    expect(now).toHaveAttribute("data-default");
    expect(now).toHaveAccessibleDescription("Nothing is lost.");
    expect(document.activeElement).toBe(now);
  });

  it("a phone that keeps no memory says everything since it started goes; an image run as it is has nothing to delete", async () => {
    const h = await started();
    renderIn(h, <App />);
    freeze();
    await screen.findByRole("list", { name: "Phone instances" });
    act(() => {
      h.store.getState().setDraft({ keep_state: false });
    });
    await settled(() => h.store.getState().powerOn("dies/ab12-0100/r3/final.nor"));
    await runningOn(h);
    const user = person();
    const ask = await asked(user);
    expect(choices(ask)).toEqual(["Stop now", "Save snapshot and stop"]);
    expect(within(ask).getByRole("button", { name: "Stop now" })).toHaveAccessibleDescription(
      "Everything since it started is lost; snapshots stay.",
    );
    expect(within(ask).queryByRole("button", { name: "Switch off and stop" })).toBeNull();
    expect(within(ask).queryByRole("button", { name: "Stop and delete this phone instance" })).toBeNull();
    await user.click(within(ask).getByRole("button", { name: "Cancel" }));
    expect(h.store.getState().phone?.state).toBe("running");
    await user.click(within(await asked(user)).getByRole("button", { name: "Stop now" }));
    expect(await screen.findByRole("list", { name: "Phone instances" })).toBeInTheDocument();
    expect(h.store.getState().phone).toBeNull();
  });

  it("Stop and delete this phone instance: unarmed at first, then the instance stopped and gone, its flash image there", async () => {
    const h = await phone();
    const image = h.store.getState().library?.phones.find((p) => p.key === "phone:everyday")?.image;
    expect(image).toBe("dies/cd34-0200/r1/final.nor");
    const user = person();
    // the dialog's own clock (`performance.now`) held where it opened: its first moments last as long as this test
    // needs to click in them, however slowly a loaded host runs it (a click that came 600 ms late deleted the phone)
    const opened = performance.now();
    let late = 0;
    const clock = vi.spyOn(performance, "now").mockImplementation(() => opened + late);
    const ask = await asked(user);
    const gone = within(ask).getByRole("button", { name: "Stop and delete this phone instance" });
    // in the dialog's first moments it takes no click: one on its way elsewhere deletes nothing
    await user.click(gone);
    expect(h.store.getState().phone?.state).toBe("running");
    expect(screen.getByRole("alertdialog")).toBeInTheDocument();
    late = STOP_ARM_MS + 80;
    await user.click(gone);
    clock.mockRestore();
    // stopped at once; its row says it is being deleted and offers nothing meanwhile
    await waitFor(() => {
      expect(h.store.getState().phone).toBeNull();
    });
    await waitFor(() => {
      expect(h.store.getState().removing).toBeNull();
    });
    const s = h.store.getState();
    expect(s.library?.phones.some((p) => p.key === "phone:everyday")).toBe(false);
    expect(s.library?.images.some((i) => i.key === image)).toBe(true);
    expect(s.message).toEqual({ text: "Everyday phone is deleted. Its flash image stays.", error: false });
    expect(screen.queryByRole("listitem", { name: "Everyday phone" })).toBeNull();
  });

  it("says when the instance could not be deleted: it is stopped, and still listed with all it had", async () => {
    const h = await phone("phone:everyday", { tickMs: 20, fail: "delete" });
    await settled(() => h.store.getState().stopAndDelete());
    const s = h.store.getState();
    expect(s.phone).toBeNull();
    expect(s.removing).toBeNull();
    expect(s.library?.phones.some((p) => p.key === "phone:everyday")).toBe(true);
    expect(s.message).toEqual({
      text: "Everyday phone was not deleted: its folder is in use by another program",
      error: true,
    });
    // listed, and startable again
    const row = await screen.findByRole("listitem", { name: "Everyday phone" });
    expect(within(row).getByRole("button", { name: "Start Everyday phone" })).toBeEnabled();
  });

  it("says its row is being deleted, and offers nothing of it meanwhile", async () => {
    const h = await phone();
    const remove = vi.spyOn(h.core, "remove").mockImplementation(() => undefined);
    let deleting: Promise<void> = Promise.resolve();
    act(() => {
      deleting = h.store.getState().stopAndDelete();
    });
    const row = await screen.findByRole("listitem", { name: "Everyday phone" });
    await waitFor(() => {
      expect(within(row).getByRole("status")).toHaveTextContent("Deleting…");
    });
    expect(within(row).queryByRole("button", { name: "Start Everyday phone" })).toBeNull();
    expect(within(row).queryByRole("button", { name: "Actions for Everyday phone" })).toBeNull();
    // asked of the core once the stopped phone's files were written, never while it runs
    await waitFor(() => {
      expect(remove).toHaveBeenCalledWith("phone:everyday");
    });
    expect(h.store.getState().closing).toBe(false);
    // the core's answer: the phone no longer listed
    remove.mockRestore();
    act(() => {
      h.core.remove("phone:everyday");
    });
    await settle(deleting);
    expect(h.store.getState().removing).toBeNull();
    expect(screen.queryByRole("listitem", { name: "Everyday phone" })).toBeNull();
  });

  it("a phone that opens a list to be switched off isn't offered to do it by itself, and no words name that button", async () => {
    const h = await phone("phone:wide", { tickMs: 20, skins: "wide", fail: "snapshot" });
    const user = person();
    expect(choices(await asked(user))).toEqual([
      "Stop now",
      "Save snapshot and stop",
      "Stop and delete this phone instance",
    ]);
    for (const said of ["Snapshot not saved.", "Snapshot not saved again (2 tries)."]) {
      await user.click(within(screen.getByRole("alertdialog")).getByRole("button", { name: "Save snapshot and stop" }));
      await waitFor(() => {
        expect(screen.getByRole("alert")).toHaveTextContent(said);
      });
    }
    expect(screen.getByRole("alert")).toHaveTextContent("Stop now still keeps what the phone saved itself.");
    expect(h.store.getState().phone?.state).toBe("running");
  });

  it("a snapshot that could not be saved keeps the phone running, and the dialog says why — its choices as they were", async () => {
    const h = await phone("phone:everyday", { tickMs: 20, fail: "snapshot" });
    const user = person();
    const ask = await asked(user);
    const before = choices(ask);
    await user.click(within(ask).getByRole("button", { name: "Save snapshot and stop" }));
    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent("Snapshot not saved. The storage is full: nothing was written");
    expect(h.store.getState().phone?.state).toBe("running");
    const again = screen.getByRole("alertdialog", { name: "Stop this phone?" });
    // the reason stands over the choices, outside their scroll: the focused default scrolled into view on a short
    // window never takes it out of sight
    const scroller = again.querySelector("[data-stop-choices]");
    expect(scroller?.contains(alert)).toBe(false);
    expect(alert.compareDocumentPosition(scroller as Node)).toBe(Node.DOCUMENT_POSITION_FOLLOWING);
    expect(choices(again)).toEqual(before);
    // the focus on the default again, not on what failed
    await waitFor(() => {
      expect(document.activeElement).toBe(within(again).getByRole("button", { name: "Switch off and stop" }));
    });
    // a second failure says that it is one: never the same dialog back in silence
    await user.click(within(again).getByRole("button", { name: "Save snapshot and stop" }));
    await waitFor(() => {
      expect(screen.getByRole("alert")).toHaveTextContent(
        "Snapshot not saved again (2 tries). The storage is full: nothing was written. Stop now or Switch off and stop still keeps what the phone saved itself.",
      );
    });
    expect(h.store.getState().phone?.state).toBe("running");
    // another choice works as it says, and the problem is said no more
    await user.click(within(screen.getByRole("alertdialog")).getByRole("button", { name: "Stop now" }));
    expect(await screen.findByRole("list", { name: "Phone instances" })).toBeInTheDocument();
    expect(h.store.getState().stopProblem).toBeNull();
    expect(h.store.getState().library?.phones.some((p) => p.key === "phone:everyday")).toBe(true);
  });

  it("says that a phone isn't being saved, and stops it once the browser has the snapshot, though its storage refuses it", async () => {
    const t = refusing({ tickMs: 20 }, true);
    const h = await phone("phone:everyday", { tickMs: 20 }, t.core);
    const user = person();
    await waitFor(() => {
      expect(h.store.getState().phone?.status.not_kept).toBe("this browser's storage is full");
    });
    const ask = await asked(user);
    expect(within(ask).getByRole("alert")).toHaveTextContent(
      "This phone isn't being saved (this browser's storage is full).",
    );
    expect(choices(ask)).toEqual([
      "Save snapshot and stop",
      "Stop without saving",
      "Stop and delete this phone instance",
    ]);
    const first = within(ask).getByRole("button", { name: "Save snapshot and stop" });
    expect(document.activeElement).toBe(first);
    await user.click(first);
    expect(await screen.findByRole("list", { name: "Phone instances" })).toBeInTheDocument();
    expect(h.store.getState().downloads.map((d) => d.name)).toEqual(["snap-lle-20261226-100000.snap"]);
    // and Home promises nothing either
    await waitFor(() => {
      expect(h.store.getState().message?.text).toBe("Stopped: Everyday phone wasn't being saved");
    });
    // where the snapshot is, is said by its notice alone, in the place of its file's
    expect(await screen.findByText(ONLY_DOWNLOADED)).toBeInTheDocument();
    expect(screen.queryByText(/^snap-.* · /)).toBeNull();
  });

  it("always has a way to stop a phone that isn't being saved, its snapshot refused too", async () => {
    const t = refusing({ tickMs: 20, desktop: true }, false);
    const h = await phone("phone:everyday", { tickMs: 20, desktop: true }, t.core);
    const user = person();
    await waitFor(() => {
      expect(h.store.getState().phone?.status.not_kept).toBe("this browser's storage is full");
    });
    const ask = await asked(user);
    for (const tries of ["Snapshot not saved.", "Snapshot not saved again (2 tries)."]) {
      await user.click(within(screen.getByRole("alertdialog")).getByRole("button", { name: "Save snapshot and stop" }));
      await waitFor(() => {
        expect(screen.getByRole("alert")).toHaveTextContent(`${tries} The storage is full: nothing was written`);
      });
      // nothing said to be kept that isn't
      expect(screen.getByRole("alert")).not.toHaveTextContent("still keeps");
    }
    expect(ask).not.toHaveTextContent("everything saved is kept");
    await user.click(within(screen.getByRole("alertdialog")).getByRole("button", { name: "Stop without saving" }));
    expect(await screen.findByRole("list", { name: "Phone instances" })).toBeInTheDocument();
    expect(h.store.getState().phone).toBeNull();
  });

  // a computer's words, and a device's
  it.each(["the disk is full", "there is no room left on this device"])(
    "says to free some space where %s: a snapshot finds no room there either",
    async (why) => {
      const t = refusing({ tickMs: 20, desktop: true }, false);
      t.refusal.why = why;
      await phone("phone:everyday", { tickMs: 20, desktop: true }, t.core);
      await waitFor(() => {
        expect(document.querySelector("[data-not-kept]")).toHaveAttribute(
          "title",
          `This phone isn't being saved (${why}). Free some space, and it is saved again.`,
        );
      });
      expect(within(await asked(person())).getByRole("alert")).toHaveTextContent(
        `This phone isn't being saved (${why}). Free some space first to keep it.`,
      );
    },
  );

  it("offers the export first for a phone whose files the browser deleted, then stopping without it", async () => {
    const t = refusing({ tickMs: 20 }, true);
    t.refusal.gone = true;
    const h = await phone("phone:everyday", { tickMs: 20 }, t.core);
    const user = person();
    await waitFor(() => {
      expect(h.store.getState().phone?.status.files_gone).toBe(true);
    });
    const ask = await asked(user);
    expect(within(ask).getByRole("alert")).toHaveTextContent(
      "The browser deleted this phone's files. Export the phone now to keep it, without its snapshots, screenshots and captured sounds.",
    );
    expect(choices(ask)).toEqual(["Export phone instance…", "Stop without saving"]);
    await waitFor(() => {
      expect(document.activeElement).toBe(within(ask).getByRole("button", { name: "Export phone instance…" }));
    });
    // an error's toast says it too, with the same way
    const toast = [...document.querySelectorAll<HTMLElement>("[data-sonner-toast]")].filter((t) =>
      t.textContent.includes("The browser deleted"),
    );
    expect(toast.length).toBeLessThanOrEqual(1);
    // the bar's mark says the same, and advises no snapshot
    expect(document.querySelector("[data-not-kept]")).toHaveAttribute(
      "title",
      "The browser deleted this phone's files. Export the phone now to keep it, without its snapshots, screenshots and captured sounds.",
    );
    await user.click(within(ask).getByRole("button", { name: "Stop without saving" }));
    await waitFor(() => {
      expect(h.store.getState().message?.text).toBe("Stopped: Everyday phone is gone, its files deleted");
    });
  });

  it("exports a phone whose files are gone from what it holds: said while it works, the phone running on", async () => {
    const t = refusing({ tickMs: 20 }, true);
    t.refusal.gone = true;
    const h = await phone("phone:everyday", { tickMs: 20 }, t.core);
    const made: (() => void)[] = [];
    const exported = vi.spyOn(t.core, "exportPhone").mockImplementation(
      () =>
        new Promise((done) => {
          made.push(done);
        }),
    );
    const user = person();
    await waitFor(() => {
      expect(h.store.getState().phone?.status.files_gone).toBe(true);
    });
    await user.click(within(await asked(user)).getByRole("button", { name: "Export phone instance…" }));
    const dialog = await screen.findByRole("dialog", { name: "Export phone instance" });
    expect(screen.queryByRole("alertdialog")).toBeNull();
    // nothing to leave out: what is not in the file is said
    expect(within(dialog).queryByRole("checkbox")).toBeNull();
    expect(dialog.querySelector("[data-no-history]")).toHaveTextContent(
      "Its snapshots, replays, screenshots, captured sounds, sent multimedia messages and e-mails are not in the file.",
    );
    await user.click(within(dialog).getByRole("button", { name: "Export" }));
    expect(exported).toHaveBeenCalledExactlyOnceWith("", { history: false });
    // it stays until the file is there, and asks for no second one
    const working = await within(dialog).findByRole("button", { name: "Exporting…" });
    expect(working).toHaveAttribute("aria-busy", "true");
    await user.click(working);
    expect(exported).toHaveBeenCalledOnce();
    act(() => {
      made[0]?.();
    });
    await waitFor(() => {
      expect(screen.queryByRole("dialog", { name: "Export phone instance" })).toBeNull();
    });
    // the phone runs on and has the keyboard, Stop asked with the pointer
    expect(h.store.getState().phone?.state).toBe("running");
    await waitFor(() => {
      expect(screen.getByRole("application")).toHaveFocus();
    });
  });

  it("knows a phone whose files are gone by its name and its cards, once the list has it no more", async () => {
    const t = refusing({ tickMs: 20 }, true);
    t.refusal.gone = true;
    const key = "phone:everyday";
    const h = await phone(key, { tickMs: 20 }, t.core);
    const user = person();
    await waitFor(() => {
      expect(h.store.getState().phone?.status.files_gone).toBe(true);
    });
    const all = h.store.getState().library;
    if (all === null) throw new Error("no library");
    const cards = { card: 32 << 20, out: 8 << 20 };
    act(() => {
      t.list({ ...all, phones: all.phones.map((p) => (p.key === key ? { ...p, card_slot: cards } : p)) });
    });
    // read again twice, its folder gone
    for (let i = 0; i < 2; i++) {
      act(() => {
        t.list({ ...all, phones: all.phones.filter((p) => p.key !== key) });
      });
    }
    expect(h.store.getState().library?.phones.some((p) => p.key === key)).toBe(false);
    expect(document.querySelector("header")).toHaveTextContent("Everyday phone");
    const ask = await asked(user);
    expect(choices(ask)).toEqual(["Export phone instance…", "Stop without saving"]);
    await user.click(within(ask).getByRole("button", { name: "Export phone instance…" }));
    const dialog = await screen.findByRole("dialog", { name: "Export phone instance" });
    expect(dialog).toHaveAccessibleDescription(
      "Everyday phone as one file, with its memory, its memory card and its settings. Import it to have the phone back.",
    );
    expect(dialog.querySelector("[data-no-history]")).toHaveTextContent(
      "e-mails are not in the file. The memory card you took out isn't in the file either: the browser deleted it.",
    );
    await user.click(within(dialog).getByRole("button", { name: "Cancel" }));
    await user.click(within(await asked(user)).getByRole("button", { name: "Stop without saving" }));
    await waitFor(() => {
      expect(h.store.getState().message?.text).toBe("Stopped: Everyday phone is gone, its files deleted");
    });
  });

  it("stops a phone that is saved once the browser has the snapshot, though its storage refuses that", async () => {
    const t = refusing({ tickMs: 20 }, true);
    t.refusal.why = "";
    const h = await phone("phone:everyday", { tickMs: 20 }, t.core);
    const user = person();
    await user.click(within(await asked(user)).getByRole("button", { name: "Save snapshot and stop" }));
    expect(await screen.findByRole("list", { name: "Phone instances" })).toBeInTheDocument();
    await waitFor(() => {
      expect(h.store.getState().message?.text).toBe("Stopped: Everyday phone is saved");
    });
    expect(await screen.findByText(ONLY_DOWNLOADED)).toBeInTheDocument();
    expect(screen.queryByText(/^snap-.* · /)).toBeNull();
  });

  it("has its usual choices again once the phone is saved again", async () => {
    const t = refusing({ tickMs: 20 }, true);
    const h = await phone("phone:everyday", { tickMs: 20 }, t.core);
    const user = person();
    await waitFor(() => {
      expect(h.store.getState().phone?.status.not_kept).toBe("this browser's storage is full");
    });
    await user.click(within(await asked(user)).getByRole("button", { name: "Cancel" }));
    t.refusal.why = "";
    await waitFor(() => {
      expect(h.store.getState().phone?.status.not_kept).toBe("");
    });
    const ask = await asked(user);
    expect(within(ask).queryByRole("alert")).toBeNull();
    expect(choices(ask)[0]).toBe("Switch off and stop");
  });

  it("opens with its choices at their top, the default whole in sight, whatever the focus ring's scroll did", async () => {
    await phone();
    const user = person();
    // the browser's focus ring kept in view a frame after the focus (`focusRoom`): on a short window it scrolled the
    // choices a few pixels, the default's top edge cut
    const real = Object.getOwnPropertyDescriptor(Element.prototype, "matches")?.value as (
      this: Element,
      selectors: string,
    ) => boolean;
    vi.spyOn(Element.prototype, "matches").mockImplementation(function (this: Element, selectors: string) {
      return selectors === ":focus-visible" ? this === document.activeElement : real.call(this, selectors);
    });
    const ringScroll = vi.fn(function (this: Element) {
      const list = this.closest<HTMLElement>("[data-stop-choices]");
      if (list !== null) list.scrollTop = 10;
    });
    const own = Object.getOwnPropertyDescriptor(Element.prototype, "scrollIntoView");
    Element.prototype.scrollIntoView = ringScroll;
    try {
      const ask = await asked(user);
      const list = ask.querySelector<HTMLElement>("[data-stop-choices]");
      if (list === null) throw new Error("no choices");
      await waitFor(() => {
        expect(ringScroll).toHaveBeenCalled();
      });
      await waitFor(() => {
        expect(list.scrollTop).toBe(0);
      });
      expect(document.activeElement).toBe(within(ask).getByRole("button", { name: "Switch off and stop" }));
    } finally {
      vi.restoreAllMocks();
      if (own) Object.defineProperty(Element.prototype, "scrollIntoView", own);
    }
  });

  it("keeps its rows where they were when the phone switches itself off while it is asked", async () => {
    const h = await phone();
    const user = person();
    const ask = await asked(user);
    const before = choices(ask);
    expect(before).toHaveLength(4);
    // the phone's own key, held: it is off a moment later — the dialog still open
    act(() => {
      h.store.getState().phoneCommand({ cmd: "power" });
    });
    await waitFor(
      () => {
        expect(h.store.getState().phone?.status.powered).toBe(false);
      },
      { timeout: 8000 },
    );
    // no row left, none moved: the one that keeps nothing is where it was, never where a safe one stood
    expect(choices(screen.getByRole("alertdialog"))).toEqual(before);
    // and a choice whose time has passed still does the safe thing: the phone is off, so it stops
    await user.click(within(screen.getByRole("alertdialog")).getByRole("button", { name: "Switch off and stop" }));
    expect(await screen.findByRole("list", { name: "Phone instances" })).toBeInTheDocument();
    expect(h.store.getState().library?.phones.some((p) => p.key === "phone:everyday")).toBe(true);
  });
});
