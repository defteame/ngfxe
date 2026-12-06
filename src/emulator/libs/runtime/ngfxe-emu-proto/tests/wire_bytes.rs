// SPDX-License-Identifier: MPL-2.0

//! The internet's and the relay's octet fields (a fetch's body, a page's, a link's and a flow's data) encode as
//! postcard byte strings: a length, then the octets. The bytes pinned here are those an element-by-element encoding
//! writes: a change to how the fields serialise must move no byte of the wire, a replay or a hash.

use ngfxe_bytes::hex::Hex;
use ngfxe_emu_proto::payload::{NetAnswer, NetAsk, NetMethod, NetOutcome, NetRequest, RelayAnswer, RelayAsk};
use ngfxe_emu_proto::{decode_value, encode_value};

/// `n` octets, every value among them past 37 (so a length past 127 takes two octets of its varint).
fn octets(n: usize) -> Vec<u8> {
    (0..n).map(|k| (k * 7 % 256) as u8).collect()
}

/// `value`'s canonical bytes are `before`, `n` of [`octets`], then `after` (hexadecimal); and they decode back to it.
fn held<T>(value: &T, before: &str, n: usize, after: &str)
where
    T: serde::Serialize + for<'a> serde::Deserialize<'a> + PartialEq + std::fmt::Debug,
{
    let bytes = encode_value(value).unwrap();
    assert_eq!(
        Hex(&bytes).to_string(),
        format!("{before}{}{after}", Hex(&octets(n))),
        "{value:?}"
    );
    assert_eq!(&decode_value::<T>(&bytes).unwrap(), value);
}

#[test]
fn the_octet_fields_encode_as_they_always_have() {
    // a POST: id 1, Fetch, Post, the URL, one header, then the body's length (130: 82 01) and its octets
    held(
        &NetRequest {
            id: 1,
            ask: NetAsk::Fetch {
                method: NetMethod::Post,
                url: String::from("http://a/"),
                headers: vec![(String::from("A"), String::from("b"))],
                body: octets(130),
            },
        },
        "01000209687474703a2f2f612f01014101628201",
        130,
        "",
    );
    // no body: its length, 0
    held(
        &NetRequest {
            id: 2,
            ask: NetAsk::Fetch {
                method: NetMethod::Get,
                url: String::from("http://a/"),
                headers: Vec::new(),
                body: Vec::new(),
            },
        },
        "02000009687474703a2f2f612f0000",
        0,
        "",
    );
    // a page: the status, the URL, the type, the body (300: ac 02), then the cookies
    held(
        &NetAnswer {
            id: 3,
            outcome: NetOutcome::Page {
                status: 200,
                url: String::from("http://a/"),
                content_type: String::from("text/vnd.wap.wml"),
                body: octets(300),
                set_cookies: vec![String::from("c=1")],
            },
        },
        "0300c80109687474703a2f2f612f10746578742f766e642e7761702e776d6cac02",
        300,
        "0103633d31",
    );
    held(
        &RelayAsk::Send {
            id: 4,
            data: octets(200),
        },
        "0104c801",
        200,
        "",
    );
    held(
        &RelayAsk::Datagram {
            id: 5,
            addr: [1, 2, 3, 4],
            port: 9000,
            data: octets(3),
        },
        "030501020304a84603",
        3,
        "",
    );
    held(
        &RelayAnswer::Data {
            id: 6,
            data: octets(129),
        },
        "02068101",
        129,
        "",
    );
    held(
        &RelayAnswer::Datagram {
            id: 7,
            data: Vec::new(),
        },
        "040700",
        0,
        "",
    );
}
