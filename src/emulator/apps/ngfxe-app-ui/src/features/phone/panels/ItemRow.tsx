// SPDX-License-Identifier: MPL-2.0
// A file on its way to the phone, as a row (`QueueRow.tsx`): in the list its state in a word where the heading over it
// doesn't say it, and as the one at work (`now`) with where it stands under it: how far it is, the person's step on the
// phone set apart, or the question what becomes of a name the phone has. A press opens what a row has no room for: the
// file's own name, where it goes, the way it takes where there is a choice, and *Send again* for one that is there.

import { RefreshCwIcon, SmartphoneIcon } from "lucide-react";

import type { SendWay } from "@ngfxe/core";
import { Thumb, type Thumbs } from "@ngfxe/preview";
import { Button } from "@ngfxe/ui-kit/components/button";
import { Callout, Progress, Spinner } from "@ngfxe/ui-kit/components/form";
import { NativeSelect, NativeSelectOption } from "@ngfxe/ui-kit/components/native-select";
import { formatBytes, formatSize } from "@ngfxe/ui-kit/format";

import type { ItemView, QueueCmd, Via } from "../../../core/types";
import { againHelps, cancelCmds, itemFacts, ownNames, rowSays, symbolOf } from "../../../model/content/queue";
import { isApp, percent, says } from "../../../model/content/says";
import { cancellable, ended, otherWayWords, wayToldWords } from "../../../store/content";
import { useAppStore } from "../../../store/context";
import { QueueRow, type Opens } from "./QueueRow";
import { RowX } from "./RowX";

/** Where the file at work stands, under its row. */
function Standing({ item, command }: { item: ItemView; command: (cmd: QueueCmd) => () => void }) {
  const s = says(item);
  const p = percent(item);
  if (s.tone === "step")
    return (
      <Callout variant="primary" icon={<SmartphoneIcon aria-hidden="true" />} data-phone-step="">
        <div className="flex min-w-0 flex-1 flex-col gap-0.5">
          {s.step === undefined ? null : <span className="text-note text-muted-foreground">{s.line}</span>}
          <span className="font-medium wrap-anywhere">
            {s.step ?? s.line}
            {s.code === undefined ? null : (
              <>
                {" "}
                <span className="font-mono select-text" data-phone-code="">
                  {s.code}
                </span>
              </>
            )}
          </span>
          {s.note === undefined ? null : <span className="text-note text-muted-foreground">{s.note}</span>}
          {/* a name the phone has: nothing is written until one of the two is chosen */}
          {item.stage.stage === "name_taken" ? (
            <span className="flex flex-wrap gap-2 pt-1.5">
              <Button variant="outline" size="xs" onClick={command({ op: "name", item: item.id, replace: true })}>
                Replace
              </Button>
              <Button variant="outline" size="xs" onClick={command({ op: "name", item: item.id, replace: false })}>
                Keep both
              </Button>
            </span>
          ) : null}
        </div>
      </Callout>
    );
  const sending = item.stage.stage === "sending";
  return (
    <div className="flex flex-col gap-1.5">
      <span className="flex items-center gap-2 text-note">
        {sending || item.stage.stage === "checked" ? null : <Spinner size="note" className="shrink-0" />}
        <span className="min-w-0 flex-1">{s.line}</span>
        {/* the bytes going out are not read out */}
        {s.note === undefined ? null : (
          <span className="text-muted-foreground tabular-nums" aria-live={sending ? "off" : "polite"}>
            {s.note}
          </span>
        )}
      </span>
      {sending && p !== null ? <Progress value={p} aria-label={`${item.title}: sent`} /> : null}
    </div>
  );
}

export function ItemRow({
  item,
  ways,
  chosen,
  thumbs,
  now = false,
  above = false,
  open,
  onOpen,
  lit,
}: {
  item: ItemView;
  ways: readonly SendWay[];
  chosen: Via | null;
  thumbs: Thumbs;
  now?: boolean;
  /** What is left to do with it stands in the row above already. */
  above?: boolean;
  open: boolean;
  onOpen: (id: number | null) => void;
  lit: boolean;
}) {
  const store = useAppStore();
  const command =
    (...cmds: QueueCmd[]) =>
    () => {
      for (const cmd of cmds) store.getState().contentCommand(cmd);
    };
  const { title } = item;
  const { tone } = says(item);
  const done = ended(item);
  const gone = item.stage.stage === "refused" || item.stage.stage === "cancelled";
  const standing = now && (!done || tone === "step");
  const row = rowSays(item);
  const route = item.routes[item.route ?? 0];
  const names = ownNames(item);
  const way = done ? null : wayToldWords(item, ways, chosen);
  const facts = gone || (!standing && row.placed) ? [] : itemFacts(item, way);
  // another way for one that waits, or before it is sent again
  const choose = item.routes.length > 1 && (done || item.stage.stage === "checked");
  const againWords = item.stage.stage === "installed" && isApp(item) ? "Install again" : "Send again";
  const again = (
    <Button
      variant="outline"
      size="xs"
      aria-label={`${againWords}: ${title}`}
      data-send-again=""
      onClick={command({ op: "retry", item: item.id })}
    >
      <RefreshCwIcon /> {againWords}
    </Button>
  );
  const where = route === undefined || route.words === "" ? null : route.words;
  const other = otherWayWords(item, chosen);
  const body = (
    <>
      {names === null ? null : <span>{names}</span>}
      {/* what it is, where the row's line has no room for it */}
      {facts.length === 0 ? <span className="tabular-nums">{itemFacts(item).join(" · ")}</span> : null}
      {choose ? (
        <NativeSelect
          wrapperClassName="w-full"
          aria-label={`How ${title} goes to the phone`}
          value={item.route ?? 0}
          onChange={(e) => {
            command({ op: "route", item: item.id, route: Number(e.target.value) })();
          }}
        >
          {item.routes.map((r, k) => (
            <NativeSelectOption key={r.words} value={k}>
              {r.words}
            </NativeSelectOption>
          ))}
        </NativeSelect>
      ) : where === null ? null : (
        <span>
          {done ? "Sent to" : "Goes to"} {where}
        </span>
      )}
      {done && !gone ? <span className="pt-1">{again}</span> : null}
    </>
  );
  const opens: Opens | null =
    names === null && where === null && !choose && !done
      ? null
      : {
          open,
          choice: choose,
          toggle: () => {
            onOpen(open ? null : item.id);
          },
          body,
        };
  const tip = [...itemFacts(item), names, item.bytes === 0 ? null : formatBytes(item.bytes), where]
    .filter((x) => x !== null && x !== formatSize(item.bytes))
    .join(" · ");
  return (
    <QueueRow
      thumb={
        <Thumb
          file={{
            id: String(item.id),
            name: title,
            kind: "unknown",
            kind_by: "extension",
            size: item.bytes,
            marks: [],
          }}
          symbol={symbolOf(item)}
          thumbs={thumbs}
          version={0}
        />
      }
      name={title}
      tone={row.tone}
      lead={standing ? undefined : row.lead}
      facts={facts}
      tip={tip}
      why={standing ? undefined : row.why}
      more={standing ? undefined : row.more}
      above={above}
      // the way chosen does not take its kind: said in whole where it is at work
      notes={now && !done && other !== null ? [...item.warnings, other] : item.warnings}
      opens={opens}
      lit={lit}
      end={
        <>
          {gone && againHelps(item) ? again : null}
          {cancellable(item) ? (
            <RowX tip="Cancel" name={title} data-cancel-item="" onClick={command(...cancelCmds(item))} />
          ) : null}
          {done ? (
            <RowX tip="Remove" name={title} data-clear-item="" onClick={command({ op: "remove", item: item.id })} />
          ) : null}
        </>
      }
      data-item={item.id}
      data-stage={item.stage.stage}
      data-says={tone}
    >
      {standing ? (
        <div className="px-3 pb-3 phone:px-2 phone:pb-2" role="status" data-standing="">
          <Standing item={item} command={command} />
        </div>
      ) : null}
    </QueueRow>
  );
}
