// SPDX-License-Identifier: MPL-2.0
// The core's storage worker. Keep each file referenced even while its access request is pending.

import { append, type Append, type Answer } from "./worker/append.ts";

const port = self as unknown as {
  onmessage: (event: MessageEvent<Append>) => void;
  postMessage(answer: Answer | "ready"): void;
};
const active = new Set<Append>();
port.onmessage = ({ data }) => {
  active.add(data);
  void append(data).then((answer) => {
    active.delete(data);
    port.postMessage(answer);
  });
};
port.postMessage("ready");
