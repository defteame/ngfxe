// SPDX-License-Identifier: MPL-2.0
// The menu's Snapshots section: saving one with a name or loading one from a file, in one group; then the list of those
// saved. The captures from before the phone's failures are a group of their own: first once the phone failed, else last.

import { SaveIcon, UploadIcon } from "lucide-react";
import { useId, useState } from "react";

import { Button } from "@ngfxe/ui-kit/components/button";
import { Collapsible } from "@ngfxe/ui-kit/components/collapsible";
import { Input } from "@ngfxe/ui-kit/components/form";
import { KeyValue, KeyValueList } from "@ngfxe/ui-kit/components/key-value-list";
import { Rows } from "@ngfxe/ui-kit/components/list";
import { PathLine } from "@ngfxe/ui-kit/components/path-line";
import type { FailureCapture } from "../../../core/types";
import { folderPlace } from "../../../model/status/aboutFacts";
import { BEFORE_FAILURE, capturesHint } from "../../../model/status/failureWords";
import { useApp, useAppStore, usePicks } from "../../../store/context";
import { type PhoneSession } from "../../../store/store";
import { SnapshotList } from "../../home";
import { ActionButton } from "./ActionButton";
import { Group } from "./Group";

/** Over the list where the memory card of this start could not be kept (the status's `card_not_kept`). */
const CARD_NOT_KEPT =
  "The memory card as it was at this start could not be kept, so a snapshot saved now won't open later. Stop the phone and start it again before you save one.";

/** The captures from before the phone's failures, each with *Start from it*; `capture`: the one this session left, with
 *  what a report needs of it under *Details*. */
function BeforeFailure({ phone, capture }: { phone: string; capture: FailureCapture | null }) {
  const earlier = useApp((s) => (s.snapshotsOf[phone] ?? []).some((x) => x.rewind && x.taken === 0));
  const step = (n: number) => n.toLocaleString("en-US");
  return (
    <Group title={BEFORE_FAILURE} name="rewind">
      <p className="text-body text-muted-foreground">{capturesHint(earlier)}</p>
      <SnapshotList phone={phone} running={true} only="captures" />
      {capture ? (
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
      ) : null}
    </Group>
  );
}

/** The running phone's snapshots: save one with a name or load a file; the list (restore, rename, delete); the captures
 *  from before its failures. */
export function SnapshotsTab({ phone }: { phone: PhoneSession }) {
  const store = useAppStore();
  const imports = usePicks();
  const [name, setName] = useState("");
  const id = useId();
  const act = store.getState;
  const captures = useApp((s) => (s.snapshotsOf[phone.key] ?? []).some((x) => x.rewind));
  return (
    <div className="flex flex-col gap-5">
      {phone.rewind ? <BeforeFailure phone={phone.key} capture={phone.rewind} /> : null}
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
        {phone.status.card_not_kept ? (
          <p className="text-body text-muted-foreground" data-card-not-kept="">
            {CARD_NOT_KEPT}
          </p>
        ) : null}
        <SnapshotList phone={phone.key} running={true} only="saved" />
      </Group>
      {captures && !phone.rewind ? <BeforeFailure phone={phone.key} capture={null} /> : null}
    </div>
  );
}
