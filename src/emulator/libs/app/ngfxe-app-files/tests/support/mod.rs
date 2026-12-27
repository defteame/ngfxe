// SPDX-License-Identifier: MPL-2.0

//! A synthetic 6220-shaped die with files in its FileManager, and the files themselves.

#![allow(dead_code, reason = "each test takes what it needs")]

use ngfxe_testkit::synth::pmm::{BASE, PageSpec, RecSpec, TablesSpec, lay_tables, object, store};

/// The die's length.
pub(crate) const LEN: usize = 16 << 20;

/// A file: its folder's path, its name, its type in the store and its bytes.
pub(crate) struct File {
    pub(crate) folder: &'static str,
    pub(crate) name: &'static str,
    pub(crate) typ: u32,
    pub(crate) data: Vec<u8>,
    /// The store's page its records are in.
    pub(crate) page: u32,
}

pub(crate) fn file(folder: &'static str, name: &'static str, typ: u32, data: &[u8]) -> File {
    File {
        folder,
        name,
        typ,
        data: data.to_vec(),
        page: 0,
    }
}

impl File {
    /// The same in the store's page `n`.
    pub(crate) fn on_page(mut self, n: u32) -> File {
        self.page = n;
        self
    }
}

/// A whole JPEG of `fill`.
pub(crate) fn jpeg(fill: u8) -> Vec<u8> {
    let mut b = vec![0xFF, 0xD8, 0xFF, 0xE0, 0, 4, 1, 1];
    // a baseline frame of 1 by 1, one scan
    b.extend([0xFF, 0xC0, 0, 11, 8, 0, 1, 0, 1, 1, 1, 0x11, 0]);
    b.extend([0xFF, 0xDA, 0, 8, 1, 1, 0, 0, 63, 0]);
    b.extend([fill & 0x7F; 40]);
    b.extend([0xFF, 0xD9]);
    b
}

/// A whole GIF of one pixel.
pub(crate) fn gif() -> Vec<u8> {
    let mut b = b"GIF89a\x01\0\x01\0\x80\0\0\0\0\0\xFF\xFF\xFF".to_vec();
    b.extend(b"\x2C\0\0\0\0\x01\0\x01\0\0\x02\x02\x44\x01\0\x3B");
    b
}

/// An AMR recording of silence.
pub(crate) fn amr() -> Vec<u8> {
    let mut b = b"#!AMR\n".to_vec();
    for _ in 0..4 {
        b.push(0x3C);
        b.extend([0; 31]);
    }
    b
}

/// A received multimedia message: a layout that shows its picture, then its text, then the picture and the text in the
/// other order, and a part without a name.
pub(crate) fn mms(subject: &str, at: u64) -> Vec<u8> {
    use ngfxe_media::mms::{Envelope, Part, SMIL, retrieve_conf};
    let part = |content_type: &str, name: &str, data: &[u8]| Part {
        content_type: content_type.into(),
        name: name.into(),
        content_id: String::new(),
        data: data.to_vec(),
    };
    let layout = b"<smil><body><par><img src=\"sun.gif\"/><text src=\"words.txt\"/></par></body></smil>";
    let e = Envelope {
        tid: "t",
        message_id: "m",
        date: at,
        from: "+15550100",
        to: &["+15550199".to_owned()],
        subject,
    };
    let parts = [
        part(SMIL, "layout.smil", layout),
        part("text/plain; charset=utf-8", "words.txt", "Grüße".as_bytes()),
        part("image/gif", "sun.gif", &gif()),
        part("image/jpeg", "", &jpeg(1)),
    ];
    retrieve_conf(&e, &parts)
}

/// The first bytes of a PNG picture of 16 by 16.
pub(crate) const PNG: &[u8] = b"\x89PNG\r\n\x1A\n\0\0\0\x0DIHDR\0\0\0\x10\0\0\0\x10\x08\x02\0\0\0";

/// A Java app's JAR whose manifest is `manifest`, with a picture `icon.png`.
pub(crate) fn jar(manifest: &str) -> Vec<u8> {
    let files: [(&str, &[u8]); 3] = [
        ("META-INF/MANIFEST.MF", manifest.as_bytes()),
        ("a/M.class", b"\xCA\xFE\xBA\xBE"),
        ("icon.png", PNG),
    ];
    let mut w = ngfxe_zip::Writer::new(false);
    for (n, b) in files {
        w.add(n, b, ngfxe_zip::DosTime::EARLIEST).expect("an archive");
    }
    w.finish().expect("an archive")
}

/// The first page of the category the files' records are in.
const PAGES: u32 = 0x01A0_0000;
const SECTOR: u32 = 0x1_0000;

/// A die with `files`, each folder made once, object ids in order. The folders of the two upper levels (`Gallery/Images`)
/// are the phone's own, those in them a person's.
pub(crate) fn die(files: &[File]) -> Vec<u8> {
    let mut folders: Vec<(String, u16)> = vec![(String::new(), 1)];
    let mut pages: Vec<Vec<RecSpec>> = vec![vec![RecSpec::live(157, 1, &object("root", 2, 0x0FFF_FFFF, 0, 0, &[]))]];
    let mut next = 2_u16;
    let mut want = Vec::new();
    for f in files {
        let mut path = String::new();
        let mut parent = 1_u16;
        for part in f.folder.split('/').filter(|p| !p.is_empty()) {
            path.push('/');
            path.push_str(part);
            parent = match folders.iter().find(|(p, _)| *p == path) {
                Some((_, id)) => *id,
                None => {
                    let id = next;
                    next += 1;
                    let mut o = object(part, 2, 0x0001_0000 | u32::from(parent), 0, 0, &[]);
                    o[0xE1] = u8::from(path.matches('/').count() <= 2);
                    pages[0].push(RecSpec::live(157, id, &o));
                    folders.push((path.clone(), id));
                    id
                }
            };
        }
        want.push((f, parent));
    }
    for (i, (f, parent)) in want.iter().enumerate() {
        let id = 100 + i as u16;
        let at = f.page as usize;
        if pages.len() <= at {
            pages.resize(at + 1, Vec::new());
        }
        let mut o = object(f.name, f.typ, 0x0001_0000 | u32::from(*parent), 0, id, &[]);
        // no attribute set: the phone sends it on
        o[0xE0..0xE4].fill(0);
        pages[at].push(RecSpec::live(157, id, &o));
        pages[at].push(RecSpec::live(158, id, &f.data));
    }
    let specs: Vec<PageSpec> = pages
        .into_iter()
        .enumerate()
        .map(|(i, r)| PageSpec::active(PAGES + SECTOR * i as u32, SECTOR, r))
        .collect();
    let (mut img, _) = store(BASE, LEN, &specs);
    let mut tables = TablesSpec::one_device(170);
    for t in &mut tables.types {
        // the FileManager's records in the category the pages above are of
        if matches!(t.0, 157 | 158) {
            *t = (t.0, 900_000, 20, 0, 2);
        }
    }
    let _ = lay_tables(&mut img, 0x8000, &tables);
    img
}

/// The block of the store's page `n`.
pub(crate) fn block_of_page(n: u32) -> u32 {
    (PAGES - BASE) / SECTOR + n
}
