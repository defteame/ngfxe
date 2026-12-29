// SPDX-License-Identifier: MPL-2.0
// *PC tools*: the cable's and infrared's links, each a switch and a port, with what it is doing under it (the running
// phone's status; the words are `../../model/options/links.ts`'s), what to do where it cannot open, and the settings to
// copy into a PC tool. A port is taken when it is left or Enter is pressed, never as it is typed: a running phone's link
// moves at once. Nothing here reaches for the person's computer: turning a link on does.

import { Button } from "@ngfxe/ui-kit/components/button";
import { CodeBlock } from "@ngfxe/ui-kit/components/code-block";
import { CheckRow, type FormRowIds } from "@ngfxe/ui-kit/components/form-row";
import { Input } from "@ngfxe/ui-kit/components/form";
import { Segmented, SegmentedItem } from "@ngfxe/ui-kit/components/segmented";
import { Switch } from "@ngfxe/ui-kit/components/switch";
import { TextLink } from "@ngfxe/ui-kit/components/text-link";
import { cn } from "@ngfxe/ui-kit/utils";
import { CopyIcon } from "lucide-react";
import { useId, useState } from "react";

import type { LinkView } from "../../core/types";
import {
  bridgeCommand,
  DOWNLOAD,
  FIRST_PORT,
  infraredNote,
  linkLine,
  type LinkLine,
  readListen,
  stoppedLine,
  TOOLS_WHERE,
  toolSettings,
  webRequestsLine,
  writeListen,
} from "../../model/options/links";
import { useApp, useAppStore } from "../../store/context";

const TONES: Record<LinkLine["tone"], string> = {
  muted: "text-muted-foreground",
  good: "text-success",
  warning: "text-warning",
};

/** How to start the bridge, for someone who only uses the website. */
function BridgeHow() {
  const store = useAppStore();
  const command = bridgeCommand(window.location.origin);
  return (
    <ol
      className="flex list-decimal flex-col gap-1.5 ps-5 text-note text-pretty text-muted-foreground"
      data-bridge-how=""
    >
      <li>
        Download <TextLink href={DOWNLOAD}>ngfxe for Windows</TextLink> and unzip it. ngfxe bridge is part of it.
      </li>
      <li>Open the unzipped folder, right-click in it and choose Open in Terminal.</li>
      <li>
        <span className="flex flex-wrap items-center gap-2">
          Run
          <code className="rounded-md border bg-tint px-1.5 py-0.5 font-mono wrap-anywhere" data-bridge-command="">
            {command}
          </code>
          <Button
            variant="ghost"
            size="sm"
            onClick={() => {
              store.getState().copyText(command, "Command");
            }}
          >
            <CopyIcon /> Copy
          </Button>
        </span>
      </li>
      <li>
        Leave that window open, and choose Try again here. If the browser asks whether this site may reach other apps on
        this device, choose Allow.
      </li>
    </ol>
  );
}

/** The settings to copy into a PC tool. */
function Settings({ link, port }: { link: "fbus" | "ir"; port: number }) {
  const store = useAppStore();
  const [shown, setShown] = useState<string | null>(null);
  const all = toolSettings(link, port);
  const one = all.find((t) => t.tool === shown) ?? null;
  return (
    <div className="flex flex-col gap-2" data-tool-settings={link}>
      <div className="flex flex-wrap items-center gap-x-2 gap-y-1">
        <span className="text-note text-muted-foreground">Settings for</span>
        <Segmented aria-label="Settings for" width="fit" value={shown ?? ""} onValueChange={setShown}>
          {all.map((t) => (
            <SegmentedItem key={t.tool} value={t.tool}>
              {t.tool}
            </SegmentedItem>
          ))}
        </Segmented>
      </div>
      {one === null ? null : (
        <>
          <CodeBlock>{one.text}</CodeBlock>
          <div className="flex flex-wrap items-start gap-2">
            <Button
              variant="ghost"
              size="sm"
              onClick={() => {
                store.getState().copyText(one.text, `${one.tool}'s settings`);
              }}
            >
              <CopyIcon /> Copy
            </Button>
            <p className="min-w-0 flex-1 basis-52 pt-1 text-note text-pretty text-muted-foreground">{TOOLS_WHERE}</p>
          </div>
        </>
      )}
    </div>
  );
}

/** One link's control cell. */
export function LinkControl({
  link,
  label,
  value,
  onChange,
  view,
  direct,
  blocked,
  row,
}: {
  link: "fbus" | "ir";
  label: string;
  /** The option's text (empty: off). */
  value: string;
  onChange: (value: string) => void;
  /** The running phone's link; null: no phone runs with these options. */
  view: LinkView | null;
  /** The host listens itself (the desktop app), so the port can be opened to other computers. */
  direct: boolean;
  /** There are no links here (said once, under the section's note). */
  blocked: boolean;
  row: FormRowIds;
}) {
  const store = useAppStore();
  const id = useId();
  const ways = useApp((s) => (view === null ? null : s.phone?.face.send_ways)) ?? [];
  const listen = readListen(value);
  const on = value !== "";
  // the port to come back to when the link is turned on again
  const [last, setLast] = useState(listen?.port ?? FIRST_PORT[link]);
  const [typed, setTyped] = useState<string | null>(null);
  const port = listen?.port ?? last;
  const line = blocked ? null : linkLine(link, on, view);
  const stopped = blocked ? null : stoppedLine(view);
  const refused = blocked ? null : webRequestsLine(view);
  const bad = typed !== null && (!/^[0-9]{1,5}$/.test(typed) || Number(typed) < 1 || Number(typed) > 65535);
  const take = () => {
    if (typed === null) return;
    if (!bad) {
      setLast(Number(typed));
      onChange(writeListen({ port: Number(typed), addr: listen?.addr ?? null }));
    }
    setTyped(null);
  };
  return (
    <div className="flex min-w-0 flex-col gap-2" data-link={link}>
      <div className="flex min-h-input flex-wrap items-center gap-x-4 gap-y-2">
        <Switch
          checked={on}
          disabled={blocked}
          aria-label={label}
          aria-describedby={row.describedBy}
          data-link-switch={link}
          onCheckedChange={(want) => {
            setTyped(null);
            if (listen !== null) setLast(listen.port);
            onChange(want ? writeListen({ port: last, addr: null }) : "");
          }}
        />
        {on ? (
          <label className="flex items-center gap-2" htmlFor={`${id}-port`}>
            <span className="text-note text-muted-foreground">Port</span>
            <Input
              id={`${id}-port`}
              mono
              className="w-24"
              inputMode="numeric"
              name={link === "fbus" ? "fbus_tcp" : "ir_tcp"}
              disabled={blocked}
              aria-invalid={bad || undefined}
              value={typed ?? String(port)}
              onChange={(e) => {
                setTyped(e.target.value.trim());
              }}
              onBlur={take}
              onKeyDown={(e) => {
                if (e.key !== "Enter") return;
                e.preventDefault();
                take();
              }}
            />
          </label>
        ) : null}
      </div>
      {bad ? (
        <p className="text-note text-destructive" role="alert">
          A port is a number from 1 to 65535.
        </p>
      ) : null}
      {line === null ? null : (
        <p className={cn("text-note text-pretty wrap-anywhere", TONES[line.tone])} role="status" data-link-line={link}>
          {line.text}
        </p>
      )}
      {line?.bridge === true && !direct ? <BridgeHow /> : null}
      {line?.retry === true || line?.free === true ? (
        <div className="flex flex-wrap gap-2">
          {line.free === true ? (
            <Button
              variant="outline"
              size="sm"
              data-link-free={link}
              onClick={() => {
                store.getState().freeLinkPort(link);
              }}
            >
              Use a free port
            </Button>
          ) : null}
          {line.retry === true ? (
            <Button
              variant="outline"
              size="sm"
              data-link-retry={link}
              onClick={() => {
                store.getState().retryLinks();
              }}
            >
              Try again
            </Button>
          ) : null}
        </div>
      ) : null}
      {stopped === null ? null : (
        <p className="text-note text-pretty text-warning" role="status" data-link-stopped={link}>
          {stopped}
        </p>
      )}
      {refused === null ? null : <p className="text-note text-muted-foreground">{refused}</p>}
      {on && link === "ir" ? <p className="text-note text-pretty text-muted-foreground">{infraredNote(ways)}</p> : null}
      {on && direct ? (
        <CheckRow
          id={`${id}-all`}
          checked={listen?.addr != null}
          note={
            listen?.addr == null
              ? undefined
              : "Anyone on your network can read and change everything on this phone while this is on."
          }
          onCheckedChange={(all) => {
            onChange(writeListen({ port, addr: all === true ? "*" : null }));
          }}
        >
          From other computers too
        </CheckRow>
      ) : null}
      {on && !blocked && port !== 0 ? <Settings link={link} port={port} /> : null}
    </div>
  );
}
