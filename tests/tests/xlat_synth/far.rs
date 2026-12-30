// SPDX-License-Identifier: MPL-2.0

//! **Another page's words read past a block's first bundle, and as long words** (`BusRules::FAR_READS`, the TIKU
//! node's mode), in run-ahead runs across the machine's steps, against the interpreter run by run. The bus's words
//! past page 0 change with the machine's step (a block that read one at a stale step would differ), some keep the core
//! waiting, and some the bus counts apart (a block's ports refuse those, and a long word where either word is one). A
//! loop reads them (`MOV Smem, ACx` through AR6; `MOV[40] dbl(Lmem), ACx` and `ADD dbl(Lmem), ACx, ACy` through AR7, at
//! even or odd words; now and then under a single repeat) among plain bundles and stores to the internal RAM. The bus
//! lets the steps be crossed in most runs and holds them in some; offers are refused at random, so blocks start at
//! every bundle; the core's rate is now and then fractional. Every run must end alike on both cores: the exit, the
//! registers, the counts, the time, the internal RAM, the machine's step and every count of the bus. The blocks must
//! read long words through their ports, read words past their first bundles, and cross the step inside themselves
//! before such a read.
//!
//! **Waited ends taken in the block** (`BusRules::WAITS_IN_CODE`, the TIKU node's too): the same loop with port
//! reads and writes (`*port(#k16)`, now and then under a single repeat) in the bus's I/O space, events that keep the
//! steps from being crossed. Some ports keep the core waiting (1 to 90 ticks), some make a device due (the bus wants
//! the core back), and a run's first event makes the bus want the core back until the node cuts the run to its step's
//! end, as TIKU's bus does. A bundle whose access waited ends its block at a point the run goes on from, its waits taken
//! in the block and rounded as the core rounds a bundle's; where the bus wants the core back it leaves as before. Every
//! port access is logged with the machine's step it fell in and compared too; the blocks must take waits themselves.
//!
//! **Another page's words written** (`BusRules::FAR_WRITES`): the loop stores to page 0x41 through AR6 (and moves words
//! within it, `MOV Xmem, Ymem`: two bus accesses in one bundle) and calls code islands in data page 0x43 (island A
//! first at each iteration, so its code is decoded before any store rewrites it), which it also rewrites with absolute
//! stores (`MOV AC3, *(#k23)`, each value another `ADD`); one island's store writes into its own fetch window across a
//! 256-byte page's end (the interpreter trips). The bus waits on a waiting word's write as on its read, through its
//! ports and its interpreter's path alike. A block may write a far word only where no decoded code lies in its page or
//! within 64 bytes before it: the islands' words stay the interpreter's (its write drops the decoded bundles over them,
//! and trips), and every count, the tripwires' too, must agree. With `BusRules::WORD_BESIDE_READ` a move between two
//! such words runs in a block too, its read taken back where the write is refused, a long move (`MOV dbl(Xmem),
//! dbl(Ymem)`) from such words, to them or both as well, and so does a soft-dual packet with one
//! of them or with a read and a write of two.
//!
//! **I/O at a block-repeat loop's end**: loops whose last bundle reaches the far page or the I/O space (a far word
//! written or read, a long word read, a port read or written), repeated by a single repeat there (one level; two levels
//! with the repeat at level 1's end, at the end both share, or at level 0's end after level 1's loop) or alone (the
//! loop's plain last bundle). Each iteration of such a repeat starts before the step's edge as a top-level repeat's
//! does, an access that waits ends the block after its iteration, the loop's decision is S1's: every count must agree.

use super::*;

use ngfxe_emu_core::{RunExit, StepCrossing, Time};
use ngfxe_isa_c55x::encode::{Encoded, encode_bits};
use ngfxe_isa_c55x::operand::{ar_indirect, dual_indirect};
use ngfxe_xlat_c55x::front::BusRules;

/// `MOV Smem, ACx`; `MOV[40] dbl(Lmem), ACx`; `ADD dbl(Lmem), ACx, ACy`; `MOV ACx, Smem`.
const LOAD: &str = "1010DDDD MMMMMMMM";
const LOAD_DBL: &str = "11101101 MMMMMMMM xxdd100g";
const ADD_DBL: &str = "11101101 MMMMMMMM ssdd000x";
const STORE: &str = "1100SSSS MMMMMMMM";
/// `*port(#k16)`: a load's or a store's operand in the I/O space, its port in the extension word.
const PORT: u32 = 0x51;
/// The ports a program reaches: some wait (low two bits 0), some make a device due (`Far::port_due`).
const PORTS: [u16; 7] = [0x0010, 0x0014, 0x0021, 0x0033, 0x0038, 0x0054, 0x0061];
/// `ADD #k4, dst`; `MOV K16, dst` (an AR's code 8 + n); `MOV k7, MDP67`; `RPT #k8`; `B L16`.
const ADD_K4: &str = "0100000E kkkkDDDD";
const MOV_K16: &str = "01110110 KKKKKKKK KKKKKKKK DDDD10xx";
const MDP67_K7: &str = "0001011E xxxxxkkk kkkk0010";
const RPT_K8: &str = "0100110E kkkkkkkk";
const B_L16: &str = "0000011E LLLLLLLL LLLLLLLL";
/// `RPTB pmad` (its field: the body's last bundle's offset from the byte after it); `BRC0 = #k12`, `BRC1 = #k12` (BRS1
/// too), `CSR = #k12`; `RPT CSR`.
const RPTB: &str = "0000111E llllllll llllllll";
const BRC0_K12: &str = "0001011E kkkkkkkk kkkk1001";
const BRC1_K12: &str = "0001011E kkkkkkkk kkkk1010";
const CSR_K12: &str = "0001011E kkkkkkkk kkkk1000";
const RPT_CSR: &str = "0100100E xxxxx000";
/// The internal RAM's words the stores reach (AR2 in page 0, set again at each iteration).
const STORES: u32 = 0x6000;
/// `CALL P24`; `RET`; the absolute operand `*(#k23)`, its address in a 24-bit extension.
const CALL_P24: &str = "01101100 PPPPPPPP PPPPPPPP PPPPPPPP";
const RET: &str = "0100100E xxxxx100";
const ABS23: u32 = 0x31;
/// `MOV Xmem, Ymem`; `MOV dbl(Xmem), dbl(Ymem)`.
const MOV_XY: &str = "10000000 mmmmmmnn nnnn01xx";
const MOV_DBL_XY: &str = "10000000 mmmmmmnn nnnn00xx";
/// `SUB Smem, src, dst`; `MPYM[R][U] [T3 =]Smem, Tx, ACy`.
const SUB_SMEM: &str = "11010111 MMMMMMMM DDDDSSSS";
const MPYM_T: &str = "11010011 MMMMMMMM Urddu1tt";
/// The code islands (program bytes, in data page 0x43, past the words the MMRs take in every data page): A, six `ADD`s
/// and a `RET` the loop rewrites; B at the end of a 256-byte page, a store into the next page's first word (within its
/// own fetch window: the interpreter trips) and a `RET`.
const ISLAND_A: u32 = 0x86_0200;
const ISLAND_B: u32 = 0x86_04F0;
/// Island B's store's word: the next 256-byte page's first, 11 bytes past the island's store.
const PAST_B: u32 = 0x43_0280;
/// The pages AR6 and AR7 read (MDP67): page 1 (past the fast path's one page), others, the A-DSP's own part of its
/// block (0x41).
const PAGES: [u32; 4] = [0x01, 0x02, 0x41, 0x5C];
/// Master ticks a machine step, by case: whole cycles and not.
const STEPS: [u64; 3] = [18 * 23, 18 * 7 + 5, 18 * 97];
/// The core's rates (master ticks a cycle, `num / den`), by case.
const RATES: [(u64, u64); 3] = [(18, 1), (7, 3), (40, 3)];
/// The master ticks a word that waits keeps the core waiting (not a whole cycle).
const FAR_WAIT: u64 = 5;

fn enc(bits: &str, fields: &[(u8, u32)]) -> Encoded {
    enc_ext(bits, fields, None)
}

fn enc_ext(bits: &str, fields: &[(u8, u32)], ext: Option<u32>) -> Encoded {
    encode_bits(bits, fields, false, ext, &[]).unwrap_or_else(|e| panic!("{bits}: {e:?}"))
}

/// What a case's loop reaches: another page's words alone, or ports too.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum World {
    Far,
    Ports,
    Writes,
    /// [`World::Writes`] with moves between two far words ([`BusRules::WORD_BESIDE_READ`]) and of long words from far,
    /// to far and both, now and then near the islands' code.
    Moves,
    /// Words read in soft-dual packets, one of each in the granule of the internal RAM that holds the loop's own code.
    BesideCode,
    LoopEnd,
}

impl World {
    /// Whether the loop writes far words and rewrites the islands.
    const fn writes(self) -> bool {
        matches!(self, World::Writes | World::Moves)
    }
}

/// The machine's step and the bus's counts, which a block's ports share with the bus: compared after every run.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Far {
    /// Each word's value past page 0 is drawn from it.
    seed: u64,
    /// Master ticks a machine step; the machine's step; the steps crossed.
    step: u64,
    now: u64,
    crossed: u64,
    /// This run's steps may not be crossed (something waits at their end).
    held: bool,
    /// Data words read and written (the internal RAM's that blocks reached as `Ram::counted` reports them).
    reads: u64,
    writes: u64,
    /// Reads of the words the bus counts apart, and writes past page 0 (none expected).
    apart: u64,
    stray: u64,
    /// The waits not yet taken.
    wait: u64,
    /// Port accesses (events) so far, and their count at the run's start: an event in the run keeps its steps from
    /// being crossed.
    events: u64,
    run_events: u64,
    /// The node has cut the run to its step's end after its first event: the bus no longer wants the core back for
    /// events.
    cut: bool,
    /// A device a port access touched is due: the bus wants the core back (the node takes it before the next run).
    due: bool,
    /// Each port's reads (its next value moves with them), and every port access: (a write, the port, the value, the
    /// machine's step).
    port_reads: [u16; 8],
    log: Vec<(bool, u16, u16, u64)>,
    /// The words past page 0 written or placed (the islands' code): a read or a fetch finds them; and the interpreter's
    /// writes of the islands' words.
    mem: std::collections::BTreeMap<u32, u16>,
    code_writes: u64,
}

impl Far {
    /// Word `w`'s value past page 0 at the machine's step: as written, else drawn.
    fn value(&self, w: u32) -> u16 {
        if let Some(&v) = self.mem.get(&w) {
            return v;
        }
        let h = (self.seed ^ u64::from(w)).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        (h >> 40) as u16 ^ (self.now as u16).wrapping_mul(0x9E37)
    }

    /// A word the bus counts apart: a block's ports refuse it.
    const fn apart(w: u32) -> bool {
        w & 0x3F == 0x21
    }

    /// A word that keeps the core waiting.
    const fn waits(w: u32) -> bool {
        w & 0x1F == 0x0C
    }

    /// The bus's read of word `w` past page 0.
    fn read(&mut self, w: u32) -> u16 {
        self.reads += 1;
        if Far::apart(w) {
            self.apart += 1;
        }
        if Far::waits(w) {
            self.wait += FAR_WAIT;
        }
        self.value(w)
    }

    /// Whether word `w` is an island's code.
    const fn island(w: u32) -> bool {
        (w >= ISLAND_A / 2 && w < ISLAND_A / 2 + 8) || (w >= ISLAND_B / 2 && w < ISLAND_B / 2 + 4)
    }

    /// Stores `value` at word `w` past page 0.
    fn store(&mut self, w: u32, value: u16) {
        self.mem.insert(w, value);
    }

    /// The master ticks an access to `port` keeps the core waiting: 1 to 90 where its low two bits are 0.
    const fn port_wait(port: u16) -> u64 {
        if port & 3 == 0 { (port as u64 * 37) % 90 + 1 } else { 0 }
    }

    /// An access to `port` makes a device due.
    const fn port_due(port: u16) -> bool {
        port & 0x1F == 0x14
    }

    /// The bus's read of `port`: an event, its value moving with its reads.
    fn io_read(&mut self, port: u16) -> u16 {
        self.events += 1;
        self.wait += Far::port_wait(port);
        self.due |= Far::port_due(port);
        let k = usize::from(port & 7);
        self.port_reads[k] = self.port_reads[k].wrapping_add(1);
        let v = (self.seed as u16 ^ port).wrapping_mul(0x2F1B) ^ self.port_reads[k];
        self.log.push((false, port, v, self.now));
        v
    }

    /// The bus's write of `value` to `port`: an event.
    fn io_write(&mut self, port: u16, value: u16) {
        self.events += 1;
        self.wait += Far::port_wait(port);
        self.due |= Far::port_due(port);
        self.log.push((true, port, value, self.now));
    }

    /// Whether the bus wants the core back after a step: a device due, or the run's first event before the node cut
    /// the run.
    fn wants_back(&self) -> bool {
        self.due || (!self.cut && self.events != self.run_events)
    }

    /// Whether the run's steps may be crossed: not held, no event in the run.
    fn crossable(&self) -> bool {
        !self.held && self.events == self.run_events
    }

    /// Crosses to the step holding `local`, unless the run's steps may not be crossed: that step's end.
    fn cross(&mut self, local: u64) -> Option<u64> {
        let to = local / self.step;
        if to != self.now {
            if !self.crossable() {
                return None;
            }
            self.crossed += to.checked_sub(self.now)?;
            self.now = to;
        }
        Some((to + 1) * self.step)
    }
}

/// What blocks' ports did, which the interpreter never does: long words and words read, the words read past a block's
/// first bundle (in runs of one block an offer, a plain word read's own pc other than the offer's), steps crossed,
/// reads refused, waits taken in a block (`Guest::waits`: the bus asked whether it wants the core back, then its waits
/// taken).
#[derive(Clone, Copy, Debug, Default)]
struct Seen {
    longs: u64,
    words: u64,
    past: u64,
    crossed: u64,
    refused: u64,
    in_code: u64,
    /// Words past page 0 written, and those that were an island's code (none may be).
    writes: u64,
    code_writes: u64,
    /// Ports read or written.
    ports: u64,
    /// Long words written, and reads taken back as the write beside them was refused.
    long_writes: u64,
    taken_back: u64,
}

/// The bus: the internal RAM (page 0, the program in it), the machine's state, what blocks' ports did, the pc an offer
/// of one block starts at (`u32::MAX`: none), and the plain word reads' pcs.
#[derive(Clone)]
struct FarBus {
    ram: Vec<u8>,
    far: Far,
    seen: Seen,
    entry: u32,
    plain: Vec<u32>,
}

impl FarBus {
    fn word(&self, w: u32) -> u16 {
        u16::from_be_bytes([self.ram[w as usize * 2], self.ram[w as usize * 2 + 1]])
    }
}

impl C55xBus for FarBus {
    const CORE: ngfxe_cpu_c55x::CoreFacts = core_facts();

    fn fetch(&mut self, addr: u32, buf: &mut [u8]) -> usize {
        for (i, b) in buf.iter_mut().enumerate() {
            let a = (addr as usize + i) & 0xFF_FFFF;
            *b = match self.ram.get(a) {
                Some(&x) => x,
                // past the RAM: the words written or placed there (the islands), else NOPs
                None => self
                    .far
                    .mem
                    .get(&(a as u32 / 2))
                    .map_or(synth::NOP, |w| w.to_be_bytes()[a & 1]),
            };
        }
        buf.len()
    }

    fn read(&mut self, word: u32, _: Origin) -> Result<u16, BusFault> {
        let w = word & 0x7F_FFFF;
        if w < 0x1_0000 {
            self.far.reads += 1;
            return Ok(self.word(w));
        }
        Ok(self.far.read(w))
    }

    fn write(&mut self, word: u32, value: u16, _: Origin) -> Result<(), BusFault> {
        self.far.writes += 1;
        let w = word & 0x7F_FFFF;
        if w < 0x1_0000 {
            let [hi, lo] = value.to_be_bytes();
            self.ram[w as usize * 2] = hi;
            self.ram[w as usize * 2 + 1] = lo;
        } else {
            // a word that waits keeps the core waiting when written too, as a block's ports make it wait
            if Far::waits(w) {
                self.far.wait += FAR_WAIT;
            }
            self.far.code_writes += u64::from(Far::island(w));
            self.far.store(w, value);
        }
        Ok(())
    }

    fn io_read(&mut self, port: u16, _: Origin) -> Result<u16, BusFault> {
        Ok(self.far.io_read(port))
    }

    fn io_write(&mut self, port: u16, value: u16, _: Origin) -> Result<(), BusFault> {
        self.far.io_write(port, value);
        Ok(())
    }

    fn take_wait(&mut self) -> u64 {
        core::mem::take(&mut self.far.wait)
    }
}

/// The machine's steps: crossed unless the run holds them or met an event; a translated run may pass the edge where
/// they may be crossed. The core is wanted back after a device came due and after the run's first event.
impl StepCrossing for FarBus {
    fn yield_after_step(&mut self) -> bool {
        self.far.wants_back()
    }

    fn cross_step(&mut self, local: u64) -> Option<u64> {
        self.far.cross(local)
    }

    fn may_cross(&mut self) -> bool {
        self.far.crossable()
    }
}

impl Ram for FarBus {
    fn with_parts(&mut self, f: &mut dyn FnMut(&mut [u8], &mut dyn Ports)) {
        let mut ports = FarPorts {
            far: &mut self.far,
            seen: &mut self.seen,
            entry: self.entry,
            plain: &self.plain,
            asked: false,
            last: 0,
            wait: 0,
        };
        f(&mut self.ram, &mut ports);
    }

    fn counted(&mut self, reads: u64, writes: u64) {
        self.far.reads += reads;
        self.far.writes += writes;
    }
}

/// A block's ports: the bus's ports and its reads past page 0 (refused where the bus counts a word apart), answered as
/// the nodes' ports answer (waited where the access waited or the bus wants the core back), its steps. `asked`: the
/// last call asked whether the bus wants the core back, and it did not.
struct FarPorts<'a> {
    far: &'a mut Far,
    seen: &'a mut Seen,
    entry: u32,
    plain: &'a [u32],
    asked: bool,
    /// The words last read and their wait, taken back together.
    last: u64,
    wait: u64,
}

impl FarPorts<'_> {
    /// An access the bus made: waited where it waited or the bus wants the core back (the block leaves after the
    /// bundle).
    fn done(&self, waited: bool) -> Access {
        if waited || self.far.wants_back() {
            Access::Waited
        } else {
            Access::Done
        }
    }

    /// Word `w` written, which is none the bus counts apart.
    fn put(&mut self, w: u32, value: u16) {
        self.seen.writes += 1;
        self.seen.code_writes += u64::from(Far::island(w));
        self.far.writes += 1;
        self.far.code_writes += u64::from(Far::island(w));
        if Far::waits(w) {
            self.far.wait += FAR_WAIT;
        }
        self.far.store(w, value);
    }
}

impl Ports for FarPorts<'_> {
    fn read(&mut self, port: u16, _: u32) -> (u16, Access) {
        self.asked = false;
        self.seen.ports += 1;
        let v = self.far.io_read(port);
        (v, self.done(Far::port_wait(port) != 0))
    }

    fn write(&mut self, port: u16, value: u16, _: u32) -> Access {
        self.asked = false;
        self.seen.ports += 1;
        self.far.io_write(port, value);
        self.done(Far::port_wait(port) != 0)
    }

    fn take_wait(&mut self) -> u64 {
        let w = core::mem::take(&mut self.far.wait);
        if core::mem::take(&mut self.asked) && w != 0 {
            self.seen.in_code += 1;
        }
        w
    }

    fn data_read(&mut self, word: u32, at: u32) -> (u16, Access) {
        self.asked = false;
        let w = word & 0x7F_FFFF;
        if Far::apart(w) {
            self.seen.refused += 1;
            return (0, Access::Refused);
        }
        self.seen.words += 1;
        if self.entry != u32::MAX && at != self.entry && self.plain.contains(&at) {
            self.seen.past += 1;
        }
        let before = self.far.wait;
        let v = self.far.read(w);
        (self.last, self.wait) = (1, self.far.wait - before);
        (v, self.done(Far::waits(w)))
    }

    fn take_back(&mut self) {
        self.seen.taken_back += 1;
        self.far.reads -= core::mem::take(&mut self.last);
        self.far.wait -= core::mem::take(&mut self.wait);
    }

    fn data_write(&mut self, word: u32, value: u16, at: u32) -> Access {
        self.asked = false;
        assert_eq!(at >> 24, 0, "an instruction's address");
        let w = word & 0x7F_FFFF;
        if Far::apart(w) {
            self.seen.refused += 1;
            return Access::Refused;
        }
        self.put(w, value);
        self.done(Far::waits(w))
    }

    fn data_write2(&mut self, word: u32, value: u32, at: u32) -> Access {
        self.asked = false;
        assert_eq!(at >> 24, 0, "an instruction's address");
        let w = word & 0x7F_FFFF;
        let second = w ^ 1;
        if Far::apart(w) || Far::apart(second) {
            self.seen.refused += 1;
            return Access::Refused;
        }
        self.seen.long_writes += 1;
        self.put(w, (value >> 16) as u16);
        self.put(second, value as u16);
        self.done(Far::waits(w) || Far::waits(second))
    }

    fn data_read2(&mut self, word: u32, _: u32) -> (u32, Access) {
        self.asked = false;
        let w = word & 0x7F_FFFF;
        let second = w ^ 1;
        if Far::apart(w) || Far::apart(second) {
            self.seen.refused += 1;
            return (0, Access::Refused);
        }
        self.seen.longs += 1;
        let before = self.far.wait;
        let hi = self.far.read(w);
        let lo = self.far.read(second);
        (self.last, self.wait) = (2, self.far.wait - before);
        let waited = Far::waits(w) || Far::waits(second);
        (u32::from(hi) << 16 | u32::from(lo), self.done(waited))
    }

    fn yield_after_step(&mut self) -> bool {
        let back = self.far.wants_back();
        self.asked = !back;
        back
    }

    fn cross_step(&mut self, local: u64) -> Option<u64> {
        self.asked = false;
        let before = self.far.now;
        let end = self.far.cross(local);
        if self.far.now != before {
            self.seen.crossed += 1;
        }
        end
    }
}

/// The translator behind a coin: an offer refused at random (the core interprets the bundle), so blocks start at every
/// bundle. Where an offer runs one block (`one`: no chains), the bus is told the pc it starts at.
struct Coin<'a, X> {
    x: &'a mut X,
    rng: Rng,
    one: bool,
}

impl<X: Blocks<FarBus>> Blocks<FarBus> for Coin<'_, X> {
    fn run_blocks(&mut self, core: &mut Lead3<FarBus>, bus: &mut FarBus, limit: u64, edge: u64) -> u64 {
        if self.rng.chance(1, 5) {
            return 0;
        }
        bus.entry = if self.one { core.regs().pc } else { u32::MAX };
        let n = self.x.run_blocks(core, bus, limit, edge);
        bus.entry = u32::MAX;
        n
    }
}

/// A program under construction: its bytes and its plain word reads' offsets.
#[derive(Default)]
struct Prog {
    bytes: Vec<u8>,
    plain: Vec<u32>,
}

impl Prog {
    fn ins(&mut self, bits: &str, fields: &[(u8, u32)]) {
        self.bytes.extend_from_slice(enc(bits, fields).bytes());
    }

    /// A word read through AR6 (`*AR6+` or `*AR6-`: a walk that stays past the MMRs' offsets).
    fn word_read(&mut self, rng: &mut Rng, plain: bool) {
        if plain {
            self.plain.push(self.bytes.len() as u32);
        }
        let d = rng.below(4) as u32;
        self.ins(LOAD, &[(b'D', d), (b'M', ar_indirect(6, 1 + rng.below(2) as u32))]);
    }

    /// A port's read (`MOV *port(#k16), ACx`) or write (`MOV ACx, *port(#k16)`).
    fn port(&mut self, rng: &mut Rng, write: bool) {
        let (d, port) = (rng.below(4) as u32, u32::from(rng.pick(&PORTS)));
        let bits = if write { STORE } else { LOAD };
        let fields = if write {
            [(b'S', d), (b'M', PORT)]
        } else {
            [(b'D', d), (b'M', PORT)]
        };
        self.bytes.extend_from_slice(enc_ext(bits, &fields, Some(port)).bytes());
    }

    /// A long word read through AR7 (`*AR7+` or `*AR7-`, by two): `MOV dbl(Lmem), ACx`, now and then
    /// `ADD dbl(Lmem), ACx, ACy`.
    fn long_read(&mut self, rng: &mut Rng) {
        let m = ar_indirect(7, 1 + rng.below(2) as u32);
        let d = rng.below(4) as u32;
        if rng.chance(1, 4) {
            self.ins(ADD_DBL, &[(b'M', m), (b's', rng.below(4) as u32), (b'd', d)]);
        } else {
            self.ins(LOAD_DBL, &[(b'M', m), (b'd', d), (b'g', 0)]);
        }
    }

    /// A soft-dual packet that reaches a word of the far page (AR6, AR7) beside one of the internal RAM (AR2), either
    /// first, now and then two of the far page's: a subtraction, a load or a store beside a multiplication, a load or a
    /// store.
    fn packet(&mut self, rng: &mut Rng) {
        let first = match rng.below(4) {
            0 | 1 => enc(SUB_SMEM, &[(b'D', rng.below(2) as u32), (b'S', rng.below(4) as u32)]),
            2 => enc(LOAD, &[(b'D', rng.below(2) as u32)]),
            _ => enc(STORE, &[(b'S', rng.below(4) as u32)]),
        };
        let second = match rng.below(4) {
            0 | 1 => enc(MPYM_T, &[(b'd', 2 + rng.below(2) as u32), (b't', rng.below(4) as u32)]),
            2 => enc(LOAD, &[(b'D', 2 + rng.below(2) as u32)]),
            _ => enc(STORE, &[(b'S', rng.below(4) as u32)]),
        };
        let mut at = |n| dual_indirect(n, 1 + rng.below(2) as u32) as u8;
        let (near, six, seven) = (at(2), at(6), at(7));
        let (x, y) = match rng.below(8) {
            0..=2 => (six, near),
            3..=5 => (near, seven),
            6 => (six, seven),
            _ => (seven, six),
        };
        let p = ngfxe_isa_c55x::soft_dual::encode_memory(&first, &second, x, y).unwrap();
        self.bytes.extend_from_slice(p.bytes());
    }

    /// A plain bundle: an accumulator stepped.
    fn plain(&mut self, rng: &mut Rng) {
        self.ins(ADD_K4, &[(b'k', rng.bits(4) as u32), (b'D', rng.below(4) as u32)]);
    }

    /// `RPT k8` (0, a few, or past the unrolled length) or `RPT CSR`.
    fn rpt(&mut self, rng: &mut Rng) {
        if rng.chance(1, 5) {
            self.ins(RPT_CSR, &[]);
            return;
        }
        let k = match rng.below(5) {
            0 => 0,
            1..=3 => 1 + rng.below(12),
            _ => 30 + rng.below(16),
        };
        self.ins(RPT_K8, &[(b'k', k as u32)]);
    }

    /// A bundle that reaches the far page or the I/O space: a word written or read through AR6, a long word read
    /// through AR7, a port read or written.
    fn io(&mut self, rng: &mut Rng) {
        match rng.below(6) {
            0 | 1 => self.ins(
                STORE,
                &[
                    (b'S', rng.below(4) as u32),
                    (b'M', ar_indirect(6, 1 + rng.below(2) as u32)),
                ],
            ),
            2 => self.word_read(rng, false),
            3 => self.long_read(rng),
            _ => {
                let write = rng.chance(1, 2);
                self.port(rng, write);
            }
        }
    }

    /// `RPTB` over `body` (its bytes; `last`, its last bundle's offset in them), the body after it.
    fn rptb(&mut self, body: &[u8], last: usize) {
        self.ins(RPTB, &[(b'l', last as u32)]);
        self.bytes.extend_from_slice(body);
    }
}

/// A block-repeat loop whose last bundle reaches the far page or the I/O space, in one of six shapes: under a single
/// repeat at one level's end; at level 1's end with level 0 going on past it; at the end both levels share; at level
/// 0's end after level 1's loop; or alone as one level's plain last bundle (two shapes in six), now and then right
/// after a BRC0 load (the BRC tripwire then counts there).
fn io_loop_end(p: &mut Prog, rng: &mut Rng) {
    p.ins(BRC0_K12, &[(b'k', rng.below(5) as u32)]);
    match rng.below(6) {
        0 => {
            let mut b = Prog::default();
            for _ in 0..rng.below(2) {
                b.plain(rng);
            }
            b.rpt(rng);
            let last = b.bytes.len();
            b.io(rng);
            p.rptb(&b.bytes, last);
        }
        1 => {
            let mut inner = Prog::default();
            if rng.chance(1, 2) {
                inner.plain(rng);
            }
            inner.rpt(rng);
            let last1 = inner.bytes.len();
            inner.io(rng);
            let mut outer = Prog::default();
            outer.plain(rng);
            outer.rptb(&inner.bytes, last1);
            let last0 = outer.bytes.len();
            outer.plain(rng);
            p.rptb(&outer.bytes, last0);
        }
        2 => {
            let mut inner = Prog::default();
            inner.plain(rng);
            inner.rpt(rng);
            let last1 = inner.bytes.len();
            inner.io(rng);
            let mut outer = Prog::default();
            outer.plain(rng);
            let at = outer.bytes.len() + 3;
            outer.rptb(&inner.bytes, last1);
            p.rptb(&outer.bytes, at + last1);
        }
        3 => {
            let mut inner = Prog::default();
            inner.plain(rng);
            let mut outer = Prog::default();
            outer.rptb(&inner.bytes, 0);
            outer.plain(rng);
            outer.rpt(rng);
            let last0 = outer.bytes.len();
            outer.io(rng);
            p.rptb(&outer.bytes, last0);
        }
        _ => {
            let mut b = Prog::default();
            for _ in 0..1 + rng.below(2) {
                b.plain(rng);
            }
            // now and then BRC0 loaded (with 0: the loop's last pass) just before its last bundle, where the BRC
            // tripwire counts
            if rng.chance(1, 3) {
                b.ins(BRC0_K12, &[(b'k', 0)]);
            }
            let last = b.bytes.len();
            b.io(rng);
            p.rptb(&b.bytes, last);
        }
    }
}

/// [`World::LoopEnd`]'s loop: MDP67 at page 0x41, CSR and BRC1 set; at each iteration AR6 and AR7 set in the page past
/// its MMRs, then three loops whose last bundles reach the far page or the I/O space ([`io_loop_end`]), plain bundles
/// between; then a branch back.
fn loop_end_main(rng: &mut Rng) -> (Vec<u8>, Vec<u32>) {
    let mut p = Prog::default();
    p.ins(MDP67_K7, &[(b'k', 0x41)]);
    p.ins(CSR_K12, &[(b'k', rng.below(40) as u32)]);
    p.ins(BRC1_K12, &[(b'k', rng.below(4) as u32)]);
    let head = p.bytes.len() as i32;
    p.ins(MOV_K16, &[(b'K', 0x1000 + rng.below(0xE000) as u32), (b'D', 8 + 6)]);
    let a7 = (0x1000 + rng.below(0xE000) as u32) & !1 | rng.below(2) as u32;
    p.ins(MOV_K16, &[(b'K', a7), (b'D', 8 + 7)]);
    for _ in 0..3 {
        io_loop_end(&mut p, rng);
        if rng.chance(1, 2) {
            p.plain(rng);
        }
    }
    let back = head - (p.bytes.len() as i32 + 3);
    p.ins(B_L16, &[(b'L', back as u32 & 0xFFFF)]);
    p.bytes.extend_from_slice(&[synth::NOP, synth::NOP]);
    (p.bytes, Vec::new())
}

/// The loop: MDP67 at a page past page 0 first; at each iteration AR6 and AR7 set in it (AR7 at an odd word half the
/// time; set again each time, so no walk drifts into the MMRs' offsets) and AR2 to the stores' words, then plain
/// bundles, word and long word reads (now and then under a single repeat), stores, and in [`World::Ports`] port reads
/// and writes (now and then reads under a single repeat); then a branch back. Returns the program and its plain word
/// reads' pcs.
fn far_main(rng: &mut Rng, world: World) -> (Vec<u8>, Vec<u32>) {
    let mut p = Prog::default();
    let page = match world {
        // the islands' page now and then
        World::Moves if rng.chance(1, 2) => 0x43,
        World::Writes | World::Moves => 0x41,
        _ => rng.pick(&PAGES),
    };
    p.ins(MDP67_K7, &[(b'k', page)]);
    let head = p.bytes.len() as i32;
    // between the islands, within a fetch's reach of A or not, where the page is theirs
    let a6 = if world == World::Moves && rng.chance(1, 2) {
        0x180 + rng.below(0x40)
    } else {
        0x1000 + rng.below(0xE000)
    };
    p.ins(MOV_K16, &[(b'K', a6 as u32), (b'D', 8 + 6)]);
    let a7 = (0x1000 + rng.below(0xE000) as u32) & !1 | rng.below(2) as u32;
    p.ins(MOV_K16, &[(b'K', a7), (b'D', 8 + 7)]);
    p.ins(MOV_K16, &[(b'K', STORES + rng.below(0x100) as u32), (b'D', 8 + 2)]);
    // island A called first at each iteration: its code is decoded before any store rewrites it
    if world.writes() {
        p.ins(CALL_P24, &[(b'P', ISLAND_A)]);
    }
    for _ in 0..6 + rng.below(7) {
        if world.writes() && rng.chance(1, 2) {
            match rng.below(if world == World::Moves { 18 } else { 6 }) {
                // a store to page 0x41
                0 | 1 => p.ins(
                    STORE,
                    &[
                        (b'S', rng.below(4) as u32),
                        (b'M', ar_indirect(6, 1 + rng.below(2) as u32)),
                    ],
                ),
                2 => p.ins(CALL_P24, &[(b'P', ISLAND_A)]),
                // island A rewritten: one of its ADDs another
                3 => {
                    let add = enc(ADD_K4, &[(b'k', rng.bits(4) as u32), (b'D', rng.below(4) as u32)]);
                    let v = u16::from_be_bytes([add.bytes()[0], add.bytes()[1]]);
                    p.ins(MOV_K16, &[(b'K', u32::from(v)), (b'D', 3)]);
                    let w = ISLAND_A / 2 + rng.below(6) as u32;
                    p.bytes
                        .extend_from_slice(enc_ext(STORE, &[(b'S', 3), (b'M', ABS23)], Some(w)).bytes());
                }
                4 => p.ins(CALL_P24, &[(b'P', ISLAND_B)]),
                12.. => p.packet(rng),
                // a long move within page 0x41, or between it and the internal RAM
                9.. => {
                    let (from, to) = rng.pick(&[(7, 6), (7, 6), (7, 2), (2, 6)]);
                    p.ins(
                        MOV_DBL_XY,
                        &[
                            (b'm', dual_indirect(from, 1 + rng.below(2) as u32)),
                            (b'n', dual_indirect(to, 1 + rng.below(2) as u32)),
                        ],
                    );
                }
                // a dual move from page 0x41 to page 0x41 (two bus accesses: a far read, then a far write)
                _ => p.ins(
                    MOV_XY,
                    &[
                        (b'm', dual_indirect(7, 1 + rng.below(2) as u32)),
                        (b'n', dual_indirect(6, 1 + rng.below(2) as u32)),
                    ],
                ),
            }
            continue;
        }
        if world == World::Ports && rng.chance(1, 3) {
            if rng.chance(1, 4) {
                p.ins(RPT_K8, &[(b'k', rng.below(12) as u32)]);
                p.port(rng, false);
            } else {
                let write = rng.chance(1, 2);
                p.port(rng, write);
            }
            continue;
        }
        match rng.below(8) {
            0 | 1 => p.ins(ADD_K4, &[(b'k', rng.bits(4) as u32), (b'D', rng.below(4) as u32)]),
            2 | 3 => p.word_read(rng, true),
            4 | 5 => p.long_read(rng),
            6 => p.ins(STORE, &[(b'S', rng.below(4) as u32), (b'M', ar_indirect(2, 1))]),
            _ => {
                p.ins(RPT_K8, &[(b'k', rng.below(40) as u32)]);
                if rng.chance(1, 2) {
                    p.long_read(rng);
                } else {
                    p.word_read(rng, false);
                }
            }
        }
    }
    let back = head - (p.bytes.len() as i32 + 3);
    p.ins(B_L16, &[(b'L', back as u32 & 0xFFFF)]);
    p.bytes.extend_from_slice(&[synth::NOP, synth::NOP]);
    let plain = p.plain.iter().map(|o| synth::CODE + o).collect();
    (p.bytes, plain)
}

/// A loop of soft-dual packets that store nothing, each reading a word of page 0x41 (AR6) and one of the loop's own
/// code (AR2), either first.
fn beside_code_main(rng: &mut Rng) -> (Vec<u8>, Vec<u32>) {
    let mut p = Prog::default();
    p.ins(MDP67_K7, &[(b'k', 0x41)]);
    let head = p.bytes.len() as i32;
    p.ins(MOV_K16, &[(b'K', 0x1000 + rng.below(0xE000) as u32), (b'D', 8 + 6)]);
    p.ins(MOV_K16, &[(b'K', synth::CODE / 2 + rng.below(4) as u32), (b'D', 8 + 2)]);
    for _ in 0..8 {
        let first = enc(SUB_SMEM, &[(b'D', rng.below(2) as u32), (b'S', rng.below(4) as u32)]);
        let second = enc(MPYM_T, &[(b'd', 2 + rng.below(2) as u32), (b't', rng.below(4) as u32)]);
        let (far, near) = (dual_indirect(6, 1) as u8, dual_indirect(2, 1) as u8);
        let (x, y) = if rng.chance(1, 2) { (far, near) } else { (near, far) };
        let packet = ngfxe_isa_c55x::soft_dual::encode_memory(&first, &second, x, y).unwrap();
        p.bytes.extend_from_slice(packet.bytes());
    }
    let back = head - (p.bytes.len() as i32 + 3);
    p.ins(B_L16, &[(b'L', back as u32 & 0xFFFF)]);
    p.bytes.extend_from_slice(&[synth::NOP, synth::NOP]);
    (p.bytes, Vec::new())
}

/// What a run of the cases did.
#[derive(Default, Debug)]
struct Tally {
    cases: u64,
    runs: u64,
    /// Runs whose steps the bus held.
    held: u64,
    instret: u64,
    /// Bundles blocks ran.
    translated: u64,
    /// Steps the machine crossed.
    crossed: u64,
    stopped: u64,
    /// Runs the node cut to their step's end at their first event, and runs that ended with a device due.
    cuts: u64,
    dues: u64,
    /// The interpreter's writes of the islands' code.
    code_writes: u64,
    /// Offers and ends refused at a single repeat reaching the I/O space at a block-repeat loop's end.
    io_at_end: u64,
    /// Those refused as a word lies in another page.
    paged: u64,
    seen: Seen,
    mismatches: Vec<String>,
}

/// The dispatcher of case `k` over `exec`: run-ahead's budget in cycles, a port access in a block's first bundle
/// only, another page's words read past it and as long words; waited ends taken in the block where `waits`.
fn translator<E: Executor<C55x>>(world: World, k: u32, exec: E, waits: bool) -> Dispatcher<E> {
    let bus = if waits { BusRules::ALL } else { BusRules::FAR_READS };
    let o = DispatchOptions {
        hot: 1 + k % 2,
        chain: k % 4 != 1,
        front: FrontOptions {
            segment: [8, 2, 1, 0][(k / 4 % 4) as usize],
            unit: Unit::Cycles,
            io: IoMode::FirstBundle,
            resumes: !k.is_multiple_of(5),
            link_rechecks: k / 3 % 2 == 1,
            bus: if matches!(world, World::Moves | World::BesideCode) {
                bus.with(BusRules::WORD_BESIDE_READ)
            } else {
                bus
            },
            ..FrontOptions::default()
        },
        ..DispatchOptions::default()
    };
    Dispatcher::of(exec, o)
}

/// The desktop executor.
fn native() -> impl Executor<C55x> {
    use ngfxe_xlat_native::{Native, NativeOptions};
    Native::new(NativeOptions {
        log_writes: true,
        ..NativeOptions::default()
    })
    .unwrap()
}

/// Case `k` of `world` and `seed` over `exec`, waited ends taken in the block where `waits`: `runs` run-ahead runs on
/// both cores, compared after each; a run whose first event made the bus want the core back goes on, cut to its step's
/// end, as the node runs it.
fn far_case<E: Executor<C55x>>(world: World, seed: u64, k: u32, runs: u32, exec: E, waits: bool, t: &mut Tally) {
    let cfg = RefConfig::new(RefModel::Lead3Mdp);
    let cs = case_seed(seed, &[0xFA2, u64::from(k)]);
    let mut rng = Rng::new(cs);
    let (main, plain) = match world {
        World::LoopEnd => loop_end_main(&mut rng),
        World::BesideCode => beside_code_main(&mut rng),
        _ => far_main(&mut rng, world),
    };
    let islands = islands(&mut rng);
    let mut st = synth::state(&mut rng, cfg.model, synth::CODE);
    synth::tame(&mut rng, cfg.model, &mut st, true);
    ngfxe_c55x_ref::model::status::set_flag(cfg.model, &mut st, Flag::C54cm, false);
    let mem = synth::memory(&mut rng, cfg.model, &st);
    let ccfg = ngfxe_c55x_kit::core_config(&cfg);
    let mut regs = ngfxe_c55x_kit::regs_of(&st, RefModel::Lead3Mdp);
    regs.mdp05 = 0;
    regs.mdp67 = 0;
    regs.dph = 0;
    // every pointer linear
    regs.st[2] &= !0x1FF;
    let mut ram = vec![0u8; RAM_BYTES];
    for w in 0..0x1_0000usize {
        let [hi, lo] = mem.data_word(w as u32).to_be_bytes();
        ram[w * 2] = hi;
        ram[w * 2 + 1] = lo;
    }
    ram[synth::CODE as usize..][..main.len()].copy_from_slice(&main);
    let (num, den) = RATES[k as usize % RATES.len()];
    let mut a: Box<Lead3<FarBus>> = Box::new(Lead3::new(ccfg));
    let mut b: Box<Lead3<FarBus>> = Box::new(Lead3::new(ccfg));
    for core in [&mut a, &mut b] {
        core.force_pc(synth::CODE);
        *core.regs_mut() = regs;
        core.regs_mut().pc = synth::CODE;
        core.set_irq_inputs(IrqInputs(0));
        core.set_rate(num, den);
    }
    let mut ba = FarBus {
        ram,
        far: Far {
            seed: rng.next_u64(),
            step: STEPS[k as usize / 3 % STEPS.len()],
            ..Far::default()
        },
        seen: Seen::default(),
        entry: u32::MAX,
        plain,
    };
    if world.writes() {
        for &(w, v) in &islands {
            ba.far.store(w, v);
        }
    }
    let mut bb = ba.clone();
    let mut xl = translator(world, k, exec, waits);
    let one = !xl.opts.chain;
    let mut runs_rng = Rng::new(cs ^ 0x5EED_0FA2);
    let mut coin = Coin {
        x: &mut xl,
        rng: Rng::new(cs ^ 0xC014),
        one,
    };
    t.cases += 1;
    let mut cut: Option<Time> = None;
    for r in 0..runs {
        // a new run: its events counted from here, no device due (the node took it), not cut; or the run the node cut
        // at its first event, on to its step's end
        let (limit, edge) = match cut.take() {
            Some(end) => (end, end),
            None => {
                let held = runs_rng.chance(1, 5);
                for bus in [&mut ba, &mut bb] {
                    bus.far.held = held;
                    bus.far.run_events = bus.far.events;
                    bus.far.cut = false;
                    bus.far.due = false;
                }
                t.held += u64::from(held);
                (
                    Time(a.local().0 + 18 * (5 + runs_rng.below(300))),
                    Time((ba.far.now + 1) * ba.far.step),
                )
            }
        };
        let ea = a.run_ahead(&mut ba, limit, edge);
        let eb = b.run_ahead_with(&mut bb, limit, edge, Some(&mut coin));
        t.runs += 1;
        if ea != eb
            || a.regs() != b.regs()
            || a.instret() != b.instret()
            || a.cycles() != b.cycles()
            || a.local() != b.local()
            || a.tripwires() != b.tripwires()
            || ba.ram != bb.ram
            || ba.far != bb.far
        {
            t.mismatches.push(format!(
                "case {k} seed {cs:#x} run {r}: exits {ea:?} / {eb:?}; {:?}; instret {}/{} cycles {}/{} local {}/{}; \
                 memory the same {}; the bus {:?} / {:?}",
                ngfxe_xlat_testkit::replay::regs_diff(b.regs(), a.regs()),
                b.instret(),
                a.instret(),
                b.cycles(),
                a.cycles(),
                b.local().0,
                a.local().0,
                ba.ram == bb.ram,
                bb.far,
                ba.far,
            ));
            return;
        }
        if ea == RunExit::Stop {
            t.stopped += 1;
            break;
        }
        if ea == RunExit::Yield && ba.far.due {
            t.dues += 1;
        } else if ea == RunExit::Yield && !ba.far.cut && ba.far.events != ba.far.run_events {
            // the run's first event: the node cuts the run to its step's end and lets it go on
            let end = Time(limit.0.min((ba.far.now + 1) * ba.far.step));
            for bus in [&mut ba, &mut bb] {
                bus.far.cut = true;
            }
            t.cuts += 1;
            cut = Some(end);
        }
    }
    t.instret += a.instret();
    t.crossed += ba.far.crossed;
    t.translated += xl.stats.steps;
    let s = bb.seen;
    t.seen.longs += s.longs;
    t.seen.words += s.words;
    t.seen.past += s.past;
    t.seen.crossed += s.crossed;
    t.seen.refused += s.refused;
    t.seen.in_code += s.in_code;
    t.seen.writes += s.writes;
    t.seen.long_writes += s.long_writes;
    t.seen.code_writes += s.code_writes;
    t.code_writes += ba.far.code_writes;
    t.seen.ports += s.ports;
    t.seen.taken_back += s.taken_back;
    t.io_at_end += xl
        .stats()
        .why
        .iter()
        .filter(|(w, _)| w.contains("a single repeat reaching the I/O space"))
        .map(|(_, n)| n)
        .sum::<u64>();
    t.paged += xl
        .stats()
        .why
        .iter()
        .filter(|(w, _)| w.contains("a data page"))
        .map(|(_, n)| n)
        .sum::<u64>();
}

/// A packet that stores nothing runs in a block wherever the word it reads in the internal RAM lies, the granule of the
/// loop's own code too, over the safe executor and the desktop's.
#[test]
fn far_words_are_read_beside_a_word_of_the_code_exactly() {
    let (mut safe, mut desktop) = (Tally::default(), Tally::default());
    for k in 0..60 {
        far_case(World::BesideCode, 0x5AFE_C0DE, k, 400, Safe::new(), true, &mut safe);
        far_case(World::BesideCode, 0x5AFE_C0DE, k, 400, native(), true, &mut desktop);
    }
    for (what, t) in [("safe", &safe), ("desktop", &desktop)] {
        assert!(
            t.mismatches.is_empty(),
            "{what}: the translator disagreed with the interpreter:\n{}",
            t.mismatches.iter().take(8).cloned().collect::<Vec<_>>().join("\n")
        );
        println!(
            "xlat_synth beside the code, {what}: {} of {} bundles in blocks",
            t.translated, t.instret
        );
        assert!(
            t.translated * 2 > t.instret,
            "{what}: {} of {} in blocks",
            t.translated,
            t.instret
        );
    }
}

/// The islands' words: A, six `ADD`s and a `RET`; B, a store of AC3 into its own fetch window past a 256-byte page's
/// end and a `RET`, NOPs after.
fn islands(rng: &mut Rng) -> Vec<(u32, u16)> {
    let mut a = Vec::new();
    for _ in 0..6 {
        a.extend_from_slice(enc(ADD_K4, &[(b'k', rng.bits(4) as u32), (b'D', rng.below(4) as u32)]).bytes());
    }
    a.extend_from_slice(enc(RET, &[]).bytes());
    a.extend_from_slice(&[synth::NOP, synth::NOP]);
    let mut b = enc_ext(STORE, &[(b'S', 3), (b'M', ABS23)], Some(PAST_B))
        .bytes()
        .to_vec();
    b.extend_from_slice(enc(RET, &[]).bytes());
    b.resize(8, synth::NOP);
    let words = |at: u32, bytes: &[u8]| -> Vec<(u32, u16)> {
        bytes
            .chunks(2)
            .enumerate()
            .map(|(i, c)| (at / 2 + i as u32, u16::from_be_bytes([c[0], c[1]])))
            .collect()
    };
    let mut out = words(ISLAND_A, &a);
    out.extend(words(ISLAND_B, &b));
    out
}

/// Exact; long words and words past a block's first bundle read in blocks, the step crossed inside them; most of the
/// run in blocks.
fn in_blocks(what: &str, t: &Tally) {
    let said = format!(
        "xlat_synth far {what}: {} cases ({} stopped), {} runs ({} held), {} instructions, {} bundles in blocks, {} \
         steps crossed; in blocks {} long words and {} words read ({} past a block's first bundle), {} refused, {} \
         steps crossed inside; {} mismatches",
        t.cases,
        t.stopped,
        t.runs,
        t.held,
        t.instret,
        t.translated,
        t.crossed,
        t.seen.longs,
        t.seen.words,
        t.seen.past,
        t.seen.refused,
        t.seen.crossed,
        t.mismatches.len()
    );
    println!("{said}");
    assert!(
        t.mismatches.is_empty(),
        "the translator disagreed with the interpreter:\n{}",
        t.mismatches.iter().take(8).cloned().collect::<Vec<_>>().join("\n")
    );
    assert!(t.seen.longs > 1_000, "too few long words read in blocks: {said}");
    assert!(
        t.seen.past > 100,
        "too few words read past a block's first bundle: {said}"
    );
    assert!(t.seen.crossed > 100, "too few steps crossed inside blocks: {said}");
    assert!(
        t.seen.refused > 0 && t.held > 0,
        "no read refused or no run held: {said}"
    );
    assert!(t.translated * 2 >= t.instret, "too few bundles in blocks: {said}");
}

/// Over the safe executor.
#[test]
fn far_reads_past_the_first_bundle_and_long_ones_run_in_blocks_exactly() {
    let mut t = Tally::default();
    for k in 0..96 {
        far_case(World::Far, 0xFA2_0001, k, 300, Safe::new(), k % 2 == 1, &mut t);
    }
    in_blocks("the safe executor", &t);
}

/// Over the desktop executor.
#[test]
fn far_reads_past_the_first_bundle_and_long_ones_run_in_blocks_on_the_desktop_executor() {
    let mut t = Tally::default();
    for k in 0..64 {
        far_case(World::Far, 0xFA2_0002, k, 300, native(), k % 2 == 1, &mut t);
    }
    in_blocks("the desktop executor", &t);
}

/// Exact; waits taken in blocks at their waited ends, cut runs and devices due met.
fn waits_in_blocks(what: &str, t: &Tally) {
    let said = format!(
        "xlat_synth far {what}: {} cases ({} stopped), {} runs ({} held, {} cut at their first event, {} ended with a \
         device due), {} instructions, {} bundles in blocks; in blocks {} waits taken, {} long words and {} words read; \
         {} mismatches",
        t.cases,
        t.stopped,
        t.runs,
        t.held,
        t.cuts,
        t.dues,
        t.instret,
        t.translated,
        t.seen.in_code,
        t.seen.longs,
        t.seen.words,
        t.mismatches.len()
    );
    println!("{said}");
    assert!(
        t.mismatches.is_empty(),
        "the translator disagreed with the interpreter:\n{}",
        t.mismatches.iter().take(8).cloned().collect::<Vec<_>>().join("\n")
    );
    assert!(t.seen.in_code > 1_000, "too few waits taken in blocks: {said}");
    assert!(t.cuts > 100 && t.dues > 100, "too few cut runs or devices due: {said}");
    assert!(t.translated * 2 >= t.instret, "too few bundles in blocks: {said}");
}

/// Waited ends taken in blocks, over the safe executor.
#[test]
fn waited_ends_go_on_in_blocks_exactly() {
    let mut t = Tally::default();
    for k in 0..96 {
        far_case(World::Ports, 0xFA2_0003, k, 300, Safe::new(), true, &mut t);
    }
    waits_in_blocks("waited ends, the safe executor", &t);
}

/// Waited ends taken in blocks, over the desktop executor.
#[test]
fn waited_ends_go_on_in_blocks_on_the_desktop_executor() {
    let mut t = Tally::default();
    for k in 0..64 {
        far_case(World::Ports, 0xFA2_0004, k, 300, native(), true, &mut t);
    }
    waits_in_blocks("waited ends, the desktop executor", &t);
}

/// Exact; far words written in blocks, never an island's code (the interpreter's alone, which it wrote).
fn writes_in_blocks(what: &str, t: &Tally) {
    let said = format!(
        "xlat_synth far {what}: {} cases ({} stopped), {} runs ({} held), {} instructions, {} bundles in blocks; in \
         blocks {} far words written ({} of them an island's code), {} read, {} of these taken back; the \
         interpreter's writes of the islands {}; {} mismatches",
        t.cases,
        t.stopped,
        t.runs,
        t.held,
        t.instret,
        t.translated,
        t.seen.writes,
        t.seen.code_writes,
        t.seen.words + t.seen.longs,
        t.seen.taken_back,
        t.code_writes,
        t.mismatches.len()
    );
    println!("{said}");
    assert!(
        t.mismatches.is_empty(),
        "the translator disagreed with the interpreter:\n{}",
        t.mismatches.iter().take(8).cloned().collect::<Vec<_>>().join("\n")
    );
    assert!(t.seen.writes > 1_000, "too few far words written in blocks: {said}");
    assert_eq!(t.seen.code_writes, 0, "a block wrote an island's code: {said}");
    assert!(t.code_writes > 100, "too few island writes met: {said}");
    assert!(t.translated * 2 >= t.instret, "too few bundles in blocks: {said}");
}

/// Far words written in blocks, over the safe executor.
#[test]
fn far_writes_run_in_blocks_exactly() {
    let mut t = Tally::default();
    for k in 0..96 {
        far_case(World::Writes, 0xFA2_0005, k, 300, Safe::new(), true, &mut t);
    }
    writes_in_blocks("far writes, the safe executor", &t);
}

/// Words moved from far to far in one bundle ([`BusRules::WORD_BESIDE_READ`]), over the safe executor and the
/// desktop's: a write the bus or the decoded code near it refuses takes its read back; and soft-dual packets with one.
#[test]
fn far_words_move_to_far_words_in_blocks_exactly() {
    let (mut safe, mut desktop) = (Tally::default(), Tally::default());
    for k in 0..96 {
        far_case(World::Moves, 0xFA2_0009, k, 300, Safe::new(), true, &mut safe);
    }
    for k in 0..64 {
        far_case(World::Moves, 0xFA2_000A, k, 300, native(), true, &mut desktop);
    }
    for (what, t) in [
        ("far moves, the safe executor", &safe),
        ("far moves, the desktop executor", &desktop),
    ] {
        writes_in_blocks(what, t);
        assert!(
            t.seen.taken_back > 100,
            "too few reads taken back: {}",
            t.seen.taken_back
        );
        assert!(
            t.seen.long_writes > 1_000,
            "too few long words written in blocks: {}",
            t.seen.long_writes
        );
        assert_eq!(t.paged, 0, "{what}: bundles left for a word in another page");
    }
}

/// Exact; the I/O at loops' ends in blocks: no repeat refused there, far words and ports reached in blocks, steps
/// crossed inside them; most of the run in blocks.
fn loop_ends_in_blocks(what: &str, t: &Tally) {
    let said = format!(
        "xlat_synth far {what}: {} cases ({} stopped), {} runs ({} held), {} instructions, {} bundles in blocks, {} \
         steps crossed; in blocks {} far words written, {} read, {} long, {} port accesses, {} steps crossed inside; I/O \
         repeats refused at a loop's end {}; {} mismatches",
        t.cases,
        t.stopped,
        t.runs,
        t.held,
        t.instret,
        t.translated,
        t.crossed,
        t.seen.writes,
        t.seen.words,
        t.seen.longs,
        t.seen.ports,
        t.seen.crossed,
        t.io_at_end,
        t.mismatches.len()
    );
    println!("{said}");
    assert!(
        t.mismatches.is_empty(),
        "the translator disagreed with the interpreter:\n{}",
        t.mismatches.iter().take(8).cloned().collect::<Vec<_>>().join("\n")
    );
    assert_eq!(t.io_at_end, 0, "an I/O repeat refused at a loop's end: {said}");
    assert!(
        t.seen.writes > 1_000 && t.seen.words > 1_000,
        "too few far words in blocks: {said}"
    );
    assert!(t.seen.ports > 1_000, "too few port accesses in blocks: {said}");
    assert!(t.seen.crossed > 100, "too few steps crossed inside blocks: {said}");
    assert!(t.translated * 2 >= t.instret, "too few bundles in blocks: {said}");
}

/// I/O at loops' ends, over the safe executor.
#[test]
fn io_at_a_loop_s_end_runs_in_blocks_exactly() {
    let mut t = Tally::default();
    for k in 0..96 {
        far_case(World::LoopEnd, 0xFA2_0007, k, 300, Safe::new(), true, &mut t);
    }
    loop_ends_in_blocks("I/O at a loop's end, the safe executor", &t);
}

/// I/O at loops' ends, over the desktop executor.
#[test]
fn io_at_a_loop_s_end_runs_in_blocks_on_the_desktop_executor() {
    let mut t = Tally::default();
    for k in 0..64 {
        far_case(World::LoopEnd, 0xFA2_0008, k, 300, native(), true, &mut t);
    }
    loop_ends_in_blocks("I/O at a loop's end, the desktop executor", &t);
}

/// Far words written in blocks, over the desktop executor.
#[test]
fn far_writes_run_in_blocks_on_the_desktop_executor() {
    let mut t = Tally::default();
    for k in 0..64 {
        far_case(World::Writes, 0xFA2_0006, k, 300, native(), true, &mut t);
    }
    writes_in_blocks("far writes, the desktop executor", &t);
}
