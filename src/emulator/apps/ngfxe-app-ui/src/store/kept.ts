// SPDX-License-Identifier: MPL-2.0
// The lists of a person's that a phone keeps in its files (a 7610, a 6600): they come with the listing of its files, whether
// it runs or not, and change with them, so nothing is read over its cable.

import type { FilesView, Personal, PersonalData, PersonalList } from "../core/types";
import { listName } from "../model/files/listing";
import type { ListRead, PersonalSlice } from "./state";

/** Those that are read from its files, in the order they are shown. */
export const IN_FILES: readonly PersonalList[] = ["contacts", "messages", "calls"];

const UNREAD: ListRead = { row: null, found: null, at: null, pace: [] };

/** The lists in `view`, each as a read over the cable stands: none read where the phone's memory was not. */
export function keptLists(view: FilesView | null): PersonalSlice["personal"] {
  const of = (list: PersonalList): ListRead => {
    const kept = view?.personal?.find((k) => k.row.list === list);
    return kept === undefined ? UNREAD : { ...UNREAD, row: kept.row, found: kept.found ?? null, at: view?.at ?? null };
  };
  return { contacts: of("contacts"), messages: of("messages"), calendar: of("calendar"), calls: of("calls") };
}

/** What an export takes of `lists` in `view`; it throws where one is not there. */
export function keptData(view: FilesView | null, lists: readonly PersonalList[]): PersonalData {
  const all = keptLists(view);
  const none: Personal = { contacts: null, messages: null, calendar: null, calls: null };
  return lists.reduce<PersonalData>(
    (data, list) => {
      const { found } = all[list];
      if (found === null) throw new Error(`${listName(list)} could not be read.`);
      return {
        ...data,
        found: { ...data.found, [list]: found.found[list] },
        ...(found.no_sim === undefined ? {} : { no_sim: found.no_sim }),
        lost: data.lost + found.lost,
      };
    },
    { found: none, lost: 0 },
  );
}
