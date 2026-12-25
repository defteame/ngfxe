<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-tcpip

The internet protocols a small network needs, without a socket or a clock of its own: IPv4, ICMP echo and UDP packets,
a deterministic TCP, and DNS queries with their answers. Layer `base`, `no_std` with `alloc`.

- `wire`: reads and writes the packets; stateless.
- `tcp`: a fixed table of connections. Their state is plain data, so a snapshot can hold one mid-transfer. The caller
  gives it the time, in ticks of any length, and takes the packets it sends.
- `dns`: reads a query and writes its answer. Which names exist is the caller's.

It is here because the machine's side of a phone's packet data (`ngfxe-ipnet`, the operator's IP network, which hands
these modules on under its own path) and a PC's side of a phone's cable (`ngfxe-pc`) sit in layers that may not name
each other.

Written from the IETF's RFC 791, 792, 768, 1071, 9293, 6298 and 1035.
