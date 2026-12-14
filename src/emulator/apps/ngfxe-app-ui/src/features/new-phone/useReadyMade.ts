// SPDX-License-Identifier: MPL-2.0
// The model's pre-built flash images in the registry's offer, and why there are none.

import { useMemo } from "react";

import type { ImageOfferRow } from "../../core/types";
import { useApp, useCan } from "../../store/context";
import { catalogRows } from "../../store/premade";

/** The model's offer rows, and why there are none (null: there are some, or the offer is still being asked for). */
export function useReadyMade(product: string): { rows: ImageOfferRow[]; why: string | null; loading: boolean } {
  const premade = useCan("premade");
  const catalog = useApp((s) => s.images.catalog);
  const loading = useApp((s) => s.images.loading);
  const error = useApp((s) => s.images.error);
  const rows = useMemo(
    () => catalogRows(catalog).filter((r) => catalog?.groups.find((g) => g.rows.includes(r))?.product === product),
    [catalog, product],
  );
  if (!premade) return { rows, why: "No registry.", loading: false };
  // the desktop's registries off (its banner says so): nothing was asked, so nothing to say
  if (catalog?.off === true) return { rows, why: null, loading: false };
  if (catalog === null) {
    if (loading) return { rows, why: null, loading: true };
    return {
      rows,
      why:
        error === null
          ? "No flash images in the registry."
          : // the service's own words in the line's tooltip (an address and a status code are no line for a person)
            "Registry unavailable.",
      loading: false,
    };
  }
  // said of the registry's own (pre-built) images, so a list of imported ones under it is not read as none
  if (rows.length === 0) return { rows, why: "No pre-built flash images yet.", loading: false };
  return { rows, why: null, loading: false };
}
