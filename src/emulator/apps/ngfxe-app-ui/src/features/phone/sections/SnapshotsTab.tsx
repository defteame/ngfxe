// SPDX-License-Identifier: MPL-2.0
// The menu's Snapshots section: after a failure the capture from before it, first; then saving one with a name or
// loading one from a file, in one group; then the list.

import { HistoryIcon, SaveIcon, UploadIcon } from "lucide-react";
import { useId, useState } from "react";

import { Button } from "@ngfxe/ui-kit/components/button";
import { Collapsible } from "@ngfxe/ui-kit/components/collapsible";
import { Input } from "@ngfxe/ui-kit/components/form";
import { KeyValue, KeyValueList } from "@ngfxe/ui-kit/components/key-value-list";
import { Rows } from "@ngfxe/ui-kit/components/list";
import { PathLine } from "@ngfxe/ui-kit/components/path-line";
import type { FailureCapture } from "../../../core/types";
import { folderPlace } from "../../../model/status/aboutFacts";
import { BEFORE_FAILURE, beforeWords } from "../../../model/status/failureWords";
import { useAppStore, usePicks } from "../../../store/context";
import { type PhoneSession } from "../../../store/store";
import { SnapshotList } from "../../home";
import { ActionButton } from "./ActionButton";
import { Group } from "./Group";

/** The capture a failure left: from when it is, *Start from it*, and what a report needs under *Details*. */
function BeforeFailure({ capture }: { capture: FailureCapture }) {
  const store = useAppStore();
  const step = (n: number) => n.toLocaleString("en-US");
  return (
    <Group title={BEFORE_FAILURE} name="rewind">
      <p className="text-body text-muted-foreground">From {beforeWords(capture.before_ms)} the phone failed.</p>
      <Rows>
        <ActionButton
          icon={<HistoryIcon />}
          onClick={() => {
            void store.getState().restart({ snapshot: capture.path });
          }}
        >
          Start from it
        </ActionButton>
      </Rows>
      <Collapsible variant="plain" summary="Details" data-failure-details="">
        <KeyValueList className="mt-2">
          <KeyValue label="Failure">{capture.what}</KeyValue>
          <KeyValue label="Failed at step">{step(capture.failed)}</KeyValue>
          <KeyValue label="Taken at step">{step(capture.step)}</KeyValue>
          <KeyValue label="File">
            <PathLine {...folderPlace(capture.path)} />
          </KeyValue>
        </KeyValueList>
      </Collapsible>
    </Group>
  );
}

/** The running phone's snapshots: the capture a failure left; save one with a name or load a file; the list (restore,
 *  rename, delete). */
export function SnapshotsTab({ phone }: { phone: PhoneSession }) {
  const store = useAppStore();
  const imports = usePicks();
  const [name, setName] = useState("");
  const id = useId();
  const act = store.getState;
  return (
    <div className="flex flex-col gap-5">
      {phone.rewind ? <BeforeFailure capture={phone.rewind} /> : null}
      <Group title="Save snapshot" name="save">
        <div className="flex flex-col gap-2">
          <form
            className="flex gap-2"
            onSubmit={(e) => {
              e.preventDefault();
              act().saveSnapshot(name);
              setName("");
            }}
          >
            <Input
              id={`${id}-name`}
              name="snapshot_name"
              aria-label="Snapshot name"
              placeholder="Name"
              maxLength={80}
              className="min-w-0 flex-1"
              value={name}
              onChange={(e) => {
                setName(e.target.value);
              }}
            />
            <Button type="submit">
              <SaveIcon /> Save
            </Button>
          </form>
          {imports ? (
            <Rows>
              <ActionButton
                icon={<UploadIcon />}
                onClick={() => {
                  act().runCommand("load");
                }}
              >
                Load snapshot file…
              </ActionButton>
            </Rows>
          ) : null}
        </div>
      </Group>
      <Group title="Saved" name="saved">
        <SnapshotList
          phone={phone.key}
          running={true}
          {...(phone.rewind === null ? {} : { without: phone.rewind.path })}
        />
      </Group>
    </div>
  );
}
