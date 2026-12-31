// SPDX-License-Identifier: MPL-2.0

//! The cell's options as a replay log's header holds them: format 6's fields, with the content, push-to-talk and relay
//! settings in its internet field ([`crate::options::CellOptions`]), the streaming server's switch after them in
//! options format 8 ([`CellWire8`]), and the refusal of a value this build does not know in the internet field.

use alloc::string::String;

use serde::{Deserialize, Serialize};

use crate::options::{AirOptions, BoardOptions, CellOptions, Content, Internet, MediaOptions};

/// [`CellOptions`] as a replay log's header writes it: format 6's fields in its order (postcard writes a struct as its
/// fields in order and a unit variant as its index, so this is format 6 byte for byte). The content, push-to-talk and
/// relay settings, which format 6 has no field for, ride in the last field. `I` is [`InternetWire`], or the bare number
/// for [`unknown_value`] (`u32`: postcard writes a `u32` as it writes a variant's index, a varint).
#[derive(Serialize, Deserialize)]
pub(crate) struct CellWire<I> {
    on: bool,
    arfcn: u16,
    bsic: u8,
    mcc: u16,
    mnc: u16,
    mnc3: bool,
    lac: u16,
    ci: u16,
    rxlev_dbm: i32,
    name: String,
    short_name: String,
    answer_ms: u32,
    gprs: bool,
    rac: u8,
    air: AirOptions,
    internet: I,
}

/// The internet option and the content, push-to-talk and relay settings as format 6's internet field holds them.
/// Values 0 to 2 are [`Internet`]'s own, at their indices, with the content adapted; 3 to 5 the same with the content
/// served; 6 to 9 the operator's internet and the internet through the host, adapted then served, with push-to-talk;
/// 10 to 13 the internet through the host, adapted then served, without then with push-to-talk, with the relay. An
/// option set that uses none of the settings is written in values 0 to 2, and a build without a setting refuses its
/// values as undecodable. Push-to-talk is nothing without the internet, and the relay nothing without the internet
/// through the host: there they are written as off. This build refuses a value of 14 or more (a newer build's) by the
/// option's name ([`unknown_value`]).
#[derive(Copy, Clone, Serialize, Deserialize)]
pub(crate) enum InternetWire {
    Off,
    Operator,
    Host,
    OffServed,
    OperatorServed,
    HostServed,
    OperatorPoc,
    HostPoc,
    OperatorServedPoc,
    HostServedPoc,
    HostRelay,
    HostServedRelay,
    HostPocRelay,
    HostServedPocRelay,
}

/// The values [`InternetWire`] has: 0 to 13.
const INTERNET_WIRE_VALUES: u32 = 14;

/// The option [`InternetWire`] holds, as a refusal names it.
const INTERNET_WIRE_OPTION: &str =
    "the network's internet, content, push-to-talk and relay options (--net internet=, content=, poc=, relay=)";

/// Why the replay log header in `body` (the bytes after its format, options first) was refused, when the cause is the
/// internet field's value: a number past the 14 this build knows (a newer build's). postcard says only that a value was
/// out of range, so a reader whose decoding failed asks here: the options are read again up to the cell (the media and
/// the board, then the cell with its last field as a bare number), and a value past the known ones is refused by the
/// option's name. `None`: the header failed for another reason (cut short, damaged), which the caller's error reports.
#[must_use]
pub(super) fn unknown_value(body: &[u8], format: u16) -> Option<crate::ProtoError> {
    // the cell's fields up to the internet field are the same in formats 6 to 8; format 6's board has no accessories
    let cell = if format == super::OPTIONS_UNFITTED {
        postcard::take_from_bytes::<(MediaOptions, super::wire6::BoardV6, CellWire<u32>)>(body)
            .ok()?
            .0
            .2
    } else {
        postcard::take_from_bytes::<(MediaOptions, BoardOptions, CellWire<u32>)>(body)
            .ok()?
            .0
            .2
    };
    (cell.internet >= INTERNET_WIRE_VALUES).then_some(crate::ProtoError::Value {
        option: INTERNET_WIRE_OPTION,
        value: cell.internet,
        known: INTERNET_WIRE_VALUES,
    })
}

/// [`CellOptions`] as options format 8 writes it: format 7's cell ([`CellWire`], field for field), then the streaming
/// server's switch, written as off unless the server can run ([`CellOptions::stream_on`]). postcard writes a struct
/// inside a struct as its fields, so format 8's cell is format 7's bytes and one octet more.
#[derive(Serialize, Deserialize)]
pub(crate) struct CellWire8 {
    cell: CellWire<InternetWire>,
    stream: bool,
}

impl From<CellOptions> for CellWire8 {
    fn from(c: CellOptions) -> CellWire8 {
        let stream = c.stream_on();
        CellWire8 { cell: c.into(), stream }
    }
}

impl From<CellWire8> for CellOptions {
    fn from(w: CellWire8) -> CellOptions {
        CellOptions {
            stream: w.stream,
            ..w.cell.into()
        }
    }
}

impl From<CellOptions> for CellWire<InternetWire> {
    fn from(c: CellOptions) -> CellWire<InternetWire> {
        let relay = c.relay && c.internet == Internet::Host;
        let internet = match (c.internet, c.content, c.poc) {
            (Internet::Host, Content::Adapted, false) if relay => InternetWire::HostRelay,
            (Internet::Host, Content::Served, false) if relay => InternetWire::HostServedRelay,
            (Internet::Host, Content::Adapted, true) if relay => InternetWire::HostPocRelay,
            (Internet::Host, Content::Served, true) if relay => InternetWire::HostServedPocRelay,
            (Internet::Off, Content::Adapted, _) => InternetWire::Off,
            (Internet::Operator, Content::Adapted, false) => InternetWire::Operator,
            (Internet::Host, Content::Adapted, false) => InternetWire::Host,
            (Internet::Off, Content::Served, _) => InternetWire::OffServed,
            (Internet::Operator, Content::Served, false) => InternetWire::OperatorServed,
            (Internet::Host, Content::Served, false) => InternetWire::HostServed,
            (Internet::Operator, Content::Adapted, true) => InternetWire::OperatorPoc,
            (Internet::Host, Content::Adapted, true) => InternetWire::HostPoc,
            (Internet::Operator, Content::Served, true) => InternetWire::OperatorServedPoc,
            (Internet::Host, Content::Served, true) => InternetWire::HostServedPoc,
        };
        CellWire {
            on: c.on,
            arfcn: c.arfcn,
            bsic: c.bsic,
            mcc: c.mcc,
            mnc: c.mnc,
            mnc3: c.mnc3,
            lac: c.lac,
            ci: c.ci,
            rxlev_dbm: c.rxlev_dbm,
            name: c.name,
            short_name: c.short_name,
            answer_ms: c.answer_ms,
            gprs: c.gprs,
            rac: c.rac,
            air: c.air,
            internet,
        }
    }
}

impl From<CellWire<InternetWire>> for CellOptions {
    fn from(w: CellWire<InternetWire>) -> CellOptions {
        let relay = matches!(
            w.internet,
            InternetWire::HostRelay
                | InternetWire::HostServedRelay
                | InternetWire::HostPocRelay
                | InternetWire::HostServedPocRelay
        );
        let (internet, content, poc) = match w.internet {
            InternetWire::HostRelay => (Internet::Host, Content::Adapted, false),
            InternetWire::HostServedRelay => (Internet::Host, Content::Served, false),
            InternetWire::HostPocRelay => (Internet::Host, Content::Adapted, true),
            InternetWire::HostServedPocRelay => (Internet::Host, Content::Served, true),
            InternetWire::Off => (Internet::Off, Content::Adapted, false),
            InternetWire::Operator => (Internet::Operator, Content::Adapted, false),
            InternetWire::Host => (Internet::Host, Content::Adapted, false),
            InternetWire::OffServed => (Internet::Off, Content::Served, false),
            InternetWire::OperatorServed => (Internet::Operator, Content::Served, false),
            InternetWire::HostServed => (Internet::Host, Content::Served, false),
            InternetWire::OperatorPoc => (Internet::Operator, Content::Adapted, true),
            InternetWire::HostPoc => (Internet::Host, Content::Adapted, true),
            InternetWire::OperatorServedPoc => (Internet::Operator, Content::Served, true),
            InternetWire::HostServedPoc => (Internet::Host, Content::Served, true),
        };
        CellOptions {
            on: w.on,
            arfcn: w.arfcn,
            bsic: w.bsic,
            mcc: w.mcc,
            mnc: w.mnc,
            mnc3: w.mnc3,
            lac: w.lac,
            ci: w.ci,
            rxlev_dbm: w.rxlev_dbm,
            name: w.name,
            short_name: w.short_name,
            answer_ms: w.answer_ms,
            gprs: w.gprs,
            rac: w.rac,
            air: w.air,
            internet,
            content,
            poc,
            relay,
            stream: false,
            services: false,
            // all four held by name (`super::named`)
            mail: false,
            sync: false,
            mailbox: false,
            clock_again: false,
            // a header of an earlier format ran without the time; format 21 gives it after the header
            time: crate::options::NetTime::BEFORE,
            // format 22 says so after the time where they were off
            settings: true,
            // an earlier log ran without the push server
            push: false,
            broadcast: false,
        }
    }
}
