// SPDX-License-Identifier: MPL-2.0
// The files the running phone sent to the PC, told from its own by their ids (`received/3`).

/** What such an id begins with (`ID`, ngfxe-app-model's src/content/received.rs). */
const RECEIVED = "received/";

/** Whether `id` is a file's that the phone sent. */
export const isReceived = (id: string): boolean => id.startsWith(RECEIVED);
