// SPDX-License-Identifier: MPL-2.0
// The menu's Snapshots section: saving one with a name or loading one from a file, in one group; then the list; then
// the rewind capture.

import { HistoryIcon, SaveIcon, UploadIcon } from "lucide-react";
import { useId, useState } from "react";

import { Button } from "@ngfxe/ui-kit/components/button";
import { Input } from "@ngfxe/ui-kit/components/form";
import { Rows } from "@ngfxe/ui-kit/components/list";
import { useAppStore, usePicks } from "../../../store/context";
import { type PhoneSession } from "../../../store/store";
import { SnapshotList } from "../../home";
import { ActionButton } from "./ActionButton";
import { Group } from "./Group";

/** The running phone's snapshots: save one with a name or load a file; the list (restore, rename, delete); the rewind
 *  capture a failure left. */
export function SnapshotsTab({ phone }: { phone: PhoneSession }) {
  const store = useAppStore();
  const imports = usePicks();
  const [name, setName] = useState("");
  const id = useId();
  const act = store.getState;
  return (
    <div className="flex flex-col gap-5">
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
        <SnapshotList phone={phone.key} running={true} />
      </Group>
      {phone.rewind ? (
        <Group title="Rewind capture" name="rewind">
          <Rows>
            <ActionButton
              icon={<HistoryIcon />}
              title={phone.rewind.path}
              onClick={() => {
                if (phone.rewind) void act().restart({ snapshot: phone.rewind.path });
              }}
            >
              Start from it
            </ActionButton>
          </Rows>
        </Group>
      ) : null}
    </div>
  );
}
