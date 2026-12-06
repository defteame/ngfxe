// SPDX-License-Identifier: MPL-2.0
// A Java app offered over the air, a dialog that holds no machine: the person picks its .jad and .jar, and the emulated
// operator's server offers them (`ota_offer`, each file a `data:` URL); the operator's home page lists the app, and the
// phone's browser fetches and installs it. The core answers in a notice once the network has it, and keeps the app
// offered at each start. Under the title, one sentence says where the app appears (the running phone's way to the home
// page, its face's `browser_home`). Offer waits for both files.

import { useId, useRef, useState } from "react";

import { Dialog } from "@ngfxe/ui-kit/patterns/dialog";
import { Button } from "@ngfxe/ui-kit/components/button";
import { FilePick } from "@ngfxe/ui-kit/components/file-pick";
import { Spinner } from "@ngfxe/ui-kit/components/form";
import { FormField, FormFields } from "@ngfxe/ui-kit/components/form-field";
import { formatSize } from "@ngfxe/ui-kit/format";
import { errorText } from "../../../shared/lib/text";
import { useApp, useAppStore } from "../../../store/context";
import { usePhoneUi } from "../PhoneUi";
import { JAD_MAX, JAR_MAX, otaAppears } from "../../../model/messages/ota";
import { dataUrlOf } from "../../../shared/lib/dataUrl";
import { NetworkNeeded } from "./NetworkNeeded";

/** A chosen file: none, being read, read (its `data:` URL), or refused (why). */
type Chosen =
  | { kind: "none" }
  | { kind: "reading"; name: string; size: number }
  | { kind: "ready"; name: string; size: number; url: string }
  | { kind: "failed"; name: string; size: number; why: string };

/** One of the two files: its field, the file chosen, why it cannot go. */
function FileField({
  id,
  label,
  name,
  accept,
  chosen,
  onChoose,
}: {
  id: string;
  label: string;
  name: string;
  accept: string;
  chosen: Chosen;
  onChoose: (f: File | undefined) => void;
}) {
  return (
    <FormField
      id={id}
      label={label}
      help={
        chosen.kind === "reading" ? (
          <span className="inline-flex items-center gap-2">
            <Spinner size="note" /> Reading…
          </span>
        ) : undefined
      }
      error={chosen.kind === "failed" ? chosen.why : undefined}
    >
      <FilePick
        name={name}
        accept={accept}
        file={chosen.kind === "none" ? null : { name: chosen.name, size: chosen.size }}
        onPick={onChoose}
        onRemove={() => {
          onChoose(undefined);
        }}
      />
    </FormField>
  );
}

/** A file's chooser: read once chosen, refused past `max` bytes; a file read after another was chosen is dropped. */
function useChosen(max: number, what: string): [Chosen, (f: File | undefined) => void] {
  const [chosen, setChosen] = useState<Chosen>({ kind: "none" });
  const turn = useRef(0);
  const choose = (f: File | undefined) => {
    const n = ++turn.current;
    if (f === undefined) {
      setChosen({ kind: "none" });
      return;
    }
    if (f.size > max) {
      setChosen({ kind: "failed", name: f.name, size: f.size, why: `The ${what} is larger than ${formatSize(max)}` });
      return;
    }
    setChosen({ kind: "reading", name: f.name, size: f.size });
    dataUrlOf(f).then(
      (url) => {
        if (n === turn.current) setChosen({ kind: "ready", name: f.name, size: f.size, url });
      },
      (e: unknown) => {
        if (n === turn.current) setChosen({ kind: "failed", name: f.name, size: f.size, why: errorText(e) });
      },
    );
  };
  return [chosen, choose];
}

export function OtaDialog() {
  const store = useAppStore();
  const ui2 = usePhoneUi();
  const open = useApp((s) => s.dialog === "ota");
  const home = useApp((s) => s.phone?.face.browser_home);
  const close = () => {
    store.getState().closeDialog();
  };
  const [jad, chooseJad] = useChosen(JAD_MAX, ".jad file");
  const [jar, chooseJar] = useChosen(JAR_MAX, ".jar file");
  const id = useId();
  const can = jad.kind === "ready" && jar.kind === "ready";
  const waiting = jad.kind === "none" || jar.kind === "none";
  return (
    <Dialog
      open={open}
      onClose={close}
      onCloseFocus={ui2.focusStage}
      // the first file's button, where the focus starts (a network notice above it holds a link)
      initialFocus={() => document.getElementById(`${id}-jad`)}
      title="Java app over the air"
      description={otaAppears(home)}
      footerStart={waiting ? "Choose a JAD and a JAR file" : undefined}
      footer={
        <>
          <Button variant="outline" onClick={close}>
            Cancel
          </Button>
          <Button type="submit" form={`${id}-f`} disabled={!can}>
            Offer
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-4">
        <NetworkNeeded />
        <form
          id={`${id}-f`}
          onSubmit={(e) => {
            e.preventDefault();
            if (jad.kind !== "ready" || jar.kind !== "ready") return;
            store.getState().phoneCommand({ cmd: "ota_offer", jad: jad.url, jar: jar.url });
            close();
          }}
        >
          <FormFields>
            <FileField
              id={`${id}-jad`}
              label="JAD file"
              name="jad"
              accept=".jad,text/vnd.sun.j2me.app-descriptor"
              chosen={jad}
              onChoose={chooseJad}
            />
            <FileField
              id={`${id}-jar`}
              label="JAR file"
              name="jar"
              accept=".jar,application/java-archive"
              chosen={jar}
              onChoose={chooseJar}
            />
          </FormFields>
        </form>
      </div>
    </Dialog>
  );
}
