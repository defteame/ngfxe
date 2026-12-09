// SPDX-License-Identifier: MPL-2.0
// The menu's Phone content section: the running phone's own files (`../../files`), the browser's chunk loaded the first
// time the section is shown.

import { Suspense } from "react";

import { chunk } from "../../chrome";
import { loadFilesSection } from "../../files";

const FilesSection = chunk(loadFilesSection);

export function FilesTab() {
  return (
    <Suspense fallback={null}>
      <FilesSection />
    </Suspense>
  );
}
