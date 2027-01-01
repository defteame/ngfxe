// SPDX-License-Identifier: MPL-2.0
// The toasts: the core's answer to a command just given is a toast beside the hint line, shown as long as its words
// take to read; a notice that answers nothing stays on the hint line alone unless it is an error.

import { act, fireEvent, renderHook, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { clearRecentNotices, useRecentNotices } from "@ngfxe/ui-kit/components/sonner";

import type { DemoCore } from "../core/mock";
import type { ItemView } from "../core/types";
import { LEFT_OUT, LEFT_OUT_WHY } from "../model/status/leftOutWords";
import { unsavedWords } from "../model/status/storageWords";
import type { SentMail, SentMms } from "../store/state";
import { NOTICE_MS, noticeMs } from "../store/store";
import { type Harness, renderIn, running, runningStore, started, wait } from "../test/harness";
import { Toasts } from "./Toasts";

/** A window `width` wide whose primary pointer is coarse (`touch`) or not. */
function screenOf(width: number, touch: boolean): void {
  Object.defineProperty(window, "innerWidth", { configurable: true, value: width });
  vi.stubGlobal(
    "matchMedia",
    (q: string) =>
      ({
        matches: touch && q === "(pointer: coarse)",
        media: q,
        addEventListener: () => undefined,
        removeEventListener: () => undefined,
      }) as unknown as MediaQueryList,
  );
}

afterEach(() => {
  Object.defineProperty(window, "innerWidth", { configurable: true, value: 1024 });
  vi.unstubAllGlobals();
});

async function phone(): Promise<Harness> {
  const h = await runningStore();
  renderIn(h, <Toasts />);
  return h;
}

describe("the toasts", () => {
  it("show a command's answer, news or error, and leave a notice that answers nothing to the hint line", async () => {
    const h = await phone();
    // a notice of the core's that answers no command: the hint line's alone
    act(() => {
      h.store.getState().showNotice({ text: "Live camera off", error: false });
    });
    expect(h.store.getState().notice).toMatchObject({ text: "Live camera off", answers: false });
    expect(screen.queryByText("Live camera off")).toBeNull();
    // a text message from the page: the core's answer, a toast
    act(() => {
      h.store.getState().phoneCommand({ cmd: "sms", from: "+15550100", text: "hi" });
    });
    expect(h.store.getState().notice).toMatchObject({ answers: true, error: false });
    const answer = h.store.getState().notice?.text ?? "";
    expect(answer).not.toBe("");
    expect(await screen.findByText(answer)).toBeTruthy();
  });

  it("show the phone's own answer to a command when it comes", async () => {
    const h = await phone();
    act(() => {
      h.store.getState().showNotice({ text: "Position request: allowed on the phone", error: false, late: true });
    });
    expect(await screen.findByText("Position request: allowed on the phone")).toBeTruthy();
  });

  it("say a call that is on its way until the phone rings for it: its display says who calls", async () => {
    const h = await phone();
    const words = "Call from +15550123";
    const said = () =>
      [...document.querySelectorAll('[data-sonner-toast]:not([data-removed="true"])')].filter((t) =>
        t.textContent.includes(words),
      );
    const answer = (id: number) => {
      act(() => {
        h.store.setState({ notice: { id, text: words, error: false, answers: true, until: Date.now() + 9000 } });
      });
    };
    answer(993);
    expect(await screen.findByText(words)).toBeTruthy();
    act(() => {
      h.core.command({ cmd: "call", from: "+15550123" });
    });
    await waitFor(() => {
      expect(h.store.getState().phone?.status.call).toBe("ringing");
      expect(said()).toHaveLength(0);
    });
    expect(h.store.getState().notice).toBeNull();
    // it rang before the words came
    answer(994);
    expect(h.store.getState().notice).toBeNull();
    expect(said()).toHaveLength(0);
  });

  it("show the operator's settings answer whole, never cut, and keep it to read again", async () => {
    // the message word for word, as the core answers Send all settings on a phone that takes client
    // provisioning (`ngfxe-app-model`'s settings.rs)
    const words =
      'The operator sends its internet and multimedia settings: on "Connection settings received", press Options, then Save.';
    clearRecentNotices();
    const h = await phone();
    act(() => {
      h.store.setState({ notice: { id: 991, text: words, error: false, answers: true, until: Date.now() + 9000 } });
    });
    // the toast holds the whole sentence, for the eye and a screen reader, under no clamp
    const said = await screen.findByText(words);
    expect(said.textContent).toBe(words);
    expect(said.closest("[data-sonner-toast]")).not.toBeNull();
    expect(said.className).not.toMatch(/line-clamp|truncate/);
    // and Recent notices keeps it whole once the toast has gone
    const { result } = renderHook(() => useRecentNotices());
    expect(result.current.map((n) => n.title)).toContain(words);
  });

  it("put the gateway's back in its warning's place: one toast, never a stale warning", async () => {
    // the gateway in use (the demo's relay down: the phone's internet through it)
    const h = await runningStore(undefined, { mock: { tickMs: 20, relay: "down" } });
    renderIn(h, <Toasts />);
    const gateway = (state: "working" | "unavailable") => {
      act(() => {
        h.store.setState({
          gateway: {
            health: state === "working" ? { state } : { state, seconds: 34 },
            internetOff: null,
            relayOff: null,
          },
        });
      });
    };
    const shown = () =>
      [...document.querySelectorAll("[data-sonner-toast]")].filter((t) => t.getAttribute("data-removed") !== "true");
    gateway("working");
    gateway("unavailable");
    const warned = (await screen.findByText("Gateway not answering: no internet")).closest("[data-sonner-toast]");
    // its × the one button on it
    expect([...(warned?.querySelectorAll("button") ?? [])].map((b) => b.getAttribute("aria-label"))).toEqual(["Close"]);
    gateway("working");
    expect(await screen.findByText("The phone's internet is back")).toBeTruthy();
    await waitFor(() => {
      expect(shown()).toHaveLength(1);
    });
    expect(screen.queryByText("Gateway not answering: no internet")).toBeNull();
  });

  it("take the notice of files that were left out away once they are saved", async () => {
    const h = await phone();
    const save = vi.spyOn(h.core, "saveFiles");
    const why = "the phone was paused while it wrote it";
    /** A save of `ids` that leaves out the files `names`, of what has the ids `missed`. */
    const saves = async (ids: string[], names: string[] = [], missed: string[] = [], key = "") => {
      const left = names.length === 0 ? {} : { left_out: names.map((name) => ({ name, why })), missed };
      save.mockResolvedValueOnce({ key, name: "", files: 1, bytes: 1, ...left });
      await act(() => h.store.getState().saveFiles(key, ids));
    };
    const said = async (...words: string[]) => {
      await waitFor(() => {
        expect(screen.queryAllByText(/^\d files were not saved$/).map((t) => t.textContent)).toEqual(words);
      });
    };
    await saves(["m1", "m2", "m3"], ["message.txt", "a.jpg", "message.txt", "b.jpg"], ["m2", "m3"]);
    await said("4 files were not saved");
    // neither another message's save nor another phone's takes it away, nor one of the two alone
    await saves(["m1"]);
    await saves(["m2", "m3"], [], [], "another");
    await saves(["m3"]);
    expect(h.store.getState().filesLeft.map((l) => [...l.files])).toEqual([["m2"]]);
    await said("4 files were not saved");
    // left out again: the one notice, with what is still not saved
    await saves(["m2", "m3"], ["message.txt", "a.jpg"], ["m2"]);
    await said("2 files were not saved");
    // saved, as the phone that runs or by its own key
    await saves(["m2"], [], [], h.store.getState().phone?.key);
    await said();
  });

  it("say where a file was saved, and not its name again where that is all the place says", async () => {
    const h = await phone();
    const save = vi.spyOn(h.core, "saveFiles");
    const name = "ngfxe-two.bmp";
    const saves = async (path: string) => {
      save.mockResolvedValueOnce({ key: "", name, files: 1, bytes: 1, path });
      await act(() => h.store.getState().saveFiles("", ["p1"]));
      return h.store.getState().filesSaid;
    };
    expect(await saves(`Documents/${name}`)).toEqual({ text: `Saved ${name}`, more: `Documents/${name}`, left: false });
    expect(await saves(name)).toEqual({ text: `Saved ${name}`, left: false });
  });

  it("take a camera's error away once the camera works again", async () => {
    const h = await phone();
    act(() => {
      h.store.getState().showNotice({ text: "The live camera cannot be used: it is in use", error: true });
    });
    expect(await screen.findByText("The live camera cannot be used: it is in use")).toBeTruthy();
    act(() => {
      h.store.getState().showNotice({ text: "Live camera: Front", error: false });
    });
    await waitFor(() => {
      expect(screen.queryByText("The live camera cannot be used: it is in use")).toBeNull();
    });
  });

  it("take away that a snapshot was not loaded once one loads, or that phone stops or starts again", async () => {
    clearRecentNotices();
    const h = await phone();
    const words = "Snapshot not loaded: it belongs to Everyday phone, not to Demo Phone";
    const lost = "Not saved: this browser's storage is full";
    const say = () => {
      act(() => {
        h.store.getState().showNotice({ text: words, error: true });
      });
    };
    const shown = (text: string) => screen.queryByText(text, { selector: "[data-sonner-toast] *" });
    const said = async () => {
      say();
      await waitFor(() => {
        expect(shown(words)).not.toBeNull();
      });
    };
    const away = () =>
      waitFor(() => {
        expect(shown(words)).toBeNull();
      });
    act(() => {
      h.store.getState().showNotice({ text: lost, error: true });
    });
    await screen.findByText(lost, { selector: "[data-sonner-toast] *" });
    await said();
    act(() => {
      h.store.getState().showNotice({ text: "Snapshot loaded", error: false });
    });
    await away();
    // the phone started again
    await said();
    await act(() => h.store.getState().restart("kept"));
    await away();
    await running(h);
    // the phone ended by itself, its failure view over it
    await said();
    const state = h.store.getState().phone?.state;
    act(() => {
      h.store.setState((s) => ({ phone: s.phone && { ...s.phone, state: { ended: "the machine halted" } } }));
    });
    await away();
    act(() => {
      h.store.setState((s) => ({ phone: s.phone && { ...s.phone, state: state ?? "running" } }));
    });
    // stopped, also between the notice and its toast, and said for a phone that is gone: nothing stands over the next one
    await said();
    say();
    act(() => {
      h.store.getState().stop(true);
    });
    await away();
    say();
    expect(h.store.getState().message?.text ?? "").not.toBe(words);
    await act(() => h.store.getState().powerOn("phone:everyday"));
    await running(h);
    expect(shown(words)).toBeNull();
    // what was lost is said until the person closes it
    expect(shown(lost)).not.toBeNull();
  });

  it("show an error that answers nothing, as before", async () => {
    const h = await phone();
    act(() => {
      h.store.getState().showNotice({ text: "The DSP was not switched: no", error: true });
    });
    expect(await screen.findByText("The DSP was not switched: no")).toBeTruthy();
  });

  it("say the computer has no sound output where no bar says it, once, gone when one is back", async () => {
    const none = "No sound output on this computer";
    const output = (h: Awaited<ReturnType<typeof phone>>, no_sound: string) => {
      act(() => {
        h.store.setState((s) => ({ phone: s.phone && { ...s.phone, status: { ...s.phone.status, no_sound } } }));
      });
    };
    screenOf(390, true);
    const h = await phone();
    output(h, "no default output device");
    expect(await screen.findByText(none)).toBeTruthy();
    output(h, "");
    await waitFor(() => {
      expect(screen.queryByText(none)).toBeNull();
    });
  });

  it("say once a run that sounds and films may play wrong, however often the phone leaves something out", async () => {
    const h = await phone();
    const leaves = (n?: number) => {
      act(() => {
        h.store.setState((s) => {
          if (s.phone === null) return {};
          const { dsp_left_out: _, ...status } = s.phone.status;
          return { phone: { ...s.phone, status: n === undefined ? status : { ...status, dsp_left_out: n } } };
        });
      });
    };
    const shown = () =>
      [...document.querySelectorAll("[data-sonner-toast]")].filter(
        (t) => t.getAttribute("data-removed") !== "true" && t.textContent.includes(LEFT_OUT),
      );
    leaves();
    expect(screen.queryByText(LEFT_OUT)).toBeNull();
    leaves(1);
    expect(await screen.findByText(LEFT_OUT)).toBeTruthy();
    expect(screen.getByText(LEFT_OUT_WHY)).toBeTruthy();
    // dismissed by its reader: a larger count, and a smaller one from an earlier snapshot, say nothing new
    fireEvent.click(within(shown()[0] as HTMLElement).getByRole("button", { name: "Close" }));
    await waitFor(() => {
      expect(screen.queryByText(LEFT_OUT)).toBeNull();
    });
    leaves(7);
    leaves();
    leaves(2);
    await wait(50);
    expect(screen.queryByText(LEFT_OUT)).toBeNull();
    // the next run says it again
    act(() => {
      h.store.setState((s) => ({
        phone: s.phone && {
          ...s.phone,
          session: s.phone.session + 1,
          status: { ...s.phone.status, dsp_left_out: 1 },
        },
      }));
    });
    await waitFor(() => {
      expect(shown()).toHaveLength(1);
    });
  });

  it("say a file saved once: its toast, a screenshot's with the screen's scale, and no notice of it on the status line", async () => {
    const h = await started();
    await h.store.getState().powerOn();
    await running(h);
    // the notices the store took, before the toasts' own subscriber lets one go
    const said: string[] = [];
    const off = h.store.subscribe((st, was) => {
      if (st.notice !== was.notice && st.notice) said.push(st.notice.text);
    });
    renderIn(h, <Toasts />);
    // the core's notice first, the file a moment after: one event
    act(() => {
      h.store.getState().showNotice({ text: "Snapshot saved", error: false });
    });
    expect(h.store.getState().notice?.text).toBe("Snapshot saved");
    act(() => {
      h.store.setState({ downloads: [...h.store.getState().downloads, { name: "snap-000002.snap", size: 900 }] });
    });
    expect(await screen.findByText("snap-000002.snap · 900 B")).toBeTruthy();
    expect(screen.getByText("Sent to your downloads")).toBeTruthy();
    expect(h.store.getState().notice).toBeNull();
    // a screenshot: the file, then the core's notice
    const scale = h.store.getState().phone?.scale ?? 0;
    act(() => {
      h.store.getState().runCommand("screenshot");
    });
    expect(
      await screen.findByText(new RegExp(`^screen-.*\\.png · .* · the screen at ${String(scale)}×$`)),
    ).toBeTruthy();
    await waitFor(() => {
      expect(said.some((t) => t.startsWith("Screenshot"))).toBe(true);
    });
    expect(h.store.getState().notice).toBeNull();
    off();
  });

  it("say a screenshot an app saved, and where, on a window without the hint line", async () => {
    clearRecentNotices();
    const taken = (h: Harness, place: string) => {
      act(() => {
        h.store.getState().showNotice({ text: `Screenshot: ${place}`, error: false });
      });
    };
    // a computer's window says it on the hint line
    const wide = await runningStore();
    const { unmount } = renderIn(wide, <Toasts />);
    taken(wide, "screenshots/screen-1.png");
    expect(wide.store.getState().notice?.text).toBe("Screenshot: screenshots/screen-1.png");
    await wait(50);
    expect(screen.queryByText("Screenshot saved")).toBeNull();
    unmount();
    // a phone's has none
    screenOf(390, true);
    const h = await phone();
    taken(h, "Pictures/ngfxe/screen-2.png");
    const said = (await screen.findByText("Pictures/ngfxe/screen-2.png")).closest("[data-sonner-toast]");
    expect(said).toHaveTextContent("Screenshot saved");
    // the next one in its place
    taken(h, "Pictures/ngfxe/screen-3.png");
    expect(await screen.findByText("Pictures/ngfxe/screen-3.png")).toBeTruthy();
    expect(screen.queryByText("Pictures/ngfxe/screen-2.png")).toBeNull();
    expect(screen.getAllByText("Screenshot saved")).toHaveLength(1);
  });

  it("say a snapshot the browser's storage refused in its file's place: one toast, the true one", async () => {
    clearRecentNotices();
    const h = await phone();
    act(() => {
      h.store.setState({ downloads: [...h.store.getState().downloads, { name: "snap-000777.snap", size: 900 }] });
    });
    const sent = (await screen.findByText("snap-000777.snap · 900 B")).closest("[data-sonner-toast]");
    expect(sent).toHaveTextContent("Sent to your downloads");
    // a file of another kind keeps its own toast
    act(() => {
      h.store.setState({ downloads: [...h.store.getState().downloads, { name: "screen-000777.png", size: 800 }] });
    });
    expect(await screen.findByText(/^screen-000777\.png · 800 B/)).toBeTruthy();
    const refused = "The snapshot went only to your downloads: this browser's storage is full";
    act(() => {
      h.store.getState().showNotice({ text: refused, error: true });
    });
    const said = (await screen.findByText(refused)).closest("[data-sonner-toast]");
    expect(screen.queryByText("snap-000777.snap · 900 B")).toBeNull();
    expect(said?.textContent).toBe(refused);
    expect(screen.getByText(/^screen-000777\.png · 800 B/)).toBeTruthy();
  });

  it("say that the browser deleted the running phone's files, with the export, until that or Stop is open", async () => {
    clearRecentNotices();
    const h = await phone();
    const gone = unsavedWords({ why: "its file is gone", gone: true });
    const say = () => {
      act(() => {
        h.store.getState().showNotice({ text: gone, error: true });
      });
    };
    const away = () =>
      waitFor(() => {
        expect(screen.queryByText(gone, { selector: "[data-sonner-toast] *" })).toBeNull();
      });
    say();
    await screen.findByText(gone, { selector: "[data-sonner-toast] *" });
    fireEvent.click(screen.getByRole("button", { name: "Export phone instance…" }));
    expect(h.store.getState().instanceOpen).toBe("");
    await away();
    act(() => {
      h.store.getState().showInstance(null);
    });
    say();
    await screen.findByText(gone, { selector: "[data-sonner-toast] *" });
    act(() => {
      h.store.getState().openAsk({ kind: "stop", key: h.store.getState().phone?.key ?? "" });
    });
    await away();
  });

  it("say that the phone failed and what can be done, one press from the capture, and let go as it starts again", async () => {
    const h = await phone();
    const capture = {
      step: 5_900_000_000,
      path: "phones/demo/snapshots/rewind-lle-5900000000.snap",
      failed: 6_234_458_948,
      what: "reset 0x1A",
      before_ms: 12_863,
    };
    const fails = (rewind: typeof capture | null) => {
      act(() => {
        h.store.setState((s) => ({ phone: s.phone && { ...s.phone, rewind } }));
      });
    };
    fails(capture);
    const said = (await screen.findByText("The phone failed")).closest("[data-sonner-toast]");
    expect(said).toHaveTextContent("You can start it again from about 13 seconds before.");
    // the steps and the file are for a report: the Snapshots section's Details
    expect(said).not.toHaveTextContent(/5900000000|6234458948|0x1A|\.snap/);
    act(() => {
      screen.getByRole("button", { name: "Open Snapshots" }).click();
    });
    expect(h.store.getState().menu).toMatchObject({ section: "snapshots", group: "rewind" });
    // a later failure says it again; the phone started again takes it away
    fails({ ...capture, failed: 7_000_000_000, before_ms: 900 });
    expect(await screen.findByText("You can start it again from just before.")).toBeTruthy();
    fails(null);
    await waitFor(() => {
      expect(screen.queryByText("The phone failed")).toBeNull();
    });
  });

  it("leave a failure that stops the phone to its dialog", async () => {
    const h = await phone();
    act(() => {
      h.store.setState((s) => ({
        phone: s.phone && {
          ...s.phone,
          rewind: { step: 1, path: "phones/demo/snapshots/rewind-1.snap", failed: 2, what: "assert", before_ms: 9000 },
        },
      }));
    });
    act(() => {
      h.store.setState((s) => ({ phone: s.phone && { ...s.phone, state: { ended: "assert" } } }));
    });
    await act(async () => {
      await new Promise((ok) => setTimeout(ok, 400));
    });
    expect(screen.queryByText("The phone failed")).toBeNull();
  });

  it("leave an error the open stop dialog states to it: no toast, no status line", async () => {
    const h = await phone();
    act(() => {
      h.store.setState({ stopProblem: "Snapshot not saved. The disk is full" });
      h.store.getState().showNotice({ text: "The disk is full", error: true });
    });
    await act(async () => {
      await new Promise((ok) => setTimeout(ok, 50));
    });
    expect(screen.queryByText("The disk is full")).toBeNull();
    expect(h.store.getState().notice).toBeNull();
  });

  it("say no message sent while the sent messages list it", async () => {
    const h = await phone();
    const sent = { key: 7, id: 3, to: ["+15550100"], saved: false } as unknown as SentMms;
    act(() => {
      h.store.setState({ dialog: "mms-sent", mmsSent: [sent] });
    });
    await act(async () => {
      await new Promise((ok) => setTimeout(ok, 50));
    });
    expect(screen.queryByText("Multimedia message 3 sent")).toBeNull();
    // with the list closed: a toast
    act(() => {
      h.store.setState({ dialog: null, mmsSent: [sent, { ...sent, key: 8, id: 4 }] });
    });
    expect(await screen.findByText("Multimedia message 4 sent")).toBeTruthy();
  });

  it("say an e-mail the phone sent, unless the sent e-mail lists it", async () => {
    const h = await phone();
    const sent = { key: 7, id: 3, to: ["friend@example.com"], saved: false, text: "", files: [] };
    act(() => {
      h.store.setState({ dialog: "mail-sent", mailSent: [sent as unknown as SentMail] });
    });
    await act(async () => {
      await new Promise((ok) => setTimeout(ok, 50));
    });
    expect(screen.queryByText("E-mail 3 sent")).toBeNull();
    act(() => {
      h.store.setState({
        dialog: null,
        mailSent: [sent as unknown as SentMail, { ...sent, key: 8, id: 4 } as unknown as SentMail],
      });
    });
    expect(await screen.findByText("E-mail 4 sent")).toBeTruthy();
  });

  it("say how a file that waited for its person ended, unless the queue shows it, and lead there", async () => {
    const h = await phone();
    const item = (id: number, stage: ItemView["stage"]): ItemView => ({
      id,
      files: [`${String(id)}.jpg`],
      title: `${String(id)}.jpg`,
      kind: "a picture",
      bytes: 9,
      routes: [],
      route: null,
      stage,
      warnings: [],
    });
    const say = (open: boolean, ...items: ItemView[]) => {
      act(() => {
        h.store.setState({ content: { ...h.store.getState().content, open, view: { phone: "", items } } });
      });
    };
    const first: ItemView["stage"] = { stage: "unnoticed" };
    const bluetooth: ItemView["stage"] = { stage: "waiting_link", words: "Turn on Bluetooth", step: true };
    const sending: ItemView["stage"] = { stage: "sending", done: 0, total: 9 };
    const saved: ItemView["stage"] = { stage: "installed", words: "in Gallery" };
    const gone: ItemView["stage"] = { stage: "refused", by: "link", why: "unnoticed", words: "", left: false };
    const quiet = async () => {
      await act(async () => {
        await new Promise((ok) => setTimeout(ok, 50));
      });
      // (toasts of the tests before may stand beside it)
      const up = [...document.querySelectorAll("[data-sonner-toast]:not([data-removed=true])")];
      expect(up.filter((t) => /\d\.jpg is /.test(t.textContent))).toEqual([]);
    };
    // what waited for nobody goes unsaid, and so does what the open queue shows
    say(false, item(1, { stage: "connecting" }));
    say(false, item(1, saved));
    say(true, item(2, first));
    say(true, item(2, saved));
    say(false, item(2, saved));
    await quiet();
    // the one that waited, and the one behind it; nothing opens by itself
    say(false, item(3, bluetooth), item(4, { stage: "checked" }));
    say(false, item(3, sending), item(4, { stage: "checked" }));
    await quiet();
    say(false, item(3, saved), item(4, sending));
    const went = (await screen.findByText("3.jpg is on the phone")).closest("[data-sonner-toast]");
    // nothing to do in the queue then: its × the one button on it
    expect([...(went?.querySelectorAll("button") ?? [])].map((b) => b.getAttribute("aria-label"))).toEqual(["Close"]);
    say(false, item(3, saved), item(4, saved));
    expect(await screen.findByText("4.jpg is on the phone")).toBeTruthy();
    expect(h.store.getState().content.open).toBe(false);
    // no answer: why, and the queue one press away
    say(false, item(5, first));
    say(false, item(5, gone));
    expect(await screen.findByText("5.jpg is not on the phone")).toBeTruthy();
    expect(
      screen.getByText(
        "The phone didn't answer. If it asks for the time and the date, answer that first, then send it again.",
      ),
    ).toBeTruthy();
    const warned = screen.getByText("5.jpg is not on the phone").closest("[data-sonner-toast]");
    act(() => {
      [...(warned?.querySelectorAll("button") ?? [])].find((b) => b.textContent === "Show")?.click();
    });
    expect(h.store.getState().content.open).toBe(true);
    await waitFor(() => {
      expect(screen.queryByText("5.jpg is not on the phone")).toBeNull();
    });
    // one its person cancelled
    say(false, item(6, first));
    say(false, item(6, { stage: "cancelled", words: "" }));
    await quiet();
  });

  it("say how the phone's synchronisation ended, unless its dialog does", async () => {
    const h = await phone();
    const core = h.core as DemoCore;
    const counts = [
      { store: "contacts" as const, added: 2, changed: 0, deleted: 0, sent: 0, refused: 0, deletions: 0 },
    ];
    act(() => {
      core.emitSync({ stage: "running", counts: [], kept: null });
      core.emitSync({ stage: "done", counts, kept: null });
    });
    const gone = () =>
      waitFor(() => {
        expect(screen.queryByText(/^(Synchronised|The phone stopped)/)).toBeNull();
      });
    expect(await screen.findByText("Synchronised. From the phone: 2 contacts added.")).toBeTruthy();
    // the next one takes it away, and its dialog what that one leaves
    act(() => {
      core.emitSync({ stage: "running", counts: [], kept: null });
    });
    await gone();
    act(() => {
      core.emitSync({ stage: "ended", counts: [], kept: null });
    });
    expect(await screen.findByText(/^The phone stopped before the end/)).toBeTruthy();
    act(() => {
      h.store.setState({ dialog: "sync" });
    });
    await gone();
    act(() => {
      core.emitSync({ stage: "running", counts: [], kept: null });
      core.emitSync({ stage: "ended", counts: [], kept: null });
    });
    await act(async () => {
      await new Promise((ok) => setTimeout(ok, 50));
    });
    expect(screen.queryByText(/^The phone stopped before the end/)).toBeNull();
  });

  it("say no longer that entries wait for the next synchronisation once it is under way", async () => {
    const h = await phone();
    const text = "1 contact added. The phone gets it when it next synchronises.";
    act(() => {
      h.store.setState({ notice: { id: 992, text, error: false, answers: true, until: Date.now() + 9000 } });
    });
    expect(await screen.findByText(text)).toBeTruthy();
    act(() => {
      (h.core as DemoCore).emitSync({ stage: "running", counts: [], kept: null });
    });
    await waitFor(() => {
      expect(screen.queryByText(text)).toBeNull();
    });
  });

  it("keep an answer as long as its words take to read, a short one six seconds", () => {
    expect(noticeMs("Real time", false)).toBe(NOTICE_MS);
    expect(noticeMs("Real time", true)).toBe(NOTICE_MS);
    const long = "x".repeat(250);
    expect(noticeMs(long, true)).toBe(15_000);
    expect(noticeMs(long, false)).toBe(NOTICE_MS);
  });
});
