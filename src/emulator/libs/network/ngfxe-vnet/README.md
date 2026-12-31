<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-vnet

The virtual GSM network: one cell and enough BSC, MSC, SMSC and SGSN behind it for a phone to camp, register, send and
receive text messages, make and take calls and attach to GPRS, with the host script's API. Layer `world`, `no_std`.
The assembly builds it beside the phone and hands the node whose radio camps on it one port (`ngfxe-bts`'s `Network`,
which `Vnet` implements); no node names this crate.

The phone reaches it as a real phone reaches a base station: in LLE mode through `ngfxe-bts`'s bursts, in HLE mode
through `ngfxe_um::AirL2` ([the radio boundary](../ngfxe-um/README.md)). Nothing of the network differs between the
two modes.

- `Vnet`: the network, behind `ngfxe_um::AirL2` (`--net` sets the cell's fields; `--net off` takes it off the air).
  Its clock advances only through `AirL2::clock`, and the session's network pump (`Vnet::pump`) fires the host
  script's events (`--sms-in`, `--call-in`, `--hangup`, `--settings-in`, `--service-in`,
  `--broadcast-in`, `--port-in`, `--smart-in`, `--flash-in`, `--position-in`, `--time-in`).
- `msc`: after each registration, MM INFORMATION with the network's names and, unless `time=off`, its time: the local
  time zone, the universal time with it and the daylight saving (24.008 10.5.3.8, 10.5.3.9, 10.5.3.12). The network's
  clock is a start (`clock=`; 2026-01-01 00:00 UTC by default, the computer's clock in the apps) plus the machine's
  clock, in `zone=` with `dst=` hours of daylight saving; the text messages' time stamps read it too. The phones set
  their clock from 10.5.3.9 where their Auto-update of date and time is On or, after asking, Confirm first [C:run]:
  Nokia's phones left their factory with it Off, ngfxe's factory makes them with it On. The start and the zone are the
  run's input, not snapshot facts. The host may set the clock anew while the phone runs (`--time-in`; the apps do it
  after the phone stood still for a minute or more). A phone in the network is told by another MM INFORMATION before the
  release of the next connection that ends (24.008 4.3.6), and is paged for one unless the host says to wait. One with a
  data connection isn't paged: GMM INFORMATION tells it there (4.7.12), and the connection goes on. The apps give the
  clock at once without a page, and with one when nobody uses the phone.
- A call for the phone is paged for, or, where the phone is on a signalling channel already, set up on that connection
  (24.008 4.5.1.3.1). So a call that comes in the middle of a message of several parts shows at once: the part on its way
  ends beside it, and the others come once the call is up. A phone that doesn't confirm it there is paged for it once the
  channel is free.
- `gprs`: with `gprs=1`, RLC/MAC on a PDCH, the SGSN (LLC, GMM) and the user plane to the operator's IP network
  (`ngfxe-ipnet`). Text messages are not carried here: a phone set to send them over GPRS is refused at once (24.011
  6.3.1) and sends them on a dedicated channel.
- `ota`: with the operator's internet on, its internet, MMS, push-to-talk and e-mail settings and the MMSC's
  notifications, pushed over SMS in the form each phone takes (the session says which, `Handset`). The 6610i, 7250i,
  3100 and 8310 take the OTA settings format. The 6220, 3220, 5140 and 6230 take OMA client provisioning [C]. The
  settings go out 15 s after the phone first registers [S]. A real operator's device detection takes seconds to minutes.
  A 6230 still starting refuses a push. A 6220, a 7610 or a 7710 takes what is for one of its programs and loses it, so
  that waits at the service centre until they are up, some seconds after the phone registers (`Handset::port_wait_s`)
  [C]. A text for its user goes before it. A new 7710's programs take longest, so its first settings wait two minutes;
  a new 9500's wait one, until its first start is over, which they would make longer. What else is for the programs
  goes behind them (`Handset::first_settings_s`) [C]. A 7250i 05.41 or a 6220 04.08 loses an MMS notification it takes
  in the first minute after it is switched on [C], so one taken then goes once more, 70 s after the phone registered,
  unless the phone has answered it [S]. The service centre sends everything it holds on one connection (24.011 s5.4).
  With `push=on`, service messages go the same way (`ota::service`: WAP-167 service indication, WAP-168 service
  loading). A text for a program that waits at a port (`--port-in`) is a short message with the port in its header; a
  flash text (`--flash-in`), which the phone shows at once, one of class 0.
- `smart`: special texts (`--smart-in`), short messages to a port of the phone of its own: a business card, a calendar
  entry, a ringing tone, a logo, a picture message (Smart Messaging) or a bookmark (OTA settings).
- `services`: with `services=on`, what the subscriber sets by service codes and the phone's Settings (24.080): call
  divert, call waiting, call barring (its password is 0000 at first), who sees the number, the operator's menu behind
  `*100#`, and texts and questions of the network's own.
- `second`: with `services=on`, a second call beside the first (waiting, on hold, exchanged, joined, connected without
  the phone) and what diverts and barring make of a call.
- `position`: with `services=on`, somebody's request for the phone's position (`--position-in`, 24.030 s4.1): the phone
  tells its user or asks, and the network hears the answer; no place is measured. The network asks no phone whose
  classmark says that its software takes no request.
- `broadcast`: with `broadcast=on`, cell broadcast (23.041): texts on topics that every phone in the cell receives on
  the CBCH, one page every 1.88 s, over and over. Topic 050 carries the area's name, "Area 1" [S].
- `farend`: what a call's far end plays by its number (the echo test, music on hold), from the built-in sounds.
- `stream`: with `stream=on`, the operator's streaming server's clip (`ngfxe-ipnet`'s `stream`): the project's test
  patterns from the built-in sounds, in the AMR mode the PDCH's coding scheme carries in real time.
- `operator`, `sections`, `handset`: the operator's services as the host reaches them; the network's sections (`net`
  and, with their options, `net.ota`, `net.ip`, `net.inet`, `net.poc`, `net.mms`, `net.relay`, `net.stream`,
  `net.services`, `net.broadcast`, `net.mail`, `net.sync` and `net.position`); the port the node holds.

A change to the `net` section's layout takes a new version and moves the schema goldens (`tests/golden/schema/`). The
cell has no handover, frequency hopping or ciphering.

## Sources

Written from 3GPP's specifications: TS 45.002 (the cell's channel combinations), 44.018 (RR), 24.008 (MM, CC, GMM, SM),
24.080 to 24.091 (the subscriber's services), 24.011 and 23.040 (SMS), 23.041 and 44.012 (cell broadcast), 44.060
(RLC/MAC) and 44.064 (LLC); the settings it pushes from Ericsson and Nokia's Over The Air Settings Specification 7.0 and
the WAP Forum's and OMA's provisioning specifications (WAP-192 WBXML, WAP-230 WSP, WAP-259 WDP, OMA client
provisioning); its service messages from the WAP Forum's WAP-167 and WAP-168.
