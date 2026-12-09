// SPDX-License-Identifier: MPL-2.0

//! A phone's flash image to look at and to drive a page over: pictures, a tone, a message and a file of the phone's own, all
//! made here and none of it anyone's.

use super::phone::{FileSpec, PhoneSpec, phone};
use super::pmm::{RecSpec, object};

/// A picture of one pixel.
pub const GIF: &[u8] = b"GIF89a\x01\0\x01\0\0\0\0\x2C\0\0\0\0\x01\0\x01\0\0\x02\x02\x44\x01\0\x3B";

/// A PNG picture of `w` by `h` pixels, each what `rgb` says of its place, its rows stored as they are.
fn png(w: u32, h: u32, rgb: impl Fn(u32, u32) -> [u8; 3]) -> Vec<u8> {
    let mut rows = Vec::new();
    for y in 0..h {
        rows.push(0);
        rows.extend((0..w).flat_map(|x| rgb(x, y)));
    }
    let (mut a, mut b) = (1u32, 0u32);
    for v in &rows {
        a = (a + u32::from(*v)) % 65_521;
        b = (b + a) % 65_521;
    }
    let mut data = vec![0x78, 0x01];
    let blocks = rows.chunks(0xFFFF);
    let last = blocks.len() - 1;
    for (i, block) in blocks.enumerate() {
        let len = block.len() as u16;
        data.push(u8::from(i == last));
        data.extend_from_slice(&len.to_le_bytes());
        data.extend_from_slice(&(!len).to_le_bytes());
        data.extend_from_slice(block);
    }
    data.extend_from_slice(&(b << 16 | a).to_be_bytes());
    let head = [&w.to_be_bytes()[..], &h.to_be_bytes(), &[8, 2, 0, 0, 0]].concat();
    let mut out = b"\x89PNG\r\n\x1A\n".to_vec();
    for (tag, body) in [(b"IHDR", head), (b"IDAT", data), (b"IEND", Vec::new())] {
        let chunk = [&tag[..], &body].concat();
        out.extend_from_slice(&(body.len() as u32).to_be_bytes());
        out.extend_from_slice(&chunk);
        out.extend_from_slice(&ngfxe_digest::crc::crc32(&chunk).to_be_bytes());
    }
    out
}

/// The sky over the sea at a pixel.
fn sky(x: u32, y: u32) -> [u8; 3] {
    let (dx, dy) = (x.abs_diff(88), y.abs_diff(96));
    match dx * dx + dy * dy {
        0..=900 => [255, 214, 120],
        _ if y > 104 => [30, 44, 92u8.saturating_sub((y - 104) as u8)],
        _ => [(90 + y) as u8, (60 + y / 2) as u8, (150 - y / 2) as u8],
    }
}

/// The picture `Gallery/Graphics/Sunset.png` of the phone, 176 by 132 pixels.
#[must_use]
pub fn sunset() -> Vec<u8> {
    png(176, 132, sky)
}

/// The phone's flash image: 30 files, one of them cut short and one with no data, and a picture deleted on the phone.
#[must_use]
pub fn album() -> Vec<u8> {
    let tone = b"MThd\0\0\0\x06\0\0\0\x01\0\x60MTrk\0\0\0\x0C\0\x90\x3C\x40\x60\x80\x3C\x40\0\xFF\x2F\0";
    let mut files = vec![
        FileSpec::new("Gallery/Clip-arts/Star.gif", 0x2_0005, GIF),
        // longer than a record: kept in pieces
        FileSpec {
            piece: Some(30_000),
            ..FileSpec::new("Gallery/Graphics/Sunset.png", 0x2_0006, &sunset())
        },
        FileSpec {
            attrs: [1, 0, 1, 0],
            ..FileSpec::new("Gallery/Tones/Morning.mid", 0x4_0001, tone)
        },
        FileSpec {
            record: 19,
            ..FileSpec::new("Messages/INBOX/19+15550100TYPE=PLMN", 1, b"\x8C\x84\x98a\0\x8D\x90")
        },
        FileSpec {
            data: None,
            ..FileSpec::new("Hidden/settings.bin", 1, &[7; 40])
        },
        // its end never written
        FileSpec {
            size: 9000,
            ..FileSpec::new("Gallery/Images/Image002.png", 0x2_0006, &png(40, 30, sky))
        },
    ];
    for n in 1..=24 {
        files.push(FileSpec::new(
            &format!("Gallery/Graphics/Wallpaper{n:02}.gif"),
            0x2_0005,
            GIF,
        ));
    }
    // a picture deleted on the phone, its records still there
    let gone = png(40, 30, |x, y| [200, (x * 6) as u8, (y * 8) as u8]);
    let object = object("Holiday.png", 0x2_0006, 0x1_0001, gone.len() as u32, 900, &[]);
    let deleted = |id, sub, payload: &[u8]| RecSpec {
        status: 0xCF30,
        ..RecSpec::live(id, sub, payload)
    };
    phone(&PhoneSpec {
        files,
        records: vec![deleted(157, 900, &object), deleted(158, 900, &gone)],
        ..PhoneSpec::default()
    })
    .die
}
