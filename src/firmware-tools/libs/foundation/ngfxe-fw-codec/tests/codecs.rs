// SPDX-License-Identifier: MPL-2.0

//! The codecs on synthetic streams from the testkit's encoders, which share no code with the decoders: exact and
//! bounded output, truncation and corruption as typed errors, the MSZIP window carried across per-block resets,
//! InstallShield chunks without the NUL, LZMA always with the exact size.

use std::cell::RefCell;

use exact::decode_exact;
use ngfxe_bytes::{DriveCtx, Memory};
use ngfxe_fw_codec::deflate::{End, InflateFactory, Inflater, SourceEnd};
use ngfxe_fw_codec::is_chunk::{self, CHUNK_OUT};
use ngfxe_fw_codec::lzma::{LzmaDecoder, LzmaProps};
use ngfxe_fw_codec::lzx::LzxDecoder;
use ngfxe_fw_codec::mszip::MszipDecoder;
use ngfxe_fw_codec::{CodecError, CodecLimits};
use ngfxe_fw_core::ctx::DefaultCtx;
use ngfxe_fw_core::entry::{Produced, Producer, ProducerFactory};
use ngfxe_fw_core::{CodecId, Error, FormatId, IoError, Limits, Source, Stage, StatusCode};
use ngfxe_testkit::Rng;
use ngfxe_testkit::synth::deflate as sdeflate;
use ngfxe_testkit::synth::dpc as sdpc;
use ngfxe_testkit::synth::is_chunk as sis;
use ngfxe_testkit::synth::mszip as smszip;
use proptest::prelude::*;

#[path = "support/exact.rs"]
mod exact;

fn limits(output: u64) -> CodecLimits {
    CodecLimits {
        output,
        working_set: 1 << 30,
    }
}

fn text(seed: u64, n: usize) -> Vec<u8> {
    Rng::seeded(seed).text(n)
}

fn discard(_: &[u8]) -> Result<(), CodecError> {
    Ok(())
}

// ---- deflate --------------------------------------------------------------------------------------------------

/// A whole raw DEFLATE stream through the streaming inflater, at once: its output and the input it used.
fn inflate_all(input: &[u8], l: &CodecLimits) -> Result<(Vec<u8>, usize), CodecError> {
    let mut inf = Inflater::new(l)?;
    let mut out = Vec::new();
    let fed = inf.feed(input, false, &mut |p| {
        out.extend_from_slice(p);
        Ok(())
    })?;
    Ok((out, fed.consumed))
}

#[test]
fn deflate_is_whole_or_refused_never_short() {
    let data = text(1, 100_000);
    let stream = sdeflate::raw_fixed(&[], &data);
    let (out, used) = inflate_all(&stream, &CodecLimits::default()).unwrap();
    assert_eq!((out, used), (data, stream.len()));
    // the output limit refuses; it does not truncate
    let r = inflate_all(&stream, &limits(50_000));
    assert!(matches!(r, Err(CodecError::OutputLimit { limit: 50_000, .. })), "{r:?}");
}

#[test]
fn deflate_truncation_corruption_and_trailing_bytes() {
    let data = text(2, 20_000);
    let stream = sdeflate::raw_fixed(&[], &data);
    let l = CodecLimits::default();
    let cut = &stream[..stream.len() / 2];
    assert!(matches!(inflate_all(cut, &l), Err(CodecError::Truncated { .. })));
    // BFINAL = 1, BTYPE = 11 (reserved)
    assert!(matches!(
        inflate_all(&[0x07, 0, 0], &l),
        Err(CodecError::Corrupt { .. })
    ));
    // bytes after the final block are not consumed, and are the caller's to judge
    let mut padded = stream.clone();
    padded.extend_from_slice(&[0xAA; 5]);
    let (out, used) = inflate_all(&padded, &l).unwrap();
    assert_eq!((out.len(), used), (data.len(), stream.len()));
}

#[test]
fn the_streaming_inflater_gives_the_stream_in_any_slicing() {
    let data = text(4, 100_000);
    let stream = sdeflate::raw_fixed(&[], &data);
    for step in [1usize, 7, 4096, stream.len()] {
        let mut inf = Inflater::new(&CodecLimits::default()).unwrap();
        let mut out = Vec::new();
        let (mut at, mut idle) = (0usize, 0u32);
        while !inf.is_done() {
            let end = (at + step).min(stream.len());
            let fed = inf
                .feed(&stream[at..end], end < stream.len(), &mut |p| {
                    out.extend_from_slice(p);
                    Ok(())
                })
                .unwrap();
            at += fed.consumed;
            idle = if fed.consumed == 0 { idle + 1 } else { 0 };
            assert!(idle < 3, "the inflater stalled at {at} (step {step})");
        }
        assert_eq!(out, data, "step {step}");
        assert_eq!(inf.produced(), data.len() as u64);
    }
}

#[test]
fn the_streaming_inflater_refuses_past_its_limit_and_reports_truncation() {
    let data = text(5, 100_000);
    let stream = sdeflate::raw_fixed(&[], &data);
    let mut inf = Inflater::new(&limits(10_000)).unwrap();
    let r = inf.feed(&stream, false, &mut discard);
    assert!(matches!(r, Err(CodecError::OutputLimit { limit: 10_000, .. })), "{r:?}");
    let mut inf = Inflater::new(&CodecLimits::default()).unwrap();
    let r = inf.feed(&stream[..stream.len() / 2], false, &mut discard);
    assert!(matches!(r, Err(CodecError::Truncated { .. })), "{r:?}");
    // a sink's error stops the decode and comes back unchanged
    let mut inf = Inflater::new(&CodecLimits::default()).unwrap();
    let r = inf.feed(&stream, false, &mut |_| Err(CodecError::NoMem { wanted: 7 }));
    assert_eq!(r, Err(CodecError::NoMem { wanted: 7 }));
}

// ---- deflate held in a source ---------------------------------------------------------------------------------

/// A drive context that keeps its progress ticks.
#[derive(Default)]
struct Ticks(RefCell<Vec<(&'static str, u64, u64)>>);

impl DriveCtx for Ticks {
    fn cancelled(&self) -> bool {
        false
    }
    fn progress(&self, stage: &'static str, done: u64, total: u64) {
        self.0.borrow_mut().push((stage, done, total));
    }
    fn charge(&self, _what: &'static str, _bytes: u64) -> Result<(), IoError> {
        Ok(())
    }
    fn release(&self, _what: &'static str, _bytes: u64) {}
}

/// What driving a producer to its end gave: the output, each step's length, how it ended.
struct Driven {
    out: Vec<u8>,
    steps: Vec<usize>,
    end: Result<(), IoError>,
}

fn drive_all(p: &mut dyn Producer, cx: &Ticks) -> Driven {
    let mut out = Vec::new();
    let mut steps = Vec::new();
    loop {
        let before = out.len();
        let r = p.produce(
            &mut |b| {
                out.extend_from_slice(b);
                Ok(())
            },
            cx,
        );
        steps.push(out.len() - before);
        match r {
            Ok(Produced::More) => {}
            Ok(Produced::Done) => {
                return Driven {
                    out,
                    steps,
                    end: Ok(()),
                };
            }
            Err(e) => {
                return Driven {
                    out,
                    steps,
                    end: Err(e),
                };
            }
        }
    }
}

fn drive(mut f: InflateFactory, cx: &Ticks) -> Driven {
    let mut p = f.build(cx).unwrap();
    drive_all(p.as_mut(), cx)
}

fn held(b: &[u8]) -> Source {
    Memory::source(b.to_vec())
}

#[test]
fn an_inflate_producer_replays_its_stream_a_mebibyte_a_step_under_every_rule() {
    let data = text(20, 2_500_000);
    let stream = sdeflate::stored_blocks(&data, true);
    let n = data.len() as u64;
    for end in [End::Exact, End::ExactToInput, End::Cut { skip: 0 }] {
        let cx = Ticks::default();
        let mut f = InflateFactory::new(held(&stream), n, end, "test.inflate");
        let mut p = f.build(&cx).unwrap();
        assert_eq!(p.final_len(), n);
        assert_eq!(p.stage(), "test.inflate");
        let d = drive_all(p.as_mut(), &cx);
        assert_eq!(d.end, Ok(()), "{end:?}");
        assert!(d.out == data, "{end:?}");
        assert!(
            // a step stops once it holds a mebibyte: here, stored blocks, within one 64 KiB read past it
            d.steps.len() == 3 && d.steps.iter().all(|&s| s < (1 << 20) + (64 << 10)),
            "{end:?}: {:?}",
            d.steps
        );
        assert_eq!(cx.0.borrow().last(), Some(&("test.inflate", n, n)));
        // a restart replays from the start
        p.restart().unwrap();
        assert!(drive_all(p.as_mut(), &cx).out == data, "{end:?} restarted");
    }
}

#[test]
fn an_exact_stream_fails_on_the_side_its_rule_says() {
    let data = text(21, 5_000);
    let stream = sdeflate::raw_fixed(&[], &data);
    let n = data.len() as u64;
    let cx = Ticks::default();
    // one byte past the stated length: refused before the step's output is given, under both exact rules
    for end in [End::Exact, End::ExactToInput] {
        let d = drive(InflateFactory::new(held(&stream), n - 1, end, "t"), &cx);
        assert!(d.out.is_empty(), "{end:?}");
        assert!(
            matches!(d.end, Err(IoError::Decode { produced: 0, .. })),
            "{end:?}: {:?}",
            d.end
        );
    }
    // a stream that ends short: given, then refused; Exact counts the step, ExactToInput the output before it
    let d = drive(InflateFactory::new(held(&stream), n + 1, End::Exact, "t"), &cx);
    assert!(d.out == data);
    assert!(
        matches!(d.end, Err(IoError::Decode { produced, .. }) if produced == n),
        "{:?}",
        d.end
    );
    let d = drive(InflateFactory::new(held(&stream), n + 1, End::ExactToInput, "t"), &cx);
    assert!(d.out == data);
    assert!(matches!(d.end, Err(IoError::Decode { produced: 0, .. })), "{:?}", d.end);
    // an input cut short: the decoder reports it under both
    let cut = &stream[..stream.len() / 2];
    for end in [End::Exact, End::ExactToInput] {
        let d = drive(InflateFactory::new(held(cut), n, end, "t"), &cx);
        assert!(
            matches!(d.end, Err(IoError::UnexpectedEof { .. })),
            "{end:?}: {:?}",
            d.end
        );
    }
    // no input at all: the decoder's word under Exact, the producer's (after a tick) under ExactToInput
    let d = drive(InflateFactory::new(held(&[]), n, End::Exact, "empty.exact"), &cx);
    assert!(matches!(d.end, Err(IoError::UnexpectedEof { .. })), "{:?}", d.end);
    let d = drive(InflateFactory::new(held(&[]), n, End::ExactToInput, "empty.input"), &cx);
    assert_eq!(
        d.end,
        Err(IoError::Decode {
            codec: "deflate",
            input_offset: 0,
            produced: 0
        })
    );
    let ticks = cx.0.borrow();
    assert!(!ticks.iter().any(|t| t.0 == "empty.exact"));
    assert_eq!(ticks.iter().filter(|t| t.0 == "empty.input").count(), 1);
}

#[test]
fn a_cut_drops_its_skip_and_stops_at_its_length() {
    let data = text(22, 5_000);
    let stream = sdeflate::raw_fixed(&[], &data);
    let n = data.len() as u64;
    let cx = Ticks::default();
    let mut f = InflateFactory::new(held(&stream), 3_000, End::Cut { skip: 100 }, "t");
    assert_eq!(f.build(&cx).unwrap().final_len(), 2_900);
    let d = drive(f, &cx);
    assert_eq!(d.end, Ok(()));
    assert!(d.out == data[100..3_000]);
    // a stream that ends short of the length: given, then refused, counting it
    let d = drive(
        InflateFactory::new(held(&stream), n + 10, End::Cut { skip: 100 }, "t"),
        &cx,
    );
    assert!(d.out == data[100..]);
    assert!(
        matches!(d.end, Err(IoError::Decode { produced, .. }) if produced == n),
        "{:?}",
        d.end
    );
    // the input fed as if more followed: one that ends first is the producer's refusal, where it ended
    let cut = &stream[..stream.len() / 2];
    let d = drive(InflateFactory::new(held(cut), n, End::Cut { skip: 0 }, "t"), &cx);
    assert!(
        matches!(d.end, Err(IoError::Decode { input_offset, .. }) if input_offset == cut.len() as u64),
        "{:?}",
        d.end
    );
    let d = drive(InflateFactory::new(held(&[]), n, End::Cut { skip: 0 }, "t"), &cx);
    assert!(
        matches!(
            d.end,
            Err(IoError::Decode {
                input_offset: 0,
                produced: 0,
                ..
            })
        ),
        "{:?}",
        d.end
    );
}

#[test]
fn a_chain_concatenates_its_streams() {
    let (a, b) = (text(23, 70_000), text(24, 1_200_000));
    let (sa, sb) = (sdeflate::raw_fixed(&[], &a), sdeflate::stored_blocks(&b, true));
    let mut file = vec![0xEE; 5];
    file.extend_from_slice(&sa);
    let ra = 5..file.len() as u64;
    file.extend_from_slice(&[0; 8]);
    let at = file.len() as u64;
    file.extend_from_slice(&sb);
    let rb = at..file.len() as u64;
    file.extend_from_slice(&[0; 8]);
    let n = (a.len() + b.len()) as u64;
    let cx = Ticks::default();
    let d = drive(
        InflateFactory::chain(held(&file), vec![ra.clone(), rb.clone()], n, "t"),
        &cx,
    );
    assert_eq!(d.end, Ok(()));
    assert!(d.out[..a.len()] == a[..] && d.out[a.len()..] == b[..]);
    let d = drive(InflateFactory::chain(held(&file), vec![ra, rb], n + 1, "t"), &cx);
    assert!(
        matches!(d.end, Err(IoError::Decode { produced, .. }) if produced == n),
        "{:?}",
        d.end
    );
}

#[test]
fn read_from_finds_where_a_stream_in_a_source_ends() {
    let data = text(25, 150_000);
    let stream = sdeflate::raw_fixed(&[], &data);
    let mut file = b"head".to_vec();
    file.extend_from_slice(&stream);
    file.extend_from_slice(b"trailer!");
    let d = DefaultCtx::with_limits(Limits::desktop());
    let read = |file: &[u8], l: &CodecLimits| {
        let mut inf = Inflater::new(l).unwrap();
        let mut out = Vec::new();
        let end = inf
            .read_from(&held(file), 4, &d.ctx(), Stage("t.walk"), &mut |p| {
                out.extend_from_slice(p)
            })
            .unwrap();
        (end, out, inf.produced())
    };
    let (end, out, produced) = read(&file, &CodecLimits::default());
    assert_eq!(end, SourceEnd::At(4 + stream.len() as u64));
    assert!(out == data);
    assert_eq!(produced, data.len() as u64);
    // the source ends inside the stream: the decoder's truncation, on the last read
    let (end, _, _) = read(&file[..4 + stream.len() / 2], &CodecLimits::default());
    assert!(
        matches!(
            end,
            SourceEnd::Failed {
                error: CodecError::Truncated { .. },
                ..
            }
        ),
        "{end:?}"
    );
    // a reserved block type, and an output past the limit
    let (end, _, _) = read(b"head\x07\x00\x00", &CodecLimits::default());
    assert!(
        matches!(
            end,
            SourceEnd::Failed {
                at: 4,
                error: CodecError::Corrupt { .. }
            }
        ),
        "{end:?}"
    );
    let (end, _, _) = read(&file, &limits(1_000));
    assert!(
        matches!(
            end,
            SourceEnd::Failed {
                error: CodecError::OutputLimit { .. },
                ..
            }
        ),
        "{end:?}"
    );
}

// ---- MSZIP ----------------------------------------------------------------------------------------------------

fn folder_r(blocks: &[smszip::MszipBlock], l: &CodecLimits) -> Result<Vec<u8>, CodecError> {
    let mut d = MszipDecoder::new(l)?;
    let mut out = Vec::new();
    for b in blocks {
        d.decode_block(&b.data, b.uncompressed, &mut |p| {
            out.extend_from_slice(p);
            Ok(())
        })?;
    }
    Ok(out)
}

#[test]
fn mszip_carries_the_window_across_per_block_resets() {
    let data = text(6, 200_000);
    let blocks = smszip::blocks(&data, 32 * 1024, smszip::BlockCoding::Fixed);
    let cross: usize = blocks.iter().map(|b| b.cross_refs).sum();
    assert!(
        cross > 100 && blocks[1].cross_refs > 0,
        "the fixture must reach into earlier blocks ({cross})"
    );
    let l = CodecLimits::default();
    assert_eq!(folder_r(&blocks, &l).unwrap(), data);
    // negative controls: without the carried window a block that reaches back cannot be reproduced
    let second = &blocks[1];
    let mut fresh = MszipDecoder::new(&l).unwrap();
    let mut out = Vec::new();
    let r = fresh.decode_block(&second.data, second.uncompressed, &mut |p| {
        out.extend_from_slice(p);
        Ok(())
    });
    assert!(r.is_err() || out != data[32 * 1024..64 * 1024]);
    // and one continuous inflater stops after the first block's BFINAL
    let mut joined = Vec::new();
    for b in &blocks {
        joined.extend_from_slice(&b.data[2..]);
    }
    let (one, _) = inflate_all(&joined, &l).unwrap();
    assert_eq!(one.len(), 32 * 1024);
}

#[test]
fn mszip_errors_are_typed() {
    let data = text(8, 40_000);
    let blocks = smszip::blocks(&data, 20_000, smszip::BlockCoding::Fixed);
    let b0 = &blocks[0];
    let l = CodecLimits::default();
    let fresh = || MszipDecoder::new(&l).unwrap();
    assert_eq!(
        fresh().decode_block(&b0.data[2..], b0.uncompressed, &mut discard),
        Err(CodecError::BadSignature { codec: CodecId::MSZIP })
    );
    for n in [b0.uncompressed - 1, b0.uncompressed + 1] {
        let r = fresh().decode_block(&b0.data, n, &mut discard);
        assert!(matches!(r, Err(CodecError::LengthMismatch { .. })), "{n}: {r:?}");
    }
    let r = fresh().decode_block(&b0.data[..b0.data.len() / 2], b0.uncompressed, &mut discard);
    assert!(matches!(r, Err(CodecError::Truncated { .. })), "{r:?}");
    let r = fresh().decode_block(&b0.data, 40_000, &mut discard);
    assert!(matches!(r, Err(CodecError::BadParams { .. })), "{r:?}");
    let r = MszipDecoder::new(&limits(1000))
        .unwrap()
        .decode_block(&b0.data, b0.uncompressed, &mut discard);
    assert!(matches!(r, Err(CodecError::OutputLimit { limit: 1000, .. })), "{r:?}");
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 32, ..ProptestConfig::default() })]

    /// The ring decoder gives the input back for any block size and coding.
    #[test]
    fn mszip_decodes_any_folder(
        seed in any::<u64>(),
        len in 0usize..80_000,
        block in 1usize..=32_768,
        coding in 0usize..3,
        random in any::<bool>(),
    ) {
        let mut rng = Rng::seeded(seed);
        let data = if random { rng.bytes(len) } else { rng.text(len) };
        let block = block.max(len / 48 + 1).min(32_768);
        let coding = [smszip::BlockCoding::Fixed, smszip::BlockCoding::Stored, smszip::BlockCoding::Alternate][coding];
        let blocks = smszip::blocks(&data, block, coding);
        let l = CodecLimits::default();
        prop_assert_eq!(folder_r(&blocks, &l).unwrap(), data);
    }

    /// Hostile input: every decoder returns, none panics, none exceeds its limit.
    #[test]
    fn hostile_bytes_never_panic(bytes in proptest::collection::vec(any::<u8>(), 0..2048), n in 0u16..=40_000) {
        let l = limits(1 << 20);
        if let Ok((out, _)) = inflate_all(&bytes, &l) {
            prop_assert!(out.len() <= 1 << 20);
        }
        let mut ck = b"CK".to_vec();
        ck.extend_from_slice(&bytes);
        let _ = MszipDecoder::new(&l).unwrap().decode_block(&ck, n, &mut discard);
        let _ = is_file(&bytes);
        let props = LzmaProps { props: 0x5D, dict_size: 1 << 16 };
        let _ = decode_exact(props, &bytes, u64::from(n), &l);
    }
}

// ---- InstallShield chunks -------------------------------------------------------------------------------------

/// Every chunk of a compressed file inflated in order, each from a fresh state: the bytes, the chunks, and the chunks
/// with input after their final block.
fn is_file(stream: &[u8]) -> Result<(Vec<u8>, usize, usize), CodecError> {
    let ranges = is_chunk::split_chunks(stream)?;
    let mut out = Vec::new();
    let mut trailing = 0;
    for r in &ranges {
        let rep = is_chunk::inflate_chunk(&stream[r.clone()], &mut out)?;
        trailing += usize::from(rep.trailing > 0);
        if out.len() > 1 << 20 {
            break;
        }
    }
    Ok((out, ranges.len(), trailing))
}

#[test]
fn is_chunks_decode_independently_without_a_nul() {
    let data = text(9, 100_000);
    for coding in [
        sis::ChunkCoding::Fixed,
        sis::ChunkCoding::Stored,
        sis::ChunkCoding::Miniz(6),
    ] {
        let stream = sis::stream(&data, coding);
        let (out, chunks, trailing) = is_file(&stream).unwrap();
        assert_eq!(out, data, "{coding:?}");
        assert_eq!(chunks, data.len().div_ceil(CHUNK_OUT));
        assert_eq!(trailing, 0);
    }
}

#[test]
fn bytes_after_a_chunks_final_block_are_reported_not_needed() {
    let data = text(10, 70_000);
    let stream = sis::stream(&data, sis::ChunkCoding::Fixed);
    let ranges = is_chunk::split_chunks(&stream).unwrap();
    // a writer that pads each chunk with a NUL: the decoder neither needs nor rejects it, it reports it
    let mut padded = Vec::new();
    for r in &ranges {
        padded.extend_from_slice(&u16::try_from(r.len() + 1).unwrap().to_le_bytes());
        padded.extend_from_slice(&stream[r.clone()]);
        padded.push(0);
    }
    let (out, _, trailing) = is_file(&padded).unwrap();
    assert_eq!(out, data);
    assert_eq!(trailing, ranges.len());
    let mut out = Vec::new();
    let one = is_chunk::inflate_chunk(&padded[2..2 + ranges[0].len() + 1], &mut out).unwrap();
    assert_eq!((one.produced, one.trailing, out.len()), (CHUNK_OUT, 1, CHUNK_OUT));
}

#[test]
fn is_chunk_errors_are_typed() {
    let data = text(11, 70_000);
    let stream = sis::stream(&data, sis::ChunkCoding::Fixed);
    let ranges = is_chunk::split_chunks(&stream).unwrap();
    // a chunk cut short has no final block
    let mut out = Vec::new();
    let r = is_chunk::inflate_chunk(&stream[ranges[0].start..ranges[0].end - 10], &mut out);
    assert!(matches!(r, Err(CodecError::Truncated { .. })), "{r:?}");
    // a length running past the end
    assert!(matches!(
        is_chunk::split_chunks(&[0xFF, 0x00, 1, 2]),
        Err(CodecError::Truncated { .. })
    ));
    assert!(matches!(
        is_chunk::split_chunks(&[0x01]),
        Err(CodecError::Truncated { .. })
    ));
}

// ---- LZMA -----------------------------------------------------------------------------------------------------

fn dpc_fixture(seed: u64) -> (sdpc::Dpc, Vec<u8>) {
    let mut rng = Rng::seeded(seed);
    let members = vec![
        sdpc::Member {
            name: "a.txt".into(),
            data: rng.text(50_000),
        },
        sdpc::Member {
            name: "b & c.bin".into(),
            data: rng.bytes(3_000),
        },
        sdpc::Member {
            name: "d.txt".into(),
            data: rng.text(70_000),
        },
    ];
    let payload = members.iter().flat_map(|m| m.data.iter().copied()).collect();
    (sdpc::build(&members, 1 << 16), payload)
}

#[test]
fn lzma_decodes_exactly_the_declared_size() {
    let (d, payload) = dpc_fixture(12);
    let props = LzmaProps::parse(&d.bytes).unwrap();
    assert_eq!((props.props, props.dict_size), (d.props, d.dict_size));
    let stream = &d.bytes[d.stream_offset..];
    let l = CodecLimits::default();
    let (out, used) = decode_exact(props, stream, d.total, &l).unwrap();
    assert_eq!(out, payload);
    assert!(used <= stream.len());
    assert_eq!(decode_exact(props, &[], 0, &l).unwrap().0, Vec::<u8>::new());
}

#[test]
fn lzma_streams_in_any_slicing() {
    let (d, payload) = dpc_fixture(13);
    let props = LzmaProps::parse(&d.bytes).unwrap();
    let stream = &d.bytes[d.stream_offset..];
    for (in_step, out_step) in [(1usize, 3usize), (7, 100), (4096, 65_536), (stream.len(), 1 << 20)] {
        let mut dec = LzmaDecoder::new(props, d.total, &CodecLimits::default()).unwrap();
        let mut out = Vec::new();
        let mut buf = vec![0u8; out_step];
        let (mut pos, mut idle) = (0usize, 0u32);
        while !dec.is_done() {
            let end = (pos + in_step).min(stream.len());
            let s = dec.decode(&stream[pos..end], &mut buf, end == stream.len()).unwrap();
            out.extend_from_slice(&buf[..s.produced]);
            pos += s.consumed;
            idle = if s.consumed == 0 && s.produced == 0 {
                idle + 1
            } else {
                0
            };
            assert!(idle < 3, "the decoder stalled ({in_step}, {out_step})");
        }
        assert_eq!(out, payload, "({in_step}, {out_step})");
        assert_eq!(dec.produced(), d.total);
    }
}

#[test]
fn lzma_never_succeeds_short() {
    let (d, _) = dpc_fixture(14);
    let props = LzmaProps::parse(&d.bytes).unwrap();
    let stream = &d.bytes[d.stream_offset..];
    let l = CodecLimits::default();
    let r = decode_exact(props, &stream[..stream.len() - 100], d.total, &l).map(|(o, _)| o.len());
    assert!(matches!(r, Err(CodecError::Truncated { .. })), "{r:?}");
    // a declared size past the stream's end: the input runs out, a typed error, not garbage
    let r = decode_exact(props, stream, d.total + 1_000_000, &l).map(|(o, _)| o.len());
    assert!(matches!(r, Err(CodecError::Truncated { .. })), "{r:?}");
    // the streaming decoder says the same
    let mut dec = LzmaDecoder::new(props, d.total, &l).unwrap();
    let mut buf = vec![0u8; d.total as usize];
    let first = dec.decode(&stream[..stream.len() / 2], &mut buf, false).unwrap();
    let mut r = dec
        .decode(&stream[first.consumed..stream.len() - 100], &mut buf, true)
        .map(|_| ());
    for _ in 0..4 {
        if r.is_ok() {
            r = dec.decode(&[], &mut buf, true).map(|_| ());
        }
    }
    assert!(matches!(r, Err(CodecError::Truncated { .. })), "{r:?}");
}

#[test]
fn lzma_charges_the_dictionary_before_allocating() {
    let (d, _) = dpc_fixture(15);
    let props = LzmaProps::parse(&d.bytes).unwrap();
    let stream = &d.bytes[d.stream_offset..];
    let tight = CodecLimits {
        output: u64::MAX,
        working_set: 64 * 1024,
    };
    assert!(matches!(
        decode_exact(props, stream, d.total, &tight),
        Err(CodecError::WorkingSet { .. })
    ));
    assert!(matches!(
        LzmaDecoder::new(props, d.total, &tight),
        Err(CodecError::WorkingSet { .. })
    ));
    let r = decode_exact(props, stream, d.total, &limits(d.total - 1));
    assert!(matches!(r, Err(CodecError::OutputLimit { .. })));
    // a 64 MiB dictionary on a small member costs the member, not the dictionary
    let big = LzmaProps {
        props: 0x5D,
        dict_size: 64 << 20,
    };
    assert!(big.working_set(1000) < 64 * 1024);
}

// ---- LZX, limits and the error channels -----------------------------------------------------------------------

#[test]
fn lzx_checks_its_window_and_names_its_feature() {
    assert!(matches!(LzxDecoder::new(14), Err(CodecError::BadParams { .. })));
    assert!(matches!(LzxDecoder::new(22), Err(CodecError::BadParams { .. })));
    #[cfg(not(feature = "lzx"))]
    assert_eq!(
        LzxDecoder::new(21).unwrap_err(),
        CodecError::Unsupported {
            codec: CodecId::LZX,
            missing_feature: Some("lzx"),
        }
    );
    #[cfg(feature = "lzx")]
    {
        // block type 0 is invalid: a typed error (or a caught assertion), and the decoder stays failed
        let mut d = LzxDecoder::new(21).unwrap();
        let zeros = [0u8; 64];
        assert!(matches!(
            d.decode_block(&zeros, 100, &mut discard),
            Err(CodecError::Corrupt { .. })
        ));
        assert!(matches!(
            d.decode_block(&zeros, 100, &mut discard),
            Err(CodecError::Corrupt { .. })
        ));
    }
}

#[test]
fn codec_limits_follow_the_operation_limits() {
    let web = Limits::web();
    let l = CodecLimits::from_limits(&web);
    assert_eq!((l.output, l.working_set), (web.node_bytes, web.decoder_working_set));
    assert_eq!(CodecLimits::default(), CodecLimits::from_limits(&Limits::desktop()));
}

#[test]
fn codec_errors_map_to_the_error_channel() {
    let f = FormatId::new("archive.zip");
    let cases = [
        (
            CodecError::Truncated {
                codec: CodecId::MSZIP,
                produced: 10,
                expected: 30,
            },
            StatusCode::Format,
        ),
        (
            CodecError::Corrupt {
                codec: CodecId::DEFLATE,
                input_offset: 1,
                produced: 0,
            },
            StatusCode::Format,
        ),
        (
            CodecError::WorkingSet {
                codec: CodecId::LZMA_ALONE,
                needed: 9,
                limit: 8,
            },
            StatusCode::Limit,
        ),
        (
            CodecError::OutputLimit {
                codec: CodecId::IS_CHUNK,
                limit: 8,
            },
            StatusCode::Limit,
        ),
        (CodecError::NoMem { wanted: 8 }, StatusCode::NoMem),
        (
            CodecError::Unsupported {
                codec: CodecId::LZX,
                missing_feature: Some("lzx"),
            },
            StatusCode::FeatureDisabled,
        ),
    ];
    for (e, status) in cases {
        assert_eq!(e.clone().into_format_error(f, 0).status(), status, "{e}");
    }
    let io: IoError = CodecError::Corrupt {
        codec: CodecId::LZMA_ALONE,
        input_offset: 9,
        produced: 4,
    }
    .into();
    assert_eq!(
        io,
        IoError::Decode {
            codec: "lzma-alone",
            input_offset: 9,
            produced: 4,
        }
    );
    assert_eq!(Error::from(io).status(), StatusCode::Format);
    let io: IoError = CodecError::Truncated {
        codec: CodecId::MSZIP,
        produced: 4,
        expected: 10,
    }
    .into();
    assert!(matches!(io, IoError::UnexpectedEof { wanted: 6, .. }));
    // a producer places a decode failure in its own input and output; anything else is as `From` says
    let corrupt = CodecError::Corrupt {
        codec: CodecId::MSZIP,
        input_offset: 9,
        produced: 4,
    };
    assert_eq!(
        corrupt.into_io_error(100, 70_000),
        IoError::Decode {
            codec: "mszip",
            input_offset: 100,
            produced: 70_000,
        }
    );
    let limit = CodecError::OutputLimit {
        codec: CodecId::MSZIP,
        limit: 8,
    };
    assert_eq!(limit.clone().into_io_error(100, 70_000), IoError::from(limit));
}
