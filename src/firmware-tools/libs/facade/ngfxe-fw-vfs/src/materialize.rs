// SPDX-License-Identifier: MPL-2.0

//! Sources that decode: [`Materialized`] drives a format's [`Producer`] into a store of 1 MiB blocks (memory below the
//! spill threshold, one spill extent above it) with a high-water mark, and [`ChunkIndexed`] reads InstallShield
//! compressed files chunk by chunk. Both know their final length up front, charge it before decoding, and turn every
//! decode failure into a typed [`IoError`].
//!
//! A decoded source keeps every block it decodes: full random access, what interactive sessions and extraction use.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use ngfxe_bytes::{Cost, DriveCtx, IoError, ReadAt, Source, SourceUid};
use ngfxe_fw_codec::is_chunk;
use ngfxe_fw_core::entry::{ChunkedSpec, EntrySource, Produced, Producer, ProducerFactory, StreamSpec};
use ngfxe_fw_core::{Cancel, CodecId, Error, Limits};

use crate::host::{SpillExtent, SpillStore};

/// The block size of a memory store.
const BLOCK: u64 = 1 << 20;

/// The per-session materialisation budget: the limits and the bytes currently charged.
#[derive(Debug)]
pub(crate) struct Accounting {
    limits: Limits,
    used: AtomicU64,
}

impl Accounting {
    /// A budget under `limits`.
    #[must_use]
    pub(crate) fn new(limits: Limits) -> Self {
        Accounting {
            limits,
            used: AtomicU64::new(0),
        }
    }

    fn charge(&self, limits: &Limits, what: &'static str, bytes: u64) -> Result<(), IoError> {
        match what {
            "materialised" => {
                if bytes > limits.node_bytes {
                    return Err(IoError::LimitExceeded {
                        what: "node_bytes",
                        limit: limits.node_bytes,
                    });
                }
                let before = self.used.fetch_add(bytes, Ordering::Relaxed);
                if before.saturating_add(bytes) > limits.session_bytes {
                    self.used.fetch_sub(bytes, Ordering::Relaxed);
                    return Err(IoError::LimitExceeded {
                        what: "session_bytes",
                        limit: limits.session_bytes,
                    });
                }
                Ok(())
            }
            "decoder_working_set" if bytes > limits.decoder_working_set => Err(IoError::LimitExceeded {
                what: "decoder_working_set",
                limit: limits.decoder_working_set,
            }),
            _ => Ok(()),
        }
    }

    fn release(&self, what: &'static str, bytes: u64) {
        if what == "materialised" {
            let _ = self
                .used
                .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |u| Some(u.saturating_sub(bytes)));
        }
    }
}

/// A [`DriveCtx`] over a session budget, optionally cancellable, under the operation's limits.
pub(crate) struct BudgetDrive<'a> {
    acct: &'a Accounting,
    limits: &'a Limits,
    cancel: Option<&'a Cancel>,
}

impl<'a> BudgetDrive<'a> {
    /// Charges to `acct` under `limits`, cancelled through `cancel`.
    #[must_use]
    pub(crate) fn new(acct: &'a Accounting, limits: &'a Limits, cancel: Option<&'a Cancel>) -> Self {
        BudgetDrive { acct, limits, cancel }
    }
}

impl DriveCtx for BudgetDrive<'_> {
    fn cancelled(&self) -> bool {
        self.cancel.is_some_and(Cancel::is_cancelled)
    }

    fn progress(&self, _stage: &'static str, _done: u64, _total: u64) {}

    fn charge(&self, what: &'static str, bytes: u64) -> Result<(), IoError> {
        self.acct.charge(self.limits, what, bytes)
    }

    fn release(&self, what: &'static str, bytes: u64) {
        self.acct.release(what, bytes);
    }
}

/// What a decoding source needs from its session.
#[derive(Clone)]
pub(crate) struct MatEnv {
    /// The session budget.
    pub(crate) acct: Arc<Accounting>,
    /// Where streams at or above `spill_threshold` are stored.
    pub(crate) spill: Arc<dyn SpillStore>,
    /// The size from which a stream is spilled.
    pub(crate) spill_threshold: u64,
    /// The new source's id.
    pub(crate) uid: SourceUid,
}

/// Turns what a container returned for an entry into a readable source. A window of a shared stream needs its
/// container, so the session resolves [`EntrySource::Shared`] itself and never passes it here.
///
/// # Errors
/// [`Error::Unsupported`] for a chunked codec other than InstallShield chunks, and for a shared-stream window
/// outside its container.
pub(crate) fn materialize(src: EntrySource, env: &MatEnv) -> Result<Source, Error> {
    match src {
        EntrySource::Bytes(s) => Ok(s),
        EntrySource::Stream(spec) => Ok(Arc::new(Materialized::new(spec, env))),
        EntrySource::Chunked(spec) => Ok(Arc::new(ChunkIndexed::new(spec, env.uid)?)),
        EntrySource::Shared { .. } => Err(Error::unsupported(
            None,
            "a shared-stream window outside the container that owns the stream",
        )),
    }
}

enum Slot {
    Unbuilt,
    Live(Box<dyn Producer>),
    Done,
    Failed(IoError),
}

struct State {
    factory: Box<dyn ProducerFactory>,
    slot: Slot,
    pending: Vec<u8>,
    produced: u64,
    charged: bool,
}

enum Store {
    Segments(Mutex<Vec<Option<Arc<[u8]>>>>),
    Spill(Mutex<Option<Arc<dyn SpillExtent>>>),
}

/// A progressive stream: readable below its high-water mark without the producer lock; a read beyond it drives the
/// producer under that lock. Blocks are published whole and immutable, so every output byte is copied once into the
/// store.
pub struct Materialized {
    len: u64,
    codec: CodecId,
    hwm: AtomicU64,
    store: Store,
    spill: Arc<dyn SpillStore>,
    state: Mutex<State>,
    acct: Arc<Accounting>,
    uid: SourceUid,
}

impl std::fmt::Debug for Materialized {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Materialized")
            .field("len", &self.len)
            .field("codec", &self.codec)
            .field("hwm", &self.hwm.load(Ordering::Relaxed))
            .finish_non_exhaustive()
    }
}

impl Materialized {
    /// A stream of `spec.len` bytes; nothing is decoded until the first read or drive.
    #[must_use]
    pub(crate) fn new(spec: StreamSpec, env: &MatEnv) -> Self {
        let store = if spec.len >= env.spill_threshold {
            Store::Spill(Mutex::new(None))
        } else {
            Store::Segments(Mutex::new(Vec::new()))
        };
        Materialized {
            len: spec.len,
            codec: spec.codec,
            hwm: AtomicU64::new(0),
            store,
            spill: Arc::clone(&env.spill),
            state: Mutex::new(State {
                factory: spec.factory,
                slot: Slot::Unbuilt,
                pending: Vec::new(),
                produced: 0,
                charged: false,
            }),
            acct: Arc::clone(&env.acct),
            uid: env.uid,
        }
    }

    fn publish(&self, block: Vec<u8>) -> Result<(), IoError> {
        let at = self.hwm.load(Ordering::Acquire);
        let n = block.len() as u64;
        match &self.store {
            Store::Segments(blocks) => {
                let mut b = blocks.lock().unwrap_or_else(PoisonError::into_inner);
                b.push(Some(Arc::from(block)));
            }
            Store::Spill(ext) => {
                let e = ext.lock().unwrap_or_else(PoisonError::into_inner).clone();
                match e {
                    Some(e) => e.write_at(at, &block)?,
                    None => {
                        return Err(IoError::Backend {
                            code: -1,
                            message: "spill extent missing".into(),
                        });
                    }
                }
            }
        }
        self.hwm.store(at.saturating_add(n), Ordering::Release);
        Ok(())
    }

    fn first_drive(&self, st: &mut State, cx: &dyn DriveCtx) -> Result<(), IoError> {
        if !st.charged {
            cx.charge("materialised", self.len)?;
            st.charged = true;
            match &self.store {
                Store::Segments(blocks) => {
                    let n = usize::try_from(self.len.div_ceil(BLOCK)).unwrap_or(usize::MAX);
                    blocks
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .try_reserve_exact(n)
                        .map_err(|_| IoError::NoMem { wanted: self.len })?;
                }
                Store::Spill(ext) => {
                    let e = self.spill.alloc(self.len).map_err(|e| match e {
                        Error::NoMem { wanted } => IoError::NoMem { wanted },
                        other => IoError::Backend {
                            code: -1,
                            message: other.to_string().into_boxed_str(),
                        },
                    })?;
                    *ext.lock().unwrap_or_else(PoisonError::into_inner) = Some(Arc::from(e));
                }
            }
        }
        let p = st.factory.build(cx)?;
        cx.charge("decoder_working_set", p.working_set())?;
        st.slot = Slot::Live(p);
        Ok(())
    }

    fn drive_to(&self, upto: u64, cx: &dyn DriveCtx) -> Result<(), IoError> {
        let target = upto.min(self.len);
        if self.hwm.load(Ordering::Acquire) >= target {
            return Ok(());
        }
        let mut st = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        loop {
            if self.hwm.load(Ordering::Acquire) >= target {
                return Ok(());
            }
            if cx.cancelled() {
                return Err(IoError::Cancelled);
            }
            match std::mem::replace(&mut st.slot, Slot::Unbuilt) {
                Slot::Failed(e) => {
                    st.slot = Slot::Failed(e.clone());
                    return Err(e);
                }
                Slot::Done => {
                    st.slot = Slot::Done;
                    return Err(IoError::UnexpectedEof {
                        offset: self.hwm.load(Ordering::Acquire),
                        wanted: target.saturating_sub(self.hwm.load(Ordering::Acquire)),
                        len: self.len,
                    });
                }
                Slot::Unbuilt => {
                    if let Err(e) = self.first_drive(&mut st, cx) {
                        if !matches!(e, IoError::Cancelled | IoError::KeyRequired { .. }) {
                            st.slot = Slot::Failed(e.clone());
                        }
                        return Err(e);
                    }
                }
                Slot::Live(mut p) => {
                    let r = self.produce_once(&mut st, p.as_mut(), cx);
                    match r {
                        Ok(Produced::More) => st.slot = Slot::Live(p),
                        Ok(Produced::Done) => st.slot = Slot::Done,
                        Err(IoError::Cancelled) => {
                            st.slot = Slot::Live(p);
                            return Err(IoError::Cancelled);
                        }
                        Err(e) => {
                            st.slot = Slot::Failed(e.clone());
                            return Err(e);
                        }
                    }
                }
            }
        }
    }

    fn produce_once(&self, st: &mut State, p: &mut dyn Producer, cx: &dyn DriveCtx) -> Result<Produced, IoError> {
        let len = self.len;
        let stage = p.stage();
        let State { pending, produced, .. } = st;
        let r = p.produce(
            &mut |piece: &[u8]| {
                if produced.saturating_add(piece.len() as u64) > len {
                    return Err(IoError::Decode {
                        codec: "declared-length",
                        input_offset: 0,
                        produced: *produced,
                    });
                }
                pending.try_reserve(piece.len()).map_err(|_| IoError::NoMem {
                    wanted: piece.len() as u64,
                })?;
                pending.extend_from_slice(piece);
                *produced = produced.saturating_add(piece.len() as u64);
                Ok(())
            },
            cx,
        )?;
        // publish whole blocks, and the final partial block when the stream is complete
        while pending.len() as u64 >= BLOCK || (r == Produced::Done && !pending.is_empty()) {
            let n = usize::try_from(BLOCK).unwrap_or(usize::MAX).min(pending.len());
            let rest = pending.split_off(n);
            let block = std::mem::replace(pending, rest);
            self.publish(block)?;
            cx.progress(stage, self.hwm.load(Ordering::Acquire), len);
        }
        if r == Produced::Done && *produced != len {
            return Err(IoError::UnexpectedEof {
                offset: *produced,
                wanted: len.saturating_sub(*produced),
                len,
            });
        }
        if r == Produced::Done
            && let Store::Spill(ext) = &self.store
            && let Some(e) = ext.lock().unwrap_or_else(PoisonError::into_inner).as_ref()
        {
            e.seal();
        }
        Ok(r)
    }
}

impl Drop for Materialized {
    fn drop(&mut self) {
        let charged = match self.state.get_mut() {
            Ok(s) => s.charged,
            Err(p) => p.into_inner().charged,
        };
        if charged {
            self.acct.release("materialised", self.len);
        }
    }
}

impl ReadAt for Materialized {
    fn len(&self) -> u64 {
        self.len
    }

    fn read_at(&self, off: u64, buf: &mut [u8]) -> Result<usize, IoError> {
        if off >= self.len || buf.is_empty() {
            return Ok(0);
        }
        let end = off.saturating_add(buf.len() as u64).min(self.len);
        if end > self.hwm.load(Ordering::Acquire) {
            let limits = self.acct.limits;
            self.drive_to(end, &BudgetDrive::new(&self.acct, &limits, None))?;
        }
        let n = usize::try_from(end.saturating_sub(off)).unwrap_or(usize::MAX);
        match &self.store {
            Store::Segments(blocks) => {
                let mut done = 0usize;
                while done < n {
                    let at = off.saturating_add(done as u64);
                    let k = usize::try_from(at / BLOCK).unwrap_or(usize::MAX);
                    let block = blocks
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .get(k)
                        .cloned()
                        .flatten();
                    let Some(block) = block else {
                        return Err(IoError::UnexpectedEof {
                            offset: at,
                            wanted: n.saturating_sub(done) as u64,
                            len: self.len,
                        });
                    };
                    let inner = usize::try_from(at % BLOCK).unwrap_or(0);
                    let src = block.get(inner..).unwrap_or_default();
                    let take = src.len().min(n.saturating_sub(done));
                    if let (Some(d), Some(s)) = (buf.get_mut(done..done.saturating_add(take)), src.get(..take)) {
                        d.copy_from_slice(s);
                    }
                    if take == 0 {
                        break;
                    }
                    done = done.saturating_add(take);
                }
                Ok(done)
            }
            Store::Spill(ext) => {
                let e = ext.lock().unwrap_or_else(PoisonError::into_inner).clone();
                let Some(e) = e else {
                    return Ok(0);
                };
                e.read_at(off, buf.get_mut(..n).unwrap_or_default())
            }
        }
    }

    fn cost(&self) -> Cost {
        Cost::Decode
    }

    fn drive(&self, upto: u64, cx: &dyn DriveCtx) -> Result<(), IoError> {
        self.drive_to(upto, cx)
    }

    fn uid(&self) -> Option<SourceUid> {
        Some(self.uid)
    }
}

/// An InstallShield compressed file: a lazily built index of `u16le`-length chunks, each an independent raw DEFLATE
/// stream of 32,768 output bytes (the last shorter), inflated on demand with a fresh state and cached (four chunks).
pub struct ChunkIndexed {
    input: Source,
    len: u64,
    index: OnceLock<Result<ChunkTable, IoError>>,
    cache: Mutex<VecDeque<(usize, Arc<[u8]>)>>,
    uid: SourceUid,
}

impl std::fmt::Debug for ChunkIndexed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ChunkIndexed")
            .field("len", &self.len)
            .finish_non_exhaustive()
    }
}

/// Chunk `k`: its data offset in the input and its length.
type ChunkTable = Arc<[(u64, u16)]>;

const CHUNK: u64 = is_chunk::CHUNK_OUT as u64;
const IS: &str = "is-chunk";

/// Where chunk `k`'s expanded bytes start in the file: a chunk of a position below the file's length, so never past it.
fn chunk_start(k: usize) -> u64 {
    (k as u64).saturating_mul(CHUNK)
}

impl ChunkIndexed {
    /// A file of `spec.len` expanded bytes over `spec.input`.
    ///
    /// # Errors
    /// [`Error::Unsupported`] for another codec or chunk size.
    pub(crate) fn new(spec: ChunkedSpec, uid: SourceUid) -> Result<Self, Error> {
        if spec.codec != CodecId::IS_CHUNK || u64::from(spec.chunk_out) != CHUNK {
            return Err(Error::unsupported(
                None,
                "chunked streams other than InstallShield's 32 KiB chunks",
            ));
        }
        Ok(ChunkIndexed {
            input: spec.input,
            len: spec.len,
            index: OnceLock::new(),
            cache: Mutex::new(VecDeque::new()),
            uid,
        })
    }

    fn index(&self) -> Result<ChunkTable, IoError> {
        self.index
            .get_or_init(|| {
                let mut out = Vec::new();
                let total = self.input.len();
                let mut pos = 0u64;
                while pos < total {
                    let mut l = [0u8; 2];
                    self.input.read_exact_at(pos, &mut l)?;
                    let n = u16::from_le_bytes(l);
                    let data = pos.saturating_add(2);
                    if data.saturating_add(u64::from(n)) > total {
                        return Err(IoError::UnexpectedEof {
                            offset: data,
                            wanted: u64::from(n),
                            len: total,
                        });
                    }
                    out.try_reserve(1).map_err(|_| IoError::NoMem { wanted: 16 })?;
                    out.push((data, n));
                    pos = data.saturating_add(u64::from(n));
                }
                if out.len() as u64 != self.len.div_ceil(CHUNK) {
                    return Err(IoError::Decode {
                        codec: IS,
                        input_offset: 0,
                        produced: 0,
                    });
                }
                Ok(Arc::from(out))
            })
            .clone()
    }

    fn chunk(&self, k: usize) -> Result<Arc<[u8]>, IoError> {
        {
            let c = self.cache.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some((_, b)) = c.iter().find(|(i, _)| *i == k) {
                return Ok(Arc::clone(b));
            }
        }
        let index = self.index()?;
        let &(at, n) = index.get(k).ok_or(IoError::UnexpectedEof {
            offset: chunk_start(k),
            wanted: 1,
            len: self.len,
        })?;
        let mut data = vec![0u8; usize::from(n)];
        self.input.read_exact_at(at, &mut data)?;
        let mut out = Vec::new();
        let rep = is_chunk::inflate_chunk(&data, &mut out).map_err(|e| match IoError::from(e) {
            IoError::Decode { codec, produced, .. } => IoError::Decode {
                codec,
                input_offset: at,
                produced: chunk_start(k).saturating_add(produced),
            },
            other => other,
        })?;
        let want = self.len.saturating_sub(chunk_start(k)).min(CHUNK);
        if rep.produced as u64 != want {
            return Err(IoError::Decode {
                codec: IS,
                input_offset: at,
                produced: chunk_start(k).saturating_add(rep.produced as u64),
            });
        }
        let block: Arc<[u8]> = Arc::from(out);
        let mut c = self.cache.lock().unwrap_or_else(PoisonError::into_inner);
        if c.len() >= 4 {
            c.pop_front();
        }
        c.push_back((k, Arc::clone(&block)));
        Ok(block)
    }
}

impl ReadAt for ChunkIndexed {
    fn len(&self) -> u64 {
        self.len
    }

    fn read_at(&self, off: u64, buf: &mut [u8]) -> Result<usize, IoError> {
        let end = off.saturating_add(buf.len() as u64).min(self.len);
        let mut at = off;
        while at < end {
            let k = usize::try_from(at / CHUNK).unwrap_or(usize::MAX);
            let block = self.chunk(k)?;
            let inner = usize::try_from(at % CHUNK).unwrap_or(0);
            let take = usize::try_from(end.saturating_sub(at))
                .unwrap_or(usize::MAX)
                .min(block.len().saturating_sub(inner));
            if take == 0 {
                break;
            }
            let done = usize::try_from(at.saturating_sub(off)).unwrap_or(0);
            if let (Some(d), Some(s)) = (
                buf.get_mut(done..done.saturating_add(take)),
                block.get(inner..inner.saturating_add(take)),
            ) {
                d.copy_from_slice(s);
            }
            at = at.saturating_add(take as u64);
        }
        Ok(usize::try_from(at.saturating_sub(off)).unwrap_or(0))
    }

    fn cost(&self) -> Cost {
        Cost::Decode
    }

    fn uid(&self) -> Option<SourceUid> {
        Some(self.uid)
    }
}

#[cfg(test)]
#[allow(clippy::arithmetic_side_effects)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::Ordering;

    use ngfxe_bytes::{DriveCtx, IoError, ReadAt, SourceUid};
    use ngfxe_fw_core::entry::{EntrySource, Produced, Producer, ProducerFactory, StreamSpec};
    use ngfxe_fw_core::{Cancel, CodecId, Error, Limits};

    use super::{Accounting, BudgetDrive, MatEnv, Materialized, materialize};
    use crate::host::MemorySpill;

    fn env() -> MatEnv {
        MatEnv {
            acct: Arc::new(Accounting::new(Limits::desktop())),
            spill: Arc::new(MemorySpill),
            spill_threshold: 64 << 20,
            uid: SourceUid(1),
        }
    }

    /// Gives `abc`, then `de`; an operation that `cancel_with` names is cancelled while the first piece is decoded.
    struct TwoPieces {
        given: u8,
        cancel_with: Option<Cancel>,
    }

    impl Producer for TwoPieces {
        fn stage(&self) -> &'static str {
            "test.pieces"
        }

        fn final_len(&self) -> u64 {
            5
        }

        fn working_set(&self) -> u64 {
            0
        }

        fn produce(
            &mut self,
            out: &mut dyn FnMut(&[u8]) -> Result<(), IoError>,
            _cx: &dyn DriveCtx,
        ) -> Result<Produced, IoError> {
            self.given += 1;
            if self.given == 1 {
                out(b"abc")?;
                if let Some(c) = &self.cancel_with {
                    c.cancel();
                }
                Ok(Produced::More)
            } else {
                out(b"de")?;
                Ok(Produced::Done)
            }
        }

        fn restart(&mut self) -> Result<(), IoError> {
            self.given = 0;
            Ok(())
        }
    }

    struct TwoPiecesFactory(Option<Cancel>);

    impl ProducerFactory for TwoPiecesFactory {
        fn build(&mut self, _cx: &dyn DriveCtx) -> Result<Box<dyn Producer>, IoError> {
            Ok(Box::new(TwoPieces {
                given: 0,
                cancel_with: self.0.take(),
            }))
        }
    }

    fn two_pieces(env: &MatEnv, cancel_with: Option<Cancel>) -> Materialized {
        let spec = StreamSpec {
            len: 5,
            codec: CodecId::DEFLATE,
            factory: Box::new(TwoPiecesFactory(cancel_with)),
        };
        Materialized::new(spec, env)
    }

    fn charged(env: &MatEnv) -> u64 {
        env.acct.used.load(Ordering::Relaxed)
    }

    /// Whether a budget drive is cancelled is its flag's say, and only a raised flag's.
    #[test]
    fn a_budget_drive_is_cancelled_by_its_flag_alone() {
        let env = env();
        let limits = Limits::desktop();
        let cancel = Cancel::new();
        let flagged = BudgetDrive::new(&env.acct, &limits, Some(&cancel));
        let unflagged = BudgetDrive::new(&env.acct, &limits, None);
        assert!(!flagged.cancelled());
        assert!(!unflagged.cancelled());
        cancel.cancel();
        assert!(flagged.cancelled());
        assert!(!unflagged.cancelled());
    }

    /// A flag already raised stops the stream before it is built: nothing is charged.
    #[test]
    fn a_cancelled_operation_does_not_start_a_decode() {
        let env = env();
        let limits = Limits::desktop();
        let cancel = Cancel::new();
        cancel.cancel();
        let src = two_pieces(&env, None);
        let drive = BudgetDrive::new(&env.acct, &limits, Some(&cancel));
        assert_eq!(src.drive(5, &drive), Err(IoError::Cancelled));
        assert_eq!(charged(&env), 0);
    }

    /// A flag raised during the decode stops the drive between pieces; a later drive goes on from there, and the
    /// stream reads whole.
    #[test]
    fn a_cancelled_operation_stops_a_decode_and_a_later_drive_resumes() {
        let env = env();
        let limits = Limits::desktop();
        let cancel = Cancel::new();
        let src = two_pieces(&env, Some(cancel.clone()));
        let drive = BudgetDrive::new(&env.acct, &limits, Some(&cancel));
        assert_eq!(src.drive(5, &drive), Err(IoError::Cancelled));
        assert_eq!(charged(&env), 5);
        src.drive(5, &BudgetDrive::new(&env.acct, &limits, None)).unwrap();
        let mut b = [0u8; 5];
        assert_eq!(src.read_at(0, &mut b).unwrap(), 5);
        assert_eq!(&b, b"abcde");
    }

    #[test]
    fn a_shared_window_outside_its_container_is_refused() {
        let env = env();
        let r = materialize(
            EntrySource::Shared {
                stream: 0,
                offset: 0,
                len: 1,
            },
            &env,
        );
        assert!(matches!(r, Err(Error::Unsupported { .. })));
    }
}
