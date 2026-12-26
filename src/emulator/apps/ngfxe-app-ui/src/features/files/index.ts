// SPDX-License-Identifier: MPL-2.0
// The files browser's loaders: the rest of the app reaches it only through this file. The browser, its preview and
// *Export all content…* are a chunk of their own, loaded the first time one of them is shown.

/** The running phone's files, its menu's section. */
export const loadFilesSection = () => import("./FilesSection").then((m) => m.FilesSection);
/** A stopped phone's files, in a window over Home. */
export const loadFilesDialog = () => import("./FilesDialog").then((m) => m.FilesDialog);
/** *Export all content…*. */
export const loadExportDialog = () => import("./ExportDialog").then((m) => m.ExportDialog);
/** *Export phone instance…*. */
export const loadInstanceDialog = () => import("./InstanceDialog").then((m) => m.InstanceDialog);
/** What is asked before files go on a memory card. */
export const loadCardAsks = () => import("./CardAsks").then((m) => m.CardAsks);
export const loadMemoryCardDialog = () => import("./MemoryCardDialog").then((m) => m.MemoryCardDialog);
/** *Synchronisation…* of the running phone. */
export const loadSyncDialog = () => import("./SyncDialog").then((m) => m.SyncDialog);
