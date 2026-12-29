// SPDX-License-Identifier: MPL-2.0

/** Whether this scope may share memory with its workers and its worklets: cross-origin isolated, where
 *  `SharedArrayBuffer` is. */
export function canShare(scope: unknown = globalThis): boolean {
  const g = scope as { crossOriginIsolated?: boolean; SharedArrayBuffer?: unknown };
  return typeof g.SharedArrayBuffer === "function" && g.crossOriginIsolated === true;
}
