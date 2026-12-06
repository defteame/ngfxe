// SPDX-License-Identifier: MPL-2.0
// What removing, deleting or replacing a flash image means for the phones made from it: one that has run keeps its own
// memory; one that never ran has nothing else.

/** The question when a flash image is replaced by the registry's: it can't be undone; phones made from it that never
 *  ran (`fresh`) start from the registry's image, the rest keep their memory. */
export function imageUsers(fresh: readonly string[]): string {
  if (fresh.length === 0) return "This can't be undone; phone instances keep their memory.";
  return `This can't be undone. ${fresh.join(", ")} never ran and will start from the registry's flash image; the others keep their memory.`;
}

/** The phones a flash image's removal leaves unable to start (`fresh`: made from it, never ran), in one line. */
export function notStarting(fresh: readonly string[]): string {
  const n = fresh.length;
  return `${n === 1 ? "1 phone instance" : `${n} phone instances`} can't start without it: ${fresh.join(", ")}.`;
}
