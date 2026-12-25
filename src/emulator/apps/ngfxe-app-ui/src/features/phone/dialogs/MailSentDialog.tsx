// SPDX-License-Identifier: MPL-2.0
// *Sent e-mail*: each e-mail the running phone sent (`../../../store/mail.ts`), newest first, with its recipients,
// subject, text and attached files, to save or send back to the phone.

import { List } from "@ngfxe/ui-kit/components/list";
import { Dialog } from "@ngfxe/ui-kit/patterns/dialog";
import type { SentMail } from "../../../store/state";
import { dataUrlOctets, dataUrlParts } from "../../../shared/lib/dataUrl";
import { useApp, useAppStore } from "../../../store/context";
import { mailDownloads } from "../../../store/mail";
import { usePhoneUi } from "../PhoneUi";
import { SentCard } from "./SentCard";

/** An e-mail the phone sent, as a card: its text shown, and below it only its attached files. */
function MailCard({ m, onBack }: { m: SentMail; onBack: () => void }) {
  const store = useAppStore();
  const files = m.files.map((f) => ({
    name: f.name,
    url: f.data_url,
    type: dataUrlParts(f.data_url)?.type ?? "",
    size: dataUrlOctets(f.data_url),
  }));
  return (
    <SentCard
      title={`E-mail ${m.id}`}
      to={m.to}
      subject={m.subject}
      pictures={files.filter((f) => f.type.startsWith("image/"))}
      texts={m.text === "" ? [] : [m.text]}
      files={{ label: "Attached files", rows: files }}
      folder={m.folder}
      saved={m.saved}
      savable={mailDownloads(m).length > 0}
      onSave={() => {
        store.getState().saveMail(m.key);
      }}
      onBack={() => {
        store.getState().sendMailBack(m.key);
        onBack();
      }}
    />
  );
}

/** The e-mail the running phone sent (module head). */
export function MailSentDialog() {
  const store = useAppStore();
  const ui2 = usePhoneUi();
  const open = useApp((s) => s.dialog === "mail-sent");
  const sent = useApp((s) => s.mailSent);
  const close = () => {
    store.getState().closeDialog();
  };
  return (
    <Dialog
      open={open}
      onClose={close}
      onCloseFocus={ui2.focusStage}
      wide
      title="Sent e-mail"
      description="Newest first. Nobody else receives these: the emulated operator keeps them here."
    >
      {sent.length === 0 ? (
        <p className="text-body text-muted-foreground">None yet.</p>
      ) : (
        <List asChild>
          <ul aria-label="E-mails">
            {[...sent].reverse().map((m) => (
              <MailCard key={m.key} m={m} onBack={close} />
            ))}
          </ul>
        </List>
      )}
    </Dialog>
  );
}
