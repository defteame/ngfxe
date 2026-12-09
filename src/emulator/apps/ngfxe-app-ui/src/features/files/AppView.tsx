// SPDX-License-Identifier: MPL-2.0
// A Java app opened from its row: its icon, larger, its maker, its version and the rest that is known of it.

import { useMemo } from "react";

import { badgesOf, factsOf, MarkBadges, type Fact } from "@ngfxe/preview";
import { KeyValue, KeyValueList } from "@ngfxe/ui-kit/components/key-value-list";
import { count, formatSize } from "@ngfxe/ui-kit/format";

import type { PhoneApp } from "../../core/types";
import { inItsMenuAlone, type Listed } from "../../model/files/apps";
import { IN_ITS_MENU } from "../../model/files/words";
import { useAppStore } from "../../store/context";
import { AppTile } from "./AppTile";
import { iconsOf, LARGE_ICON } from "./icons";
import type { Files } from "./useFiles";

/** What is known of it, its maker and its version first. */
function factsOfApp(row: Listed, app: PhoneApp): Fact[] {
  return [
    ...(app.vendor === undefined ? [] : [{ name: "Maker", value: app.vendor }]),
    ...(app.version === undefined ? [] : [{ name: "Version", value: app.version }]),
    ...factsOf(row, (n) => `${formatSize(n)} in ${count(app.files.length, "file")}`).map((x) =>
      x.name === "Kind" && app.kind === "game" ? { ...x, value: "Java game" } : x,
    ),
  ];
}

export function AppView({ f, row, app }: { f: Files; row: Listed; app: PhoneApp }) {
  const store = useAppStore();
  const { phone } = f;
  const icons = useMemo(() => iconsOf((x) => store.getState().fileBytes(phone, x.id), LARGE_ICON), [store, phone]);
  return (
    <div className="flex flex-col gap-4" data-app-view={app.kind ?? ""}>
      <div className="flex items-center gap-4">
        <AppTile row={row} icons={icons} side={LARGE_ICON} />
        {badgesOf(app.marks).length === 0 ? null : (
          <div className="flex flex-wrap gap-1.5">
            <MarkBadges marks={app.marks} />
          </div>
        )}
      </div>
      <KeyValueList>
        {factsOfApp(row, app).map((x) => (
          <KeyValue key={`${x.name} ${x.value}`} label={x.name}>
            <span className="wrap-anywhere">{x.value}</span>
          </KeyValue>
        ))}
      </KeyValueList>
      {f.deletes && inItsMenuAlone(f.view?.apps ?? [], app) ? (
        <p className="text-note text-muted-foreground">{IN_ITS_MENU}</p>
      ) : null}
    </div>
  );
}
