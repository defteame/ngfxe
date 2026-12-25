// SPDX-License-Identifier: MPL-2.0
// A Java app offered over the air, a dialog that holds no machine: the person picks its .jad and .jar, and the emulated
// operator's server offers them (`ota_offer`, each file a `data:` URL); the operator's home page lists the app, and the
// phone's browser fetches and installs it. The core answers in a notice once the network has it, and keeps the app
// offered at each start. Under the title, one sentence says where the app appears (the running phone's way to the home
// page, its face's `browser_home`). Offer waits for both files.

import { useId } from "react";

import { Dialog } from "@ngfxe/ui-kit/patterns/dialog";
import { Button } from "@ngfxe/ui-kit/components/button";
import { FormFields } from "@ngfxe/ui-kit/components/form-field";
import { useApp, useAppStore } from "../../../store/context";
import { usePhoneUi } from "../PhoneUi";
import { JAD_MAX, JAR_MAX, otaAppears } from "../../../model/messages/ota";
import { FileField, useChosen } from "./ChosenFile";
import { NetworkNeeded } from "./NetworkNeeded";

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
