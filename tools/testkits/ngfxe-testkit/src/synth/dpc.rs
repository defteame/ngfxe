// SPDX-License-Identifier: MPL-2.0

//! DPcompactor LZMA `.dpc` files: 5 bytes of LZMA1 properties (`5D` + `u32le` dictionary), a `u32le` record count, the
//! directory `{u32 namelen, name, u32 0, u32 size, u32 0}`, then one raw LZMA1 stream **without an end marker** whose
//! output is the members concatenated. Validated by: the directory walk held on all 435 archive `.dpc` files; 434/434
//! intact streams decode exactly with the Σ size. The stream is encoded by `lzma-rust2`, whose decoder the parser
//! uses: the only exception to the kit's independence rule, guarded by that corpus.

use lzma_rust2::{LzmaOptions, LzmaWriter};

/// One member.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Member {
    /// The name (printable ASCII; may contain `&` and spaces).
    pub name: String,
    /// The contents.
    pub data: Vec<u8>,
}

/// A built `.dpc`.
#[derive(Clone, Debug)]
pub struct Dpc {
    /// The file.
    pub bytes: Vec<u8>,
    /// Where the LZMA stream starts.
    pub stream_offset: usize,
    /// Σ member sizes: the exact output size of the stream.
    pub total: u64,
    /// The properties byte.
    pub props: u8,
    /// The dictionary size.
    pub dict_size: u32,
}

/// A raw LZMA1 stream of `payload` without an end marker.
// The 6 KiB encoder moves by value through `new_no_header` and `finish`, so this frame is ~20 KB: a test-only
// builder, run on a test thread's stack (2 MiB and up), never in the tools.
#[allow(clippy::large_stack_frames)]
fn encode(payload: &[u8], opts: &LzmaOptions) -> Vec<u8> {
    let mut w = LzmaWriter::new_no_header(Vec::new(), opts, false).expect("encoder");
    std::io::Write::write_all(&mut w, payload).expect("encode");
    w.finish().expect("finish")
}

/// Builds a `.dpc` of `members` with a `dict_size` dictionary (8 MiB on 424 of 435 archive files; 16/32/64 MiB on
/// the rest).
///
/// # Panics
/// If the encoder fails (it does not on in-memory output).
#[must_use]
pub fn build(members: &[Member], dict_size: u32) -> Dpc {
    let mut opts = LzmaOptions::with_preset(6);
    opts.dict_size = dict_size;
    opts.lc = 3;
    opts.lp = 0;
    opts.pb = 2;
    let props = opts.get_props();
    let payload: Vec<u8> = members.iter().flat_map(|m| m.data.iter().copied()).collect();
    let stream = encode(&payload, &opts);
    let mut out = Vec::new();
    out.push(props);
    out.extend_from_slice(&dict_size.to_le_bytes());
    out.extend_from_slice(&(members.len() as u32).to_le_bytes());
    for m in members {
        out.extend_from_slice(&(m.name.len() as u32).to_le_bytes());
        out.extend_from_slice(m.name.as_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&(m.data.len() as u32).to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
    }
    let stream_offset = out.len();
    out.extend(stream);
    Dpc {
        bytes: out,
        stream_offset,
        total: payload.len() as u64,
        props,
        dict_size,
    }
}

#[cfg(test)]
mod tests {
    use super::{Member, build};
    use crate::rng::Rng;

    #[test]
    fn the_props_byte_is_5d_and_the_directory_leads() {
        let mut r = Rng::seeded(31);
        let members = vec![
            Member {
                name: "0510000.ini".into(),
                data: r.text(900),
            },
            Member {
                name: "image file.fls".into(),
                data: r.bytes(20_000),
            },
        ];
        let d = build(&members, 8 << 20);
        assert_eq!(d.props, 0x5D);
        assert_eq!(&d.bytes[1..5], &(8u32 << 20).to_le_bytes());
        assert_eq!(u32::from_le_bytes(d.bytes[5..9].try_into().unwrap()), 2);
        assert_eq!(d.total, 20_900);
        assert!(d.stream_offset < d.bytes.len());
    }
}
