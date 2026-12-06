// SPDX-License-Identifier: MPL-2.0
// The route the address names, a list's bare address read with the person's opening view (`model/routes.ts`).

import { useMemo } from "react";

import { type Route, parseRoute } from "../model/routes.ts";
import { usePref } from "../store/prefs.ts";
import { type Address, useAddress } from "../shared/lib/router.ts";

export function useRoute(): { route: Route; address: Address } {
  const address = useAddress();
  const [products] = usePref("opening.products");
  const [hardware] = usePref("opening.hardware");
  const { path, search, hash } = address;
  const route = useMemo(
    () => parseRoute({ path, search, hash }, { products, hardware }),
    [path, search, hash, products, hardware],
  );
  return { route, address };
}
