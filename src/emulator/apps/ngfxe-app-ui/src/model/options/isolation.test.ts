// SPDX-License-Identifier: MPL-2.0
// The page's isolation in its words: isolated, the ring unless the page's flags turn it off; not, messages, a call's
// first seconds slower; the desktop's.
import { describe, expect, it } from "vitest";

import { resolveFlags } from "../../core/flags";
import { isolationOf } from "./isolation";

describe("the page's cross-origin isolation", () => {
  it("isolated: the maker's answers through shared memory, unless the page's flags turn the ring off", () => {
    const on = isolationOf({ crossOriginIsolated: true }, false, resolveFlags("?dsp=lle", null, null));
    expect(on).toMatchObject({ isolated: true, ring: true });
    expect(on.line).toBe("isolated");
    const byAddress = isolationOf(
      { crossOriginIsolated: true },
      false,
      resolveFlags("?dsp=lle&xlatring=off", null, null),
    );
    expect(byAddress).toMatchObject({ isolated: true, ring: false });
    expect(byAddress.line).toBe("isolated; shared memory off (dsp.xlat_ring)");
    const byEnv = isolationOf(
      { crossOriginIsolated: true },
      false,
      resolveFlags(
        "",
        { schema: "ngfxe.env/1", env: "local", public: false, overrides: "any", flags: { "dsp.xlat_ring": false } },
        null,
      ),
    );
    expect(byEnv).toMatchObject({ isolated: true, ring: false });
  });

  it("not isolated: messages, a call's first seconds slower — whatever the reason", () => {
    const plain = isolationOf({ crossOriginIsolated: false });
    expect(plain).toMatchObject({ isolated: false, ring: false });
    expect(plain.line).toBe("not isolated: a call's first seconds are slower");
    expect(isolationOf({}).isolated).toBe(false);
  });

  it("the desktop: nothing to share, its machine is native", () => {
    expect(isolationOf({ crossOriginIsolated: false }, true)).toMatchObject({ ring: false });
    expect(isolationOf({ crossOriginIsolated: false }, true).line).toBe("not needed");
  });
});
