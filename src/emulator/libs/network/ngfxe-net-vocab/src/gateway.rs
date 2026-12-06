// SPDX-License-Identifier: MPL-2.0

//! **The hosted gateway's routes** (`ngfxe-gateway`), which a web page's core calls (the apps' model), and the wire
//! versions both ends speak. Each route names its wire version in its path.

/// The internet route's wire version: the canonical bytes of a `NetRequest` and a `NetAnswer` as `ngfxe-emu-proto`
/// encodes them.
pub const NET_WIRE: u16 = 1;
/// The internet route, of wire version [`NET_WIRE`]: `POST` a request's canonical bytes to get the answer's; `GET` the
/// gateway's status.
pub const INTERNET_PATH: &str = "/api/internet/v1";

/// The relay WebSocket's wire version (its subprotocol, [`RELAY_PROTOCOL`]).
pub const RELAY_WIRE: u16 = 1;
/// The relay WebSocket's route for a phone's own connections, of wire version [`RELAY_WIRE`].
pub const RELAY_PATH: &str = "/api/relay/v1";
/// The relay WebSocket's subprotocol (`Sec-WebSocket-Protocol`), of wire version [`RELAY_WIRE`].
pub const RELAY_PROTOCOL: &str = "ngfxe-relay.1";

#[cfg(test)]
mod tests {
    use alloc::format;

    use super::*;

    /// Each route and the subprotocol name their wire version.
    #[test]
    fn each_names_its_wire() {
        assert_eq!(INTERNET_PATH, format!("/api/internet/v{NET_WIRE}"));
        assert_eq!(RELAY_PATH, format!("/api/relay/v{RELAY_WIRE}"));
        assert_eq!(RELAY_PROTOCOL, format!("ngfxe-relay.{RELAY_WIRE}"));
    }
}
