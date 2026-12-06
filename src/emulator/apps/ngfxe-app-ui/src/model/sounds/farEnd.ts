// SPDX-License-Identifier: MPL-2.0
// What a caller plays once a call is answered, in words: the built-in sounds' dial plan, the page's twin of
// `ngfxe_vnet::farend::plan`, held to the manifest's uses digit by digit by the credits' test
// (`@ngfxe/core/sound-credits.json`). Its two numbers are the network's own (`@ngfxe/core/operator-services.json`).

import { OPERATOR_SERVICES, spacedNumber } from "../messages/services";

/** The dial plan in a line, under *Other side of a call*. */
export const DIAL_PLAN_HELP =
  `${spacedNumber(OPERATOR_SERVICES.calls.echo)}: echo test. ${spacedNumber(OPERATOR_SERVICES.calls.hold)}: music ` +
  "on hold. Others: a sound by the last digit.";

/** The dial plan (`ngfxe_vnet::farend::plan`): the tune a number plays by its last digit, after the two special numbers
 *  (a test pattern of the project's, or one of the three pieces of music). */
const TUNES: Record<string, string> = {
  "4": "Arpeggio",
  "9": "Arpeggio",
  "5": "Glide",
  "0": "Glide",
  "6": "Keypad tones",
  "1": "Keypad tones",
  "7": "Counting pips",
  "2": "Counting pips",
  "8": "Monkeys Spinning Monkeys",
  "3": "Monkeys Spinning Monkeys",
};

/** What a caller's number plays once answered, in words (with the far end by number, the default). */
export function farEndWords(number: string): string {
  const digits = number.replace(/\D/g, "");
  if (digits === "") return "Silent (no number)";
  if (digits.endsWith(OPERATOR_SERVICES.calls.echo)) return "Plays the echo test";
  if (digits.endsWith(OPERATOR_SERVICES.calls.hold)) return "Plays music on hold";
  const tune = TUNES[digits.slice(-1)] ?? "";
  return `Plays “${tune}”`;
}
