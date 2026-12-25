// SPDX-License-Identifier: MPL-2.0
// *Sent multimedia messages*: each message the running phone sent (`../../../store/mms.ts`), newest first, with its
// recipients, subject, pictures, texts and parts (a sound or a video by its name), to save or send back to the phone.

import { CheckIcon, ReplyIcon, SaveIcon } from "lucide-react";
import { useId } from "react";

import { cn } from "@ngfxe/ui-kit/utils";
import { LIST_ROW_LINE, List } from "@ngfxe/ui-kit/components/list";
import { Dialog } from "@ngfxe/ui-kit/patterns/dialog";
import { Button } from "@ngfxe/ui-kit/components/button";
import { PathLine } from "@ngfxe/ui-kit/components/path-line";
import { formatBytes, formatSize } from "@ngfxe/ui-kit/format";
import { folderPlace } from "../../../model/status/aboutFacts";
import type { SentMms } from "../../../store/state";
import { useApp, useAppStore } from "../../../store/context";
import { mmsDownloads } from "../../../store/mms";
import { usePhoneUi } from "../PhoneUi";

/** A message the phone sent: what it says, its parts, and Save and Send back. */
function SentCard({ m, onBack }: { m: SentMms; onBack: () => void }) {
  const store = useAppStore();
  const pictures = m.parts.filter((p) => p.content_type.startsWith("image/") && typeof p.data_url === "string");
  const texts = m.parts.filter((p) => typeof p.text === "string");
  const saved = mmsDownloads(m).length;
  const labelled = useId();
  return (
    <li className={cn("flex flex-col gap-2 px-4 py-3", LIST_ROW_LINE)} aria-labelledby={labelled}>
      <div className="flex flex-wrap items-baseline justify-between gap-x-3">
        <h3 id={labelled} className="font-heading text-section-title font-semibold">
          Message {m.id}
        </h3>
        <span className="min-w-0 text-note break-words text-muted-foreground">
          To {m.to.length === 0 ? "nobody" : m.to.join(", ")}
        </span>
      </div>
      <p className="text-body">
        <span className="text-muted-foreground">Subject: </span>
        {m.subject === "" ? <span className="text-muted-foreground">none</span> : m.subject}
      </p>
      {pictures.length === 0 ? null : (
        <div className="flex flex-wrap gap-2">
          {pictures.map((p) => (
            <img
              key={p.name}
              src={p.data_url ?? undefined}
              alt={p.name}
              className="max-h-40 max-w-full rounded-md border bg-tint object-contain"
            />
          ))}
        </div>
      )}
      {texts.map((p) => (
        <p key={p.name} className="rounded-md bg-tint px-2.5 py-1.5 text-body whitespace-pre-wrap">
          {p.text}
        </p>
      ))}
      <ul className="flex flex-col gap-0.5 text-note text-muted-foreground" aria-label="Its parts">
        {m.parts.map((p) => (
          <li key={p.name} className="flex flex-wrap gap-x-2">
            <span className="font-mono text-foreground">{p.name}</span>
            <span>{p.content_type}</span>
            <span className="tabular-nums" title={formatBytes(p.size)}>
              {formatSize(p.size)}
            </span>
            {typeof p.data_url === "string" || typeof p.text === "string" ? null : <span>(files only)</span>}
          </li>
        ))}
      </ul>
      <PathLine {...folderPlace(m.folder)} />
      <div className="flex flex-wrap items-center gap-2">
        <Button
          size="sm"
          variant="outline"
          disabled={saved === 0}
          onClick={() => {
            store.getState().saveMms(m.key);
          }}
        >
          {m.saved ? <CheckIcon /> : <SaveIcon />} {m.saved ? "Save again" : "Save"}
        </Button>
        <Button
          size="sm"
          variant="outline"
          onClick={() => {
            store.getState().sendMmsBack(m.key);
            onBack();
          }}
        >
          <ReplyIcon /> Send back
        </Button>
        {saved === 0 ? <span className="text-note text-muted-foreground">Nothing to save</span> : null}
      </div>
    </li>
  );
}

/** The messages the running phone sent (module head). */
export function MmsSentDialog() {
  const store = useAppStore();
  const ui2 = usePhoneUi();
  const open = useApp((s) => s.dialog === "mms-sent");
  const sent = useApp((s) => s.mmsSent);
  const close = () => {
    store.getState().closeDialog();
  };
  return (
    <Dialog
      open={open}
      onClose={close}
      onCloseFocus={ui2.focusStage}
      wide
      title="Sent multimedia messages"
      description="Newest first. Save downloads the pictures, sounds, videos and texts."
    >
      {sent.length === 0 ? (
        <p className="text-body text-muted-foreground">None yet.</p>
      ) : (
        <List asChild>
          <ul aria-label="Messages">
            {[...sent].reverse().map((m) => (
              <SentCard key={m.key} m={m} onBack={close} />
            ))}
          </ul>
        </List>
      )}
    </Dialog>
  );
}
