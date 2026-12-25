// SPDX-License-Identifier: MPL-2.0
// The menu's Status section: the phone's readouts (the status card's rows and the DSP in the configuration's words) as
// one key/value list, then what the phone sees and hears (`./MediaGroups.tsx`). Asked for at a group (`menu.group`: the
// camera and microphone), the menu's own scroller brings that group to the top (the page never moves).

import { useEffect, useRef } from "react";

import { KeyValue, KeyValueList } from "@ngfxe/ui-kit/components/key-value-list";
import { cn } from "@ngfxe/ui-kit/utils";
import { asked, pageFlags } from "../../../core/flags";
import { OFFERS } from "../../../model/options/dsp";
import { useApp } from "../../../store/context";
import { type PhoneSession } from "../../../store/store";
import { Bars } from "../meters/Bars";
import { statusRows, type StatusRow } from "../../../model/status/status";
import { Group } from "./Group";
import { MediaGroups } from "./MediaGroups";

const TONE: Record<StatusRow["tone"], string> = {
  text: "text-foreground",
  dim: "text-muted-foreground",
  on: "text-success",
  warn: "text-warning",
};

/** The DSP in the configuration's words: its offer's name, before what it lacks. */
function dspWords(dsp: string): string {
  const offer = OFFERS.find((o) => o.dsp === dsp)?.words ?? dsp;
  return offer.split(":")[0] ?? offer;
}

/** The phone's readouts: the status card's rows in order (the second core's where the page was asked for one), then the
 *  DSP. */
function StatusRows({ phone }: { phone: PhoneSession }) {
  const relay = useApp((s) => s.gateway?.health ?? null);
  const dsp = useApp((s) => s.dsp);
  return (
    <KeyValueList>
      {statusRows(phone.status, relay, asked(pageFlags(), "core.second")).map((r) => (
        <KeyValue key={r.label} label={r.label} data-tone={r.tone}>
          <span className={cn("inline-flex min-w-0 items-center gap-2 [overflow-wrap:anywhere]", TONE[r.tone])}>
            {r.bars === undefined ? null : <Bars n={r.bars} />}
            <span>{r.value}</span>
          </span>
        </KeyValue>
      ))}
      <KeyValue label="DSP" data-tone="text">
        {dspWords(dsp)}
      </KeyValue>
    </KeyValueList>
  );
}

export function StatusTab({ phone }: { phone: PhoneSession }) {
  const asked = useApp((s) => s.menu.asked);
  const group = useApp((s) => s.menu.group);
  const root = useRef<HTMLDivElement>(null);
  // a group asked for: brought to the top of the menu's scroller, once per asking
  useEffect(() => {
    if (group === null) return;
    const at = root.current?.querySelector<HTMLElement>(`[data-menu-group="${group}"]`);
    const scroller = at?.closest<HTMLElement>("[data-menu-scroll]");
    const content = at?.closest<HTMLElement>("[data-menu-content]");
    if (!at || !scroller || !content) return;
    const pad = parseFloat(getComputedStyle(content).paddingTop) || 0;
    scroller.scrollTop += at.getBoundingClientRect().top - scroller.getBoundingClientRect().top - pad;
  }, [asked, group]);
  return (
    <div ref={root} className="flex flex-col gap-5">
      <Group title="Phone" name="phone">
        <StatusRows phone={phone} />
      </Group>
      <MediaGroups phone={phone} />
    </div>
  );
}
