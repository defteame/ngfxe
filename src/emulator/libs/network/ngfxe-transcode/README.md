<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-transcode

The operator's gateway's content rules: what a 2003 phone's browser gets from today's web. Layer `world`, `no_std`. Its
one user is the operator's network (`ngfxe-ipnet`), which keeps what lasts between requests, such as the cookie jar. A
pure library: the upstream response and the phone's profile in, the phone's octets out, with no host, clock or
randomness, so the result is the same natively and in wasm.

- `for_phone` (`--net content=adapted`, the default): a page that fits passes; WML is compiled for a WSP browser; HTML
  is rebuilt and split into pages under the browser's limit; pictures are converted for a 128-pixel screen, or to
  black and white for an 84-pixel one of one bit a pixel.
- `as_served` (`--net content=served`): the site's octets and type; only a WML deck is compiled for a WSP browser.

GIF, PNG, WBMP and the JPEG encoder are written here, with the JPEG tables and bit writer from `ngfxe-jpeg`; inflating
uses `miniz_oxide` and JPEG decoding `zune-jpeg`. `tests/robust.rs` checks that nothing the internet sends panics the
gateway.

## Sources

Written from RFC 3986, the WAP Forum's WAP-191 (WML), WAP-192 (WBXML) and WAP-237 (WBMP), the XHTML Mobile Profile,
GIF89a, ISO/IEC 15948 (PNG) and ITU-T T.81 (JPEG).
