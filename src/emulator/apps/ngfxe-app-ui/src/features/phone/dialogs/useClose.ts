// SPDX-License-Identifier: MPL-2.0
// A phone's dialog closed: the store's dialog none, the focus back (`PhoneUi`'s `focusBack`) by the dialog's own close.

import { useAppStore } from "../../../store/context";

export function useClose() {
  const store = useAppStore();
  return () => {
    store.getState().closeDialog();
  };
}
