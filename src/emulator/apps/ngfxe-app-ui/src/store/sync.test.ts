// SPDX-License-Identifier: MPL-2.0
// The operator's Sync service in the store: what it keeps while the phone runs, when the phone's synchronisation ended,
// and files too large to add.

import { describe, expect, it, vi } from "vitest";

import type { DemoCore } from "../core/mock";
import type { SyncKept } from "../core/types";
import { SYNC_FILES_MAX } from "../model/messages/sync";
import { running, started } from "../test/harness";
import { NO_SYNC } from "./sync";

const KEPT: SyncKept = {
  ...NO_SYNC.kept,
  files: [{ name: "contacts.vcf", data_url: "data:text/vcard;base64,QkVHSU4=" }],
};

describe("the Sync service's lists", () => {
  it("stay while the phone runs, with the time it was seen to end, and go when it stops", async () => {
    const h = await started();
    const core = h.core as DemoCore;
    core.emitSync({ stage: "done", counts: [], kept: KEPT });
    expect(h.store.getState().sync).toBe(NO_SYNC);
    await h.store.getState().powerOn();
    await running(h);
    // the end of long ago a snapshot brings has no time
    core.emitSync({ stage: "done", counts: [], kept: KEPT });
    expect(h.store.getState().sync).toMatchObject({ stage: "done", kept: KEPT, at: null });
    core.emitSync({ stage: "running", counts: [], kept: null });
    expect(h.store.getState().sync).toMatchObject({ stage: "running", kept: KEPT, at: null });
    core.emitSync({ stage: "done", counts: [], kept: null });
    const { at } = h.store.getState().sync;
    expect(at).not.toBeNull();
    // entries added after it keep its time
    core.emitSync({ stage: "done", counts: [], kept: KEPT });
    expect(h.store.getState().sync.at).toBe(at);
    h.store.getState().forgetSync();
    expect(h.store.getState().sync).toBe(NO_SYNC);
  });

  it("take no more than the service keeps", async () => {
    const h = await started();
    await h.store.getState().powerOn();
    await running(h);
    const cmd = vi.spyOn(h.core, "command");
    await h.store.getState().addToSync([new File([new Uint8Array(SYNC_FILES_MAX + 1)], "all.vcf")]);
    expect(cmd).not.toHaveBeenCalled();
    expect(h.store.getState().message).toMatchObject({ error: true, text: "all.vcf is larger than 4.2 MB" });
  });
});
