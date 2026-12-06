// SPDX-License-Identifier: MPL-2.0
// A skin package's picture in React: its URL from the core (`skinPicture`: a built-in package's beside the page, a
// person's own as an object URL of the core's bytes), kept while the next one loads, a person's own revoked once
// replaced. The Skins page's tiles and Home's phone cards show their pictures with it.

import { useEffect, useRef, useState } from "react";

import type { SkinPackage } from "@ngfxe/core";

import { useAppStore } from "./context";

/** The address of `pkg`'s picture `file` (none: null). */
export function useSkinPicture(pkg: SkinPackage | null | undefined, file: string | null): string | null {
  const store = useAppStore();
  const [url, setUrl] = useState<string | null>(null);
  const shown = useRef<string | null>(null);
  const has = pkg != null && file !== null;
  useEffect(() => {
    if (pkg == null || file === null) return;
    let live = true;
    void store
      .getState()
      .skinPicture(pkg, file)
      .then((u) => {
        if (!live) {
          if (u?.startsWith("blob:")) URL.revokeObjectURL(u);
          return;
        }
        const was = shown.current;
        shown.current = u;
        setUrl(u);
        if (was !== null && was !== u && was.startsWith("blob:")) URL.revokeObjectURL(was);
      });
    return () => {
      live = false;
    };
  }, [store, pkg, file]);
  useEffect(
    () => () => {
      if (shown.current?.startsWith("blob:")) URL.revokeObjectURL(shown.current);
    },
    [],
  );
  return has ? url : null;
}
