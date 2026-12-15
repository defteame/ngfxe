// SPDX-License-Identifier: MPL-2.0
// The editor's drafts as the library lists them: the draft a package opens with, the id a new one takes, when and where
// one was kept, the mirror's state and the hidden and locked lists its editor block keeps, and a draft an older build
// kept refused in words.

import { describe, expect, it } from "vitest";

import type { Skin5Package, SkinPackage } from "@ngfxe/core";

import { testPackage } from "../../test/skinDoc";
import { draftOf, draftRefused, editorBlock, keptAt, layersKept, mirrorKept, newDraftId, wantOf } from "./drafts";
import { axisOfSession, createSession, docNow } from "./session";

const draft = (id: string, pkg: string, changed: number) => ({ id, package: pkg, title: id, fits: [], changed });

describe("the editor's drafts", () => {
  it("opens a person's own package on its draft, a built-in package on its newest copy's", () => {
    const drafts = [draft("mine", "mine", 1), draft("rh-20-copy", "rh-20", 2), draft("rh-20-copy-2", "rh-20", 3)];
    expect(draftOf({ id: "mine", built_in: false }, drafts)?.id).toBe("mine");
    expect(draftOf({ id: "other", built_in: false }, drafts)).toBeNull();
    expect(draftOf({ id: "rh-20", built_in: true }, drafts)?.id).toBe("rh-20-copy-2");
    expect(draftOf({ id: "npl-5", built_in: true }, drafts)).toBeNull();
  });

  it("keeps a new draft under a person's own package's id, a built-in package's under its copy's as a copy is offered", () => {
    expect(newDraftId({ id: "mine", built_in: false }, [{ id: "mine" }], [])).toBe("mine");
    expect(newDraftId({ id: "rh-20", built_in: true }, [{ id: "rh-20" }], [])).toBe("rh-20-copy");
    // a package of that id, or another package's draft: the next id; this package's own draft: taken over
    expect(newDraftId({ id: "rh-20", built_in: true }, [{ id: "rh-20" }, { id: "rh-20-copy" }], [])).toBe(
      "rh-20-copy-2",
    );
    expect(
      newDraftId({ id: "rh-20", built_in: true }, [{ id: "rh-20" }], [{ id: "rh-20-copy", package: "npl-5" }]),
    ).toBe("rh-20-copy-2");
    expect(
      newDraftId({ id: "rh-20", built_in: true }, [{ id: "rh-20" }], [{ id: "rh-20-copy", package: "rh-20" }]),
    ).toBe("rh-20-copy");
  });

  it("says when a draft was kept: its time that day, else its day too", () => {
    const now = new Date(2026, 10, 28, 16, 30).getTime();
    expect(keptAt(new Date(2026, 10, 28, 14, 2).getTime(), now)).toBe("14:02");
    expect(keptAt(new Date(2026, 10, 27, 9, 5).getTime(), now)).toBe("27 Nov, 09:05");
  });

  it("reads where a draft was from its editor block, and nothing from a block that says none or is of another format", () => {
    expect(wantOf('{"format":5,"look":"grey","view":"front@open"}')).toEqual({ look: "grey", view: "front@open" });
    expect(wantOf(null)).toEqual({});
    expect(wantOf("not JSON")).toEqual({});
    expect(wantOf('{"format":5,"look":3}')).toEqual({ look: undefined, view: undefined });
    // a block of no format, or another: nothing read from it
    expect(wantOf('{"skin":"grey","view":"front"}')).toEqual({});
  });

  it("refuses in words a draft an older build kept: its document of an older format", () => {
    expect(draftRefused(JSON.stringify(testPackage()))).toBeNull();
    expect(draftRefused('{"schema":"ngfxe.skin/4","skins":[]}')).toBe(
      "The draft is from an older ngfxe (`ngfxe.skin/4`): it cannot be read and is discarded.",
    );
    expect(draftRefused("{}")).toBe(
      "The draft is from an older ngfxe (no format): it cannot be read and is discarded.",
    );
  });
});

describe("the mirror in a draft", () => {
  it("keeps mirror mode, the axis set by hand and its lock, and a draft resumed has them back", () => {
    const pkg: SkinPackage = {
      id: "test-fold",
      title: "A test fold",
      built_in: false,
      skins: [],
      fits: ["TF-1"],
      findings: [],
      files: [],
      front: null,
    };
    const m: Skin5Package = testPackage();
    const s = createSession(pkg, m, {});
    s.getState().setAxis({ at: [310, 0], dir: [0, 1], keystone: 0, skew: 0 });
    s.getState().lockAxis(true);
    s.getState().setMirror(false);
    const block = editorBlock(s.getState());
    const read = JSON.parse(block) as { format?: unknown; look?: unknown; view?: unknown; mirror?: unknown };
    expect([read.format, read.look, read.view]).toEqual([5, "silver", "front@open"]);
    expect(read.mirror).toEqual({
      on: false,
      axes: { "silver/front@open": { at: [310, 0], dir: [0, 1], keystone: 0, skew: 0 } },
      locked: true,
    });
    // resumed from it: mirror mode off, the axis set by hand, locked
    const kept = mirrorKept(block);
    const r = createSession(pkg, m, {}, {}, Date.now, [], {
      id: "test-fold",
      resumed: docNow(s.getState()).manifest,
      ...(kept === undefined ? {} : { mirror: kept }),
    });
    expect(axisOfSession(r.getState())).toMatchObject({ axis: { at: [310, 0] }, hand: true, words: "set by hand" });
    expect(r.getState().axisLocked).toBe(true);
    expect(r.getState().mirror).toBe(false);
    // a block of none of it: the session as it opens
    expect(mirrorKept('{"format":5,"look":"silver"}')).toBeUndefined();
    const plain = createSession(pkg, m, {}, {}, Date.now, [], { id: "test-fold", resumed: m });
    expect([axisOfSession(plain.getState()).hand, plain.getState().axisLocked]).toEqual([false, false]);
  });

  it("keeps the lists hidden and locked, and a draft resumed has them back", () => {
    const pkg: SkinPackage = {
      id: "test-fold",
      title: "A test fold",
      built_in: false,
      skins: [],
      fits: ["TF-1"],
      findings: [],
      files: [],
      front: null,
    };
    const m: Skin5Package = testPackage();
    const s = createSession(pkg, m, {});
    s.getState().showLayer("lights", false);
    s.getState().lockLayer("keys", true);
    s.getState().lockLayer("caps", true);
    const block = editorBlock(s.getState());
    const read = JSON.parse(block) as { hidden?: unknown; locked?: unknown };
    expect([read.hidden, read.locked]).toEqual([["lights"], ["keys", "caps"]]);
    const kept = layersKept(block);
    const r = createSession(pkg, m, {}, {}, Date.now, [], {
      id: "test-fold",
      resumed: docNow(s.getState()).manifest,
      ...(kept === undefined ? {} : { layers: kept }),
    });
    expect(r.getState().layers).toEqual(s.getState().layers);
    expect(r.getState().locked).toEqual(s.getState().locked);
    // a block of neither (an older one): every list shown and none locked; a name this editor does not know: let be
    expect(layersKept('{"format":5,"look":"silver"}')).toBeUndefined();
    expect(layersKept('{"format":5,"hidden":["shoes"],"locked":["keys"]}')?.locked.keys).toBe(true);
  });
});
