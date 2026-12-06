// SPDX-License-Identifier: MPL-2.0

//! The snapshot schema's diff and tiling check (`ngfxe_emu_state::schema`, printed by `ngfxe snapshot diff` and
//! `ngfxe-ab`) on hand-built D4SN pairs. No firmware: every tier.

use ngfxe_emu_state::d4sn::{self, SnapId, SnapInfo};
use ngfxe_emu_state::diff::{self, DiffOptions, Difference};
use ngfxe_emu_state::schema::{self, COLUMNS, Schema, Value};

/// A section of a hand-built snapshot: its name, version and fields `(kind, elem, name, bytes)`.
struct Sec {
    name: &'static str,
    version: u32,
    fields: Vec<(&'static str, u64, &'static str, Vec<u8>)>,
}

/// The file and the schema written for it, rows in the schema's tab-separated format (`COLUMNS`, with `where` and
/// `func` filled as a recorder that names call sites fills them).
fn build(steps: u64, secs: &[Sec]) -> (Vec<u8>, String) {
    let mut reg = Vec::new();
    reg.extend_from_slice(&(secs.len() as u32).to_le_bytes());
    let mut schema = COLUMNS.join("\t");
    schema.push('\n');
    for s in secs {
        reg.extend_from_slice(&(s.name.len() as u16).to_le_bytes());
        reg.extend_from_slice(s.name.as_bytes());
        reg.extend_from_slice(&s.version.to_le_bytes());
        let len: usize = s.fields.iter().map(|f| f.3.len()).sum();
        reg.extend_from_slice(&(len as u64).to_le_bytes());
        let at = 64 + reg.len() as u64;
        schema.push_str(&format!(
            "{0}\t{1}\t0\t{len}\t{at}\tsection\t1\t{len}\t0\t{0}\t\t\t0\t\n",
            s.name, s.version
        ));
        let mut off = 0u64;
        for (k, (kind, elem, name, bytes)) in s.fields.iter().enumerate() {
            let n = bytes.len() as u64;
            schema.push_str(&format!(
                "{}\t{}\t{off}\t{n}\t{}\t{kind}\t{elem}\t{}\t{n}\t{name}\tsrc/x.c:{}\tx_state\t0\t\n",
                s.name,
                s.version,
                at + off,
                n / elem,
                k + 10
            ));
            reg.extend_from_slice(bytes);
            off += n;
        }
    }
    let info = SnapInfo {
        id: SnapId {
            machine_config: 11,
            firmware: 22,
            options: 33,
            die: 44,
        },
        tick: steps + 16,
        steps,
        payload_len: 0,
    };
    (d4sn::write(&info, &reg), schema)
}

/// A machine of three sections whose every kind of row the diff decodes.
fn machine(counter: u32, level: [i16; 2], fifo: [u8; 4], r0: i32, big: u64) -> Vec<Sec> {
    let mut lv = Vec::new();
    for l in level {
        lv.extend_from_slice(&l.to_le_bytes());
    }
    vec![
        Sec {
            name: "ctx",
            version: 2,
            fields: vec![("u64", 8, "ctx->now", big.to_le_bytes().to_vec())],
        },
        Sec {
            name: "upp.dev",
            version: 1,
            fields: vec![
                ("u32", 4, "d->count", counter.to_le_bytes().to_vec()),
                ("i16s", 2, "d->level", lv),
                ("bytes", 1, "d->fifo", fifo.to_vec()),
                ("bool", 1, "d->on", vec![1]),
            ],
        },
        Sec {
            name: "cpu",
            version: 4,
            fields: vec![("i32", 4, "k->gprs[i]", r0.to_le_bytes().to_vec())],
        },
    ]
}

#[test]
fn the_diff_names_every_kind_of_field() {
    let (a, sa) = build(100, &machine(7, [-1, 5], *b"wxyz", -2, 1 << 40));
    let schema = Schema::parse(&sa).unwrap();
    let fa = d4sn::File::parse(&a, "a").unwrap();
    assert_eq!(
        schema::check(&fa, &schema, 20),
        Vec::<String>::new(),
        "the schema tiles"
    );
    let opts = DiffOptions::default();
    assert!(
        diff::files(&fa, &fa, Some(&schema), &opts).is_empty(),
        "a file against itself"
    );

    // a single differing field in each kind of row, each named with its element and both values
    let cases: [(Vec<Sec>, &str); 6] = [
        (
            machine(8, [-1, 5], *b"wxyz", -2, 1 << 40),
            "upp.dev+0: d->count (u32, src/x.c:10, x_state): A 7 (0x7), B 8 (0x8)",
        ),
        (
            machine(7, [-1, -5], *b"wxyz", -2, 1 << 40),
            "upp.dev+6: d->level (i16s, src/x.c:11, x_state): A [1] 5 (0x5), B [1] -5 (0xFFFB)",
        ),
        (
            machine(7, [-1, 5], *b"wxYz", -2, 1 << 40),
            "upp.dev+10: d->fifo (bytes, src/x.c:12, x_state): A [2] 79 7a 01, B [2] 59 7a 01",
        ),
        (
            machine(7, [-1, 5], *b"wxyz", 3, 1 << 40),
            "cpu+0: k->gprs[i] (i32, src/x.c:10, x_state): A -2 (0xFFFFFFFE), B 3 (0x3)",
        ),
        (
            machine(7, [-1, 5], *b"wxyz", -2, (1 << 40) + (1 << 56)),
            "ctx+7: ctx->now (u64, src/x.c:10, x_state): A 1099511627776 (0x10000000000), B 72058693549555712 \
             (0x100010000000000)",
        ),
        (
            machine(7, [-2, 5], *b"wxyz", -2, 1 << 40),
            "upp.dev+4: d->level (i16s, src/x.c:11, x_state): A [0] -1 (0xFFFF), B [0] -2 (0xFFFE)",
        ),
    ];
    for (secs, want) in cases {
        let (b, _) = build(100, &secs);
        let fb = d4sn::File::parse(&b, "b").unwrap();
        let ds = diff::files(&fa, &fb, Some(&schema), &opts);
        assert_eq!(ds.len(), 1, "{ds:?}");
        assert_eq!(ds[0].to_string(), want);
        assert_eq!(diff::sections_differing(&ds), 1);
    }

    // several fields of one section, with --fields; the element index of each
    let (b, _) = build(100, &machine(9, [-1, 6], *b"wxyZ", -2, 1 << 40));
    let fb = d4sn::File::parse(&b, "b").unwrap();
    let all = diff::files(
        &fa,
        &fb,
        Some(&schema),
        &DiffOptions {
            fields: 10,
            header: true,
        },
    );
    let named: Vec<(String, u64)> = all
        .iter()
        .filter_map(|d| match d {
            Difference::Field { row, offset, .. } => Some((row.name.clone(), row.element(*offset))),
            _ => None,
        })
        .collect();
    assert_eq!(
        named,
        [("d->count".into(), 0), ("d->level".into(), 1), ("d->fifo".into(), 3)]
    );
    // a signed value is sign-extended; a bytes row shows up to eight bytes from the byte
    match &all[1] {
        Difference::Field {
            a: Value::Int { value, width, .. },
            ..
        } => assert_eq!((*value, *width), (5, 2)),
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_diff_reports_sections_versions_lengths_and_the_header() {
    let (a, sa) = build(100, &machine(7, [0, 0], [0; 4], 0, 0));
    let schema = Schema::parse(&sa).unwrap();
    let fa = d4sn::File::parse(&a, "a").unwrap();
    let mut secs = machine(7, [0, 0], [0; 4], 0, 0);
    secs[1].version = 2; // another version of upp.dev
    secs.remove(2); // no cpu
    secs.push(Sec {
        name: "net",
        version: 3,
        fields: vec![("u8", 1, "n->x", vec![1])],
    });
    secs[0].fields[0].3.push(0); // ctx one byte longer
    let (b, _) = build(101, &secs);
    let fb = d4sn::File::parse(&b, "b").unwrap();
    let got: Vec<String> = diff::files(&fa, &fb, Some(&schema), &DiffOptions::default())
        .iter()
        .map(ToString::to_string)
        .collect();
    assert_eq!(
        got,
        [
            "header tick: A 116 (0x74), B 117 (0x75)",
            "header steps: A 100 (0x64), B 101 (0x65)",
            "ctx+8: no row -- 8 bytes in A, 9 bytes in B",
            "upp.dev: version 1 in A, version 2 in B",
            "cpu: present in A, absent in B",
            "net: absent in A, present in B",
        ]
    );
    // the header alone, when asked not to compare it, is no difference
    let (c, _) = build(101, &machine(7, [0, 0], [0; 4], 0, 0));
    let fc = d4sn::File::parse(&c, "c").unwrap();
    let no_header = DiffOptions {
        fields: 1,
        header: false,
    };
    assert!(diff::files(&fa, &fc, Some(&schema), &no_header).is_empty());
    // without a schema a difference is a byte and the lengths
    let (d, _) = build(100, &machine(8, [0, 0], [0; 4], 0, 0));
    let fd = d4sn::File::parse(&d, "d").unwrap();
    let ds = diff::files(&fa, &fd, None, &DiffOptions::default());
    assert_eq!(ds[0].to_string(), "upp.dev+0: no row -- 13 bytes in A, 13 bytes in B");
}

#[test]
fn the_tiling_check_catches_a_schema_that_lies() {
    let (a, sa) = build(5, &machine(1, [2, 3], [4; 4], 5, 6));
    let fa = d4sn::File::parse(&a, "a").unwrap();
    // a row the recorder lost (a primitive called around its macro): a gap
    let lost: String = sa
        .lines()
        .filter(|l| !l.contains("d->level"))
        .map(|l| format!("{l}\n"))
        .collect();
    let got = schema::check(&fa, &Schema::parse(&lost).unwrap(), 20);
    assert!(
        got.iter()
            .any(|m| m.starts_with("upp.dev: a gap at offset 4 (4 byte(s))")),
        "{got:?}"
    );
    // a row written twice: an overlap
    let twice: String = sa
        .lines()
        .flat_map(|l| {
            let n = if l.contains("d->fifo") { 2 } else { 1 };
            std::iter::repeat_n(format!("{l}\n"), n)
        })
        .collect();
    let got = schema::check(&fa, &Schema::parse(&twice).unwrap(), 20);
    assert!(got.iter().any(|m| m.contains("an overlap at offset 8")), "{got:?}");
    // another snapshot's schema (a section's length differs)
    let (b, _) = build(5, &{
        let mut m = machine(1, [2, 3], [4; 4], 5, 6);
        m[2].fields[0].3.extend_from_slice(&[0; 4]);
        m
    });
    let got = schema::check(&d4sn::File::parse(&b, "b").unwrap(), &Schema::parse(&sa).unwrap(), 20);
    assert!(got[0].starts_with("the schema's sections"), "{got:?}");
}
