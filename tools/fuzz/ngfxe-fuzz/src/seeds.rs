// SPDX-License-Identifier: MPL-2.0

//! The harnesses' seeds: valid synthetic inputs built by the crates' own encoders and `ngfxe-testkit`'s builders (no
//! firmware byte, no key, no product name among them: where a table's names are wanted, the table supplies them). A
//! multi-entry harness's seed is `[selector] ++ payload` ([`crate::pick`]). The smoke mutates them; `ngfxe-fuzz-seeds`
//! writes them into libFuzzer's corpora.

use ngfxe_cpu_arm::Arm7tdmiBe32;
use ngfxe_cpu_arm::mgba::lst1::{self, Lst1RegionRef, Lst1Writer, ReplayBus};
use ngfxe_cpu_arm::mgba::{Arm7tdmi, TapKind};
use ngfxe_emu_core::TraceRec;
use ngfxe_emu_instruments::trace::{Dr4tWriter, Header};
use ngfxe_emu_proto::{
    Command, KeyId, PcmHeader, ReplayEntry, ReplayHeader, ReplayRecord, SessionOptions, encode_replay_header,
    encode_replay_record,
};
use ngfxe_emu_state::d4sn::{self, HEADER_BYTES, SnapId, SnapInfo};
use ngfxe_emu_state::schema::COLUMNS;
use ngfxe_gsm::{ie, lapdm, llc, rlcmac, sms};
use ngfxe_phonet::fbus;
use ngfxe_testkit::Rng;
use ngfxe_testkit::synth::{
    bb5, care, dct3, deflate, dpc, is_chunk, isc, launcher, mcu, mscf, mszip, pe, pftw, phoenix, pmm, ppm, sevenz,
    symbian, zip,
};

fn with(sel: u8, payload: &[u8]) -> Vec<u8> {
    let mut v = vec![sel];
    v.extend_from_slice(payload);
    v
}

fn texts(sel: u8, list: &[&str]) -> Vec<Vec<u8>> {
    list.iter().map(|t| with(sel, t.as_bytes())).collect()
}

/// A registry buffer of `(name, version, payload)` sections (the D4SN payload's framing).
fn registry(secs: &[(&str, u32, &[u8])]) -> Vec<u8> {
    let mut b = Vec::new();
    b.extend_from_slice(&(secs.len() as u32).to_le_bytes());
    for (name, ver, payload) in secs {
        b.extend_from_slice(&(name.len() as u16).to_le_bytes());
        b.extend_from_slice(name.as_bytes());
        b.extend_from_slice(&ver.to_le_bytes());
        b.extend_from_slice(&(payload.len() as u64).to_le_bytes());
        b.extend_from_slice(payload);
    }
    b
}

fn snapshot(secs: &[(&str, u32, &[u8])]) -> Vec<u8> {
    let info = SnapInfo {
        id: SnapId {
            machine_config: 1,
            firmware: 2,
            options: 3,
            die: 4,
        },
        tick: 116,
        steps: 100,
        payload_len: 0,
    };
    d4sn::write(&info, &registry(secs))
}

/// Snapshots: two and three sections, and a bare registry buffer.
pub fn d4sn() -> Vec<Vec<u8>> {
    let dev = [
        7u8, 0, 0, 0, 0xFF, 0xFF, 2, 0, 3, 0, b'a', b'b', b'c', b'd', b'e', b'f', b'g', b'h',
    ];
    let cpu = 99u64.to_le_bytes();
    // a die of 8 KiB laid erased, its second chunk written; a medium of 3 bytes behind an adapter
    let mut nor = vec![0u8; 335];
    nor[176..184].copy_from_slice(&8192u64.to_le_bytes());
    nor.extend(0u64.to_le_bytes());
    nor.extend(ngfxe_digest::fnv::fnv1a64_of(&[]).to_le_bytes());
    nor.extend(1u32.to_le_bytes());
    nor.extend(4096u32.to_le_bytes());
    nor.extend([0x5A; 4096]);
    let nand = [3u8, 0, 0, 0, 0, 0, 0, 0, 1, 2, 3];
    vec![
        snapshot(&[("dev", 1, &dev), ("cpu", 4, &cpu)]),
        snapshot(&[("tiku.nor", 1, &nor), ("tiku.medium.nand", 1, &nand)]),
        snapshot(&[("ctx", 2, &[1, 2, 3]), ("runner", 1, &[]), ("upp.ctsi", 1, &[0x55; 40])]),
        registry(&[("space", 3, &[0xAA; 64])]),
    ]
}

/// A schema for [`d4sn()`]'s first snapshot (its schema's rows), a NUL, and the snapshot.
pub fn snap_schema() -> Vec<Vec<u8>> {
    let dev_at = HEADER_BYTES as u64 + 4 + 2 + 3 + 4 + 8;
    let cpu_at = dev_at + 18 + 2 + 3 + 4 + 8;
    let mut s = COLUMNS.join("\t");
    s.push('\n');
    for r in [
        format!("dev\t1\t0\t18\t{dev_at}\tsection\t1\t18\t0\tdev\t\t\t0\t"),
        format!("dev\t1\t0\t4\t{dev_at}\tu32\t4\t1\t4\td->count\tsrc/dev.c:10\tdev_state\t0\t"),
        format!(
            "dev\t1\t4\t0\t{}\tskip\t0\t0\t8\td->cb\tsrc/dev.c:11\tdev_state\t0\tWIRING",
            dev_at + 4
        ),
        format!(
            "dev\t1\t4\t6\t{}\ti16s\t2\t3\t6\td->level\tsrc/dev.c:12\tdev_state\t0\t",
            dev_at + 4
        ),
        format!(
            "dev\t1\t10\t8\t{}\tbytes\t1\t8\t8\td->fifo\tsrc/dev.c:13\tdev_state\t0\t",
            dev_at + 10
        ),
        format!("cpu\t4\t0\t8\t{cpu_at}\tsection\t1\t8\t0\tcpu\t\t\t0\t"),
        format!("cpu\t4\t0\t8\t{cpu_at}\tu64\t8\t1\t8\tc->cycles\tsrc/cpu.c:5\tcpu_state\t0\t"),
    ] {
        s.push_str(&r);
        s.push('\n');
    }
    let mut v = s.into_bytes();
    v.push(0);
    v.extend(d4sn().swap_remove(0));
    vec![v]
}

/// DR4T traces: a header and MMIO records, after a four-byte deciding PC.
pub fn dr4t() -> Vec<Vec<u8>> {
    let mut w = Dr4tWriter::new(&Header::new(0x1234, 0x5678));
    for i in 0..12u32 {
        w.record(&TraceRec {
            ts: u64::from(i) * 100,
            pc: 0x0134_C1A0 + i * 4,
            addr: 0x0601_0112 + (i & 3) * 2,
            value: i * 7,
            size: 2,
            is_write: i % 3 == 0,
            tag: (i % 4) as u8,
            ..TraceRec::default()
        });
    }
    let mut v = 0x0134_C1A6u32.to_le_bytes().to_vec();
    v.extend(w.take_bytes());
    vec![v]
}

/// LST1 traces: a RAM region with its bytes, the core's first state, then data records.
pub fn lst1() -> Vec<Vec<u8>> {
    let ram = [0u8; 64];
    let region = [Lst1RegionRef {
        base: 0,
        size: ram.len() as u32,
        kind: lst1::kind::RAM,
        exec_ok: true,
        alias_delta: 0,
        writable: true,
        name: "ram",
        bytes: Some(&ram),
    }];
    let cpu = Arm7tdmi::<Arm7tdmiBe32, ReplayBus>::new();
    let mut w = Lst1Writer::open(&region, &cpu);
    for i in 0..6u32 {
        w.data(TapKind::Read, 4, i * 4, i);
        w.harness_byte(i, i as u8);
    }
    vec![w.drain(), Lst1Writer::open(&[], &cpu).drain()]
}

/// Scenario scripts, as the scenario tests write them.
pub fn scenario() -> Vec<Vec<u8>> {
    [
        "screen idle region=0,2,8,2 still=0,1,8,3 settle=4M timeout=50M expect=0x1,ABCD\nkey lsk hold=3M\nwait \
         5M\nmark x region=0,0,2,2\noff timeout=9G\nend\n",
        "screen boot settle=10M\nkey lsk\nscreen menu settle=10M\nend\n",
        "key 1\nkey 1\nkey 2 hold=3M gap=0\nkey 3\nend\n",
        "screen a\nmark a\nscreen b\nscreen a\nscreen a\n",
    ]
    .iter()
    .map(|s| s.as_bytes().to_vec())
    .collect()
}

/// Protocol messages: a PCM block.
pub fn proto() -> Vec<Vec<u8>> {
    vec![
        PcmHeader {
            channels: 1,
            rate: 8_000,
            first: 0,
        }
        .message(&[0, 100, -100, 32_767]),
    ]
}

/// Replay logs with keys, and a streaming session with a headset jack.
pub fn replay_log() -> Vec<Vec<u8>> {
    let header = ReplayHeader {
        headset_jack: false,
        options: SessionOptions::default(),
        start_media: Vec::new(),
        rtc: None,
        blobs: Vec::new(),
        machine_behaviour: None,
    };
    let Ok(mut log) = encode_replay_header(&header) else {
        return Vec::new();
    };
    for (i, down) in [(1u16, true), (1, false), (5, true), (5, false)] {
        let rec = ReplayRecord {
            epoch: 0,
            step: u64::from(i) * 1_000_000 + u64::from(!down),
            entry: ReplayEntry::Command(Command::Key { key: KeyId(i), down }),
        };
        if let Ok(b) = encode_replay_record(&rec) {
            log.extend(b);
        }
    }
    let mut seeds = vec![log];
    let mut streaming = header;
    streaming.headset_jack = true;
    let cell = &mut streaming.options.net.cell;
    cell.on = true;
    cell.gprs = true;
    cell.internet = ngfxe_emu_proto::options::Internet::Operator;
    cell.stream = true;
    if let Ok(log) = encode_replay_header(&streaming) {
        seeds.push(log);
    }
    seeds
}

/// `--keys` specs after a packed key code.
pub fn keys() -> Vec<Vec<u8>> {
    [
        "60M:SEND,70M:END:1M,80M:CHARGER",
        "1:a,2:b:3,1.5G:CHARGER:0",
        "5M:1,5M:2,5M:3",
    ]
    .iter()
    .map(|s| {
        let mut v = 0x0001_0203u32.to_le_bytes().to_vec();
        v.extend_from_slice(s.as_bytes());
        v
    })
    .collect()
}

/// Option specs, one per selector of [`crate::emu::session_spec`].
pub fn session_spec() -> Vec<Vec<u8>> {
    let mut v = Vec::new();
    v.extend(texts(0, &["0:1180,3:800", "7:1023"]));
    v.extend(texts(1, &["80", "3.7V", "50%"]));
    v.extend(texts(2, &["on", "off", "pin=1234"]));
    v.extend(texts(3, &["1M,2M,5M", "100"]));
    v.extend(texts(
        4,
        &["e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"],
    ));
    v.extend(texts(5, &["127.0.0.1:7000", "[::1]:80", ":6000"]));
    v.extend(texts(0x16, &["0x1F", "017", "-42", "1e3"]));
    v.extend(texts(0x07, &["123abc", "0x10", "2.5e-3", "60M"]));
    v.extend(texts(8, &["60M", "1.5G", "400000000"]));
    v
}

/// Translator profiles (`ngfxe_xlat_c55x::cache::profile_bytes`): none, one entry with checks and hints, three, and
/// two profiles back to back.
pub fn xlat_profile() -> Vec<Vec<u8>> {
    use ngfxe_xlat::field::Field;
    use ngfxe_xlat_c55x::cache::{ProfileEntry, profile_bytes};
    use ngfxe_xlat_c55x::field::C55xFields as _;
    use ngfxe_xlat_c55x::front::Key;
    let entry = |pc: u32, w: u64, checks: Vec<(Field, i64)>, hints: Vec<(Field, i64)>| ProfileEntry {
        pc,
        key: Key::from_words([w, w ^ 0x55, 0, u64::MAX, 7]),
        checks,
        hints,
    };
    let one = vec![entry(
        0x01_D3E9,
        1,
        vec![(Field::BK[0], 5), (Field::BK[1], -6)],
        vec![(Field::AR[2], 0x1234), (Field::SP, 0x0F00)],
    )];
    let three = vec![
        entry(0x100, 2, vec![], vec![]),
        entry(0x200, 3, vec![(Field::SP, i64::MIN)], vec![]),
        entry(0x300, 4, vec![], vec![(Field::BK[2], i64::MAX)]),
    ];
    let mut both = profile_bytes(&one);
    both.extend_from_slice(&profile_bytes(&three));
    vec![profile_bytes(&[]), profile_bytes(&one), profile_bytes(&three), both]
}

/// Command lines, NUL-separated, for both grammars.
pub fn args() -> Vec<Vec<u8>> {
    let lines: [&[&str]; 5] = [
        &["--firmware", "img.fls", "--steps", "100M", "--quiet"],
        &[
            "--flash",
            "die.nor",
            "--steps",
            "60M",
            "--keys",
            "60M:SEND",
            "--fold-at",
            "1M,2M",
        ],
        &[
            "--firmware",
            "a",
            "--ppm",
            "b",
            "--pmm",
            "c",
            "--net",
            "gprs=1",
            "--sms-in",
            "1M:+1:hi",
            "--snapshot-at",
            "5M",
        ],
        &["--help"],
        &[
            "--flash",
            "d",
            "--trace",
            "t.dr4t",
            "--mmio-log",
            "0x06010000-0x06010100",
            "--watch",
            "0x100",
        ],
    ];
    lines.iter().map(|l| l.join("\u{0}").into_bytes()).collect()
}

/// Option values, one per selector of [`crate::host::args_values`].
pub fn args_values() -> Vec<Vec<u8>> {
    let specs: [&[&str]; 15] = [
        &["1000", "2k"],
        &["60M", "1.5G"],
        &["0x01090000", "16"],
        &["0x0001:0x227E", "89:18"],
        &["5M:a.d4sn\u{0}boot:b.d4sn"],
        &["10M:4"],
        &["0x01090000:3"],
        &["gprs=1,mcc=244"],
        &["1M:+358:hello"],
        &["1M:0x7F:00 01 02"],
        &["0xD1:5M"],
        &["C:\\\\:5M"],
        &["0x06010000-0x06010100,0x0C000000-0x0C000010"],
        &["0x00,0x01,0x1F"],
        &["0x01090000,0x0134C194"],
    ];
    let mut v = Vec::new();
    for (sel, list) in specs.iter().enumerate() {
        v.extend(texts(sel as u8, list));
    }
    v
}

/// The key map the apps ship (`ngfxe-app-model`'s `keymaps/keymap.ini`).
pub fn keymap() -> Vec<Vec<u8>> {
    vec![
        ngfxe_app_model::keymap::DEFAULT_TEXT.as_bytes().to_vec(),
        b"[keys]\nKeyA = 2\nNumpad8 = up\nF1 = lsk\n".to_vec(),
        b"[keys]\nNumpad8 =\nF1 = lsk\n[shortcuts.web]\n5 = save\n".to_vec(),
    ]
}

/// The phone folder's files.
pub fn phone_files() -> Vec<Vec<u8>> {
    let mut v = texts(
        0,
        &[
            "# ngfxe: the UEM backup domain -- the RTC and its registers\nseconds=86401\nrtcmar=0x1F\nrtchar=0x00\n\
             rtccalr=0xC0\nsaved_unix=1790000000\n",
            "seconds=0x10\r\nsaved_unix=-5\r\n",
        ],
    );
    v.extend(texts(1, &["build = \"r3\"\nsha256 = \"00\"\n"]));
    v.extend(texts(2, &["phones = [\"a\", \"b\"]\n"]));
    v.extend(texts(3, &["scale = 2\nmute = true\n"]));
    v.extend(texts(4, &["[window]\nscale=2\nkeymap=keys.ini\n"]));
    v
}

/// MCU images: the typical synthetic image (small), one with a banner, and a DCT-3 image with its version block.
pub fn mcu() -> Vec<Vec<u8>> {
    let small = mcu::McuSpec {
        len: 0x4000,
        entry: mcu::BASE + 0x1000,
        ..mcu::McuSpec::typical(3)
    };
    let banner = mcu::McuSpec {
        banner: Some((0x2000, "V 03.10\n21-09-03\nXX-99\n(c) Nokia".to_owned())),
        ..small.clone()
    };
    let block = dct3::version_block("5.60", "10-06-02", "ZZZ-1");
    vec![
        mcu::image(&small),
        mcu::image(&banner),
        dct3::mcu_image(0x2000, &block, 0x1FC, 5),
    ]
}

/// A landmark set that resolves (two signatures), a NUL, and an image holding both patterns.
pub fn signatures() -> Vec<Vec<u8>> {
    let set = "schema = \"ngfxe.signatures/1\"\nflash_base = 0x01000000\n[[sig]]\nname = \"twohalf\"\nkind = \
               \"code\"\n  [[sig.variant]]\n  isa = \"thumb\"\n  donor = \"synthetic\"\n  donor_va = 0x01000000\n  \
               addend = 0\n  pattern = \"B5 70 1C 00 1C 11 F0 00 F8 00 20 0D\"\n  mask    = \"FF FF FF 00 FF FF F8 \
               00 F8 00 FF FF\"\n[[sig]]\nname = \"lit\"\nkind = \"literal\"\n  [[sig.variant]]\n  isa = \"arm\"\n  \
               donor = \"synthetic\"\n  donor_va = 0x01000000\n  addend = 0\n  lit_off = 0x08\n  pattern = \"E1 A0 02 \
               A2 E1 A0 12 A3 00 00 00 00\"\n  mask    = \"FF FF FF FF FF FF FF FF 00 00 00 00\"\n";
    let mut img = vec![0u8; 0x400];
    img[0x100..0x10C].copy_from_slice(&[0xB5, 0x70, 0x1C, 0x00, 0x1C, 0x11, 0xF0, 0x00, 0xF8, 0x00, 0x20, 0x0D]);
    img[0x200..0x20C].copy_from_slice(&[0xE1, 0xA0, 0x02, 0xA2, 0xE1, 0xA0, 0x12, 0xA3, 0x01, 0x09, 0x00, 0x00]);
    let mut v = set.as_bytes().to_vec();
    v.push(0);
    v.extend(img);
    vec![v, set.as_bytes().to_vec()]
}

/// Compressed streams, one per selector of [`crate::fw::codec`], each after its two-byte size.
pub fn codec() -> Vec<Vec<u8>> {
    let text = b"the quick brown fox jumps over the lazy dog; the quick brown fox jumps again".repeat(8);
    let n = (text.len() as u16).to_le_bytes();
    let seed = |sel: u8, body: &[u8]| {
        let mut v = vec![sel];
        v.extend_from_slice(&n);
        v.extend_from_slice(body);
        v
    };
    let mut out = vec![
        seed(0, &deflate::raw_fixed(&[], &text)),
        seed(2, &is_chunk::stream(&text, is_chunk::ChunkCoding::Fixed)),
        seed(2, &is_chunk::stream(&text, is_chunk::ChunkCoding::Miniz(6))),
    ];
    let mut blocks = Vec::new();
    for b in mszip::blocks(&text, 256, mszip::BlockCoding::Alternate) {
        blocks.extend_from_slice(&(b.data.len() as u16).to_le_bytes());
        blocks.extend_from_slice(&b.data);
    }
    let mut ms = vec![1u8];
    ms.extend_from_slice(&256u16.to_le_bytes());
    ms.extend(blocks);
    out.push(ms);
    let d = dpc::build(
        &[dpc::Member {
            name: "a.txt".to_owned(),
            data: text.clone(),
        }],
        1 << 16,
    );
    let mut lz = vec![3u8];
    lz.extend_from_slice(&(d.total as u16).to_le_bytes());
    let mut props = vec![d.props];
    props.extend_from_slice(&d.dict_size.to_le_bytes());
    lz.extend(props);
    lz.extend_from_slice(&d.bytes[d.stream_offset..]);
    out.push(lz);
    out.push(seed(4, &text));
    out
}

/// DCT4Crypt inputs, one per selector of [`crate::fw::crypt`].
pub fn crypt() -> Vec<Vec<u8>> {
    let head = mcu::image(&mcu::McuSpec {
        len: 0x1000,
        entry: mcu::BASE + 0x800,
        ..mcu::McuSpec::typical(1)
    });
    vec![
        with(0, b"DCT4\0DCT4 ALGORITHM"),
        with(1, &head),
        with(
            2,
            &[0, 0, 0, 1, 0, 0, 0x10, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 1, 0, 0, 0, 1],
        ),
    ]
}

/// The knowledge base's own names (a few designators and products from its tables) and the platform tokens.
pub fn kb() -> Vec<Vec<u8>> {
    let mut v: Vec<Vec<u8>> = ngfxe_fw_kb::products::PRODUCTS
        .iter()
        .step_by(37)
        .map(|p| p.designator.as_bytes().to_vec())
        .collect();
    v.push(b"DCT4\0DCT4 ALGORITHM".to_vec());
    v.push(b"a.fls".to_vec());
    v
}

/// VFS paths, from the grammar's own tests.
pub fn vfs_path() -> Vec<Vec<u8>> {
    [
        "C:/pkgs/a!!b.exe!/@overlay!/Disk1/@is/x%2Fy;2![archive.7z]/z",
        "f.zip!/",
        "f.zip!/a/b",
        "sub/dir/file.bin",
    ]
    .iter()
    .map(|s| s.as_bytes().to_vec())
    .collect()
}

fn small_set(seed: u64) -> isc::IsSet {
    let mut r = Rng::seeded(seed);
    let files = vec![
        isc::IsFile::new("a.ini", 0, r.text(300), true),
        isc::IsFile::new("b.bin", 1, r.bytes(900), false),
        isc::IsFile::alias("d.ini", 0, 0),
    ];
    isc::build(&isc::IsSetSpec::new(&["", "sub"], files))
}

/// Installers: both InstallShield launcher families, a lone cabinet, a PackageForTheWeb launcher, the DCT-3 families.
pub fn installer() -> Vec<Vec<u8>> {
    let set = small_set(1);
    let cab = mscf::build(&mscf::CabinetSpec::mszip(vec![mscf::CabFile {
        name: "a.txt".to_owned(),
        data: b"hello, cabinet".repeat(20),
    }]));
    let entries = [zip::Entry {
        name: "a.txt".to_owned(),
        data: b"zip member".to_vec(),
        method: zip::Method::Stored,
    }];
    vec![
        launcher::installer_a(&set).bytes,
        launcher::installer_b(&set).bytes,
        cab.bytes.clone(),
        pe::build(&pe::PeSpec::launcher(pftw::overlay(&cab.bytes))).bytes,
        set.header.clone(),
        dct3::ne(0x400, 2),
        dct3::winzip_overlay_pe(&entries, "C:\\NOKIA"),
        dct3::wise_pe(&[b"one".to_vec(), b"two".to_vec()]),
    ]
}

/// Archives: zip, 7z (copy and LZMA), gzip, NFP, the IA metadata database.
pub fn archive() -> Vec<Vec<u8>> {
    let entries = [
        zip::Entry {
            name: "a.txt".to_owned(),
            data: b"stored member".to_vec(),
            method: zip::Method::Stored,
        },
        zip::Entry {
            name: "d/b.bin".to_owned(),
            data: b"deflated member ".repeat(16),
            method: zip::Method::Deflate,
        },
    ];
    let members = [sevenz::Member::file("a.txt", b"seven"), sevenz::Member::dir("d")];
    let nfp_members = [dct3::NfpMember {
        name: "a.fls".to_owned(),
        data: b"flash".to_vec(),
        encrypted: true,
        own_password: None,
    }];
    let rows = [dct3::IaRow {
        key: "item/a.zip".to_owned(),
        size: 10,
        md5: [1; 16],
        secret: "synthetic".to_owned(),
    }];
    vec![
        zip::build(&entries, &[]),
        sevenz::build(&members, sevenz::Coding::Copy, false),
        sevenz::build(&members, sevenz::Coding::Lzma, true),
        dct3::gzip_member(b"gzipped text", Some("a.txt"), 3),
        dct3::nfp(&nfp_members, b"pw", dct3::NfpClass::A, 1),
        dct3::ia_sqlite(&rows),
        rar_seed(false),
        rar_seed(true),
    ]
}

/// A RAR archive: a stored member, a literal-only stream, a solid one after it and a directory — RAR 4's or RAR 5's.
fn rar_seed(five: bool) -> Vec<u8> {
    use ngfxe_testkit::synth::rar::{Archive, Lay, Member, rar4, rar5};
    let mut m = vec![
        Member::file("a.txt", b"stored member", Lay::Stored),
        Member::file("d/b.bin", &b"literal member ".repeat(8), Lay::Literal),
        Member::file("d/c.bin", b"solid after it", Lay::Literal),
        Member::dir("d"),
    ];
    m[2].solid = true;
    if five {
        rar5(&m, Archive::default())
    } else {
        rar4(&m, Archive::default())
    }
}

/// Data Package files: a `.dpc`, the Care manifests, INIs.
pub fn dp() -> Vec<Vec<u8>> {
    let id = care::Identity {
        type_designator: "ZZZ-1",
        product_code: "0000000",
        group: "EURO",
        sw: "01.00",
    };
    let files = [care::File {
        name: "a.fls",
        file_type: "MCU",
        subtype: "",
        crc: Some(0x1234_5678),
    }];
    vec![
        dpc::build(
            &[
                dpc::Member {
                    name: "a.ini".to_owned(),
                    data: b"[x]\ny=1\n".to_vec(),
                },
                dpc::Member {
                    name: "b.fls".to_owned(),
                    data: vec![7; 300],
                },
            ],
            1 << 16,
        )
        .bytes,
        care::vpl(&id, &files),
        care::signatures(&["a.fls"], 64),
        care::product_config("ZZZ-1", &[("flash", "a.fls")]),
        care::variant_config(&id, &["a.fls"]),
        b"[Product]\r\nType=ZZZ-1\r\nCode=0000000\r\n[Files]\r\nMCU=a.fls\r\n".to_vec(),
    ]
}

/// Phoenix containers: an MCU file with its records, a loader, a BB5 `B2`, FIASCO.
pub fn phoenix() -> Vec<Vec<u8>> {
    let mut img = vec![0u8; 0x400];
    img[0x100..0x104].copy_from_slice(&[0xEA, 0x00, 0x00, 0x10]);
    let records = phoenix::records_from_image(0x0100_0000, &img, 0x100, &[]);
    let tokens = phoenix::typical_mcu_tokens(&[(0x0100_0000, 0x0100_03FF)]);
    vec![
        phoenix::container(0x14, &tokens, &records),
        phoenix::loader(0xA0, &[phoenix::Token::asciiz(0xC2, "DCT4")], b"loader body"),
        bb5::b2(&[bb5::f7(1)], &bb5::block(0x10, 1, 0x0100_0000, b"payload")),
        dct3::fiasco(&img, 0x0020_0000, 0x100),
    ]
}

/// PPM and UCP windows.
pub fn ppm() -> Vec<Vec<u8>> {
    let sub = ppm::SubSpec {
        id: 1,
        name: *b"TEXT",
        flags: [0; 4],
        body: b"a string\0".to_vec(),
    };
    vec![
        ppm::window(&ppm::WindowSpec::ppm(vec![ppm::ChunkSpec::new(
            b"TEXT",
            b"synthid",
            vec![sub],
        )])),
        ppm::window(&ppm::WindowSpec::ucp(&[
            ppm::FmanEntry::folder("\\", "Images"),
            ppm::FmanEntry::file("\\Images", "a.bin", 3, b"data"),
        ])),
    ]
}

/// `.pm` text, and a PMM store with a FileManager object (selector bit 0 runs the scan).
pub fn pm() -> Vec<Vec<u8>> {
    let text = pmm::pm_text(
        &[
            (4, vec![(0, vec![1, 2, 3]), (1, vec![0xAA; 40])]),
            (7, vec![(2, vec![])]),
        ],
        Some(40),
    );
    let pages = [pmm::PageSpec::active(
        0x01FF_C000,
        0x2000,
        vec![pmm::RecSpec::live(3, 0, &pmm::object("a.txt", 1, 0, 4, 1, &[]))],
    )];
    let (flash, _) = pmm::store(0x01FF_C000, 0x4000, &pages);
    vec![with(0, &text), with(1, &flash), one_page_named_often()]
}

/// Symbian images: EKA1 and EKA2 ROMs and a ROFS; and two databases.
pub fn symbian() -> Vec<Vec<u8>> {
    let files: [(&str, &[u8]); 2] = [("sys/bin/a.exe", b"exe"), ("resource/b.rsc", b"rsc")];
    vec![
        symbian::rom(true, 0x8000_0000, &files),
        symbian::rom(false, 0x5000_0000, &files),
        symbian::rofs(0, &files, &[]),
        few_contacts(),
        few_calls(),
        ngfxe_testkit::synth::series60::notes(&["The key", &"A long note. ".repeat(30)]),
    ]
}

/// A Series 60 phone's calendar: a meeting that comes again, a memo and a to-do.
fn a_calendar() -> Vec<u8> {
    use ngfxe_testkit::synth::series60::{Again, Is, NEW_YEAR, Planned, calendar};
    let weekly = Again {
        by: 2,
        days: [NEW_YEAR, NEW_YEAR + 60],
        every: 1,
        ever: false,
        on: 8,
        without: &[NEW_YEAR + 7],
    };
    let rowing = Planned {
        again: Some(weekly),
        alarm: Some(15),
        place: "The pier",
        ..Planned::new(Is::Meeting([NEW_YEAR, 480, NEW_YEAR, 540]), "Rowing")
    };
    let memo = Planned::new(Is::Memo([NEW_YEAR, NEW_YEAR + 2]), "Away");
    let todo = Planned::new(Is::Todo(NEW_YEAR + 4, 1, None), "Bread");
    calendar(&[&[rowing], &[memo, todo]])
}

/// Three calls as a Series 60 phone keeps them.
fn few_calls() -> Vec<u8> {
    let calls = [(1, "5550123", "Ada", 0), (3, "", "", 60), (2, "5550177", "", 90)];
    ngfxe_testkit::synth::series60::calls(&calls)
}

/// A text to two people as a Series 60 phone keeps it: its file, and the index of its messages.
pub(crate) fn a_text() -> Vec<(String, Vec<u8>)> {
    use ngfxe_testkit::synth::series60::{Mail, SENT, With, mail};
    let text = Mail {
        folder: SENT,
        with: With::To(&["5550123", "5550177"]),
        words: Some("See you at eight"),
        seconds: 0,
        unread: false,
    };
    mail(&[text], 2)
}

/// A multimedia message with a text, as a Series 60 phone keeps it: its file, its part's, the part, and the index.
pub(crate) fn a_multimedia_message() -> Vec<(String, Vec<u8>)> {
    use ngfxe_testkit::synth::series60::{INBOX, Multimedia, mailbox};
    let message = Multimedia {
        folder: INBOX,
        from: "5550123",
        to: &["5550177"],
        cc: &[],
        subject: "At the lake",
        sent: 1_102_500_000,
        seconds: 0,
        parts: &[("a.txt", "text/plain", "words", 106, b"Come and see")],
    };
    mailbox(&[], 2, &[message])
}

/// Two contacts as a Series 60 phone keeps them.
fn few_contacts() -> Vec<u8> {
    ngfxe_testkit::synth::series60::contacts(&[
        &[("First name", "Ada"), ("Company", "Acme"), ("Mobile", "5550123")],
        &[
            ("Last name", "\u{417}\u{43E}\u{44F}"),
            ("E-mail", "zoya@example.com"),
            ("Note", "Likes roses"),
        ],
    ])
}

/// FBUS frames, as the phone sends them.
pub fn fbus() -> Vec<Vec<u8>> {
    let mut stream = Vec::new();
    for (i, block) in [&b"\x00\x01\x00\x03\x01\x40"[..], &b"\x00\x01\x00\x07\x01\x41"[..]]
        .iter()
        .enumerate()
    {
        let mut f = [0u8; fbus::MAX_FRAME];
        let n = fbus::encode_frame(&mut f, 0x1E, 0x0C, 0x00, 0xD1 + i as u8, block) as usize;
        stream.extend_from_slice(&f[..n]);
    }
    vec![with(4, &stream), with(5, &stream)]
}

/// A phone's answers, one after another as [`crate::personal::personal`] takes them: a contact, a call, a text message and
/// a template, a meeting, a to-do and a note, the folders and a status; a SIM card's contact and message; and a contact in
/// the phone's memory.
pub fn personal() -> Vec<Vec<u8>> {
    use ngfxe_testkit::synth::sim;
    let words = |t: &str| -> Vec<u8> { t.encode_utf16().flat_map(u16::to_be_bytes).collect() };
    let block = |kind: u8, data: &[u8]| {
        let mut b = vec![kind, 0, 0, 0, 1];
        b.extend_from_slice(data);
        b.resize(b.len().next_multiple_of(4), 0);
        b[3] = b.len() as u8;
        b
    };
    let text = |kind: u8, t: &str| block(kind, &[&[t.len() as u8 * 2][..], &words(t)].concat());
    let number = |n: &str| block(0x0B, &[&[3, 0, 0, 0, n.len() as u8 * 2][..], &words(n)].concat());
    let entry = |blocks: &[Vec<u8>]| {
        let mut p = vec![1, 0x57, 0, 8, 0, 1, 1];
        p.resize(21, 0);
        p.push(blocks.len() as u8);
        p.extend(blocks.iter().flatten());
        p
    };
    let contact = entry(&[
        text(0x07, "Ada"),
        number("+15550123"),
        text(0x0A, "=1"),
        block(0x1E, &[1]),
    ]);
    let call = entry(&[number("5550199"), block(0x13, &[0, 7, 0xEA, 12, 7, 10, 32, 43])]);
    let mut message = vec![1, 0x63, 0, 3, 0, 3, 1, 2, 0, 1, 0, 0, 0, 1, 0, 0x40, 4, 0, 0];
    message.extend([0x62, 0x21, 0x70, 0x01, 0x23, 0, 0, 0, 0, 2]);
    message.extend([0x82, 0x0C, 1, 6, 8, 0x91, 0x51, 0x55, 0x10, 0, 0, 0]);
    message.extend([0x80, 0x0C, 5, 5, 0xC8, 0x32, 0x9B, 0xFD, 0x06, 0, 0, 0]);
    let dated = |kind: u8, t: &str| {
        let mut p = vec![0u8; 54];
        p[5] = kind;
        p[13] = kind + 1;
        p[14..18].copy_from_slice(&[0, 0, 0, 15]);
        p[27] = 1;
        p[28..34].copy_from_slice(&[7, 0xEA, 12, 8, 10, 0]);
        p[34..40].copy_from_slice(&[7, 0xEA, 12, 8, 11, 0]);
        p[51] = t.len() as u8;
        p.extend(words(t));
        p
    };
    let mut folders = vec![1, 0x63, 0, 0x13, 0, 1, 1, 14, 2, 5];
    folders.extend(words("Inbox"));
    let answers = [
        (0u8, contact),
        (1, call),
        (6, folders),
        (2, message),
        (4, dated(0, "Meeting")),
        (4, dated(1, "Stamps")),
        (4, dated(2, "A note")),
        (
            7,
            vec![
                1, 0x5C, 0, 4, 0, 5, 0, 0, 0, 2, 0, 0, 0, 1, 0x10, 0, 0, 0x0C, 1, 0xF4, 0, 2,
            ],
        ),
    ];
    let one = |(what, a): &(u8, Vec<u8>)| [&[*what, a.len() as u8][..], a].concat();
    let on_sim = [sim::contact("Ada", "5550123"), sim::came("5550199", "See you", true)]
        .map(|r| one(&(7, [&[r.len() as u8][..], &r].concat())))
        .concat();
    let mut in_memory = vec![0xF4, 13, 0, 0xFF, 0, 33, 0, 0x49, 3, 0x12, 0x30];
    in_memory.resize(8 + 16, 0);
    in_memory.extend_from_slice(b"\x01Ann\xFF");
    in_memory.resize(8 + 33, 0);
    vec![
        answers.iter().flat_map(one).collect(),
        one(&answers[0]),
        one(&answers[3]),
        on_sim,
        one(&(7, in_memory)),
    ]
}

/// GSM encodings, one per selector of [`crate::net::gsm`].
pub fn gsm() -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    let mut o = [0u8; 16];
    let n = ie::mi_imsi(b"244051234567890", &mut o) as usize;
    out.push(with(0, &o[..n]));
    let mut o = [0u8; 16];
    let n = ie::bcd_encode(b"35840123", &mut o) as usize;
    out.push(with(1, &o[..n]));
    let mut o = [0u8; 64];
    let (n, septets) = ie::gsm7_pack(b"hello, world", &mut o);
    out.push(with(septets as u8 | 0x80, &o[..n as usize]));
    let mut o = [0u8; 16];
    let n = sms::tp_addr(b"35840123", &mut o) as usize;
    out.push(with(3, &o[..n]));
    // an SMS-SUBMIT: MTI 1, MR, the TP address, PID, DCS, the length and the packed text
    let mut s = vec![0x01, 0x05];
    s.extend_from_slice(&o[..n]);
    s.extend_from_slice(&[0x00, 0x00, 12]);
    let mut t = [0u8; 16];
    let (tn, _) = ie::gsm7_pack(b"hello, world", &mut t);
    s.extend_from_slice(&t[..tn as usize]);
    out.push(with(4, &s));
    let mut o = [0u8; 64];
    let n = llc::ui(&mut o, 1, 3, b"llc info") as usize;
    out.push(with(5, &o[..n]));
    let mut block = [0u8; rlcmac::BLOCK_BYTES];
    let _ = rlcmac::dl_data(&mut block, 1, false, 0, 2, false, 5, b"rlc data", 8);
    out.push(with(6, &block));
    let mut f = [0u8; 23];
    lapdm::ui(0, b"\x05\x08\x70", &mut f);
    out.push(with(7, &f));
    out.push(with(8, &[0b1010_1010, 0b0101_0101, 0xFF, 0x00, 0x2B]));
    out
}

/// A Java app's JAR with an icon.
fn app() -> Vec<u8> {
    let png = b"\x89PNG\r\n\x1A\n\0\0\0\x0DIHDR\0\0\0\x10\0\0\0\x10\x08\x02\0\0\0";
    ngfxe_zip::write(
        &[
            (
                "META-INF/MANIFEST.MF",
                b"MIDlet-Name: G\nMIDlet-Version: 1.0\nMIDlet-1: G, /i.png, B\n",
            ),
            ("i.png", png),
        ],
        ngfxe_zip::Options {
            method: ngfxe_zip::Method::Stored,
            utf8: false,
        },
        ngfxe_zip::DosTime::EARLIEST,
    )
    .expect("a seed's JAR is far below the format's limits")
}

/// The phones' files (`ngfxe_media`): one of each kind with a structure [`crate::media::media`] walks, a Java app's JAR after
/// its descriptor, and names a stranger might send.
pub fn media() -> Vec<Vec<u8>> {
    let zip = ngfxe_zip::write(
        &[("theme_descriptor.xml", b"<theme/>"), ("a.gif", b"GIF89a")],
        ngfxe_zip::Options {
            method: ngfxe_zip::Method::Stored,
            utf8: false,
        },
        ngfxe_zip::DosTime::EARLIEST,
    )
    .expect("a seed's theme is far below the format's limits");
    let files: [(&str, &[u8]); 9] = [
        ("a.jpg", b"\xFF\xD8\xFF\xE0\0\x04JF\xFF\xDA\0\x02\x01\xFF\0\xFF\xD9"),
        (
            "a.gif",
            b"GIF89a\x01\0\x01\0\0\0\0\x2C\0\0\0\0\x01\0\x01\0\0\x02\x02\x44\x01\0\x3B",
        ),
        ("a.png", b"\x89PNG\r\n\x1A\n\0\0\0\x02IHDR\0\0crc4\0\0\0\0IENDcrc4"),
        ("a.3gp", b"\0\0\0\x0Cftyp3gp5\0\0\0\x08moov"),
        ("a.amr", b"#!AMR\n\x3C\0\0\0"),
        ("a.nth", &zip),
        ("a.mid", crate::content::MIDI),
        ("a.html", b"<?xml version=\"1.0\"?><!DOCTYPE html><html>"),
        ("a.txt", b"\xFE\xFF\0H\0i"),
    ];
    let mut out: Vec<Vec<u8>> = files
        .iter()
        .map(|(name, bytes)| [&[0][..], name.as_bytes(), &[0], bytes].concat())
        .collect();
    out.push(
        [
            b"\0MIDlet-Vendor: V\nMIDlet-Icon: i.png\nMIDlet-Jar-URL: g.jar\n\0".as_slice(),
            &app(),
        ]
        .concat(),
    );
    for (sel, name) in [
        (1u8, "Image001.jpg"),
        (1, "COM\u{B9}.jpg"),
        (1, "con .jpg"),
        (1, "a\u{202E}gpj.exe"),
        (3, "Gallery/../C:/e\u{301}.GIF"),
        (29, "game.jar"),
        (57, "setup.exe"),
    ] {
        out.push([&[sel][..], name.as_bytes()].concat());
    }
    out
}

/// An e-mail with a text and a picture, its words beyond ASCII.
pub(crate) fn a_mail() -> ngfxe_media::mail::Mail {
    let part = |media: &str, name: &str, data: &[u8]| ngfxe_media::mms::Part {
        content_type: String::from(media),
        name: String::from(name),
        content_id: String::new(),
        data: data.to_vec(),
    };
    ngfxe_media::mail::Mail {
        from: String::from("Ann <ann@example.com>"),
        to: vec![String::from("phone@operator")],
        cc: Vec::new(),
        subject: String::from("Gr\u{FC}\u{DF}e"),
        parts: vec![
            part("text/plain; charset=utf-8", "", "h\u{E9}llo\r\n".as_bytes()),
            part("image/gif", "a.gif", b"GIF89a"),
        ],
    }
}

/// E-mails: one as the crate writes it, one of a single text in Latin-1, and one whose part holds others.
pub fn mail() -> Vec<Vec<u8>> {
    let latin = b"From: a@b.org\r\nSubject: =?iso-8859-1?Q?Gr=FC=DFe?=\r\nContent-Type: text/plain;\r\n \
        charset=iso-8859-1\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\nh=E9llo =\r\nthere\r\n";
    let nested = b"From: \"B, C\" <b@c.org>\r\nTo: phone@operator, d@e.org\r\nMIME-Version: 1.0\r\nContent-Type: \
        multipart/mixed; boundary=x\r\n\r\n--x\r\nContent-Type: multipart/alternative; boundary=\"y\"\r\n\r\n--y\r\n\
        \r\nplain\r\n--y\r\nContent-Type: text/html\r\n\r\n<p>plain\r\n--y--\r\n--x\r\nContent-Type: image/gif; \
        name=a.gif\r\nContent-Transfer-Encoding: base64\r\n\r\nR0lGODlh\r\n--x--\r\n";
    let heads = b"From: \"\\\"B, C\\\"\" (note) <\"b c\"@d.org>\r\nTo: Team: <e@[IPv6:1::2]>, f@;,\r\n \
        =?utf-8?Q?=3D?a?Q?g?=\r\n =?a?B?Zw==?= <g@h>\r\nCc: lone\r\nContent-Type: text/plain; name=\"\\\"i\\\".txt\"\r\n\
        Content-Disposition: attachment;\r\n filename*=utf-8''%C3%A9.txt\r\n\r\n\xC3\x83\xC2\xA1\r\n";
    vec![
        ngfxe_media::mail::write(&a_mail(), "1@operator", 1_790_000_000),
        latin.to_vec(),
        nested.to_vec(),
        heads.to_vec(),
    ]
}

/// Multimedia messages: one as a phone sends it, one as the network does, and one whose body holds another body.
pub fn mms() -> Vec<Vec<u8>> {
    use ngfxe_media::mms::{Envelope, Part, retrieve_conf, send_req};
    let part = |media: &str, name: &str, data: &[u8]| Part {
        content_type: String::from(media),
        name: String::from(name),
        content_id: String::from("p1"),
        data: data.to_vec(),
    };
    let to = [String::from("+15550100")];
    let parts = [
        part("application/smil; charset=utf-8", "mms.smil", b"<smil/>"),
        part("image/gif", "a.gif", b"GIF89a"),
        part("text/plain; charset=utf-8", "a.txt", "h\u{E9}llo".as_bytes()),
    ];
    let envelope = Envelope {
        tid: "t1",
        message_id: "1@mms.operator",
        date: 1_790_000_000,
        from: "+15550101",
        to: &to,
        subject: "Gr\u{FC}\u{DF}e",
    };
    let sent = send_req("T1", &to, "Hi", &parts);
    // a multipart of one part: its count, its headers' and its data's lengths, text/plain, "abc"
    let nested = [part(
        "application/vnd.wap.multipart.mixed",
        "m",
        &[1, 1, 3, 0x83, b'a', b'b', b'c'],
    )];
    vec![
        retrieve_conf(&envelope, &parts),
        retrieve_conf(&envelope, &nested),
        sent,
    ]
}

/// A small FAT volume of 16-bit tables' shape: 90 sectors of a volume of 5,248, which end in its first files.
fn small_volume() -> Vec<u8> {
    use ngfxe_testkit::synth::fat::{FatFile, FatSpec, volume};
    let mut v = volume(&FatSpec::phone(vec![
        FatFile::new("predefgallery/predefphotos/Image001.jpg", &[0x5A; 700]),
        FatFile::new("A long name of two parts.txt", b"hello"),
        FatFile {
            deleted: true,
            ..FatFile::new("gone", b"gone")
        },
    ]));
    v.truncate(90 * 512);
    v
}

/// A FAT volume of each width.
pub fn fat() -> Vec<Vec<u8>> {
    use ngfxe_testkit::synth::fat::{FatFile, FatSpec, volume};
    let narrow = volume(&FatSpec {
        sectors: 120,
        per_cluster: 1,
        files: vec![
            FatFile::new("a/b/c.txt", &[1; 600]),
            FatFile::new("long name here.bin", &[2; 1500]),
        ],
        scattered: true,
    });
    vec![small_volume(), narrow, folders_of_one_chain()]
}

/// A crafted volume cut short after its first clusters: 8,000 folders that all name one chain of 17,000 clusters, under
/// 300 KB.
pub fn folders_of_one_chain() -> Vec<u8> {
    let mut v = ngfxe_testkit::synth::fat::crowd(8000, 17_000, true, false, false);
    v.truncate(v.len() - 16_990 * ngfxe_testkit::synth::fat::SECTOR);
    v
}

/// A crafted flash image whose page table names one page 500 times, behind the selector that reads it as one.
pub fn one_page_named_often() -> Vec<u8> {
    with(2, &pmm::crowd())
}

/// A sector store with live, dead and double copies, and a NAND of three units, one of them twice.
pub fn cnt() -> Vec<Vec<u8>> {
    use ngfxe_testkit::synth::cnt::{DEAD, SlotSpec, block};
    use ngfxe_testkit::synth::nand::{GIVEN_UP, LIVE, PageSpec, unit};
    let page = |sector: u32, b: u8| PageSpec::live(sector, &[b; 512]);
    let given_up = PageSpec {
        state: GIVEN_UP,
        ..page(3, 4)
    };
    let nand = [
        unit(0, 1, LIVE, &[page(0, 1), page(3, 2), page(0, 3), given_up]),
        unit(1, 4, LIVE, &[page(1, 5)]),
        unit(1, 5, LIVE, &[page(1, 5), page(4, 6)]),
        unit(2, 1, LIVE, &[page(2, 7)]),
    ];
    let mut slots: Vec<SlotSpec> = (0..8).map(|n| SlotSpec::live(n % 6, &[n as u8; 512])).collect();
    slots[3].status = DEAD;
    let mut b = block(0xFFC0, 1, &slots);
    b.truncate(8 + 8 * 520);
    vec![b, nand.concat()]
}

/// A drive of three blocks with a folder, two files and the list of their records: what [`crate::media::lffs`] edits.
pub fn small_drive() -> Vec<u8> {
    let mut d = ngfxe_testkit::synth::lffs::Drive::new(3);
    d.file_at("Nokia/Images/a.jpg", &[1; 700]);
    d.file_at("Nokia/Sounds/b.amr", &[2; 90]);
    d.list();
    d.bytes
}

/// A small drive as its bytes, and edits of one: none, a file's size, an entry's state, a folder's item.
pub fn lffs() -> Vec<Vec<u8>> {
    let mut whole = vec![0];
    whole.extend(small_drive());
    vec![
        whole,
        vec![1],
        vec![1, 0x90, 0, 0, 1, 0x68, 0, 0, 0x7F],
        vec![1, 0xF0, 0xFF, 0, 3, 0x10, 0xFC, 0, 9],
    ]
}

/// The unit of a floor that holds its table, on [`small_chip`].
pub const TABLE_AT: u32 = 5;
/// The first unit of its drive, which goes on on the second floor.
const DRIVE_AT: u32 = 12;

/// Programs `data` and `beside` after it into cell `n` of unit `unit`.
pub fn cell(disk: &mut ngfxe_card::disk::Disk, unit: u32, n: usize, data: &[u8], beside: &[u8]) {
    use ngfxe_card::volumes::SECTOR;
    let block = disk.block_mut(2 * unit + (n & 1) as u32).expect("a block of the chip");
    let at = n / 2 * (SECTOR + 16);
    block[at..at + data.len()].copy_from_slice(data);
    block[at + SECTOR..][..beside.len()].copy_from_slice(beside);
}

/// A DiskOnChip of two floors whose first volume, over both, is a small FAT drive, one of its sectors written twice:
/// what [`crate::media::volumes`] edits.
pub fn small_chip() -> ngfxe_card::disk::Disk {
    use ngfxe_card::disk::{BLOCKS_MAX, Disk};
    use ngfxe_card::volumes::{IN_USE, ROWS, SECTOR, SECTORS, TABLE, UNITS};
    let mut disk = Disk::erased(BLOCKS_MAX).expect("a chip of two floors");
    // each volume's units, first and last; none where it goes on from or on the other floor
    let floors = [
        (0, vec![[1012, DRIVE_AT, 0]]),
        (UNITS, vec![[339, 0, 1362], [682, 1366, 2047]]),
    ];
    for (floor, rows) in floors {
        let mut table = [0; SECTOR];
        table[..TABLE.len()].copy_from_slice(TABLE);
        for (row, words) in ROWS.iter().zip(rows) {
            for (at, w) in [0, 0x14, 0x18].iter().zip(words) {
                table[row + at..][..4].copy_from_slice(&u32::to_le_bytes(w));
            }
        }
        cell(&mut disk, floor + TABLE_AT, 0, &table, &[]);
    }
    for (s, sector) in small_volume().chunks(SECTOR).enumerate() {
        let beside = [s as u8, IN_USE, 0, 0, 0xFF, 0xFF];
        cell(&mut disk, DRIVE_AT, s, sector, &beside[..if s == 0 { 6 } else { 2 }]);
    }
    cell(&mut disk, DRIVE_AT, SECTORS - 1, &[0x5A; SECTOR], &[89, IN_USE]);
    disk
}

/// The small chip as its file, and edits of it: none, a unit of the drive on the second floor, its first unit gone on
/// from there, a table's last unit.
pub fn volumes() -> Vec<Vec<u8>> {
    let on = [0x10, 4, 0, 3, 1, 0, 0xFF, 0xFF];
    let anew = [0x11, 4, 0, 0, 0, 0, 0, 0];
    let last = [1, 0, 0x80, 6, 0x20, 4, 0, 0];
    vec![
        with(0, &small_chip().to_file()),
        vec![1],
        with(1, &on),
        with(1, &[on, anew].concat()),
        with(1, &[on, last].concat()),
    ]
}

/// The pictures [`crate::media::frames`] decodes: the gateway's own GIF and WBMP, and the GIF grown to an animation that
/// runs three times, each frame with another disposal.
pub fn frames() -> Vec<Vec<u8>> {
    use ngfxe_transcode::image::{gif, quantize, wbmp};
    let img = gateway_picture();
    let (idx, palette, transparent) = quantize(&img, 16);
    let (w, h) = (img.w as u16, img.h as u16);
    let still = gif::encode(w, h, &idx, &palette, transparent);
    // the blocks after the screen's head and its table of 16 colours
    let (head, blocks) = still.split_at(13 + 48);
    let one = &blocks[..blocks.len() - 1];
    let mut moving = [head, b"\x21\xFF\x0BNETSCAPE2.0\x03\x01\x02\x00\x00"].concat();
    for disposal in [1u8, 2, 3, 0] {
        moving.extend_from_slice(&[0x21, 0xF9, 4, disposal << 2, 8, 0, 0, 0]);
        moving.extend_from_slice(one);
    }
    moving.push(0x3B);
    vec![
        [&[0][..], &still].concat(),
        [&[0][..], &moving].concat(),
        [&[1][..], &wbmp::encode(&img)].concat(),
        [&[2, 0, 16, 2, 1][..], &[0xAA, 0x55, 0xF0, 0x0F]].concat(),
    ]
}

/// The edit that puts `byte` at `at` of the entry of `name` in the tree of that Series 60 phone's ROM: its size, its address,
/// its attributes, the name's length and the name.
fn rom_edit(name: &str, at: usize, byte: u8) -> [u8; 4] {
    let name: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let image = crate::media::series60_image();
    let entry = image.windows(name.len()).position(|w| w == name).expect("the file") - 10;
    let [a, b, c, _] = u32::try_from(entry + at).expect("a place in the image").to_le_bytes();
    [a, b, c, byte]
}

/// A phone's permanent memory for [`crate::media::phone_media`]: two pages with a picture, a file in pieces, a message, a
/// dead copy and a half-written record; folders that are each other's parents; and a set's text.
pub fn phone_media() -> Vec<Vec<u8>> {
    use ngfxe_testkit::synth::phone::{FileSpec, PAGE, PhoneSpec, phone};
    use ngfxe_testkit::synth::pmm::{RecSpec, object};
    let pages = |spec: &PhoneSpec, n: usize| {
        let die = phone(spec).die;
        die[crate::media::PAGES..crate::media::PAGES + n].to_vec()
    };
    let gif = b"GIF89a\x01\0\x01\0\0\0\0\x2C\0\0\0\0\x01\0\x01\0\0\x02\x02\x44\x01\0\x3B";
    let files = PhoneSpec {
        files: vec![
            FileSpec::new("Gallery/Graphics/a.gif", 0x2_0005, gif),
            FileSpec {
                piece: Some(64),
                ..FileSpec::new("java/games/x/x.jar", 0x10_0001, &[0x50; 200])
            },
            FileSpec {
                record: 19,
                ..FileSpec::new("Messages/INBOX/m", 0x1_0001, b"\x8C\x84\x98a\0\x8D\x90")
            },
        ],
        records: vec![
            RecSpec {
                status: 0xCC30,
                ..RecSpec::live(158, 1, b"older")
            },
            RecSpec {
                status: 0xFFCC,
                ..RecSpec::live(158, 9, b"half")
            },
        ],
        ..PhoneSpec::default()
    };
    let folder =
        |id: u16, parent: u16| RecSpec::live(157, id, &object("d", 2, 0x1_0000 | u32::from(parent), 0, 0, &[]));
    let cyclic = PhoneSpec {
        records: vec![
            folder(20, 21),
            folder(21, 20),
            RecSpec::live(157, 22, &object("f", 0x2_0001, 0x1_0014, 0, 1, &[])),
        ],
        ..PhoneSpec::default()
    };
    let sectors = ngfxe_testkit::synth::cnt::store(&ngfxe_testkit::synth::cnt::slots_of(&small_volume()));
    let of = |sel: u8, b: &[u8]| [&[sel], b].concat();
    let mut seeds = vec![
        of(0, &pages(&files, 0x1000)),
        of(0, &pages(&files, PAGE as usize - 1)),
        of(0, &pages(&cyclic, 0x800)),
        of(0, b"path\tsize\tcrc16\n/a\t1\t00ff\n"),
        of(1, &sectors[..0x6000]),
        // a Series 60 phone's image as it is, a byte of its boot memory map changed, and in its ROM's tree a file's size and
        // a folder's address
        of(2, &[]),
        of(2, &[0x50, 6, 0, 0xFF]),
        of(2, &rom_edit("d.dll", 3, 0x70)),
        of(2, &rom_edit("Libs", 7, 0x60)),
        // the images a phone with a DiskOnChip starts from as they are, a byte of the core's ROFS and one of the language's
        // changed, and one of the directory
        of(4, &[]),
        of(4, &[0x90, 0, 0, 0x7F, 0xA0, 0, 1, 0x7F]),
        of(4, &[0x34, 0, 9]),
    ];
    // a Series 60 phone's databases and the files of its messages, each in its place
    let databases = [
        few_contacts(),
        few_calls(),
        a_calendar(),
        ngfxe_testkit::synth::series60::notes(&["The key", "Two lines"]),
    ];
    let messages = a_text().into_iter().chain(a_multimedia_message()).map(|(_, b)| b);
    seeds.extend(
        (0..)
            .zip(databases.into_iter().chain(messages))
            .map(|(n, b)| of(3, &of(n, &b))),
    );
    seeds
}

/// A phone's permanent memory twice for [`crate::media::files_followed`], as it was and as it became: a file written, its
/// name one a computer keeps for itself; the same of a phone that stands still, and with a set's text.
pub fn files_followed() -> Vec<Vec<u8>> {
    use ngfxe_testkit::synth::phone::{FileSpec, PhoneSpec, phone};
    let gif = b"GIF89a\x01\0\x01\0\0\0\0\x2C\0\0\0\0\x01\0\x01\0\0\x02\x02\x44\x01\0\x3B";
    let pages = |files: Vec<FileSpec>| {
        let spec = PhoneSpec {
            files,
            ..PhoneSpec::default()
        };
        phone(&spec).die[crate::media::PAGES..crate::media::PAGES + 0x800].to_vec()
    };
    let sky = || FileSpec::new("Gallery/Graphics/Sky.gif", 0x2_0005, gif);
    let before = pages(vec![sky()]);
    let after = pages(vec![
        sky(),
        FileSpec::new("Gallery/Graphics/..", 0x2_0005, gif),
        FileSpec::new("Gallery/Graphics/CON", 0x2_0005, gif),
        FileSpec::new("Gallery/Recordings/Record001.amr", 0x4_0005, b"#!AMR\n"),
        FileSpec::new("Messages/INBOX/m", 0x1_0001, b"\x8C\x84\x98a\0\x8D\x90"),
    ]);
    // a game, then the same with its descriptor written again
    let game = |jad: &[u8]| {
        pages(vec![
            FileSpec::new("java/games/g/g.jar", 0x10_0001, &app()),
            FileSpec::new("java/games/g/g.jad", 0x1_0005, jad),
        ])
    };
    let (new, played) = (
        game(b"MIDlet-Name: G\nMIDlet-Jar-URL: g.jar\n"),
        game(b"MIDlet-Name: G\nMIDlet-Jar-URL: g.jar\na: 1\n"),
    );
    let of = |sel: u8, a: &[u8], b: &[u8]| [&[sel], a, b].concat();
    let mut set = b"path\tsize\tcrc16\n/Gallery/Graphics/Sky.gif\t33\t00ff\n".to_vec();
    set.resize(before.len(), b'\n');
    vec![
        of(0, &before, &after),
        of(0x43, &before, &after),
        of(0x0B, &after, &after),
        of(0x41, &before, &after),
        of(6, &after, &set),
        of(0x43, &new, &played),
    ]
}

/// Content (`ngfxe_content`), one per selector of [`crate::content::content`]: a JAR built by the one ZIP
/// writer, its manifest and JAD, pictures assembled here, the MIDI file the harness installs
/// ([`crate::content::MIDI`]), a vCard, a vCalendar, the file system's answers as the phone gives them — all synthetic.
pub fn content() -> Vec<Vec<u8>> {
    let manifest: &[u8] =
        b"Manifest-Version: 1.0\r\nMIDlet-Name: Seed\r\nMIDlet-Vendor: ngfxe\r\nMIDlet-Version: 1.0\r\n\
MIDlet-1: Seed, , a.M\r\nMicroEdition-Profile: MIDP-1.0\r\nMicroEdition-Configuration: CLDC-1.0\r\n";
    // stored, the names not flagged UTF-8, every member stamped 2025-09-26 12:00: as the content tests' JARs are
    // (ngfxe-content's `fixture::build_stored`)
    let stored = ngfxe_zip::Options {
        method: ngfxe_zip::Method::Stored,
        utf8: false,
    };
    let stamp = ngfxe_zip::DosTime {
        time: 0x6000,
        date: 0x5B3A,
    };
    let jar = ngfxe_zip::write(
        &[
            ("META-INF/MANIFEST.MF", manifest),
            ("a/M.class", &[0xCA, 0xFE, 0xBA, 0xBE, 0, 3, 0, 45]),
        ],
        stored,
        stamp,
    )
    .expect("a seed's JAR is far below the format's limits");
    let jad = format!(
        "MIDlet-Name: Seed\r\nMIDlet-Vendor: ngfxe\r\nMIDlet-Version: 1.0\r\nMIDlet-Jar-URL: s.jar\r\nMIDlet-Jar-Size: {}\r\n",
        jar.len()
    );
    let gif = [
        &b"GIF87a"[..],
        &[
            1, 0, 1, 0, 0x80, 0, 0, 0, 0, 0, 0xFF, 0xFF, 0xFF, 0x2C, 0, 0, 0, 0, 1, 0, 1, 0, 0, 2, 2, 0x44, 1, 0, 0x3B,
        ],
    ]
    .concat();
    let mut png = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 13];
    png.extend_from_slice(b"IHDR");
    png.extend_from_slice(&[0, 0, 0, 4, 0, 0, 0, 4, 8, 0, 0, 0, 0, 0, 0, 0, 0]);
    let bmp = [
        &b"BM"[..],
        &[0; 12],
        &[40, 0, 0, 0, 2, 0, 0, 0, 2, 0, 0, 0, 1, 0, 24, 0],
        &[0; 40],
    ]
    .concat();
    let jpeg = vec![0xFF, 0xD8, 0xFF, 0xC0, 0, 11, 8, 0, 8, 0, 8, 1, 1, 0x11, 0, 0xFF, 0xD9];
    let wbmp = vec![0, 0, 8, 2, 0xAA, 0x55];
    let midi = crate::content::MIDI;
    let vcard = b"BEGIN:VCARD\r\nVERSION:2.1\r\nN:Tester;Iris\r\nTEL;CELL:+15550099\r\nEND:VCARD\r\n".to_vec();
    let vcal =
        b"BEGIN:VCALENDAR\r\nVERSION:1.0\r\nBEGIN:VEVENT\r\nSUMMARY:s\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n".to_vec();
    let mut pair = jar.clone();
    pair.push(0);
    pair.extend_from_slice(jad.as_bytes());
    let mut three = pair.clone();
    three.push(0);
    three.extend_from_slice(&gif);
    vec![
        with(0, &jar),
        with(8, jad.as_bytes()),
        with(16, &wbmp),
        with(1, &jar),
        with(2, manifest),
        with(10, jad.as_bytes()),
        with(3, &jar),
        with(3, &pair),
        with(4, &gif),
        with(4, &png),
        with(4, &bmp),
        with(4, &jpeg),
        with(4, &wbmp),
        with(4, midi),
        with(5, &vcard),
        with(5, &vcal),
        with(6, &three),
        with(6, midi),
        with(7, &[0x01, 0x40, 0x00, 0x05, 0x01, 0x00, 0x00, 0x01, 0x00, 0x70]),
        with(7, &[0x01, 0x40, 0x00, 0x43, 0x01, 0x00, 0x53, 0x04]),
        with(7, &[0x01, 0x40, 0x00, 0x23, 0x01, 0x00, 0x00, 0x2F, 0x38, 0x1E]),
        with(7, &install_walk()),
    ]
}

/// The answers of a whole install of the content harness's MIDI file on 04.08, as its pieces (a length byte each):
/// the Tones folder's details and the free bytes, the file made, its write taken, its CRC the phone's.
fn install_walk() -> Vec<u8> {
    use ngfxe_phonet::fs as phonet;
    let mut details = vec![0x01, 0x40, 0x00, 0x15, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00];
    details.extend_from_slice(&phonet::object("Tones", 0, phonet::FOLDER, phonet::ROOT, None));
    let crc = phonet::fs_crc16(crate::content::MIDI).to_be_bytes();
    let answers: [&[u8]; 5] = [
        &details,
        &[0x01, 0x40, 0x00, 0x23, 0x01, 0x00, 0x00, 0x2F, 0x38, 0x1E],
        &[0x01, 0x40, 0x00, 0x03, 0x01, 0x00, 0x00, 0x01, 0x00, 0x70],
        &[0x01, 0x40, 0x00, 0x0D, 0x01],
        &[0x01, 0x40, 0x00, 0x43, 0x01, 0x00, crc[0], crc[1]],
    ];
    let mut walk = Vec::new();
    for a in answers {
        walk.push(u8::try_from(a.len()).expect("an answer fits its length byte"));
        walk.extend_from_slice(a);
    }
    walk
}

/// A picture of `w` × `h` with a gradient and a transparent column every seventh (the gateway's own encoders make the
/// files: `ngfxe_transcode`'s robustness test's picture).
fn gateway_picture() -> ngfxe_transcode::image::Image {
    let (w, h) = (37u32, 23u32);
    let mut img = ngfxe_transcode::image::Image::new(w, h);
    for y in 0..h {
        for x in 0..w {
            img.px[(y * w + x) as usize] = [
                (x * 3) as u8,
                (y * 4) as u8,
                ((x + y) * 2) as u8,
                if x % 7 == 0 { 0 } else { 255 },
            ];
        }
    }
    img
}

/// The gateway's inputs, by [`crate::net::gateway`]'s selector: pages and pictures as sites answer them, each with
/// its content type's selector; the pictures alone; `Set-Cookie` lines; URLs, a charset's meta and entities.
pub fn gateway() -> Vec<Vec<u8>> {
    use ngfxe_transcode::image::{self, gif, jpeg, png, wbmp};
    let img = gateway_picture();
    let (idx, pal, t) = image::quantize(&img, 256);
    let pictures = [
        (5u8, gif::encode(img.w as u16, img.h as u16, &idx, &pal, t)),
        (6, png::encode(img.w, img.h, &idx, &pal, t)),
        (7, jpeg::encode(&img, 70)),
        (8, wbmp::encode(&img)),
    ];
    let html = b"<!doctype html><html><head><title>T &amp; t</title><base href=\"https://a.b/c/\"><script>x<y</script>\
        <meta http-equiv=refresh content=\"0;url=next\"></head><body><main><h1>Head</h1><p>Text &eacute;&#233;&#x1F600; \
        <a href=\"x?y=1#z\">link</a><img src=\"data:,\" data-src=\"p.jpg\" alt=\"pic\"></p><ul><li>a<li>b</ul>\
        <table><tr><td>1<td>2</table><form action=/s method=post><input name=q value=v><select name=s><option>1\
        <option selected>2</select><input type=radio name=r value=a><input type=radio name=r value=b checked>\
        <input type=checkbox name=c><textarea name=t>x</textarea><button>Go</button></form><pre>a\n b</pre></main>\
        <nav><a href=/>Home</a></nav></body></html>";
    let wml = b"<?xml version=\"1.0\"?><wml><card id=\"a\" title=\"$(t)\"><p>A $$ <a href=\"#b\">b</a>\
        <input name=\"n\"/><select name=\"s\"><option value=\"1\">x</option></select>\
        <anchor>Go<go href=\"/s\" method=\"post\"><postfield name=\"n\" value=\"$(n)\"/></go></anchor></p></card>\
        <card id=\"b\"><p>B</p></card></wml>";
    let mut out = vec![
        with(0, html),
        with(1 << 2, html),
        with(2 << 2, html),
        with(3 << 2, wml),
        with(4 << 2, b"line\n\nline two \xcf\xf0\n"),
        with(9 << 2, b"\x00\x01garbage"),
    ];
    for (ct, b) in &pictures {
        out.push(with(ct << 2, b));
        out.push(with(1, b));
    }
    // a page gzipped (the top bit)
    let gz = dct3::gzip_member(html, None, 0xFF);
    out.push(with(0x80, &gz));
    out.push(with(
        2,
        b"a=1; Path=/\0b=2; Domain=ex.org; Secure; HttpOnly\0c=3; Max-Age=0\0d=4; Expires=Thu, 01 Jan 1970 00:00:00 GMT",
    ));
    out.push(with(
        3,
        b"https://a.b/c/d?e=f&page=2#g\0../x?y=1+2&z=%41%zz&q=&eacute;&#233;&#x1F600;&amp<meta charset=\"windows-1251\">",
    ));
    out
}

/// The operator's IP network's inputs, by [`crate::net::ipnet`]'s selector: a DNS query and a WSP Get in UDP, an HTTP
/// Get to the site and through the proxy (the internet on) over the scripted handset's TCP, a whole IPv4 packet, the
/// parsers' heads, and the sections a driven network saves.
pub fn ipnet() -> Vec<Vec<u8>> {
    use ngfxe_ipnet::wire::{self, Ends, flag};
    use ngfxe_ipnet::{GATEWAY, dns};
    // a payload of one-byte-length chunks
    let chunks = |sel: u8, cs: &[&[u8]]| {
        let mut v = vec![sel];
        for c in cs {
            v.push(c.len() as u8);
            v.extend_from_slice(c);
        }
        v
    };
    let mut query = vec![0x12, 0x34, 0x01, 0x00, 0x00, 0x01, 0, 0, 0, 0, 0, 0];
    for label in dns::ZONE[0].0.split('.') {
        query.push(label.len() as u8);
        query.extend_from_slice(label.as_bytes());
    }
    query.extend_from_slice(&[0, 0x00, 0x01, 0x00, 0x01]);
    let mut udp_dns = vec![0u8];
    udp_dns.extend_from_slice(&query);
    let url = b"http://ex.org/a";
    let mut wsp = vec![3u8, 0x01, 0x40, url.len() as u8];
    wsp.extend_from_slice(url);
    let get = |port: u8, req: &[u8]| {
        let mut v = vec![flag::ACK | flag::PSH, port];
        v.extend_from_slice(req);
        v
    };
    let site = get(1, b"GET / HTTP/1.0\r\nHost: home\r\nAccept: text/vnd.wap.wml\r\n\r\n");
    let proxy = get(
        2,
        b"GET http://ex.org/a?b=1 HTTP/1.1\r\nHost: ex.org\r\nCookie: s=1\r\n\r\n",
    );
    let raw = wire::udp_packet(
        &Ends {
            src: [10, 64, 1, 5],
            dst: GATEWAY,
            src_port: 1026,
            dst_port: 53,
        },
        7,
        &query,
    );
    let tcp_site = chunks(
        3,
        &[&[flag::SYN, 1], &site, &[flag::ACK, 1], &[flag::FIN | flag::ACK, 1]],
    );
    let tcp_proxy = chunks(
        4 | 8,
        &[&[flag::SYN, 2], &proxy, &[flag::ACK, 2], &[flag::FIN | flag::ACK, 2]],
    );
    let mut net = crate::net::ipnet_driven(&tcp_proxy);
    let ip = ngfxe_emu_state::save("net.ip", &mut net).unwrap_or_default();
    let inet = ngfxe_emu_state::save("net.inet", &mut net.inet).unwrap_or_default();
    let mut sections = vec![7u8];
    sections.extend_from_slice(&ip);
    sections.push(0);
    sections.extend_from_slice(&inet);
    // the same through the proxy and over WSP with the content as served
    let tcp_proxy_served = chunks(
        4 | 8 | 16,
        &[&[flag::SYN, 2], &proxy, &[flag::ACK, 2], &[flag::FIN | flag::ACK, 2]],
    );
    // the phone's mail program at each of the mail service's ports
    let talk = |sel: u8, port: u8, lines: &[&[u8]]| {
        let mut segments = vec![vec![flag::SYN, port], vec![flag::ACK, port]];
        segments.extend(lines.iter().map(|l| get(port, l)));
        segments.push(vec![flag::FIN | flag::ACK, port]);
        chunks(sel | 0x20, &segments.iter().map(Vec::as_slice).collect::<Vec<_>>())
    };
    let smtp = talk(
        3,
        0,
        &[
            b"EHLO phone\r\n",
            b"MAIL FROM:<phone@operator>\r\nRCPT TO:<a@b.org>\r\nDATA\r\n",
            b"Subject: x\r\n\r\n..hello\r\n.\r\n",
            b"QUIT\r\n",
        ],
    );
    let pop3 = talk(
        4,
        1,
        &[
            b"USER phone\r\nPASS phone\r\n",
            b"STAT\r\nLIST\r\nUIDL\r\nTOP 1 0\r\n",
            b"RETR 1\r\nDELE 1\r\nQUIT\r\n",
        ],
    );
    let imap = talk(
        5,
        2,
        &[
            b"1 LOGIN phone phone\r\n2 SELECT INBOX\r\n",
            b"3 UID FETCH 1:* (UID FLAGS ENVELOPE BODYSTRUCTURE)\r\n",
            b"4 FETCH 1 BODY.PEEK[1]<0.100>\r\n5 LOGOUT\r\n",
        ],
    );
    vec![
        smtp,
        pop3,
        imap,
        chunks(0, &[&raw]),
        chunks(1, &[&udp_dns]),
        chunks(2, &[&wsp]),
        chunks(2 | 8 | 16, &[&wsp]),
        tcp_site,
        tcp_proxy,
        tcp_proxy_served,
        with(6, b"GET http://ex.org/ HTTP/1.1\r\nHost: ex.org\r\nCookie: a=1\r\n\r\n"),
        with(6, &query),
        sections,
    ]
}

/// The PC's inputs, by [`crate::net::pc_link`]'s selector: an FBUS stream from the phone (a common message, an SMS
/// and a phonebook answer) in both dialects; SIR frames and an OBEX packet; the phone's side of a discovery and a
/// connection as IrLAP frames, for a listening PC and for one that looks; a phone's login over PPP (`login`), as
/// frames and as the line's bytes.
pub fn pc_link() -> Vec<Vec<u8>> {
    use ngfxe_pc::fbus::frame::build_frame_to;
    use ngfxe_pc::irda::{lap, sir};
    use ngfxe_pc::obex;
    use ngfxe_pc::ppp::frame as ppp;
    let msg = |payload: &[u8], seq: u8| {
        let mut b = payload.to_vec();
        b.extend_from_slice(&[0x01, 0x40 | seq]);
        b
    };
    // gnokii's 0x14/0x03 answer: 13 bytes of header, then a deliver: its type, the DCS, the time stamp, the blocks
    let mut sms = vec![0x01, 0x08, 0x00, 0x03, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    sms.extend_from_slice(&[0x00, 0x00, 0x00, 0x00, 0x00, 0x00]);
    sms.extend_from_slice(&[0x62, 0x10, 0x90, 0x21, 0x43, 0x65, 0x00, 0, 0, 0x02]);
    sms.extend_from_slice(&[0x82, 0x0C, 0x01, 0x07, 0x91, 0x53, 0x48, 0x10, 0x32, 0xF4, 0, 0]);
    sms.extend_from_slice(&[0x80, 0x08, 0x04, 0x05, 0xE8, 0x32, 0x9B, 0x0F]);
    let mut pb = vec![
        0x01, 0x08, 0x00, 0x08, 0, 0, 0x00, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x02,
    ];
    pb.extend_from_slice(&[0x07, 0, 0, 0x0C, 0, 0x04, 0x00, 0x41, 0x00, 0x42, 0, 0]);
    pb.extend_from_slice(&[0x0B, 0, 0, 0x10, 0, 0, 0, 0, 0, 0x04, 0x00, 0x31, 0x00, 0x32, 0, 0]);
    let mut fbus = Vec::new();
    fbus.extend(build_frame_to(
        0x10,
        &msg(&[0x01, 0x08, 0x00, 0xF0, 0x14, 0x01, 0x01], 0),
        0x0C,
        0x00,
    ));
    fbus.extend(build_frame_to(0x14, &msg(&sms, 1), 0x0C, 0x00));
    fbus.extend(build_frame_to(0x03, &msg(&pb, 2), 0x0C, 0x00));
    // IrLAP frames as the phone sends them: its discovery (slot 0, then the last slot), its SNRM, an XID answer and a UA
    let src = [0x44, 0x33, 0x22, 0x11];
    let mut xid = vec![0xFF, lap::XID_CMD | lap::P, 0x01];
    xid.extend_from_slice(&src);
    xid.extend_from_slice(&[0xFF; 4]);
    xid.extend_from_slice(&[0x01, 0x00, 0x00]);
    let mut xid_end = xid.clone();
    xid_end[12] = 0xFF;
    xid_end.extend_from_slice(&[0x84, 0x20, 0x00]);
    xid_end.extend_from_slice(b"phone");
    let mut snrm = vec![0xFF, lap::SNRM | lap::P];
    snrm.extend_from_slice(&src);
    snrm.extend_from_slice(&[0x01, 0x00, 0x00, 0x00, 0x52]);
    snrm.extend(lap::qos_encode(&lap::QOS));
    let mut rsp = vec![0xFE, lap::XID_RSP | lap::P, 0x01];
    rsp.extend_from_slice(&src);
    rsp.extend_from_slice(&[0x01, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x84, 0x20, 0x00]);
    rsp.extend_from_slice(b"phone");
    let mut ua = vec![0x52, lap::UA | lap::P];
    ua.extend_from_slice(&src);
    ua.extend_from_slice(&[0x01, 0x00, 0x00, 0x00]);
    ua.extend(lap::qos_encode(&lap::QOS));
    let framed = |sel: u8, fs: &[&[u8]]| {
        let mut v = vec![sel];
        for f in fs {
            v.push(f.len() as u8);
            v.extend_from_slice(f);
        }
        v
    };
    let mut air = sir::sir_wrap(&xid, 10);
    air.extend(sir::sir_wrap(&snrm, 0));
    air.extend(obex::packet(0x80, &[0x10, 0x00, 0x20, 0x00]));
    let login = login();
    let login: Vec<&[u8]> = login.iter().map(Vec::as_slice).collect();
    let line: Vec<Vec<u8>> = login
        .iter()
        .map(|f| {
            let mut b = Vec::new();
            ppp::wrap(&mut b, u16::from_be_bytes([f[0], f[1]]), &f[2..], ppp::Style::PLAIN);
            b
        })
        .collect();
    let line: Vec<&[u8]> = line.iter().flat_map(|b| b.chunks(200)).collect();
    vec![
        with(0, &fbus),
        with(1, &fbus),
        with(2, &air),
        framed(3, &[&xid, &xid_end, &snrm]),
        framed(4, &[&rsp, &ua]),
        framed(5, &login),
        framed(6, &line),
    ]
}

/// A Symbian phone's login as PPP frames, each its protocol's number and its body: the link and the address agreed on,
/// the PC's name asked for, the connection to port 3004, its first octets, and its details.
fn login() -> Vec<Vec<u8>> {
    use ngfxe_tcpip::wire::{Ends, SegHead, flag, tcp_packet, udp_packet};
    const LCP: [u8; 2] = [0xC0, 0x21];
    const IPCP: [u8; 2] = [0x80, 0x21];
    const IP: [u8; 2] = [0x00, 0x21];
    let ends = |src_port, dst_port| Ends {
        src: [10, 65, 0, 2],
        dst: [10, 65, 0, 1],
        src_port,
        dst_port,
    };
    let mut query = vec![0, 9, 1, 0, 0, 1, 0, 0, 0, 0, 0, 0];
    query.extend_from_slice(b"\x09wsockhost\x07mrouter\x00\x00\x01\x00\x01");
    let said = |seq, ack, flags, data: &[u8]| {
        let head = SegHead {
            seq,
            ack,
            flags,
            window: 8_192,
            mss: None,
        };
        tcp_packet(&ends(1_026, 3_004), 1, head, data)
    };
    let mut details = Vec::new();
    for (tag, value) in [(0x11u32, "Phone"), (0x10, "Infrared"), (0x22, "FILES:3000"), (0, "")] {
        details.extend_from_slice(&tag.to_le_bytes());
        details.extend_from_slice(&(value.len() as u32 * 2).to_le_bytes());
        details.extend(value.encode_utf16().flat_map(u16::to_le_bytes));
    }
    let pc = 0x0001_0001; // the PC's first number, and one for its SYN
    [
        (LCP, vec![1, 1, 0, 10, 5, 6, 9, 8, 7, 6]),
        (LCP, vec![2, 1, 0, 20, 2, 6, 0, 0, 0, 0, 5, 6, 0, 0, 0, 1, 7, 2, 8, 2]),
        (IPCP, vec![1, 1, 0, 10, 3, 6, 10, 65, 0, 2]),
        (IPCP, vec![2, 2, 0, 10, 3, 6, 10, 65, 0, 1]),
        (IP, udp_packet(&ends(1_025, 53), 1, &query)),
        (IP, said(100, 0, flag::SYN, &[])),
        (IP, said(101, pc, flag::ACK, &[0x20, 0x00, 0x02, 0x00])),
        (IP, said(105, pc + 4, flag::ACK | flag::PSH, &details)),
    ]
    .into_iter()
    .map(|(protocol, body)| [&protocol[..], &body].concat())
    .collect()
}

/// The skin harness's package ([`crate::skin`]): a picture look of two views, one a PNG and one an SVG picture, its
/// keys with corners, rounded corners and curve points, a cap with its hole, a light, a move, a cutout's holes; a
/// generic look. Its canonical text, as the format's writer writes it.
#[must_use]
pub fn skin_manifest() -> String {
    const TEXT: &str = r##"{
  "schema": "ngfxe.skin/5", "id": "fuzz-seed", "title": "A seed", "version": 2, "author": "ngfxe",
  "description": "The fuzz harness's package.", "fits": ["XY-1"],
  "looks": [
    {
      "kind": "picture", "id": "plain", "title": "Plain", "swatch": "#2a3b4c",
      "views": [
        {
          "side": "front", "pose": "open",
          "picture": {
            "file": "front.png", "credit": "ngfxe, 2026", "licence": "CC0-1.0",
            "sources": [{ "url": "https://example.org/fuzz/front.png" }],
            "original": { "file": "front-original.png", "sha256": "1111111111111111111111111111111111111111111111111111111111111111", "size": [40, 80] },
            "cutout": { "ground": "#f0f0f0", "tolerance": 12, "band": 4, "holes": [[[1, 1], [3, 1], [2, 3]]] }
          },
          "frame": [0, 0, 40, 80], "scale": 4.5,
          "screens": [{ "display": "main", "rect": [8, 6, 24, 20], "rotate": 90 }],
          "keys": [
            { "key": "1", "outline": [[6, 50, 1], [14, 50, 1], [14, 56, 1], [6, 56, 1]] },
            { "key": "2", "pinned": true, "outline": [[16, 50], [24, 50], [24, 56], [16, 56]] },
            { "key": "up", "outline": [[14, 30, 0.5], [26, 30, 0.5], { "at": [27, 34], "out": [-1, 0.25] },
              { "at": [20, 34.5], "in": [3, 0], "out": [-3, 0], "smooth": true }, [13, 34]] },
            { "key": "down", "outline": [[13, 38], { "at": [20, 37.5], "in": [-3, 0], "out": [3, 0], "smooth": true },
              [27, 38], [26, 42, 0.5], [14, 42, 0.5]] }
          ],
          "caps": [{ "keys": ["up", "down"], "outline": [[12, 29, 2], [28, 29, 2], [28, 43, 2], [12, 43, 2]],
            "hole": [[18, 35], [22, 35], [22, 37], [18, 37]] }],
          "lights": [{ "light": "keypad", "glow": 6, "outline": [[4, 48], [36, 48], [36, 76], [4, 76]] }],
          "moves": [{ "to": "closed", "outline": [[0, 0], [40, 0], [40, 4], [0, 4]] }]
        },
        {
          "side": "back", "pose": ["open", "closed"],
          "picture": { "file": "back.svg", "credit": "ngfxe, 2026", "licence": "CC-BY-4.0",
            "sources": [{ "url": "https://example.org/fuzz/back.svg" }] },
          "frame": [0, 0, 40, 80], "scale": 4.5
        }
      ]
    },
    {
      "kind": "generic", "id": "palette", "title": "Palette",
      "colours": { "body_top": "#101010", "body_edge": "#303030", "bezel": "#404040", "key": "#505050",
        "key_down": "#707070", "key_edge": "#808080", "label": "#909090", "label_lit": "#a0a0a0", "sub": "#b0b0b0",
        "send": "#c0c0c0", "send_down": "#d0d0d0", "end": "#e0e0e0", "end_down": "#f0f0f0" }
    }
  ]
}"##;
    ngfxe_skin::v5::Package::parse(TEXT)
        .expect("the seed package reads")
        .to_json()
}

/// SVG pictures in the static profile: shapes, a group with a transform, a gradient, a `use` of a symbol, a style
/// attribute and an embedded picture (`png`).
fn skin_svgs(png: &[u8]) -> Vec<String> {
    vec![
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="80" viewBox="0 0 40 80"><rect width="40" height="80" rx="6" fill="#202020"/><circle cx="20" cy="40" r="5" fill="#808080"/></svg>"##.to_owned(),
        r##"<?xml version="1.0" encoding="UTF-8"?>
<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="40" height="80" viewBox="0 0 40 80">
  <defs>
    <linearGradient id="g" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#333"/><stop offset="1" stop-color="#111"/></linearGradient>
    <symbol id="k"><path d="M0 0 H6 A1 1 0 0 1 7 1 V5 Q7 6 6 6 H0 Z"/></symbol>
  </defs>
  <g transform="translate(2 3) scale(1.5) rotate(10)" style="fill:url(#g);stroke:#000;stroke-width:0.5">
    <polygon points="0,0 10,0 10,10"/><ellipse cx="12" cy="20" rx="4" ry="2"/>
    <use xlink:href="#k" x="4" y="30"/><polyline points="1 1 2 2 3 1"/><line x1="0" y1="0" x2="5" y2="5"/>
  </g>
  <image width="4" height="4" href="data:image/png;base64,PNG"/>
</svg>"##
            .replace("PNG", &ngfxe_bytes::base64::base64(png)),
    ]
}

/// A drawing of outlines for [`crate::skin::VIEW`]: every shape kind, named for keys, a cap and its hole, a screen, a
/// light, a move, a cutout's hole, a shape named for nothing and one with no name.
fn skin_drawing() -> String {
    r##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape" viewBox="0 0 40 80">
  <g inkscape:groupmode="layer" inkscape:label="Outlines">
    <rect id="screen-main" x="8" y="6" width="24" height="20"/>
    <rect id="key-1" x="6" y="50" width="8" height="6" rx="1"/>
    <g transform="translate(16 50)"><path id="key-2" d="M 1 0 H 7 A 1 1 0 0 1 8 1 V 5 A 1 1 0 0 1 7 6 H 1 A 1 1 0 0 1 0 5 V 1 A 1 1 0 0 1 1 0 Z"/></g>
    <circle id="key-3" cx="30" cy="53" r="3"/>
    <ellipse id="key-4" cx="10" cy="62" rx="4" ry="3"/>
    <polygon id="key-5" points="16,59 24,59 24,65 16,65"/>
    <path id="key-up" d="M14 30 C 18 29 22 29 26 30 L 27 34 Q 20 35 13 34 Z"/>
    <path id="cap-up_down" d="M12 29 h16 v14 h-16 z"/>
    <rect id="caphole-up_down" x="18" y="35" width="4" height="2"/>
    <path id="key-6" d="M30 59 h4 v6 h-4 z M31 60 h2 v2 h-2 z"/>
    <rect id="light-keypad" x="4" y="48" width="32" height="28"/>
    <rect id="move-closed" x="0" y="0" width="40" height="4"/>
    <polygon id="hole-1" points="1,1 3,1 2,3"/>
    <rect id="nothing-here" x="1" y="70" width="2" height="2"/>
    <rect x="3" y="70" width="2" height="2"/>
  </g>
</svg>"##
        .to_owned()
}

/// A picture of `w` by `h` pixels, a gradient, with an alpha channel where `alpha`.
fn skin_picture(w: usize, h: usize, alpha: bool) -> ngfxe_skin::Picture {
    let rgb: Vec<u8> = (0..w * h * 3).map(|i| (i * 7 % 251) as u8).collect();
    if alpha {
        let a: Vec<u8> = (0..w * h).map(|i| if i % 5 == 0 { 0 } else { 255 }).collect();
        ngfxe_skin::Picture::with_alpha(w, h, rgb, a).expect("a picture")
    } else {
        ngfxe_skin::Picture::new(w, h, rgb).expect("a picture")
    }
}

/// An uncompressed TIFF of `w` by `h` pixels, RGB, 8 bits a sample, little-endian: the header, the pixels, one IFD.
fn skin_tiff(w: u16, h: u16) -> Vec<u8> {
    let pixels: Vec<u8> = (0..u32::from(w) * u32::from(h) * 3).map(|i| (i % 256) as u8).collect();
    let ifd_at = 8 + pixels.len() as u32;
    let mut b = b"II*\0".to_vec();
    b.extend_from_slice(&ifd_at.to_le_bytes());
    b.extend_from_slice(&pixels);
    // (tag, type, count, value): 3 = SHORT, 4 = LONG
    let entries: [(u16, u16, u32, u32); 9] = [
        (256, 3, 1, u32::from(w)),        // ImageWidth
        (257, 3, 1, u32::from(h)),        // ImageLength
        (258, 3, 1, 8),                   // BitsPerSample (one value: every sample)
        (259, 3, 1, 1),                   // Compression: none
        (262, 3, 1, 2),                   // PhotometricInterpretation: RGB
        (273, 4, 1, 8),                   // StripOffsets
        (277, 3, 1, 3),                   // SamplesPerPixel
        (278, 3, 1, u32::from(h)),        // RowsPerStrip
        (279, 4, 1, pixels.len() as u32), // StripByteCounts
    ];
    b.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    for (tag, kind, count, value) in entries {
        b.extend_from_slice(&tag.to_le_bytes());
        b.extend_from_slice(&kind.to_le_bytes());
        b.extend_from_slice(&count.to_le_bytes());
        b.extend_from_slice(&value.to_le_bytes());
    }
    b.extend_from_slice(&0u32.to_le_bytes());
    b
}

/// The skin harness's inputs ([`crate::skin::skin`]): the package as a `.ngfxe-skin` (stored, and deflated, and in a
/// folder of its own), its manifest, SVG pictures, a drawing of outlines, SVG path data, and pictures (PNG, WebP,
/// TIFF).
pub fn skin() -> Vec<Vec<u8>> {
    use ngfxe_skin::picture::{encode_png, encode_webp};
    let manifest = skin_manifest();
    let png = encode_png(&skin_picture(40, 80, true)).expect("a PNG");
    let svgs = skin_svgs(&encode_png(&skin_picture(4, 4, false)).expect("a PNG"));
    let files = |dir: &str| -> Vec<(String, Vec<u8>)> {
        vec![
            (format!("{dir}skin.json"), manifest.clone().into_bytes()),
            (format!("{dir}front.png"), png.clone()),
            (format!("{dir}back.svg"), svgs[0].clone().into_bytes()),
        ]
    };
    let folder = |dir: &str| {
        ngfxe_skin::v5::Folder::from_files(files(dir))
            .expect("the seed folder reads")
            .0
    };
    let mut out = vec![
        with(0, &folder("").to_stored_zip().expect("a stored archive")),
        with(0, &folder("").to_zip().expect("an archive")),
        with(0, &folder("fuzz-seed/").to_stored_zip().expect("a stored archive")),
        with(1, manifest.as_bytes()),
    ];
    out.extend(svgs.iter().map(|s| with(2, s.as_bytes())));
    out.push(with(3, skin_drawing().as_bytes()));
    out.extend(texts(
        4,
        &[
            "M 1 0 H 7 A 1 1 0 0 1 8 1 V 5 A 1 1 0 0 1 7 6 H 1 A 1 1 0 0 1 0 5 V 1 A 1 1 0 0 1 1 0 Z",
            "M14 30 C 18 29 22 29 26 30 L 27 34 Q 20 35 13 34 Z M18 35 h4 v2 h-4 z",
            "m0,0l10,0 0,10s-5,5 -10,0t0,-5z",
            "M10 10 a 5 3 30 1 0 10 0 A 5 3 -30 0 1 10 10 z",
        ],
    ));
    out.push(with(5, &png));
    out.push(with(5, &encode_webp(&skin_picture(8, 6, true)).expect("a WebP")));
    out.push(with(5, &encode_webp(&skin_picture(8, 6, false)).expect("a WebP")));
    out.push(with(5, &skin_tiff(4, 3)));
    out
}

/// The camera's pictures and the microphone's WAVs ([`crate::host::picture`]): a PNG (the host's own encoder), a 24-bit
/// BMP, a binary PPM of 8 and of 16 bits a sample, and WAVs (the host's header) of a few samples and of none.
pub fn picture() -> Vec<Vec<u8>> {
    let (w, h) = (5u32, 3u32);
    let rgb: Vec<u8> = (0..w * h * 3).map(|i| (i * 17 % 256) as u8).collect();
    let png = ngfxe_host::png::encode_rgb(&rgb, w, h, 1).expect("a PNG");
    // a BMP: the file header, BITMAPINFOHEADER, rows bottom up, each padded to four bytes, BGR
    let row = (w * 3).div_ceil(4) * 4;
    let mut bmp = b"BM".to_vec();
    bmp.extend_from_slice(&(54 + row * h).to_le_bytes());
    bmp.extend_from_slice(&[0; 4]);
    bmp.extend_from_slice(&54u32.to_le_bytes());
    bmp.extend_from_slice(&40u32.to_le_bytes());
    bmp.extend_from_slice(&w.to_le_bytes());
    bmp.extend_from_slice(&h.to_le_bytes());
    bmp.extend_from_slice(&1u16.to_le_bytes());
    bmp.extend_from_slice(&24u16.to_le_bytes());
    bmp.extend_from_slice(&[0; 24]);
    for y in (0..h).rev() {
        for x in 0..w {
            let i = ((y * w + x) * 3) as usize;
            bmp.extend_from_slice(&[rgb[i + 2], rgb[i + 1], rgb[i]]);
        }
        bmp.extend(std::iter::repeat_n(0, (row - w * 3) as usize));
    }
    let mut ppm = format!("P6\n# a comment\n{w} {h}\n255\n").into_bytes();
    ppm.extend_from_slice(&rgb);
    let mut ppm16 = format!("P6 {w} {h} 1023 ").into_bytes();
    ppm16.extend(rgb.iter().flat_map(|v| (u16::from(*v) * 4).to_be_bytes()));
    let wav = |rate: u32, samples: &[i16]| {
        let mut b = ngfxe_host::wav::header(rate, samples.len() as u64).to_vec();
        b.extend(samples.iter().flat_map(|s| s.to_le_bytes()));
        b
    };
    vec![
        with(0, &png),
        with(0, &bmp),
        with(0, &ppm),
        with(0, &ppm16),
        with(1, &wav(8000, &[0, 1, -1, i16::MAX, i16::MIN, 300])),
        with(1, &wav(44_100, &[])),
    ]
}

/// A pre-built images' manifest of two images and a gzip member ([`crate::host::images`]): the manifest as its writer
/// writes it, and packed.
pub fn images() -> Vec<Vec<u8>> {
    const MANIFEST: &str = r#"{
  "schema": "ngfxe.images/1",
  "made": "2026-09-25T12:00:00Z",
  "producer": { "name": "ngfxe", "version": "0.1.0" },
  "images": [
    {
      "id": "ab12-0100-r3-m2", "build": "ab12-0100", "product": "AB-12", "model": "Test Phone", "firmware": "01.00",
      "firmware_date": "01-01-26", "board": "ab12-0100", "board_title": "a test board", "hwid": "0100",
      "factory": 3, "machine_behaviour": 2, "made": "2026-09-25T12:00:00Z",
      "image": { "size": 4096, "sha256": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa" },
      "file": { "url": "ab12-0100-r3-m2.nor.gz", "encoding": "gzip", "size": 100,
        "sha256": "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb", "mirrors": [] },
      "stamp": { "url": "ab12-0100-r3-m2.stamp.json", "size": 50,
        "sha256": "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc", "mirrors": [] },
      "notes": ""
    }
  ]
}"#;
    let m = ngfxe_images::Manifest::read(MANIFEST.as_bytes()).expect("the seed manifest reads");
    let text = m.to_json();
    vec![
        with(0, text.as_bytes()),
        with(1, &ngfxe_images::gzip::gzip(text.as_bytes())),
        with(1, &ngfxe_images::gzip::gzip(&[0x5A; 3000])),
        with(1, &ngfxe_images::gzip::gzip(&[])),
    ]
}

/// A registry's index of entries of two kinds, with a part, then a NUL and the part ([`crate::host::registry`]); and an
/// index whose part lists a flash image of two media.
pub fn registry_index() -> Vec<Vec<u8>> {
    const PART: &str = r#"{ "schema": "ngfxe.registry.part/1", "entries": [
  { "id": "tune-3", "kind": "ringtone/1", "title": "A third tune", "licence": "CC0-1.0", "added": "2026-11-10T09:00:00Z",
    "data": {}, "files": [{ "role": "tune", "path": "files/tune-3.bin", "size": 10,
      "sha256": "dddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd", "type": "application/octet-stream" }] }
] }"#;
    let index = format!(
        r#"{{ "schema": "ngfxe.registry/1", "name": "Tunes", "description": "A test registry", "updated": "2026-11-10T09:00:00Z",
  "sequence": 5, "homepage": "https://example.org/tunes", "terms": "CC0-1.0 unless an entry says",
  "parts": [{{ "url": "part.json", "size": {}, "sha256": "{}", "title": "More tunes", "kinds": ["ringtone/1"] }}],
  "entries": [
    {{ "id": "tune-1", "kind": "ringtone/1", "title": "A tune", "licence": "CC0-1.0", "added": "2026-11-10T09:00:00Z",
      "data": {{}}, "files": [{{ "role": "tune", "path": "files/tune.bin", "size": 10,
        "sha256": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", "type": "application/octet-stream" }}] }},
    {{ "id": "tune-2", "kind": "ringtone/1", "title": "Another", "licence": "CC-BY-4.0", "added": "2026-11-11T09:00:00Z",
      "data": {{ "bpm": 120 }}, "files": [{{ "role": "tune", "path": "files/tune-2.bin", "size": 12,
        "sha256": "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb", "type": "application/octet-stream" }}] }}
  ] }}"#,
        PART.len(),
        ngfxe_digest::sha256_hex(PART.as_bytes())
    );
    let read = ngfxe_registry::Index::read(index.as_bytes()).expect("the seed index reads");
    let mut both = read.index.to_json().into_bytes();
    both.push(0);
    both.extend_from_slice(PART.as_bytes());
    vec![both, index.into_bytes(), registry_media()]
}

/// An index with no entry of its own, a NUL, and its part: a flash image of two media, with a file its readers do not
/// know and may leave out.
fn registry_media() -> Vec<u8> {
    let sha = |c: char| c.to_string().repeat(64);
    let file = |role: &str, name: &str, at: char, of: &str| {
        format!(
            r#"{{ "role": "{role}",{name} "path": "a-{role}.gz", "size": 40, "sha256": "{}", "type": "application/gzip"{of} }}"#,
            sha(at)
        )
    };
    let unpacked = |at: char, size: u32| {
        let hash = sha(at);
        format!(r#", "encoding": "gzip", "unpacked": {{ "size": {size}, "sha256": "{hash}" }}"#)
    };
    let files = [
        file("image", "", 'a', &unpacked('b', 16_777_216)),
        file("medium", r#" "name": "final.nand","#, 'c', &unpacked('d', 8_650_752)),
        file("stamp", "", 'e', ""),
        file("state", "", 'f', r#", "optional": true"#),
    ]
    .join(", ");
    let part = format!(
        r#"{{ "schema": "ngfxe.registry.part/1", "entries": [
  {{ "id": "ab12-0200-r2-m9", "kind": "flash-image/2", "title": "Test Phone (AB-12), V 02.00", "licence": "NOASSERTION",
    "added": "2026-12-07T09:00:00Z", "requires": {{ "products": ["AB-12"] }}, "files": [{files}],
    "data": {{ "board": "ab12-0100", "build": "ab12-0200", "factory": 2, "firmware": "02.00", "hwid": "0100",
      "machine_behaviour": 9, "model": "Test Phone", "procedure": "test-lay", "product": "AB-12" }} }}
] }}"#
    );
    let index = format!(
        r#"{{ "schema": "ngfxe.registry/1", "name": "Images", "updated": "2026-12-07T09:00:00Z", "sequence": 1,
  "parts": [{{ "url": "part.json", "size": {}, "sha256": "{}", "kinds": ["flash-image/2"] }}], "entries": [] }}"#,
        part.len(),
        ngfxe_digest::sha256_hex(part.as_bytes())
    );
    let named = ngfxe_registry::Index::read(index.as_bytes())
        .expect("the seed index reads")
        .index
        .parts
        .remove(0);
    assert_eq!(
        crate::host::flash_images(index.as_bytes(), &named, part.as_bytes()),
        Some(1),
        "the seed's image of two media reads"
    );
    let mut both = index.into_bytes();
    both.push(0);
    both.extend_from_slice(part.as_bytes());
    both
}

/// How a connection to a PC tool's port starts, by [`crate::net::link_guard`]'s selector: a browser's request, TLS hello and
/// three kinds of WebRTC, and the tools' frame, preamble, AT line and infrared frame.
pub fn link_guard() -> Vec<Vec<u8>> {
    let frame = [
        0x1E, 0x00, 0x0C, 0x1B, 0x00, 0x08, 0x00, 0x01, 0x00, 0x07, 0x01, 0x00, 0x01, 0x60, 0x13, 0x75,
    ];
    vec![
        with(0, b"POST /x HTTP/1.1"),
        with(1, &[0x16, 0x03, 0x01, 0x02, 0x00, 0x01]),
        with(2, &[0x00, 0x03, 0x00, 0x08, 0x21, 0x12, 0xA4, 0x42, 0x2F, 0x67]),
        with(3, &[0x00, 0x64, 0x00, 0x01, 0x00, 0x50, 0x21, 0x12, 0xA4, 0x42, 0x4D]),
        with(4, &[0x80, 0x46, 0x01, 0x03, 0x01, 0x00, 0x2D]),
        with(5, &frame),
        with(6, &[&[0x55; 55][..], &frame].concat()),
        with(7, &[&b"AT*NOKIAFBUS"[..], &[0x0D]].concat()),
        with(8, &[0xFF, 0xFF, 0xC0, 0xFF, 0x3F, 0x01]),
    ]
}

/// A WebSocket client's frames, by [`crate::net::ws`]'s selector: a text message in two fragments with a ping between
/// them, a binary message of 300 octets (a 16-bit length) and a close, under each bound; and a server's frame.
pub fn ws() -> Vec<Vec<u8>> {
    use ngfxe_ws::{Opcode, client_frame, close, close_frame, frame};
    let mask = [0x12, 0x34, 0x56, 0x78];
    let mut first = client_frame(Opcode::Text, b"hel", mask);
    first[0] &= 0x7F;
    let mut talk = first;
    talk.extend(client_frame(Opcode::Ping, b"?", mask));
    talk.extend(client_frame(Opcode::Continuation, b"lo", mask));
    talk.extend(client_frame(Opcode::Binary, &[0xA5; 300], mask));
    talk.extend(client_frame(Opcode::Close, &close::NORMAL.to_be_bytes(), mask));
    vec![
        with(0, &talk),
        with(1, &talk),
        with(1, &frame(Opcode::Binary, b"a server's frame")),
        with(0, &close_frame(close::GOING_AWAY, "bye")),
        with(1, b"dGhlIHNhbXBsZSBub25jZQ=="),
    ]
}

/// What the Sync service has for the phone in its harness: a contact and an appointment.
pub(crate) const SYNC_ENTRIES: [(&str, &[u8]); 2] = [
    (
        "text/x-vcard",
        b"BEGIN:VCARD\r\nVERSION:2.1\r\nN:Bob\r\nTEL;CELL:200\r\nEND:VCARD\r\n",
    ),
    (
        "text/x-vcalendar",
        b"BEGIN:VCALENDAR\r\nVERSION:1.0\r\nBEGIN:VEVENT\r\nSUMMARY:Lunch\r\nDTSTART:20040102T120000\r\n\
          END:VEVENT\r\nEND:VCALENDAR\r\n",
    ),
];

/// A phone's Sync session: which stores and how, its entries, and what became of the service's; and its first message
/// alone.
pub fn syncml() -> Vec<Vec<u8>> {
    use ngfxe_syncml::tag::{self, Tag};
    use ngfxe_syncml::wbxml::Writer;
    let place = |w: &mut Writer, t: Tag, uri: &str| {
        w.open(t);
        w.text(tag::LOC_URI, uri);
        w.close();
    };
    let message = |number: &str, body: &dyn Fn(&mut Writer)| {
        let mut w = Writer::new(tag::SYNCML_11, "");
        w.open(tag::SYNC_ML);
        w.open(tag::SYNC_HDR);
        for (t, v) in [
            (tag::VER_DTD, "1.1"),
            (tag::VER_PROTO, "SyncML/1.1"),
            (tag::SESSION_ID, "1"),
            (tag::MSG_ID, number),
        ] {
            w.text(t, v);
        }
        place(&mut w, tag::TARGET, "http://sync.operator/");
        place(&mut w, tag::SOURCE, "a phone");
        w.open(tag::META);
        w.text(tag::MAX_MSG_SIZE, "2000");
        w.close();
        w.close();
        w.open(tag::SYNC_BODY);
        body(&mut w);
        w.empty(tag::FINAL);
        w.close();
        w.close();
        let m = w.finish();
        let n = u16::try_from(m.len()).expect("a short message");
        [&n.to_be_bytes()[..], &m].concat()
    };
    let stores = ["contacts", "calendar"];
    let asked = message("1", &|w| {
        for (i, s) in stores.iter().enumerate() {
            w.open(tag::ALERT);
            w.text(tag::CMD_ID, &(i + 1).to_string());
            w.text(tag::DATA, "200");
            w.open(tag::ITEM);
            place(w, tag::TARGET, s);
            place(w, tag::SOURCE, s);
            w.open(tag::META);
            w.open(tag::ANCHOR);
            w.text(tag::NEXT, "1");
            w.close();
            w.close();
            w.close();
            w.close();
        }
    });
    let sent = message("2", &|w| {
        for (i, (s, (kind, entry))) in stores.iter().zip(SYNC_ENTRIES).enumerate() {
            w.open(tag::SYNC);
            w.text(tag::CMD_ID, &(10 * i + 1).to_string());
            place(w, tag::TARGET, s);
            place(w, tag::SOURCE, s);
            w.open(tag::REPLACE);
            w.text(tag::CMD_ID, &(10 * i + 2).to_string());
            w.open(tag::ITEM);
            place(w, tag::SOURCE, "7");
            w.open(tag::META);
            w.text(tag::TYPE, kind);
            w.close();
            w.opaque(tag::DATA, entry);
            w.close();
            w.close();
            w.close();
        }
    });
    let mapped = message("3", &|w| {
        w.open(tag::MAP);
        w.text(tag::CMD_ID, "1");
        place(w, tag::TARGET, stores[0]);
        place(w, tag::SOURCE, stores[0]);
        w.open(tag::MAP_ITEM);
        place(w, tag::TARGET, "1");
        place(w, tag::SOURCE, "8");
        w.close();
        w.close();
    });
    vec![[&asked[..], &sent, &mapped].concat(), asked]
}
