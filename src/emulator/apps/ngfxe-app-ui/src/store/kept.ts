// SPDX-License-Identifier: MPL-2.0
// The lists of a person's that a phone keeps in its files (a 7610, a 6600): they come with the listing of its files, whether
// it runs or not, and change with them, so nothing is read over its cable.

import type { FilesView, Personal, PersonalData, PersonalList } from "../core/types";
import { listName, LISTS } from "../model/files/listing";
import { heldOf } from "../model/files/personal";
import type { ListRead, PersonalSlice } from "./state";

const UNREAD: ListRead = { row: null, found: null, at: null, pace: [] };

/** Whether an entry of a list that was read could not be. */
export const isShort = ({ found }: ListRead): boolean => (found?.lost ?? 0) > 0;

/** Whether a list could not be read, or nothing of what it has. */
export const isUnread = (list: PersonalList, read: ListRead): boolean =>
  read.found === null || (isShort(read) && heldOf(list, read.found.found) === 0);

/** The lists in `view`, each as a read over the cable stands: none read where the phone's memory was not. */
export function keptLists(view: FilesView | null): PersonalSlice["personal"] {
  const of = (list: PersonalList): ListRead => {
    const kept = view?.personal?.find((k) => k.row.list === list);
    return kept === undefined ? UNREAD : { ...UNREAD, row: kept.row, found: kept.found ?? null, at: view?.at ?? null };
  };
  return { contacts: of("contacts"), messages: of("messages"), calendar: of("calendar"), calls: of("calls") };
}

/** What an export takes of `lists` in `view`, and which of the others could not be read; it throws where one of `lists`
 *  is not there. */
export function keptData(view: FilesView | null, lists: readonly PersonalList[]): PersonalData {
  const all = keptLists(view);
  const none: Personal = { contacts: null, messages: null, calendar: null, calls: null };
  const unread = LISTS.filter((l) => (lists.includes(l) ? isShort(all[l]) : isUnread(l, all[l])));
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
    { found: none, lost: 0, ...(unread.length === 0 ? {} : { unread }) },
  );
}
