<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-gateway

The hosted site's gateway: it fetches, for the web phone, the sites a page cannot reach itself, and with
`NGFXE_GW_RELAY=on` it relays a phone's own connections (a Java app's `socket://` and `datagram://`, an `https://` site
the phone opens itself). The app's worker posts a `NetRequest`'s bytes (`ngfxe-emu-proto`) cross-origin to
`/api/internet/v1`, and the gateway fetches the page by `ngfxe-host-fetch`'s rules under the hosted policy, its guard
checking every hop. It stores no page, cookie or body: only its request lines and an abuser's address, seven days each
([the log](#the-log), [the abuse store](#blocks-and-the-abuse-store)).

Its image is the `Dockerfile` beside this page: a static `linux/amd64` musl binary on distroless, both stages pinned by
digest; `cargo xtask gateway image` builds it and runs its tests, and `ngfxe-gateway health` (asking the admin port's
`/readyz`) is its health check. Running one: [hosting ngfxe yourself](../../../../docs/guide/self-hosting.md).

## Routes

| Route | Answer |
|---|---|
| `POST /api/internet/v1` | a `NetRequest`'s bytes → its `NetAnswer`'s (`application/octet-stream` both ways) |
| `GET /api/internet/v1` | the status (`proxy`, `build`, `gate`, `wire`, `env`; `relay` with the relay on, `relay_full` while it has no place for the client), through the gate |
| `OPTIONS /api/internet/v1` | the CORS preflight: the app's one origin, `POST` or `GET`, `Content-Type` alone |
| `GET /api/relay/v1` | with `NGFXE_GW_RELAY=on`, [the relay](#the-relay)'s WebSocket (`ngfxe-relay.1`); off, `404` |
| `POST /api/counts/v1` | the app's opt-in counts, through the gate |
| `POST /api/diag/v1` | with `NGFXE_GW_DIAG=on` (never in prod), a development build's diagnostics; off, `404` |
| `/livez`, `/readyz`, `/metrics` | on the admin port: alive; ready (`503` once stopping); Prometheus's text |
| `GET /metrics` | on the metrics port: the same text, and nothing else (`404`) |

## A request's checks

In order, each refusing before any later work, in plain text with `no-store`, with CORS headers only for the app's
origin: the method and path (`405`, `404`); the `Origin`, exactly the app's (`403`); the preflight; a blocked client
(`403`); the gate, the access cookie's SHA-256 against the current and previous hashes in constant time (`403`;
`public` asks for no code); the content type
and size, at most 32 KiB (`415`, `413`); the limits (`429` with `Retry-After`): a client's rate, its scan pause, its
day's, its network's and the environment's day's octets, the fetches in flight and a site's share of them; decoding
(`400`); then the fetch under the hosted rules: http and https on ports 80, 443 and 8080, an address only as four
decimal numbers, the refused domains by name, and the guard resolving every hop and connecting only to the addresses it
allows; at most 512 KiB, 20 s and 5 redirects.

A client is the connection's peer, or with `NGFXE_GW_TRUST_CF=1` the edge's `CF-Connecting-IP` (only where nothing
reaches the gateway around that edge): an IPv4 address or an IPv6 /64, its network an IPv4 /24 or an IPv6 /48. On
SIGTERM the gateway stops taking connections, ends each after its current request and exits within `NGFXE_GW_DRAIN_S`.

## Configuration

From the environment alone, the same under Compose or Kubernetes. Each variable's meaning, default and unit are in
[`contract.json`](contract.json), which a deployment's chart and checks read; the tests hold the code and this page to
it. Nothing in it is secret but the block key. Without a gate, the gateway starts only on a loopback origin. A switch
is `on` or `off` (`1` and `0` read the same).

| Variables | Set |
|---|---|
| `NGFXE_GW_ENV`, `NGFXE_GW_ORIGIN` | the environment (`prod`, `dev`, `local`); the app's origin |
| `NGFXE_GW_GATE`, `NGFXE_GW_COOKIE` | the gate (`public`, or the code's SHA-256 and the last one); its cookie |
| `NGFXE_GW_BUILD` | the image's digest, which the status reports |
| `NGFXE_GW_LISTEN`, `NGFXE_GW_ADMIN` | the API's address; the admin port's |
| `NGFXE_GW_METRICS_PORT` | the metrics port, on the admin port's interface (8082) |
| `NGFXE_GW_WORKERS` | the front's worker threads (by default, the cores the process may use) |
| `NGFXE_GW_INTERNET` | `network`, or `canned:DIR`: a canned internet, for a measurement with no network |
| `NGFXE_GW_OWN`, `NGFXE_GW_REFUSE` | the server's own addresses, which the guard refuses; the domains refused by name |
| `NGFXE_GW_ALLOW_LOOPBACK` | loopback let through the guard, on a loopback origin only |
| `NGFXE_GW_TRUST_CF` | the client's address taken from the edge's `CF-Connecting-IP` |
| `NGFXE_GW_DAY_MIB` | the environment's octets a day |
| `NGFXE_GW_RELAY`, `NGFXE_GW_RELAY_TCP`, `NGFXE_GW_RELAY_UDP` | the relay on or off; the TCP and UDP ports it reaches |
| `NGFXE_GW_LOG_DIR`, `NGFXE_GW_LOG_MAX_MIB` | the log's folder, a file a day; the most it holds |
| `NGFXE_GW_ABUSE_DIR` | the abuse store's folder |
| `NGFXE_GW_BLOCK_KEY`, `NGFXE_GW_BLOCKS` | the block ids' key; the blocks kept across restarts (an end that is no real day stops the start) |
| `NGFXE_GW_COUNT_MODELS` | the models the app's counts may name |
| `NGFXE_GW_DIAG` | a development build's diagnostics, on or off |
| `NGFXE_GW_DRAIN_S` | how long a stop waits for the requests in progress |

## The relay

`GET /api/relay/v1`, served only with `NGFXE_GW_RELAY=on`: a phone's own connections to public addresses, from the
server's address, over one WebSocket whose messages are `ngfxe-emu-proto`'s `RelayAsk` and `RelayAnswer` as binary
frames of at most 32 KiB (`src/relay.rs`).

- Before the upgrade: the path and method; the `Origin`, exactly the app's and required (a WebSocket has no
  preflight); a blocked client; the gate; the handshake; the relay's sockets (32 at once, 8 a client, 16 a network) and
  the client's rate. A page that has answered the relay's pings and is silent for 20 s after one keeps its place until
  another finds none free: then the longest silent goes, in the asker's own network first.
- Ports: TCP `NGFXE_GW_RELAY_TCP` (by default the web's 80, 443 and 8080 and mail reading's 110, 143, 993 and 995;
  never mail sending, a remote shell, a desktop or a file share) and UDP `NGFXE_GW_RELAY_UDP` (none by default), to
  public addresses under the hosted guard. A refusal's words name the port, never an address.
- Limits: a socket's 4 links, 1 MiB each way, 60 s idle and 10 minutes; the client's rate and day, shared with the
  internet route. Past 32 far addresses of one client in 10 minutes (a scan's mark), a link fails.
- With `NGFXE_GW_INTERNET=canned:DIR`, every link opens and echoes under the same rules, with no network; a TCP link
  to port 80 answers one web request instead (a GET with a known text, a POST with its body), as the canned internet
  answers `*.relay.test`.

## The log

One line on standard output for each request that names a site or is refused at the gate or the limits: the time, the
environment, the client as an HMAC-SHA-256 of its address under a key made in memory each day, the method, the site's
host alone, the outcome, the octets and the time taken; never a path, query, header, cookie or body. One line for each
relay link: the client's hash, `tcp` or `udp`, the far address and port, how it ended and the octets each way, never
the octets themselves. A flood of refusals is one line for a client and kind each minute, with `count=N`.

With `NGFXE_GW_LOG_DIR` the lines go to a file a day, each deleted after seven days and the folder holding at most
`NGFXE_GW_LOG_MAX_MIB`, and the admin port answers `/log/<YYYY-MM-DD>`. Under Kubernetes the folder is an `emptyDir`,
because the kubelet rotates standard output by size, not age. Without it the lines go to standard output.

## Blocks and the abuse store

A block id is 16 hexadecimal digits of an HMAC-SHA-256 of a client's key under `NGFXE_GW_BLOCK_KEY`: the same every
day, unlike the log's hash, never an address, and never written to the log. A blocked client's requests are refused
`403`, its relay socket at the upgrade, and an open one closes at its next link.

The abuse store: a client that trips an abuse limit (the rate, the scan pause, the relay's far addresses) is noted
once a day and limit, with its address; nobody else's address is kept. The notes go to `NGFXE_GW_ABUSE_DIR` (a file a
day, kept seven days; in memory without it), and only the admin port reads them:

```text
2026-10-29T12:34:56Z env=prod client=3f2a9c1b0d4e5f67 block=9c0d4e1f2a3b5c6d address=203.0.113.9 limit=rate
```

An operator works through the admin port, by hand or with `cargo xtask gateway abuse`, `block-id`, `block`, `unblock`
and `blocks` (`--admin HOST:PORT`):

| Admin path | What |
|---|---|
| `GET /abuse/<YYYY-MM-DD>` | a day's abusers: the client's hash, its block id, its address, the limit |
| `GET /block-id?client=<hash>` | the block id of a day's `client=` hash (or `?address=<ip>`) |
| `POST /block?id=<id>&days=<n>` | a block at once, for `n` days (30; at most 366), and its `NGFXE_GW_BLOCKS` entry |
| `POST /unblock?id=<id>` | the block lifted until a restart (take it out of `NGFXE_GW_BLOCKS` too) |
| `GET /blocks` | the blocks in force, each with its end |

## Metrics, events and the app's counts

`GET /metrics`, on the admin port and on the metrics port, is Prometheus's text: few series, every label from a fixed
set, never a client, an address, a host or a path; their names and meanings are `contract.json`'s `metrics`. The
metrics port serves nothing else, so a scraper is let reach it and never the admin port, whose commands and abuse store
have no login. A client noted in the abuse store is also one line in the log, its time and then a JSON object: an abuse
event keyed by the day's hash alone.

The app's opt-in counts (`POST /api/counts/v1`, through the gate and from the app's origin): a JSON object of at
most 2 048 octets whose every key is from a fixed list: `wire`, `period_s`, `speed` (a band), `failures` (`panic`,
`core_died`, `load_error`, `phone_failed`), `phones` (a model's id from the contract's list or `NGFXE_GW_COUNT_MODELS`,
any other `other`) and `dsp` (`hle`, `lle`), each count at most 86 400. A report is added to the `ngfxe_app_*` counters
and nowhere else: no line is logged, and nothing of the client is kept but its rate, in memory.

A development build's diagnostics (`POST /api/diag/v1`, only with `NGFXE_GW_DIAG=on`, which a `prod` gateway
refuses at start): batches of at most 8 192 octets of events of known kinds, each event one line in the log, its time
and then a JSON object, with its fields checked and cut and an IPv4 address in its text masked; never the client's
address or hash.

## Tests

`tests/gateway.rs`, `tests/client.rs`, `tests/relay.rs` and `tests/diag.rs` run the gateway over loopback: the routes
and their checks in order, the gate, the limits, the guard against private and rebound addresses, the framing, the
stop, blocks and the abuse store, the metrics and counts, the relay's links and refusals; `tests/support/` is what they
share. `tests/web_counts.rs` is `cargo xtask gen ts`'s pair for the counts and diagnostics the web app sends
(`@ngfxe/core`'s `src/generated/counts.json` and `diag.json`).
