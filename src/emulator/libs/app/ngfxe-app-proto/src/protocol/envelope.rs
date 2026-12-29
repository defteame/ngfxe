// SPDX-License-Identifier: MPL-2.0

//! The envelope a message travels in: `{ protocol, command, … }` from the page, `{ protocol, event, blob? }` from the
//! core. Every host checks the version here, in the same words: the web core reads the envelope's fields off a
//! JavaScript object ([`check_version`], then [`command_of`]), the desktop's core reads its JSON whole
//! ([`read_command`]). A message of another [`PROTOCOL`] is answered by [`Event::Error`] and not obeyed;
//! [`Command::Hello`] names the page's protocol too ([`check_hello`]).
//!
//! Request ids: a page numbers each command it awaits an answer to (the envelope's `req`, [`request_id`]: a whole
//! number below 2^32). The core answers in envelopes of the same `req`, with the events that answer the command or its
//! one failure, [`Event::Failed`], so a page matches answers by id, never by words or order. An event no request asked
//! for carries none. Ids from [`LAYER_REQS`] up belong to the worker's own layers (`@ngfxe/core`'s images layer asks
//! the core beside the page).
//!
//! The desktop's core writes envelopes as JSON ([`event_json`], [`drop_json`]) and its binary messages, the LCD's
//! pictures and an event with bytes beside, with [`desktop`]; the web core posts a JavaScript object with a download's
//! blob beside the event.

use serde_json::Value;

use super::{Command, Event, PROTOCOL};

/// The first request id of the worker's own layers; the page's are below it.
pub const LAYER_REQS: u32 = 1 << 31;

/// An envelope's request id (its `req`, a JSON number): a whole number below 2^32, or none.
#[must_use]
pub fn request_id(req: Option<f64>) -> Option<u32> {
    let r = req?;
    (r.fract() == 0.0 && (0.0..=f64::from(u32::MAX)).contains(&r)).then_some(r as u32)
}

/// Whether an envelope's version (its `protocol`, a JSON number; `None`: none named) is this core's.
///
/// # Errors
/// The words of the error event that answers a message of another protocol, or of none.
pub fn check_version(protocol: Option<f64>) -> Result<(), String> {
    if protocol == Some(f64::from(PROTOCOL)) {
        return Ok(());
    }
    Err(format!(
        "this core speaks protocol {PROTOCOL}; the message is of protocol {}",
        protocol.map_or_else(|| "(none)".to_owned(), |p| p.to_string())
    ))
}

/// Whether the protocol a page's [`Command::Hello`] names is this core's.
///
/// # Errors
/// The words of the error event that answers a page of another protocol.
pub fn check_hello(page: u32) -> Result<(), String> {
    if page == PROTOCOL {
        Ok(())
    } else {
        Err(format!("this core speaks protocol {PROTOCOL}; the page speaks {page}"))
    }
}

/// A command of an envelope whose version was checked: its `command`'s JSON.
///
/// # Errors
/// The words of the error event that answers JSON that is no command.
pub fn command_of(json: &str) -> Result<Command, String> {
    Command::from_json(json).map_err(|e| format!("not a command of protocol {PROTOCOL}: {e}"))
}

/// A command read off an envelope's JSON whole (`{"protocol":3,"command":{…},"req":7}`): its version checked
/// ([`check_version`]), then its command, and its request id ([`request_id`]).
///
/// # Errors
/// The words of the error event that answers JSON that is no envelope, an envelope of another protocol, or one whose
/// command is none.
pub fn read_command(json: &str) -> Result<(Command, Option<u32>), String> {
    let v: Value = serde_json::from_str(json).map_err(|e| format!("not an envelope of protocol {PROTOCOL}: {e}"))?;
    check_version(v.get("protocol").and_then(Value::as_f64))?;
    let c = Command::from_value(v.get("command").unwrap_or(&Value::Null))
        .map_err(|e| format!("not a command of protocol {PROTOCOL}: {e}"))?;
    Ok((c, request_id(v.get("req").and_then(Value::as_f64))))
}

/// An event's envelope as JSON (`{"protocol":3,"event":{…}}`, with `"req":7` when it answers that request); an event
/// that does not encode is sent as an error event.
#[must_use]
pub fn event_json(e: &Event, req: Option<u32>) -> String {
    let event = e
        .to_json()
        .unwrap_or_else(|_| r#"{"type":"error","message":"an event of the native core did not encode"}"#.to_owned());
    match req {
        Some(r) => format!(r#"{{"protocol":{PROTOCOL},"event":{event},"req":{r}}}"#),
        None => format!(r#"{{"protocol":{PROTOCOL},"event":{event}}}"#),
    }
}

/// The desktop's drop as its envelope's JSON (`{"protocol":3,"command":{"type":"drop","paths":[…]}}`), read by
/// [`read_command`] as [`Command::Drop`]: the one command a host writes itself. Every other command comes from the
/// page.
#[must_use]
pub fn drop_json(paths: &[String]) -> String {
    let paths = Value::Array(paths.iter().map(|p| Value::from(p.as_str())).collect());
    format!(r#"{{"protocol":{PROTOCOL},"command":{{"type":"drop","paths":{paths}}}}}"#)
}

pub mod desktop {
    //! The desktop's binary messages beside its envelopes' JSON on the shell's channel (read by `@ngfxe/core`'s
    //! `desktop-transport.ts` over `@ngfxe/host-web`'s Tauri channel; `gen ts` writes their tags and headers): the
    //! LCD's pictures ([`frame_message`]) and an event with bytes beside ([`blob_message`]: an imported skin's
    //! picture), told apart by their first byte.

    /// A frame message's first byte.
    pub const FRAME_TAG: u8 = b'F';
    /// A frame message's header, bytes: the tag, whether the picture is whole (1: drawn at the canvas's own size; 0: at
    /// 1 ×, for the page to enlarge), the width and the height (u16, little-endian), the display (0 the main one), 0.
    pub const FRAME_HEADER: usize = 8;
    /// A blob message's first byte.
    pub const BLOB_TAG: u8 = b'B';
    /// A blob message's header, bytes: the tag, 0, 0, 0, the envelope's JSON length (u32, little-endian).
    pub const BLOB_HEADER: usize = 8;

    /// A blob message: an event whose bytes travel beside it on the web (`blob`: an imported skin's picture).
    /// [`BLOB_HEADER`] bytes, the envelope's JSON (UTF-8), then the bytes; the page's transport hands the client the
    /// envelope with its `blob`, as the worker does.
    ///
    /// # Panics
    /// Never: an envelope of 4 GiB is not one.
    #[must_use]
    pub fn blob_message(envelope: &str, bytes: &[u8]) -> Vec<u8> {
        let n = u32::try_from(envelope.len()).unwrap_or(u32::MAX).to_le_bytes();
        let mut m = Vec::with_capacity(BLOB_HEADER + envelope.len() + bytes.len());
        m.extend_from_slice(&[BLOB_TAG, 0, 0, 0, n[0], n[1], n[2], n[3]]);
        m.extend_from_slice(envelope.as_bytes());
        m.extend_from_slice(bytes);
        m
    }

    /// A blob message's envelope and its bytes ([`blob_message`]), or `None` where `m` is no blob message.
    #[must_use]
    pub fn blob_parts(m: &[u8]) -> Option<(&str, &[u8])> {
        if m.first() != Some(&BLOB_TAG) {
            return None;
        }
        let n = usize::try_from(u32::from_le_bytes(m.get(4..BLOB_HEADER)?.try_into().ok()?)).ok()?;
        let envelope = std::str::from_utf8(m.get(BLOB_HEADER..BLOB_HEADER.checked_add(n)?)?).ok()?;
        Some((envelope, &m[BLOB_HEADER + n..]))
    }

    /// A frame message: [`FRAME_HEADER`] bytes, the last but one the `display` (0 the main one), then `width × height`
    /// RGBA pixels, row after row; `whole`: drawn at the canvas's own size, as a monochrome display's is.
    ///
    /// # Panics
    /// Never: a picture larger than 65,535 pixels a side is not an LCD (the size saturates).
    #[must_use]
    pub fn frame_message(display: u8, (width, height): (u32, u32), whole: bool, rgba: &[u8]) -> Vec<u8> {
        let w = u16::try_from(width).unwrap_or(u16::MAX).to_le_bytes();
        let h = u16::try_from(height).unwrap_or(u16::MAX).to_le_bytes();
        let mut m = Vec::with_capacity(FRAME_HEADER + rgba.len());
        m.extend_from_slice(&[FRAME_TAG, u8::from(whole), w[0], w[1], h[0], h[1], display, 0]);
        m.extend_from_slice(rgba);
        m
    }

    /// The display a frame message's picture is of ([`frame_message`]), or `None` where `m` is no frame message.
    #[must_use]
    pub fn frame_display(m: &[u8]) -> Option<u8> {
        (m.len() >= FRAME_HEADER && m[0] == FRAME_TAG).then(|| m[6])
    }
}

#[cfg(test)]
mod tests {
    use super::desktop::{BLOB_HEADER, FRAME_HEADER, blob_message, blob_parts, frame_display, frame_message};
    use super::*;

    fn said(r: Result<impl core::fmt::Debug, String>) -> String {
        match r {
            Err(message) => message,
            Ok(other) => panic!("not refused: {other:?}"),
        }
    }

    #[test]
    fn a_message_of_another_protocol_is_refused_in_one_set_of_words() {
        assert_eq!(check_version(Some(f64::from(PROTOCOL))), Ok(()));
        let other = PROTOCOL + 1;
        assert_eq!(
            said(check_version(Some(f64::from(other)))),
            format!("this core speaks protocol {PROTOCOL}; the message is of protocol {other}")
        );
        assert_eq!(
            said(check_version(None)),
            format!("this core speaks protocol {PROTOCOL}; the message is of protocol (none)")
        );
        assert_eq!(check_hello(PROTOCOL), Ok(()));
        assert_eq!(
            said(check_hello(other)),
            format!("this core speaks protocol {PROTOCOL}; the page speaks {other}")
        );
    }

    /// The desktop's drop written byte for byte: the envelope, the `drop` tag, the paths in order, and a backslash, a
    /// quote and a non-ASCII letter as JSON writes them (escaped, escaped, as is).
    #[test]
    fn the_desktops_drop_is_written_byte_for_byte() {
        let paths = vec![
            r#"C:\Phones\a b\phone "7".zip"#.to_owned(),
            "/home/p/é ü/drop.bin".to_owned(),
        ];
        let want = format!(
            r#"{{"protocol":{PROTOCOL},"command":{{"type":"drop","paths":["C:\\Phones\\a b\\phone \"7\".zip","/home/p/é ü/drop.bin"]}}}}"#
        );
        assert_eq!(drop_json(&paths), want);
        // and it reads back as the drop it is
        assert_eq!(read_command(&want), Ok((Command::Drop { paths }, None)));
        // none dropped: an empty list, never a missing one
        assert_eq!(
            drop_json(&[]),
            format!(r#"{{"protocol":{PROTOCOL},"command":{{"type":"drop","paths":[]}}}}"#)
        );
    }

    #[test]
    fn an_envelope_is_read_whole_and_written_compact() {
        let refresh = format!(r#"{{"protocol":{PROTOCOL},"command":{{"type":"refresh"}}}}"#);
        assert_eq!(read_command(&refresh), Ok((Command::Refresh, None)));
        // a request's id beside the command, and the answer's beside the event
        let asked = format!(r#"{{"protocol":{PROTOCOL},"command":{{"type":"refresh"}},"req":7}}"#);
        assert_eq!(read_command(&asked), Ok((Command::Refresh, Some(7))));
        let failed = Event::Failed { message: "no".into() };
        assert_eq!(
            event_json(&failed, Some(7)),
            format!(r#"{{"protocol":{PROTOCOL},"event":{{"type":"failed","message":"no"}},"req":7}}"#)
        );
        assert_eq!(command_of(r#"{"type":"refresh"}"#), Ok(Command::Refresh));
        assert!(said(read_command("{")).starts_with(&format!("not an envelope of protocol {PROTOCOL}: ")));
        assert!(said(read_command(r#"{"protocol":0,"command":{"type":"refresh"}}"#)).ends_with("of protocol 0"));
        let none = format!(r#"{{"protocol":{PROTOCOL},"command":{{"type":"none such"}}}}"#);
        assert!(said(read_command(&none)).starts_with(&format!("not a command of protocol {PROTOCOL}: ")));
        assert!(said(command_of("[]")).starts_with(&format!("not a command of protocol {PROTOCOL}: ")));
        let e = Event::Error { message: "x".into() };
        assert_eq!(
            event_json(&e, None),
            format!(r#"{{"protocol":{PROTOCOL},"event":{{"type":"error","message":"x"}}}}"#)
        );
    }

    #[test]
    fn a_request_id_is_a_whole_number_below_two_to_the_32() {
        assert_eq!(request_id(Some(7.0)), Some(7));
        assert_eq!(request_id(Some(f64::from(u32::MAX))), Some(u32::MAX));
        assert_eq!(request_id(Some(f64::from(LAYER_REQS))), Some(1 << 31));
        for not in [None, Some(-1.0), Some(1.5), Some(4_294_967_296.0), Some(f64::NAN)] {
            assert_eq!(request_id(not), None, "{not:?}");
        }
    }

    #[test]
    fn a_frame_message_is_its_header_then_its_pixels() {
        let m = frame_message(0, (2, 1), false, &[1, 2, 3, 4, 5, 6, 7, 8]);
        assert_eq!(&m[..FRAME_HEADER], &[b'F', 0, 2, 0, 1, 0, 0, 0]);
        assert_eq!(&m[FRAME_HEADER..], &[1, 2, 3, 4, 5, 6, 7, 8]);
        assert_eq!(frame_display(&m), Some(0));
        assert_eq!(frame_display(&frame_message(1, (1, 1), true, &[0; 4])), Some(1));
        assert_eq!(frame_display(&blob_message("{}", &[])), None);
        assert_eq!(frame_display(b"F"), None);
        assert_eq!(frame_message(1, (128, 160), true, &[]), [b'F', 1, 128, 0, 160, 0, 1, 0]);
    }

    #[test]
    fn a_blob_message_is_its_header_its_envelope_then_its_bytes() {
        let m = blob_message(r#"{"protocol":1}"#, &[9, 8]);
        assert_eq!(&m[..BLOB_HEADER], &[b'B', 0, 0, 0, 14, 0, 0, 0]);
        assert_eq!(&m[BLOB_HEADER..BLOB_HEADER + 14], br#"{"protocol":1}"#);
        assert_eq!(&m[BLOB_HEADER + 14..], &[9, 8]);
        // and read back, nothing else read as one
        assert_eq!(blob_parts(&m), Some((r#"{"protocol":1}"#, &[9, 8][..])));
        assert_eq!(blob_parts(&blob_message("{}", &[9; 5])), Some(("{}", &[9; 5][..])));
        assert_eq!(blob_parts(&[b'F', 0, 0, 0, 2, 0, 0, 0, b'{', b'}']), None);
        assert_eq!(blob_parts(&[b'B', 0, 0, 0, 200, 0, 0, 0, b'{']), None);
    }
}
