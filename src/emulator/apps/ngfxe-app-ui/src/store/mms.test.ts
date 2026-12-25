// SPDX-License-Identifier: MPL-2.0
// The multimedia messages the phone sent, as the store keeps them: kept while the phone runs (the newest sixteen),
// their parts as the page saves them, and a message sent back to the phone.

import { describe, expect, it } from "vitest";

import type { DemoCore } from "../core/mock";
import type { MmsSent } from "../core/types";
import { running, started } from "../test/harness";
import { backOf, blobOfDataUrl, MMS_KEPT, mmsDownloads } from "./mms";

const SENT: MmsSent = {
  id: 3,
  to: ["+15550123", "someone@example.org"],
  subject: "Hi",
  folder: "phones/demo/mms/20261024-120000-sent-3",
  parts: [
    { content_type: "text/plain; charset=utf-8", name: "text.txt", size: 5, text: "first" },
    { content_type: "image/gif", name: "a.gif", size: 3, data_url: "data:image/gif;base64,R0lG" },
    { content_type: "image/png", name: "b.png", size: 3, data_url: "data:image/png;base64,iVBO" },
    { content_type: "text/plain", name: "2-text.txt", size: 6, text: "second" },
    { content_type: "audio/amr", name: "voice.amr", size: 6, data_url: "data:audio/amr;base64,IyFBTVIK" },
    { content_type: "video/3gpp", name: "clip.3gp", size: 3, data_url: "data:video/3gpp;base64,AAAA" },
    { content_type: "application/smil", name: "smil.xml", size: 99 },
  ],
};

describe("a message the phone sent", () => {
  it("is sent back from its first recipient: its subject, its texts, its first picture, its sound and video", () => {
    expect(backOf(SENT)).toEqual({
      cmd: "mms_in",
      from: "+15550123",
      subject: "Hi",
      text: "first\nsecond",
      picture: "data:image/gif;base64,R0lG",
      clips: [
        { name: "voice.amr", url: "data:audio/amr;base64,IyFBTVIK" },
        { name: "clip.3gp", url: "data:video/3gpp;base64,AAAA" },
      ],
    });
    // no recipient: the core's default sender; no picture, no text: none
    expect(backOf({ ...SENT, to: [], parts: [] })).toEqual({
      cmd: "mms_in",
      from: "",
      subject: "Hi",
      text: "",
      picture: null,
      clips: [],
    });
  });

  it("is saved as its files and texts, each named for the message; a part with neither stays in the folder", async () => {
    const files = mmsDownloads(SENT);
    expect(files.map((f) => [f.name, f.blob.type, f.blob.size])).toEqual([
      ["mms-3-text.txt", "text/plain;charset=utf-8", 5],
      ["mms-3-a.gif", "image/gif", 3],
      ["mms-3-b.png", "image/png", 3],
      ["mms-3-2-text.txt", "text/plain;charset=utf-8", 6],
      ["mms-3-voice.amr", "audio/amr", 6],
      ["mms-3-clip.3gp", "video/3gpp", 3],
    ]);
    expect([...new Uint8Array(await (files[1]?.blob ?? new Blob()).arrayBuffer())]).toEqual([0x47, 0x49, 0x46]);
    expect(await files[3]?.blob.text()).toBe("second");
  });

  it("reads a data: URL's octets, or says it is none", async () => {
    expect(await blobOfDataUrl("data:text/plain,a%20b")?.text()).toBe("a b");
    expect(blobOfDataUrl("data:image/png;base64,iVBO")?.size).toBe(3);
    expect(blobOfDataUrl("data:image/png;base64,***")).toBeNull();
    expect(blobOfDataUrl("data:text/plain,%E0%A4%A")).toBeNull();
    expect(blobOfDataUrl("https://example.org/a.png")).toBeNull();
  });

  it("is kept while the phone runs — the newest sixteen — and forgotten when it stops", async () => {
    const h = await started();
    const core = h.core as DemoCore;
    // none kept with no phone running
    core.emitMmsSent(SENT);
    expect(h.store.getState().mmsSent).toEqual([]);
    await h.store.getState().powerOn();
    await running(h);
    for (let i = 1; i <= MMS_KEPT + 2; i++) core.emitMmsSent({ ...SENT, id: i });
    const kept = h.store.getState().mmsSent;
    expect(kept.map((m) => m.id)).toEqual(Array.from({ length: MMS_KEPT }, (_, i) => i + 3));
    expect(new Set(kept.map((m) => m.key)).size).toBe(MMS_KEPT);
    h.store.getState().saveMms(kept[0]?.key ?? 0);
    expect(h.deps.saved.map((d) => d.name)).toEqual([
      "mms-3-text.txt",
      "mms-3-a.gif",
      "mms-3-b.png",
      "mms-3-2-text.txt",
      "mms-3-voice.amr",
      "mms-3-clip.3gp",
    ]);
    expect(h.store.getState().mmsSent[0]?.saved).toBe(true);
    h.store.getState().closePhone();
    expect(h.store.getState().mmsSent).toEqual([]);
  });
});
