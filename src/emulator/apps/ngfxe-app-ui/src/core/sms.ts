// SPDX-License-Identifier: MPL-2.0
// A text as the network takes it, for the dialogs that send one or ring the phone: how many messages it goes in and
// the most it may take, whether its sender is a number or a name, and what a service message and a cell broadcast hold.
// The rules are `@ngfxe/core`'s (`sms.ts`).

export {
  BROADCAST_TOPIC_MAX,
  noBroadcast,
  noService,
  SMS_NAME_MAX,
  SMS_PARTS_MAX,
  smsCount,
  smsNoSender,
  smsSender,
} from "@ngfxe/core";
