// SPDX-License-Identifier: MPL-2.0
import type { FileKind } from "./types";

/** The kinds `ngfxe-media-image` decodes, in the preview's worker or a host. */
export const WORKER_KINDS: readonly FileKind[] = ["gif", "wbmp", "nokia-picture"];
