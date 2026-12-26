// SPDX-License-Identifier: MPL-2.0
// The phone's install queue: the files dropped on the phone or picked with *Phone › Install content…*, each installed
// the way it would install by cable: its route (the build's first for its kind, or the person's choice where there are
// more), its state, progress and the phone's words, with Cancel (and Cancel all) while it waits or is sent, Install
// again, Remove and Clear finished once it ended. A card beside the phone, never over its keys or screens
// (`../stage/StageArea.tsx` lays the phone out in the room it leaves): the person may have a step to take on the phone
// (turning infrared on) meanwhile.

import { BanIcon, CheckCircle2Icon, FileUpIcon, PackageIcon, RefreshCwIcon, Trash2Icon, XIcon } from "lucide-react";
import { useId } from "react";

import { LIST_ROW_LINE, List } from "@ngfxe/ui-kit/components/list";
import { Button } from "@ngfxe/ui-kit/components/button";
import { Empty } from "@ngfxe/ui-kit/components/empty";
import { Label, Progress } from "@ngfxe/ui-kit/components/form";
import { NativeSelect, NativeSelectOption } from "@ngfxe/ui-kit/components/native-select";
import { FLOATING } from "@ngfxe/ui-kit/components/surface";
import { formatBytes, formatSize } from "@ngfxe/ui-kit/format";
import type { ItemView, Via } from "../../../core/types";
import { cn } from "@ngfxe/ui-kit/utils";
import { percent, stageWords } from "../../../model/content/says";
import { cancellable, EACH_OWN, ended, otherWayWords, sendVia, VIA_WORDS } from "../../../store/content";
import { useApp, useAppStore } from "../../../store/context";

function Item({ item, chosen }: { item: ItemView; chosen: Via | null }) {
  const store = useAppStore();
  const act = store.getState;
  const done = ended(item);
  const running = !done && item.stage.stage !== "checked";
  const p = percent(item);
  const route = item.route === null ? undefined : item.routes[item.route];
  const tone =
    item.stage.stage === "refused"
      ? "text-destructive"
      : item.stage.stage === "installed"
        ? "font-medium text-success"
        : item.stage.stage === "cancelled"
          ? item.stage.words === ""
            ? "text-muted-foreground"
            : "text-warning"
          : "text-foreground";
  return (
    <li
      className={cn("flex flex-col gap-2 px-4 py-3", LIST_ROW_LINE)}
      data-item={item.id}
      data-stage={item.stage.stage}
    >
      <div className="flex items-start gap-2.5">
        <span className="mt-0.5 grid size-control-sm shrink-0 place-items-center rounded-md bg-muted text-muted-foreground">
          {item.stage.stage === "installed" ? (
            <CheckCircle2Icon className="size-icon-sm text-success" aria-hidden="true" />
          ) : (
            <PackageIcon className="size-icon-sm" aria-hidden="true" />
          )}
        </span>
        <div className="flex min-w-0 flex-1 flex-col">
          <span className="truncate text-body font-medium" title={item.title}>
            {item.title}
          </span>
          <span className="text-note text-muted-foreground tabular-nums">
            {item.kind === "" ? "unsupported" : item.kind}
            {/* a card written into Contacts sends no file */}
            {item.bytes === 0 ? null : (
              <>
                {" · "}
                <span title={formatBytes(item.bytes)}>{formatSize(item.bytes)}</span>
              </>
            )}
          </span>
        </div>
      </div>
      {item.routes.length > 1 && !running ? (
        <NativeSelect
          size="sm"
          wrapperClassName="w-full"
          aria-label={`How ${item.title} goes to the phone`}
          value={item.route ?? 0}
          onChange={(e) => {
            act().contentCommand({ op: "route", item: item.id, route: Number(e.target.value) });
          }}
        >
          {item.routes.map((r, k) => (
            <NativeSelectOption key={r.words} value={k}>
              {r.words}
            </NativeSelectOption>
          ))}
        </NativeSelect>
      ) : route ? (
        <span className="text-note text-muted-foreground">{route.words}</span>
      ) : null}
      {/* the way chosen does not take its kind: the one it goes by, said */}
      {otherWayWords(item, chosen) === null ? null : (
        <span className="text-note text-muted-foreground" data-other-way="">
          {otherWayWords(item, chosen)}
        </span>
      )}
      {/* the person's step; while the item waits for it, its state says it */}
      {route && route.before.length > 0 && !done && item.stage.stage !== "waiting_link" ? (
        <span className="text-note text-warning">First, on the phone: {route.before.join("; ")}</span>
      ) : null}
      {item.stage.stage === "sending" && p !== null ? <Progress value={p} aria-label={`${item.title}: sent`} /> : null}
      <span className={cn("text-body", tone)} role="status">
        {stageWords(item)}
      </span>
      {item.warnings.map((w) => (
        <span key={w} className="text-note text-warning">
          {w}
        </span>
      ))}
      <div className="flex flex-wrap justify-end gap-1 empty:hidden">
        {/* waiting or being sent: cancelled, what the phone took of it taken back; the queue goes on */}
        {cancellable(item) ? (
          <Button
            variant="ghost"
            size="xs"
            data-cancel-item=""
            onClick={() => {
              act().contentCommand({ op: "cancel", item: item.id });
            }}
          >
            <BanIcon /> Cancel
          </Button>
        ) : null}
        {done ? (
          <Button
            variant="ghost"
            size="xs"
            onClick={() => {
              act().contentCommand({ op: "retry", item: item.id });
            }}
          >
            <RefreshCwIcon /> Install again
          </Button>
        ) : null}
        {done ? (
          <Button
            variant="ghost"
            size="xs"
            onClick={() => {
              act().contentCommand({ op: "remove", item: item.id });
            }}
          >
            <Trash2Icon /> Remove
          </Button>
        ) : null}
      </div>
    </li>
  );
}

/** The install queue's panel while open (`content.open`): as wide as its place beside the phone (a column at the
 *  stage's right, or a band at its foot on an upright phone's window) and never taller; toasts keep clear of it. */
export function InstallPanel() {
  const store = useAppStore();
  const content = useApp((s) => s.content);
  const phone = useApp((s) => s.phone);
  const id = useId();
  if (!content.open) return null;
  const act = store.getState;
  const items = content.view?.items ?? [];
  // Send by: the ways the phone takes content by, chosen before anything is sent, kept with the phone
  const ways = phone?.face.send_ways ?? [];
  const chosen = phone ? sendVia(phone.options.send_by, ways) : null;
  const first = ways.find((w) => w.via === chosen)?.before ?? [];
  return (
    <aside
      className={cn(
        FLOATING,
        "pointer-events-auto flex max-h-[min(100%,560px)] min-h-0 w-full shrink flex-col gap-3 overflow-auto p-4",
      )}
      aria-label="Install queue"
      data-install-panel=""
      data-toast-clear=""
    >
      <header className="flex items-center justify-between gap-2">
        <h2 className="font-heading text-section-title font-semibold">Install queue</h2>
        <Button
          variant="ghost"
          size="icon-xs"
          aria-label="Close the install queue"
          title="Close"
          onClick={() => {
            act().showContent(false);
          }}
        >
          <XIcon />
        </Button>
      </header>
      <p className="text-note text-muted-foreground">Drop files on the phone or add them here.</p>
      {ways.length > 1 ? (
        <div className="flex flex-col gap-1.5" data-send-by="">
          <Label size="note" htmlFor={id}>
            Send by
          </Label>
          <NativeSelect
            id={id}
            size="sm"
            wrapperClassName="w-full"
            value={chosen ?? ""}
            onChange={(e) => {
              act().sendBy(e.target.value === "" ? null : (e.target.value as Via));
            }}
          >
            <NativeSelectOption value="">{EACH_OWN}</NativeSelectOption>
            {ways.map((w) => (
              <NativeSelectOption key={w.via} value={w.via}>
                {VIA_WORDS[w.via]}
              </NativeSelectOption>
            ))}
          </NativeSelect>
          {/* the person's step before anything goes by it (turning infrared on) */}
          {first.length > 0 ? (
            <span className="text-note text-warning" data-send-first="">
              First, on the phone: {first.join("; ")}
            </span>
          ) : null}
        </div>
      ) : null}
      <div className="flex flex-wrap gap-2">
        <Button
          variant="outline"
          size="sm"
          onClick={() => {
            act().pick("content");
          }}
        >
          <FileUpIcon /> Add files…
        </Button>
        <Button
          variant="ghost"
          size="sm"
          disabled={!items.some(ended)}
          onClick={() => {
            act().contentCommand({ op: "clear" });
          }}
        >
          Clear finished
        </Button>
        {/* everything waiting or being sent: the queue stops */}
        <Button
          variant="ghost"
          size="sm"
          data-cancel-all=""
          disabled={!items.some(cancellable)}
          onClick={() => {
            act().contentCommand({ op: "cancel_all" });
          }}
        >
          Cancel all
        </Button>
      </div>
      {items.length === 0 ? (
        <Empty variant="row">Nothing queued yet.</Empty>
      ) : (
        <List asChild>
          <ol>
            {items.map((i) => (
              <Item key={i.id} item={i} chosen={chosen} />
            ))}
          </ol>
        </List>
      )}
    </aside>
  );
}
