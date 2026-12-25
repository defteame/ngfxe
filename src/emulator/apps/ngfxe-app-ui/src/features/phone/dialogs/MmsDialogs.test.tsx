// SPDX-License-Identifier: MPL-2.0
// The operator's multimedia messages on the demo core: *Incoming multimedia message…* sends the phone's command, with a
// text alone, a sound as it is, or a picture fitted in the page (the browser's decoding and canvas stood in for); the
// sent messages show, save and send back a message the phone sent; the toast's *Show* opens them; the messages go with
// the phone.

import { act, fireEvent, renderHook, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { toast as sonner, type Action, type ToastT } from "sonner";
import { afterEach, describe, expect, it, onTestFinished, vi, type MockInstance } from "vitest";

import { writeFileSync } from "node:fs";
import { join } from "node:path";

import { notify, useHeldNotices } from "@ngfxe/ui-kit/components/sonner";

import type { DemoCore } from "../../../core/mock";
import type { MmsSent } from "../../../core/types";
import { type Harness, toastSaid } from "../../../test/harness";
import { PICTURE_MAX } from "./mmsPicture";
import { MMS_SETTINGS_NOTE } from "../../../model/messages/mms";
import { runningPhone } from "../../../test/app";

const phone = () => runningPhone("dies/ab12-0100/r3/final.nor");

/** A message's text part. */
const TEXT = { content_type: "text/plain; charset=utf-8", name: "text.txt", size: 10, text: "Hello back" };

/** A message the phone sent, as the core reports it: a picture, a text, and a part the page has nothing of. */
const SENT: MmsSent = {
  id: 7,
  to: ["+15550123", "+15550124"],
  subject: "Holiday",
  folder: "phones/demo/mms/20261024-120000-sent-7",
  parts: [
    { content_type: "image/jpeg", name: "photo.jpg", size: 4, data_url: "data:image/jpeg;base64,/9j/2w==" },
    TEXT,
    { content_type: "application/smil", name: "smil.xml", size: 120 },
  ],
};

async function sent(h: Harness, m: MmsSent = SENT) {
  await act(async () => {
    (h.core as DemoCore).emitMmsSent(m);
    await Promise.resolve();
  });
}

afterEach(() => {
  vi.unstubAllGlobals();
});

/** A toast's action, where it has one (sonner's `Action`, not a node of the page's own). */
function actionOf(t: ToastT): Action | null {
  const a = t.action;
  return a !== null && typeof a === "object" && "onClick" in a ? a : null;
}

/** The toast titled `title` as the page's tree shows it, for a failure's words — not the test's measure: when it was
 *  drawn and when it went, and the moments the test marks, ms after `start()`. A toast stands for its lifetime (4 s),
 *  and on a loaded host the act of the step that raised it can outlast that: drawn and gone before the test looked. */
function toastMarks(title: string) {
  let t0 = performance.now();
  const times: Record<string, number> = {};
  const mark = (k: string) => {
    times[k] ??= Math.round(performance.now() - t0);
  };
  const tree = new MutationObserver(() => {
    const there = [...document.querySelectorAll("[data-sonner-toast]")].some((e) => e.textContent.includes(title));
    if (there) mark("drawn");
    else if (times.drawn !== undefined) mark("removed");
  });
  tree.observe(document.body, { childList: true, subtree: true });
  onTestFinished(() => {
    tree.disconnect();
  });
  return {
    times,
    mark,
    start() {
      t0 = performance.now();
    },
    /** What the tree showed, in words. */
    words(): string {
      const { drawn, removed, sent } = times;
      const at = `${JSON.stringify(times)}, ms after it was raised`;
      const gone = drawn !== undefined && removed !== undefined && sent !== undefined && removed <= sent;
      return gone ? `drawn and gone before the test looked: ${at}` : `the page's tree: ${at}`;
    },
  };
}

/** What the page did with a toast, for a failure's record: the store's messages; the kit's notices raised (`raised`,
 *  `notify.info`) and held (a quiet page's); sonner's list, active and whole; the toaster as drawn, each toast's title
 *  and state; and the toast's marks (`toastMarks`). */
function toastRecord(h: Harness, raised: MockInstance, marks: ReturnType<typeof toastMarks>) {
  const s = h.store.getState();
  const held = renderHook(() => useHeldNotices()).result.current;
  const title = (t: unknown) => {
    const v = (t as { title?: unknown }).title;
    return typeof v === "string" ? v : null;
  };
  return {
    times: marks.times,
    store: { phone: s.phone?.state ?? null, dialog: s.dialog, mms: s.mmsSent.map((m) => m.id) },
    raised: raised.mock.calls.map((c) => String(c[0])),
    held: held.notices.map((n) => n.title),
    active: sonner.getToasts().map((t) => [t.id, title(t)]),
    history: sonner.getHistory().map((t) => [t.id, title(t)]),
    toaster: document.querySelector("[data-sonner-toaster]") !== null,
    drawn: [...document.querySelectorAll<HTMLElement>("[data-sonner-toast]")].map((e) => ({
      title: e.querySelector("[data-title]")?.textContent ?? null,
      visible: e.dataset.visible ?? null,
      removed: e.dataset.removed ?? null,
    })),
  };
}

/** A failure's record kept: on the console, and as `<name>-<time>.json` in `NGFXE_DIAG_DIR` where it is set. */
function keepRecord(name: string, record: object) {
  const text = JSON.stringify(record);
  console.error(`${name}: ${text}`);
  const dir = process.env.NGFXE_DIAG_DIR;
  if (dir) writeFileSync(join(dir, `${name}-${String(Date.now())}.json`), text);
}

describe("Incoming multimedia message", () => {
  it("sends the phone a text, from the default sender, from the Phone menu", async () => {
    const h = await phone();
    const user = userEvent.setup();
    const cmd = vi.spyOn(h.core, "command");
    await user.click(screen.getByRole("menuitem", { name: "Phone" }));
    await user.click(await screen.findByRole("menuitem", { name: "Incoming multimedia message…" }));
    const dialog = await screen.findByRole("dialog", { name: "Incoming multimedia message" });
    // what the phone needs to fetch it, under the title
    expect(dialog).toHaveAccessibleDescription(MMS_SETTINGS_NOTE);
    const send = within(dialog).getByRole("button", { name: "Send" });
    // nothing to send, and the foot says why
    expect(send).toBeDisabled();
    expect(within(dialog).getByText("Add a text, a picture, a sound or a video")).toBeInTheDocument();
    expect(within(dialog).getByLabelText("From")).toHaveValue("+15551234");
    await user.type(within(dialog).getByLabelText("Subject"), "Hi");
    await user.type(within(dialog).getByLabelText("Text"), "hello");
    expect(send).toBeEnabled();
    expect(within(dialog).queryByText("Add a text, a picture, a sound or a video")).toBeNull();
    await user.click(send);
    expect(cmd).toHaveBeenCalledWith({
      cmd: "mms_in",
      from: "+15551234",
      subject: "Hi",
      text: "hello",
      picture: null,
      clips: [],
    });
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    // the core's answer is a toast as well as the hint line's (the network's commands')
    expect(h.store.getState().notice).toMatchObject({ answers: true, error: false });
  });

  it("opens on its first field with the operator network off, the notice's way to Configuration before it", async () => {
    const h = await phone();
    act(() => {
      const p = h.store.getState().phone;
      if (p) h.store.setState({ phone: { ...p, options: { ...p.options, network: false } } });
      h.store.getState().openDialog("mms");
    });
    const dialog = await screen.findByRole("dialog", { name: "Incoming multimedia message" });
    expect(within(dialog).getByText(/Emulate operator network is off/)).toBeInTheDocument();
    // the network first: the settings' line waits for it
    expect(within(dialog).queryByText(MMS_SETTINGS_NOTE)).toBeNull();
    await waitFor(() => {
      expect(document.activeElement).toBe(within(dialog).getByLabelText("From"));
    });
    // the number given selected, as SMS and Call have it: typing replaces it
    const from = within(dialog).getByLabelText<HTMLInputElement>("From");
    expect([from.selectionStart, from.selectionEnd]).toEqual([0, from.value.length]);
    // the notice's link is a Tab back
    await userEvent.setup().tab({ shift: true });
    expect(document.activeElement).toBe(within(dialog).getByRole("button", { name: "Configuration" }));
  });

  it("is in the menu's Actions and the palette too", async () => {
    const h = await phone();
    const user = userEvent.setup();
    const network = screen.getByRole("region", { name: "Network" });
    await user.click(within(network).getByRole("button", { name: "Incoming multimedia message…" }));
    expect(h.store.getState().dialog).toBe("mms");
    act(() => {
      h.store.getState().closeDialog();
    });
    // off, and why, in words at its end
    expect(within(network).getByRole("button", { name: /^Sent multimedia messages ?, None sent yet$/ })).toBeDisabled();
    act(() => {
      h.store.getState().setPalette(true);
    });
    const palette = await screen.findByRole("dialog", { name: "Commands" });
    expect(within(palette).getByRole("option", { name: /Incoming multimedia message…/ })).toBeInTheDocument();
    expect(within(palette).getByRole("option", { name: /Sent multimedia messages/ })).toHaveAttribute(
      "aria-disabled",
      "true",
    );
  });

  it("sends a picture made smaller in the page: within 640 × 480, its quality lowered until it fits", async () => {
    const h = await phone();
    const user = userEvent.setup();
    const cmd = vi.spyOn(h.core, "command");
    act(() => {
      h.store.getState().openDialog("mms");
    });
    const dialog = await screen.findByRole("dialog", { name: "Incoming multimedia message" });
    // the browser's decoding and drawing, stood in for: a 1280 × 960 picture; a JPEG of quality 0.85 too large
    const close = vi.fn();
    vi.stubGlobal(
      "createImageBitmap",
      vi.fn(() => Promise.resolve({ width: 1280, height: 960, close })),
    );
    const ctx = new Proxy({}, { get: () => () => undefined, set: () => true });
    vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue(ctx as never);
    const tries: [number, number, number | undefined][] = [];
    vi.spyOn(HTMLCanvasElement.prototype, "toDataURL").mockImplementation(function (
      this: HTMLCanvasElement,
      _type?: string,
      quality?: number,
    ) {
      tries.push([this.width, this.height, quality]);
      const octets = quality === 0.85 ? PICTURE_MAX + 3 : 3;
      return `data:image/jpeg;base64,${"A".repeat(Math.ceil(octets / 3) * 4)}`;
    });
    const input = dialog.querySelector<HTMLInputElement>('input[name="picture"]');
    expect(input).not.toBeNull();
    expect(input).toHaveAttribute("accept", "image/*");
    if (input) fireEvent.change(input, { target: { files: [new File(["png"], "photo.png", { type: "image/png" })] } });
    expect(await within(dialog).findByText("Sent as a 640 × 480 JPEG.")).toBeInTheDocument();
    const preview = dialog.querySelector('[data-slot="file-pick-thumbnail"]');
    expect(tries).toEqual([
      [640, 480, 0.85],
      [640, 480, 0.7],
    ]);
    expect(close).toHaveBeenCalled();
    // what goes: the picture's name and the fitted size
    expect(dialog.querySelector('[data-slot="file-pick-name"]')).toHaveTextContent("photo.png · 3 bytes");
    // a picture alone is a message
    const send = within(dialog).getByRole("button", { name: "Send" });
    expect(send).toBeEnabled();
    await user.click(send);
    expect(cmd).toHaveBeenCalledWith({
      cmd: "mms_in",
      from: "+15551234",
      subject: "",
      text: "",
      picture: preview?.getAttribute("src"),
      clips: [],
    });
  });

  it("sends a sound or a video as it is, and refuses one larger than a message", async () => {
    const h = await phone();
    const user = userEvent.setup();
    const cmd = vi.spyOn(h.core, "command");
    act(() => {
      h.store.getState().openDialog("mms");
    });
    const dialog = await screen.findByRole("dialog", { name: "Incoming multimedia message" });
    const input = dialog.querySelector<HTMLInputElement>('input[name="clip"]');
    const send = within(dialog).getByRole("button", { name: "Send" });
    const large = new File([new Uint8Array(PICTURE_MAX + 1)], "film.3gp", { type: "video/3gpp" });
    if (input) fireEvent.change(input, { target: { files: [large] } });
    expect(await within(dialog).findByText(/^The file is larger than /)).toBeInTheDocument();
    expect(send).toBeDisabled();
    const voice = new File(["#!AMR\n"], "voice.amr", { type: "audio/amr" });
    if (input) fireEvent.change(input, { target: { files: [voice] } });
    await waitFor(() => {
      expect(send).toBeEnabled();
    });
    await user.click(send);
    expect(cmd).toHaveBeenCalledWith({
      cmd: "mms_in",
      from: "+15551234",
      subject: "",
      text: "",
      picture: null,
      clips: [{ name: "voice.amr", url: "data:audio/amr;base64,IyFBTVIK" }],
    });
  });

  it("says in the dialog why a picture cannot go, and sends nothing until it is taken away", async () => {
    const h = await phone();
    const user = userEvent.setup();
    act(() => {
      h.store.getState().openDialog("mms");
    });
    const dialog = await screen.findByRole("dialog", { name: "Incoming multimedia message" });
    vi.stubGlobal(
      "createImageBitmap",
      vi.fn(() => Promise.resolve({ width: 4000, height: 3000, close: vi.fn() })),
    );
    vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue(
      new Proxy({}, { get: () => () => undefined, set: () => true }) as never,
    );
    // every try too large
    vi.spyOn(HTMLCanvasElement.prototype, "toDataURL").mockReturnValue(
      `data:image/jpeg;base64,${"A".repeat(Math.ceil((PICTURE_MAX + 3) / 3) * 4)}`,
    );
    await user.type(within(dialog).getByLabelText("Text"), "hello");
    const input = dialog.querySelector<HTMLInputElement>('input[name="picture"]');
    if (input) fireEvent.change(input, { target: { files: [new File(["x"], "huge.png", { type: "image/png" })] } });
    expect(await within(dialog).findByText("Too large: choose another picture")).toBeInTheDocument();
    const send = within(dialog).getByRole("button", { name: "Send" });
    expect(send).toBeDisabled();
    await user.click(within(dialog).getByRole("button", { name: "Remove" }));
    expect(send).toBeEnabled();
  });
});

describe("Sent multimedia messages", () => {
  it("shows a message the phone sent — its picture, its text, its parts — and sends it back", async () => {
    const h = await phone();
    const user = userEvent.setup();
    await user.click(screen.getByRole("menuitem", { name: "Phone" }));
    expect(await screen.findByRole("menuitem", { name: "Sent multimedia messages" })).toHaveAttribute(
      "aria-disabled",
      "true",
    );
    await user.keyboard("{Escape}");
    await sent(h);
    expect(h.store.getState().mmsSent).toHaveLength(1);
    await user.click(screen.getByRole("menuitem", { name: "Phone" }));
    await user.click(await screen.findByRole("menuitem", { name: "Sent multimedia messages (1)" }));
    const dialog = await screen.findByRole("dialog", { name: "Sent multimedia messages" });
    const card = within(dialog).getByRole("listitem", { name: "Message 7" });
    expect(within(card).getByText("To +15550123, +15550124")).toBeInTheDocument();
    expect(within(card).getByText("Holiday")).toBeInTheDocument();
    expect(within(card).getByRole("img", { name: "photo.jpg" })).toHaveAttribute(
      "src",
      "data:image/jpeg;base64,/9j/2w==",
    );
    expect(within(card).getByText("Hello back")).toBeInTheDocument();
    const parts = within(card).getByRole("list", { name: "Its parts" });
    expect(
      within(parts)
        .getAllByRole("listitem")
        .map((li) => li.textContent),
    ).toEqual([
      "photo.jpgimage/jpeg4 B",
      "text.txttext/plain; charset=utf-810 B",
      "smil.xmlapplication/smil120 B(files only)",
    ]);
    expect(within(card).getByText(SENT.folder)).toBeInTheDocument();
    const cmd = vi.spyOn(h.core, "command");
    await user.click(within(card).getByRole("button", { name: "Send back" }));
    expect(cmd).toHaveBeenCalledWith({
      cmd: "mms_in",
      from: "+15550123",
      subject: "Holiday",
      text: "Hello back",
      picture: "data:image/jpeg;base64,/9j/2w==",
      clips: [],
    });
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
  });

  it("saves its pictures and texts in the page, newest message first", async () => {
    const h = await phone();
    const user = userEvent.setup();
    await sent(h);
    await sent(h, { ...SENT, id: 8, to: [], subject: "", parts: [TEXT] });
    act(() => {
      h.store.getState().openDialog("mms-sent");
    });
    const dialog = await screen.findByRole("dialog", { name: "Sent multimedia messages" });
    const list = within(dialog).getByRole("list", { name: "Messages" });
    const cards = within(list)
      .getAllByRole("listitem")
      .filter((li) => li.parentElement === list);
    expect(cards.map((c) => within(c).getByRole("heading").textContent)).toEqual(["Message 8", "Message 7"]);
    const newest = within(dialog).getByRole("listitem", { name: "Message 8" });
    expect(within(newest).getByText("To nobody")).toBeInTheDocument();
    expect(within(newest).getByRole("button", { name: "Save" })).toBeEnabled();
    const card = within(dialog).getByRole("listitem", { name: "Message 7" });
    await user.click(within(card).getByRole("button", { name: "Save" }));
    expect(h.deps.saved.map((d) => [d.name, d.blob.type, d.blob.size])).toEqual([
      ["mms-7-photo.jpg", "image/jpeg", 4],
      ["mms-7-text.txt", "text/plain;charset=utf-8", 10],
    ]);
    expect(within(card).getByRole("button", { name: "Save again" })).toBeInTheDocument();
  });

  it("shows a sound or a video by its name, not as a picture", async () => {
    const h = await phone();
    await sent(h, {
      ...SENT,
      parts: [
        { content_type: "audio/amr", name: "ring.amr", size: 6, data_url: "data:audio/amr;base64,IyFBTVIK" },
        { content_type: "video/3gpp", name: "film.3gp", size: 4, data_url: "data:video/3gpp;base64,AAAAAA==" },
      ],
    });
    act(() => {
      h.store.getState().openDialog("mms-sent");
    });
    const dialog = await screen.findByRole("dialog", { name: "Sent multimedia messages" });
    const card = within(dialog).getByRole("listitem", { name: "Message 7" });
    expect(within(card).queryAllByRole("img")).toEqual([]);
    expect(within(card).getByText("ring.amr")).toBeInTheDocument();
    expect(within(card).getByText("film.3gp")).toBeInTheDocument();
    expect(within(card).getByRole("button", { name: "Save" })).toBeEnabled();
  });

  it("is said in a toast whose Show opens it, and goes with the phone", async () => {
    const h = await phone();
    const raised = vi.spyOn(notify, "info");
    const marks = toastMarks("Multimedia message 41 sent");
    // a number of its own: the toasts of the tests before may still stand (sonner's list is the page's)
    marks.start();
    await sent(h, { ...SENT, id: 41 });
    marks.mark("sent");
    // held against what the page did, not against the page at a moment: the toast it asked sonner for, as sonner keeps
    // it — its words, its Show. On a loaded host sent()'s act can outlast the toast's lifetime (it is drawn a timer
    // after it is asked, and taken away 4 s on), so the page's tree may hold it no longer when the test looks; what
    // the tree showed is the failures' words (`toastMarks`)
    const said = toastSaid("Multimedia message 41 sent");
    if (said === undefined) {
      keepRecord("mms-toast", toastRecord(h, raised, marks));
      const why = raised.mock.calls.some((c) => c[0] === "Multimedia message 41 sent")
        ? "raised, and held (a quiet page)"
        : "never raised";
      expect.fail(`no toast was asked for multimedia message 41: its notice ${why}; ${marks.words()}`);
    }
    expect(said.type, marks.words()).toBe("info");
    expect(said.description, marks.words()).toBe("To +15550123, +15550124");
    const show = actionOf(said);
    expect(show?.label, marks.words()).toBe("Show");
    // its Show, as sonner's button calls it
    act(() => {
      show?.onClick({} as never);
    });
    expect(h.store.getState().dialog, marks.words()).toBe("mms-sent");
    expect(screen.getByRole("dialog", { name: "Sent multimedia messages" })).toBeInTheDocument();
    act(() => {
      h.store.getState().closePhone();
    });
    expect(h.store.getState().mmsSent).toEqual([]);
  });
});
