// SPDX-License-Identifier: MPL-2.0
// The timeline's bar: the product types placed, the lineage's links, a link that lists those without the date, and the
// zoom. The date field, the lanes and the lineage are the toolbar's (`TimelineSelects.tsx`).

import type { ReactNode } from "react";

import { ClusterButton, ZoomCluster } from "@ngfxe/ui-kit/components/control-cluster";
import { TextLink } from "@ngfxe/ui-kit/components/text-link";

import { ZOOMS } from "../../../model/timeline.ts";
import { count } from "../../../model/words.ts";
import { Link } from "../../../shared/ui/Link.tsx";
import { BAND } from "../../../shared/ui/links.ts";

export function TimelineBar(props: {
  /** The lineage's arrows drawn; null where the lineage is off or nothing is placed. */
  links: number | null;
  placed: number;
  undated: number;
  /** The address that lists the rows without this date. */
  undatedHref: string;
  /** The zoom's step (`ZOOMS`), and its change; null puts back the usual one. */
  zoom: number;
  onZoom: (zoom: number | null) => void;
}): ReactNode {
  const { zoom, onZoom } = props;
  const perYear = `${ZOOMS[zoom]} px a year`;
  return (
    <div className="flex shrink-0 items-center gap-4 px-pad py-2 hairline-b">
      <p className="min-w-0 flex-1 text-note text-muted-foreground">
        {count(props.placed, "product type")} placed
        {props.links === null ? null : (
          <>
            {/* the dot kept with the words before it (a no-break space): it ends a line, never starts one */}
            {"\u00a0· "}
            <span className="tabular-nums" data-testid="lineage-count">
              {count(props.links, "lineage link")}
            </span>
          </>
        )}
        {props.undated > 0 ? (
          <>
            {"\u00a0· "}
            <TextLink asChild className={BAND}>
              <Link to={props.undatedHref}>{props.undated} without this date</Link>
            </TextLink>
          </>
        ) : null}
      </p>
      <ZoomCluster
        lift="flat"
        className="shrink-0"
        out={{ label: "Zoom out", disabled: zoom === 0, onClick: () => onZoom(Math.max(0, zoom - 1)) }}
        in={{
          label: "Zoom in",
          disabled: zoom === ZOOMS.length - 1,
          onClick: () => onZoom(Math.min(ZOOMS.length - 1, zoom + 1)),
        }}
      >
        <ClusterButton
          shape="figure"
          aria-label={`${perYear}, back to the usual zoom`}
          title="Back to the usual zoom"
          onClick={() => onZoom(null)}
        >
          {perYear}
        </ClusterButton>
      </ZoomCluster>
    </div>
  );
}
