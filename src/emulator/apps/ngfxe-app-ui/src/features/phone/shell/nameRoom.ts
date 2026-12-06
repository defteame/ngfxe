// SPDX-License-Identifier: MPL-2.0
// Whether the top bar shows the running phone's name (`./PhoneTopBar.tsx`): whole where it fits, else left out (the
// state badge stays, the name in its tooltip and accessible name, and in the panel's and sheet's heads); one rule
// whatever the theme's type, never a name cut short ("Demo p…").

export function nameShows(room: number, full: number): boolean {
  return room >= full;
}
