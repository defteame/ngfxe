// SPDX-License-Identifier: MPL-2.0
// The menu's Phone content section: the running phone's own files (`../../files`), the browser's chunk loaded the first
// time the section is shown. Every phone has the section; one whose files can't be read says so in it.

import { Suspense } from "react";

import { Empty } from "@ngfxe/ui-kit/components/empty";
import { CONTENT_UNREAD } from "../../../model/files/words";
import { contentNotYet } from "../../../model/library/models";
import { installsByCard, runningEarly, runningFiles, runningInstalls } from "../../../store/can";
import { useApp } from "../../../store/context";
import { chunk } from "../../chrome";
import { loadFilesSection } from "../../files";

const FilesSection = chunk(loadFilesSection);

/** Why there is nothing to show: a phone still being brought up says what it has not yet, in the same words as its
 *  *Actions*. */
function NoContent() {
  const early = useApp(runningEarly);
  const installs = useApp((s) => runningInstalls(s) || installsByCard(s));
  return (
    <Empty variant="row" data-no-content="">
      {(early === null ? null : contentNotYet(early, false, installs)) ?? CONTENT_UNREAD}
    </Empty>
  );
}

export function FilesTab() {
  const readable = useApp(runningFiles);
  if (!readable) return <NoContent />;
  return (
    <Suspense fallback={null}>
      <FilesSection />
    </Suspense>
  );
}
