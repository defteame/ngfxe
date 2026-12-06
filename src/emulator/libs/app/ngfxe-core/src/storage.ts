// SPDX-License-Identifier: MPL-2.0
// Persistent storage for this origin, as both cores ask for it (`persist`, `persisted`) through `navigator.storage`;
// null where it cannot say (no `navigator.storage`, Node).

/** The browser's `navigator.storage`, as far as these two use it (none in Node). */
function storageManager(): { persist?: () => Promise<boolean>; persisted?: () => Promise<boolean> } | undefined {
  return (
    globalThis as {
      navigator?: { storage?: { persist?: () => Promise<boolean>; persisted?: () => Promise<boolean> } };
    }
  ).navigator?.storage;
}

/** Asks the browser to keep this origin's storage; null where it cannot say (no `navigator.storage`, Node). Firefox
 *  asks the person first and answers only when they do. */
export async function persistStorage(): Promise<boolean | null> {
  const storage = storageManager();
  if (!storage?.persist) {
    return null;
  }
  try {
    return await storage.persist();
  } catch {
    return null;
  }
}

/** Whether the browser keeps this origin's storage now, without asking the person; null where it cannot say. */
export async function persistedStorage(): Promise<boolean | null> {
  const storage = storageManager();
  if (!storage?.persisted) {
    return null;
  }
  try {
    return await storage.persisted();
  } catch {
    return null;
  }
}
