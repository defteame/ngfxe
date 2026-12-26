<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-pc

The PC at the far end of the phone's cable and air: FBUS v2 with the Phonet session, the IrDA and Bluetooth stacks with
OBEX, and PC operations as jobs. The engines are sans-IO and `no_std`. `ngfxe-pc-tcp` runs them behind a TCP socket on the wall
clock (`ngfxe fbus`, `ngfxe irda`); the virtual PC (`ngfxe-hostlink`, the apps' model) runs them in process on guest
time, natively and in the browser's worker. Both give the same bytes.

- `io`: bytes in and out, the clock and the poll. Each operation is an `async fn` that reads as the tool's sequence.
  `io::Line` is a plain way to the phone and back, whatever link it is on.
- `fbus`: a Phonet session over a DKU-5 cable, with the identify, phonebook and SMS requests of gnokii 0.6.31 and
  Gammu 1.42, byte for byte; a phone's personal data read into records (`fbus::personal`), and its files read and
  deleted (`fbus::files`). A phone that gives the same services over USB, by a function of Nokia's own, takes the same
  jobs there (`fbus::packets`, `Job::OnUsb`): whole messages, with nothing of FBUS around them.
- `irda`: SIR framing, IrLAP, IrLMP with IAS, Tiny TP and OBEX over them: receiving what the phone pushes, pushing to
  it, and PC Suite's folder browsing.
- `bluetooth`: a PC with Bluetooth on the air around the phone's controller. The phone finds it, pairs with it and sends
  it files, whether a job runs or not (`bluetooth::station`); a job finds the phone, reads its services and uses one
  (`bluetooth::session`). L2CAP, SDP and RFCOMM each have a module. A pairing is its outcome: a code entered on both
  sides, equal or not.
- `mrouter`: the way a Symbian phone of 2003 (the 6600) reaches its PC Suite over infrared or Bluetooth. The phone
  calls: it starts PPP (`ppp`), looks the PC up by name, logs in and serves its files (`mrouter::files`), its contacts
  (`mrouter::contacts`) and its calendar (`mrouter::calendar`) at TCP ports of its own. Over infrared, `irda::serve`
  offers it the service; over Bluetooth a job rings at the phone's serial port, and the phone connects to the PC's.
- `usb`: a PC's USB system as far as a phone's cable needs it: the phone found and set up, its functions read from its
  descriptors, a bulk pair as an `io::Line` for OBEX, and its modem as a serial port. A phone that is set up stays so
  from job to job.
- `files`: work on a phone's files, one set of words for every link and service.
- `sync`: a phone's contacts, calendar and notes kept the same as the PC's, by SyncML (`ngfxe-syncml` is the service),
  over USB and infrared (`Job::Sync`).
- `obex`: OBEX for every link that carries it: packets and headers, one client (`obex::client`), the phone's folders
  with it (`obex::files`), and the PC's inbox (`obex::server`).
- `job`: PC operations as data, run one at a time; content install plans land here. `trace` is the line sink and
  `virtual_pc` what the virtual PC's two hosts share.

The tests run the jobs against scripted phones on a test clock; Bluetooth's run against the phones' controller
(`ngfxe-part-wireless`, `tests/other_device.rs`).

## Sources

The stacks are written here from the protocols' facts. [gnokii](https://github.com/pkot/gnokii) and
[Gammu](https://github.com/gammu/gammu) (GPL-2.0) and the Linux IrDA stack were read for facts only [R], and the
IrDA layers follow the IrDA Association's specifications ([clean room](src/lib.rs)). The Bluetooth layers follow the
Bluetooth core specification 1.1 and its profiles, RFCOMM's frames GSM TS 07.10. PC Suite's folder browsing was
measured on the 6220's and the 6610i's six builds [C]. PPP follows RFC 1661, 1662, 1332, 1334 and 1877; what goes over
it was read in the 6600's own software [C:fw] and tried on it.

Design: [content install](../../../../../docs/architecture/apps.md#content-install) and
[host links](../../../../../docs/architecture/apps.md#host-links).
