// SPDX-License-Identifier: MPL-2.0
// Tests the hooks that read keys: each key read once while wanted, released when the component goes, any number of
// keys at once.
import { render, screen, waitFor } from "@testing-library/react";
import type { ReactNode } from "react";
import { describe, expect, it } from "vitest";

import { FIXTURE, catalogOf } from "../../test/support.ts";
import { productKey } from "../model/keys.ts";
import { fakeApi } from "../test/fakeApi.ts";
import { createCatalog } from "./catalog.ts";
import { CatalogProvider } from "./context.tsx";
import { useResources } from "./hooks.ts";

const catalog = await catalogOf(FIXTURE);

function Types({ ids }: { ids: readonly string[] }): ReactNode {
  const reads = useResources(ids.map(productKey));
  return (
    <ul>
      {[...reads].map(([key, r]) => (
        <li key={key} data-status={r.status}>
          {r.value?.id ?? key}
        </li>
      ))}
    </ul>
  );
}

describe("useResources", () => {
  it("reads every key it is given, six as one, each once, and lets them go when unmounted", async () => {
    const api = fakeApi(catalog);
    const store = createCatalog(api, { index: catalog.current.index });
    const ids = ["ZA-1", "ZA-2", "ZA-3", "ZB-10", "ZC-5", "ZD-7"];
    const { unmount } = render(
      <CatalogProvider store={store}>
        <Types ids={ids} />
      </CatalogProvider>,
    );
    await waitFor(() =>
      expect(screen.getAllByRole("listitem").map((li) => li.dataset.status)).toEqual(ids.map(() => "ready")),
    );
    expect(screen.getAllByRole("listitem").map((li) => li.textContent)).toEqual(ids);
    expect(api.asked).toEqual(ids.map(productKey));
    unmount();
    // no one wants them now: a new reading drops them
    await store.getState().refresh();
    expect(store.getState().entries.size).toBe(0);
  });
});
