// SPDX-License-Identifier: MPL-2.0
// *Sent multimedia messages*: each message the running phone sent (`../../../store/mms.ts`), newest first, with its
// recipients, subject, pictures, texts and parts (a sound or a video by its name), to save or send back to the phone.

import { List } from "@ngfxe/ui-kit/components/list";
import { Dialog } from "@ngfxe/ui-kit/patterns/dialog";
import type { SentMms } from "../../../store/state";
import { useApp, useAppStore } from "../../../store/context";
import { mmsDownloads } from "../../../store/mms";
import { usePhoneUi } from "../PhoneUi";
import { SentCard } from "./SentCard";

/** A message the phone sent, as a card: its pictures, its texts, and every part with its name. */
function MessageCard({ m, onBack }: { m: SentMms; onBack: () => void }) {
  const store = useAppStore();
  return (
    <SentCard
      title={<>Message {m.id}</>}
      to={m.to}
      subject={m.subject}
      pictures={m.parts.flatMap((p) =>
        p.content_type.startsWith("image/") && typeof p.data_url === "string"
          ? [{ name: p.name, url: p.data_url }]
          : [],
      )}
      texts={m.parts.flatMap((p) => (typeof p.text === "string" ? [p.text] : []))}
      files={{
        label: "Its parts",
        rows: m.parts.map((p) => ({
          name: p.name,
          type: p.content_type,
          size: p.size,
          folderOnly: typeof p.data_url !== "string" && typeof p.text !== "string",
        })),
      }}
      folder={m.folder}
      saved={m.saved}
      savable={mmsDownloads(m).length > 0}
      onSave={() => {
        store.getState().saveMms(m.key);
      }}
      onBack={() => {
        store.getState().sendMmsBack(m.key);
        onBack();
      }}
    />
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
              <MessageCard key={m.key} m={m} onBack={close} />
            ))}
          </ul>
        </List>
      )}
    </Dialog>
  );
}
