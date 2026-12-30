// SPDX-License-Identifier: MPL-2.0

//! JSON lines: one object per line, UTF-8, `\n`-terminated (on every host). An event is its protocol value
//! (`ngfxe-emu-proto`'s `Event`, serde's externally tagged form), with a snapshot's, a screenshot's or a rewind
//! capture's bytes summarised by their length and SHA-256 instead of written out. A PC's result (`ngfxe fbus`, `ngfxe
//! irda`) is printed whole ([`print`]): as JSON, or its fields a line each.

use ngfxe_emu_proto::api::Event;
use ngfxe_emu_proto::payload::{MmsPart, Upload};
use ngfxe_host::console::{Console, To};
use serde::Serialize;
use serde_json::{Value, json};

/// Writes `v` as one line on stdout, compact (a [`Value`] as its `Display` writes it).
pub(crate) fn line<T: Serialize>(con: &mut Console, v: &T) {
    let mut s = serde_json::to_string(v).unwrap_or_default();
    s.push('\n');
    con.raw(To::Out, s.as_bytes());
}

/// The end of the JSON string that starts at `b[i]` (a quote): the index of its closing quote.
fn string_end(b: &[u8], i: usize) -> usize {
    let mut k = i + 1;
    while k < b.len() {
        match b[k] {
            b'\\' => k += 2,
            b'"' => return k,
            _ => k += 1,
        }
    }
    b.len()
}

/// A result's fields, in order, each as compact JSON. serde_json writes a struct's fields in their order (a
/// `serde_json::Map` would sort them), so the top level of the compact form is split as it stands.
fn fields<T: Serialize>(res: &T) -> Vec<(String, String)> {
    let text = serde_json::to_string(res).unwrap_or_default();
    let b = text.as_bytes();
    let mut out = Vec::new();
    if b.first() != Some(&b'{') {
        return out;
    }
    let mut i = 1;
    while i < b.len() && b[i] == b'"' {
        let end = string_end(b, i);
        let key = serde_json::from_str::<String>(text.get(i..=end).unwrap_or("\"\"")).unwrap_or_default();
        let start = end + 2; // past the closing quote and the colon
        let (mut k, mut depth) = (start, 0usize);
        while k < b.len() {
            match b[k] {
                b'"' => k = string_end(b, k),
                b'{' | b'[' => depth += 1,
                b'}' | b']' if depth == 0 => break,
                b'}' | b']' => depth -= 1,
                b',' if depth == 0 => break,
                _ => {}
            }
            k += 1;
        }
        out.push((key, String::from(text.get(start..k).unwrap_or(""))));
        i = k + 1;
    }
    out
}

/// Prints `res` on stdout as UTF-8: JSON (one space an indent, as `json.dumps(…, indent=1)`), or its fields a line
/// each.
pub(crate) fn print<T: Serialize>(con: &mut Console, res: &T, json: bool) {
    let mut buf = Vec::new();
    if json {
        let mut ser =
            serde_json::Serializer::with_formatter(&mut buf, serde_json::ser::PrettyFormatter::with_indent(b" "));
        if res.serialize(&mut ser).is_err() {
            return;
        }
        buf.push(b'\n');
    } else {
        for (k, v) in fields(res) {
            buf.extend_from_slice(format!("{k:16} {v}\n").as_bytes());
        }
    }
    con.raw(To::Out, &buf);
}

/// An event as a JSON value; `None` for the frontend's hints (`Flush`, `Sound`), which a reader of events never
/// needs.
pub(crate) fn event(e: &Event) -> Option<Value> {
    match e {
        Event::Flush | Event::Sound => None,
        Event::Snapshot(s) => Some(json!({"Snapshot": {
            "step": s.step,
            "cause": serde_json::to_value(s.cause).unwrap_or(Value::Null),
            "bytes": s.bytes.len(),
            "sha256": ngfxe_digest::sha256_hex(&s.bytes).to_string(),
        }})),
        Event::Screenshot(s) => Some(json!({"Screenshot": {
            "display": s.display.0,
            "step": s.step,
            "width": s.width,
            "height": s.height,
            "cause": serde_json::to_value(&s.cause).unwrap_or(Value::Null),
            "sha256": ngfxe_digest::sha256_hex(&s.rgb).to_string(),
        }})),
        Event::Rewind(r) => Some(json!({"Rewind": {
            "what": r.what,
            "step": r.step,
            "capture": r.capture.as_ref().map(|c| json!({
                "step": c.step,
                "seq": c.seq,
                "bytes": c.bytes.len(),
                "sha256": ngfxe_digest::sha256_hex(&c.bytes).to_string(),
            })),
        }})),
        // a message the phone sent: its parts' types, names, lengths and hashes, never their octets (`--mms-out` saves them)
        Event::MmsSent { id, to, subject, parts } => Some(json!({"MmsSent": {
            "id": id,
            "to": to,
            "subject": subject,
            "parts": parts.iter().map(part).collect::<Vec<_>>(),
        }})),
        // a mail the phone sent, the same way (`--mail-out` saves its parts)
        Event::MailSent {
            id,
            from,
            to,
            subject,
            parts,
        } => Some(json!({"MailSent": {
            "id": id,
            "from": from,
            "to": to,
            "subject": subject,
            "parts": parts.iter().map(part).collect::<Vec<_>>(),
        }})),
        // the phone's mailbox: a mail told with its text by its length and hash (`--mailbox` keeps them)
        Event::Mailbox(m) => Some(json!({"Mailbox": {
            "next": m.next,
            "mails": m.mails.iter().map(|k| json!({
                "number": k.number,
                "flags": k.flags,
                "date": k.date,
                "message": k.message.as_ref().map(|b| json!({
                    "bytes": b.len(),
                    "sha256": ngfxe_digest::sha256_hex(b).to_string(),
                })),
            })).collect::<Vec<_>>(),
        }})),
        // the Sync service's report: its entries by their types, lengths and hashes (`--sync-out` saves them)
        Event::Sync(r) => Some(json!({"Sync": {
            "stage": serde_json::to_value(r.stage).unwrap_or(Value::Null),
            "counts": serde_json::to_value(&r.counts).unwrap_or(Value::Null),
            "entries": r.entries.as_ref().map(|all| all.iter().map(|e| json!({
                "content_type": e.content_type,
                "bytes": e.data.len(),
                "sha256": ngfxe_digest::sha256_hex(&e.data).to_string(),
            })).collect::<Vec<_>>()),
        }})),
        // a picture the phone uploads: its length and hash (`--pictures-out` saves it)
        Event::Upload(Upload::Here { name, data }) => Some(json!({"Upload": {"Here": {
            "name": name,
            "bytes": data.len(),
            "sha256": ngfxe_digest::sha256_hex(data).to_string(),
        }}})),
        // a live input's media are personal data: its kind and its hash, never its samples or pixels
        Event::LiveInput { sha256, input } => Some(json!({"LiveInput": {
            "kind": serde_json::to_value(input.kind()).unwrap_or(Value::Null),
            "sha256": ngfxe_digest::Hex(sha256).to_string(),
        }})),
        Event::Supplied { epoch, step, input } => Some(json!({"Supplied": {
            "epoch": epoch,
            "step": step,
            "kind": serde_json::to_value(input.kind()).unwrap_or(Value::Null),
        }})),
        other => serde_json::to_value(other).ok(),
    }
}

/// A sent message's part: its type, name, length and hash.
fn part(p: &MmsPart) -> Value {
    json!({
        "content_type": p.content_type,
        "name": p.name,
        "bytes": p.data.len(),
        "sha256": ngfxe_digest::sha256_hex(&p.data).to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Serialize)]
    struct Inner {
        a: u8,
    }

    #[derive(Serialize)]
    struct Three {
        b: u8,
        a: Option<String>,
        z: Vec<Inner>,
    }

    #[test]
    fn fields_keep_their_order() {
        let f = fields(&Three {
            b: 1,
            a: Some(String::from("x\",\"a\":{")),
            z: vec![Inner { a: 2 }],
        });
        assert_eq!(
            f,
            [
                (String::from("b"), String::from("1")),
                (String::from("a"), String::from("\"x\\\",\\\"a\\\":{\"")),
                (String::from("z"), String::from("[{\"a\":2}]"))
            ]
        );
    }

    /// A value's line is what its `Display` writes, which the lines of events, refusals and summaries were.
    #[test]
    fn a_values_line_is_its_display() {
        let v = json!({"z": [1, 2.5, null], "a": {"s": "x\"y\n\u{e9}"}, "m": -0.0, "big": 1e300, "t": true});
        assert_eq!(serde_json::to_string(&v).unwrap_or_default(), v.to_string());
    }
}
