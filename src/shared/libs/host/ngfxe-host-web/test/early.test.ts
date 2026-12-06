// SPDX-License-Identifier: MPL-2.0
// A worker's first messages kept while its module loads, then handed to the handler it set, in order (../src/early.ts).

import { describe, expect, it } from "vitest";

import { holdEarly } from "../src/early.ts";

describe("a worker's first messages", () => {
  it("are kept until the module sets its handler, then handed to it in order", () => {
    const scope: { onmessage: ((ev: MessageEvent) => void) | null } = { onmessage: null };
    const release = holdEarly(scope);
    scope.onmessage?.({ data: 1 } as MessageEvent);
    scope.onmessage?.({ data: 2 } as MessageEvent);
    const got: unknown[] = [];
    // no handler of the module's yet: they stay kept
    release();
    scope.onmessage = (ev) => got.push(ev.data);
    release();
    scope.onmessage({ data: 3 } as MessageEvent);
    expect(got).toEqual([1, 2, 3]);
  });
});
