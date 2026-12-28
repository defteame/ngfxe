// SPDX-License-Identifier: MPL-2.0
// A snapshot of the running phone from an earlier run, which can't load into this one: the question whether the phone is
// to start again from it (`../../home/RestoreAsk.tsx`, the Snapshots list's too). A shortcut brings the question and
// never the answer. One the phone would not go on from as it is set now never comes here (`./OldSnapshotDialog.tsx`).

import { useApp, useAppStore } from "../../../store/context";
import { RestoreAsk } from "../../home";

export function EarlierRunAsk({ focusBack }: { focusBack: () => void }) {
  const store = useAppStore();
  const run = useApp((s) => (s.phone === null ? null : s.earlierRun));
  if (run === null) return null;
  return (
    <RestoreAsk
      phone={run.key}
      snapshot={run}
      earlier
      onClose={() => {
        store.getState().closeEarlierRun();
      }}
      closeFocus={(e) => {
        e.preventDefault();
        focusBack();
      }}
    />
  );
}
