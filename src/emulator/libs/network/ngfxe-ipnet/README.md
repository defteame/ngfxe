<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-ipnet

The operator's IP network behind the GGSN: IPv4, UDP, a deterministic TCP, DNS, the operator's gateway over HTTP and WAP
1.x with its built-in sites, the MMSC, push-to-talk, the suites offered over the air, the internet port, the relay, the
operator's streaming server, its mail service, its Sync service and its picture server. Layer `world`, `no_std`; the
virtual network's GGSN (`ngfxe-vnet`) hands it every packet a phone's PDP context sends, and the session's host side
serves what it asks of the internet.

The network is `10.64.0.0/16`, inside the machine, with the gateway at `10.64.0.1`. There a phone finds the
operator's names (`home.operator`, `wap.operator`, `mms.operator`, `apps.operator` …): the home page, test pages of
exact sizes, a canned sample of the modern web, the MMSC, the 5140's push-to-talk service and Java apps offered over
the air. One gateway serves browsers over HTTP (origin server and proxy) and over WSP, each in the markup it takes.

Two options reach outside the machine. With `--net internet=host` the host fetches the pages and names outside the
operator's zone, and the answers go through the content rules (`ngfxe-transcode`); with `--net relay=on` it carries a
phone's own connections, those through the operator's proxy to an `https://` site among them (`src/relay/tunnel.rs`):
the proxy passes the phone's own TLS on unread, on port 443 alone.

The network is deterministic: all of it is state, time is the machine's, and nothing reads the host or a random
source. The packets, TCP and the DNS messages are `ngfxe-tcpip`'s, whose TCP is plain data, so a snapshot can hold a
connection mid-transfer. The crate docs (`src/lib.rs`) map the modules.

## E-mail

With `--net mail=on` the gateway is the operator's mail service, `mail.operator` (`src/mail.rs`): SMTP on TCP 25, POP3
on 110 and IMAP4rev1 on 143, with one mailbox, `phone@operator`, whose user name is `phone` and which takes any
password. What the host puts into the mailbox waits there until the phone's own mail program fetches it; what the phone
sends goes to the host and to nobody else. Port 25 leads to this service alone, whatever `relay` says: no mail leaves
the emulated network. The service offers no TLS, neither by STARTTLS, which the phones' secure option asks for, nor on
the ports of secure mail (465, 993, 995): the phones speak SSL 3.0 or TLS 1.0 at most, which mail servers of today
refuse.

A message is MIME (`ngfxe-media`'s `mail`): its text and its attached files, at most 360 KB of them.

## Synchronisation

With `--net sync=on` the operator has a Sync service, `http://sync.operator/` (`src/sync.rs`): SyncML 1.1 over HTTP
(`ngfxe-syncml`), with the contacts, the calendar, to-dos among it, and the notes of a phone that synchronises them.
The phone's own Sync program starts every session. The host puts entries in and hears, whenever that may have changed,
how the last session went and what the service keeps. A phone that says nothing for two minutes in the middle of a
session has left it.

## Pictures

The gateway is the operator's picture server too, `http://pictures.operator` (`src/pictures.rs`), for the image uploader in
the Gallery of the 7610 and the 6600. The address is typed into the program's settings, and any user name and password
are taken. A picture comes in a form of its own (`multipart/form-data`), at most 1 MB of it, and goes to the host and to
nobody else. The server keeps nothing: it has one folder, and one that the phone makes is that one under another name.
A larger picture gets the answer at which the phone goes on with the next and says at the end how many it couldn't
upload; at an HTTP error it would leave the others.

## Streaming

With `--net stream=on` the gateway is the operator's streaming server: RTSP on TCP 554 and its one clip in RTP over UDP
from port 6970 (`src/stream.rs`). The home page has a link to it, *Streaming test*, whose address is
`rtsp://operator/clip.3gp`: the server gives its clip whatever the path, but the players of the 6600 and the 7610 want
one. Both need an access point, which is None at first: the 7610 takes the one in the operator's settings (client
provisioning's application `554`), and on the 6600 a person chooses it. The apps run the server for a phone that has a
player. Streams come from it alone, never from the internet, and it fetches nothing: a phone's request names its maker's
description of it (`x-wap-profile`), which the server never asks for. The clip is the project's four test patterns one
after another (counting pips, arpeggio, glide, keypad tones; 32 s), built-in sounds the host gives. It goes in the AMR
mode the cell's one packet-data timeslot carries in real time: 4.75 kbit/s at CS-1 (the default, and the stand-in's only
scheme), 7.95 at CS-2, 10.2 at CS-3, 12.2 at CS-4, 20 frames a packet. On the 6230 an address can be typed in too:
Menu > Media > Media player > Go to address, `rtsp://operator`.

The clip is audio alone. The 6230's 05.50 refuses every description that holds an AMR track and an H.263 track: about
a second after the server answers its DESCRIBE it resets the connection, sends no SETUP and shows nothing, and the
player then keeps that verdict for the address (Load again sends nothing at all). It takes either track alone. Every
description tried had `v=0`, `o=- 1 1 IN IP4 10.64.0.1`, `s=ngfxe`, `c=IN IP4 0.0.0.0`, `t=0 0`, `a=control:*` and
`a=range:npt=0-30.000`, and its AMR track `m=audio 0 RTP/AVP 97`, `a=rtpmap:97 AMR/8000/1`, `a=fmtp:97 octet-align=1`
and `b=AS:13` unless the row says otherwise. Its video track was `m=video 0 RTP/AVP 96` with `a=rtpmap:96` and its
control:

| The video track | The audio track | 05.50 |
|---|---|---|
| H263-2000, QCIF, the controls absolute, after the audio | AMR | resets, no SETUP |
| H263-2000, QCIF, `b=AS:40` | AMR | resets, no SETUP |
| H263-1998, `a=framesize:96 176-144`, `b=AS:20` | AMR | resets, no SETUP |
| H263-2000, `a=fmtp:96 profile=0;level=10`, `a=framesize:96 128-96`, `b=AS:20` | AMR | resets, no SETUP |
| H263-2000, no `fmtp`, `b=AS:20` | AMR | resets, no SETUP |
| H263-1998, `a=framesize:96 128-96`, `b=AS:20` | AMR | resets, no SETUP |
| H263-2000, `profile=0;level=10`, 128-96, `b=AS:8` | AMR | resets, no SETUP |
| H263-2000, `profile=0;level=10`, `a=cliprect:0,0,144,176`, 176-144, `a=framerate:10.0`, `b=AS:20` | AMR | resets, no SETUP |
| H263-1998, `a=fmtp:96 SQCIF=2;QCIF=2`, `b=AS:20` | AMR | resets, no SETUP |
| H263 (RFC 2190, payload type 34), `b=AS:20` | AMR | resets, no SETUP |
| H263-2000, `profile=0;level=10`, `b=AS:5` | AMR | resets, no SETUP |
| H263-2000, `profile=0;level=10`, no `b=AS` | AMR, no `b=AS` | resets, no SETUP |
| H263-2000, `profile=0;level=10`; only the session's `b=AS:18` | AMR, no `b=AS` | resets, no SETUP |
| H263-2000, `profile=0;level=10`, `b=AS:5`, after the audio | AMR | resets, no SETUP |
| H263-2000, `profile=0;level=10`, `b=AS:20`; and `b=AS:30` | none | SETUP, PLAY |
| none | AMR; and `b=AS:25` | SETUP, PLAY |

## Sources

Written from the IETF's RFC 791, 792, 768, 9293, 6298, 1035, 9110, 9112, 6265 and 3261, RFC 2326 (RTSP), 3550 (RTP and
RTCP), 4566 (SDP) and 4867 (AMR's RTP payload), the WAP Forum's WAP-224 (WTP), WAP-230 (WSP) and WAP-192 (WBXML), and
OMA's MMS encapsulation; for e-mail RFC 5321 (SMTP), 1939 (POP3), 3501 (IMAP4rev1), 5322 and 2045 to 2049 (MIME); for
synchronisation SyncML 1.1; the push-to-talk service follows what the 5140's client was measured to send [C:run], and
the streaming server what the 6230's player asks [C:run].

Design: [the phone's internet](../../../../../docs/architecture/apps.md#the-phones-internet).
