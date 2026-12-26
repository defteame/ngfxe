// SPDX-License-Identifier: MPL-2.0
// The toasts: the core's answer to a command just given is a toast beside the hint line, shown as long as its words
// take to read; a notice that answers nothing stays on the hint line alone unless it is an error.

import { act, renderHook, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { clearRecentNotices, useRecentNotices } from "@ngfxe/ui-kit/components/sonner";

import type { SentMail, SentMms } from "../store/state";
import { NOTICE_MS, noticeMs } from "../store/store";
import { type Harness, renderIn, running, runningStore, started } from "../test/harness";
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

  it("show an error that answers nothing, as before", async () => {
    const h = await phone();
    act(() => {
      h.store.getState().showNotice({ text: "The DSP was not switched: no", error: true });
    });
    expect(await screen.findByText("The DSP was not switched: no")).toBeTruthy();
  });

  it("say a tap brings the held sound back on a phone held upright, once a hold, gone at the tap or when it is let through", async () => {
    screenOf(390, true);
    const h = await phone();
    act(() => {
      h.store.setState({ soundHeld: true });
    });
    expect(await screen.findByText("Tap anywhere for sound")).toBeTruthy();
    // let through: gone
    act(() => {
      h.store.setState({ soundHeld: false });
    });
    await waitFor(() => {
      expect(screen.queryByText("Tap anywhere for sound")).toBeNull();
    });
    // held again: once more; the person's tap lets it go
    act(() => {
      h.store.setState({ soundHeld: true });
    });
    expect(await screen.findByText("Tap anywhere for sound")).toBeTruthy();
    act(() => {
      window.dispatchEvent(Object.assign(new Event("pointerup"), { pointerType: "touch" }));
    });
    await waitFor(() => {
      expect(screen.queryByText("Tap anywhere for sound")).toBeNull();
    });
  });

  it("say how to hear the held sound away from a touch screen too where no bar says it", async () => {
    screenOf(390, false);
    const h = await phone();
    act(() => {
      h.store.setState({ soundHeld: true });
    });
    expect(await screen.findByText("Click for sound")).toBeTruthy();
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

  it("leave the held sound to the hint where the bar shows it", async () => {
    for (const [width, touch] of [
      [852, true],
      [1440, false],
    ] as const) {
      screenOf(width, touch);
      const h = await phone();
      act(() => {
        h.store.setState({ soundHeld: true });
      });
      await act(async () => {
        await new Promise((ok) => setTimeout(ok, 50));
      });
      expect(screen.queryByText("Tap anywhere for sound"), `${width} ${touch}`).toBeNull();
    }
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
    expect(await screen.findByText("Saved snap-000002.snap")).toBeTruthy();
    expect(h.store.getState().notice).toBeNull();
    // a screenshot: the file, then the core's notice
    const scale = h.store.getState().phone?.scale ?? 0;
    act(() => {
      h.store.getState().runCommand("screenshot");
    });
    expect(await screen.findByText(/^Saved screen-.*\.png$/)).toBeTruthy();
    expect(screen.getByText(new RegExp(`· the screen at ${String(scale)}×$`))).toBeTruthy();
    await waitFor(() => {
      expect(said.some((t) => t.startsWith("Screenshot"))).toBe(true);
    });
    expect(h.store.getState().notice).toBeNull();
    off();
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

  it("keep an answer as long as its words take to read, a short one six seconds", () => {
    expect(noticeMs("Real time", false)).toBe(NOTICE_MS);
    expect(noticeMs("Real time", true)).toBe(NOTICE_MS);
    const long = "x".repeat(250);
    expect(noticeMs(long, true)).toBe(15_000);
    expect(noticeMs(long, false)).toBe(NOTICE_MS);
  });
});
