// SPDX-License-Identifier: MPL-2.0
// The search of a list.

import { SearchField } from "@ngfxe/ui-kit/components/search-field";

import type { Files } from "./useFiles";

export function ListSearch({ f, what, name }: { f: Files; what: string; name: string }) {
  return (
    <SearchField
      className="flex-1"
      value={f.words}
      onValueChange={f.find}
      clearLabel="Clear the search"
      placeholder={what}
      aria-label={name}
    />
  );
}
