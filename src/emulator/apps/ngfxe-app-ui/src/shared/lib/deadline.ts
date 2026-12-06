// SPDX-License-Identifier: MPL-2.0
// A promise given a time limit.

import { asError } from "@ngfxe/host-web/text";

/** `p`'s value, or `late` where `p` fails or has not settled within `ms`. */
export function within<T>(p: Promise<T>, ms: number, late: T): Promise<T> {
  return new Promise((done) => {
    const t = setTimeout(() => {
      done(late);
    }, ms);
    p.then(
      (v) => {
        clearTimeout(t);
        done(v);
      },
      () => {
        clearTimeout(t);
        done(late);
      },
    );
  });
}

/** `p`, or a rejection (`<what>: no answer within <s> s`) where it has not settled within `ms`. A rejection that is no
 *  `Error` is passed on as one. */
export function deadline<T>(p: Promise<T>, ms: number, what: string): Promise<T> {
  return new Promise((ok, fail) => {
    const t = setTimeout(() => {
      fail(new Error(`${what}: no answer within ${String(ms / 1000)} s`));
    }, ms);
    p.then(
      (v) => {
        clearTimeout(t);
        ok(v);
      },
      (e: unknown) => {
        clearTimeout(t);
        fail(asError(e));
      },
    );
  });
}
