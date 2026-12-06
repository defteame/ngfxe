<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-ipnet

The operator's IP network behind the GGSN: IPv4, UDP, a deterministic TCP, DNS, the operator's gateway over HTTP and
WAP 1.x with its built-in sites, the MMSC, push-to-talk, the suites offered over the air, the internet port and the
relay. Layer `world`, `no_std`; the virtual network's GGSN (`ngfxe-vnet`) hands it every packet a phone's PDP context
sends, and the session's host side serves what it asks of the internet.

The network is `10.64.0.0/16`, inside the machine, with the gateway at `10.64.0.1`. There a phone finds the
operator's names (`home.operator`, `wap.operator`, `mms.operator`, `apps.operator` …): the home page, test pages of
exact sizes, a canned sample of the modern web, the MMSC, the 5140's push-to-talk service and Java apps offered over
the air. One gateway serves browsers over HTTP (origin server and proxy) and over WSP, each in the markup it takes.

Two options reach outside the machine. With `--net internet=host` the host fetches the pages and names outside the
operator's zone, and the answers go through the content rules (`ngfxe-transcode`); with `--net relay=on` it carries a
phone's own connections.

The network is deterministic: all of it is state, time is the machine's, and nothing reads the host or a random
source. Its TCP is the crate's own, so a snapshot can hold a connection mid-transfer. The crate docs (`src/lib.rs`)
map the modules.

## Sources

Written from the IETF's RFC 791, 792, 768, 9293, 6298, 1035, 9110, 9112, 6265 and 3261, the WAP Forum's WAP-224 (WTP),
WAP-230 (WSP) and WAP-192 (WBXML), and OMA's MMS encapsulation; the push-to-talk service follows what the 5140's
client was measured to send [C:run].

Design: [the phone's internet](../../../../../docs/architecture/apps.md#the-phones-internet).
