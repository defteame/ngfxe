// SPDX-License-Identifier: MPL-2.0

//! **The variant key** ([`Key`]): the packed state a block is specialised under, a partial key's checks
//! ([`key_checks`]), a profile entry's state ([`state_of`], [`hints_of`]) and the steady state of an entry
//! ([`entry_state`]).

use super::*;

/// **The variant key**: the state a block is specialised under — the modes (`ST1_55`, `ST2_55`, `ST3_55` whole), the
/// pages, the stack configuration, the loop context and a running block repeat's addresses, the queue a local loop
/// occupies, which tripwire ages have saturated and MPNMC as the last bundle left it. The dispatcher computes it once
/// per block entry and looks the block up by (pc, key), so the block's code checks none of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Key([u64; 5]);

/// Each key field's place in the key's words ([`KEY_FIELDS`]' order, [`Key::pack`]'s layout): the word, the shift, the
/// bits (an age by its saturation, one bit).
const KEY_SLOTS: [(usize, u32, u32); 21] = [
    (0, 0, 16),
    (0, 16, 16),
    (0, 32, 16),
    (1, 0, 8),
    (1, 8, 8),
    (1, 16, 8),
    (1, 24, 8),
    (1, 32, 8),
    (0, 48, 8),
    (2, 0, 24),
    (2, 24, 24),
    (3, 0, 24),
    (3, 24, 24),
    (4, 0, 32),
    (4, 32, 32),
    (0, 56, 1),
    (0, 57, 1),
    (0, 58, 1),
    (0, 59, 1),
    (1, 40, 8),
    (1, 48, 8),
];

// words 2 and 3 hold a block repeat's two 24-bit addresses and nothing above bit 48 (`Key::tag`'s room for the pc)
const _: () = {
    let mut i = 0;
    while i < KEY_SLOTS.len() {
        let (w, sh, n) = KEY_SLOTS[i];
        assert!(!(w == 2 || w == 3) || sh + n <= 48);
        i += 1;
    }
};

/// The fields a [`Key`] is made of, in the order its exits record them ([`ngfxe_xlat::build::ExitSite::known`]).
pub const KEY_FIELDS: [Field; 21] = [
    Field::ST1,
    Field::ST2,
    Field::ST3,
    Field::DPH,
    Field::MDP05,
    Field::MDP67,
    Field::SPH,
    Field::STACK,
    Field::LOOP_CTX,
    Field::RSA0,
    Field::RSA1,
    Field::REA0,
    Field::REA1,
    Field::IBQ0,
    Field::IBQ1,
    Field::BRC_AGE0,
    Field::BRC_AGE1,
    Field::MPNMC_AGE,
    Field::MPNMC_SEEN,
    Field::INTM_WINDOW,
    Field::XCC,
];

impl Key {
    /// The key of the state `r`.
    #[inline(always)]
    #[must_use]
    pub fn of(r: &Regs) -> Key {
        Key::of_ages(r, [r.flow.brc_age[0], r.flow.brc_age[1], r.flow.mpnmc_age])
    }

    /// The key of the state `r` with the tripwires' ages `ages` (`BRC_AGE0`, `BRC_AGE1`, `MPNMC_AGE`): inside a run the
    /// current ages are the frame's (`ngfxe_xlat::frame::Head::ages`), not the register file's.
    ///
    /// Inlined, with [`Key::pack`], so that the key is in registers where it is looked up: written to memory a word at a
    /// time and read back in pairs, it waited for its own writes at every lookup.
    #[inline(always)]
    #[must_use]
    pub fn of_ages(r: &Regs, ages: [u8; 3]) -> Key {
        Key::pack(&[
            i64::from(r.st[1]),
            i64::from(r.st[2]),
            i64::from(r.st[3]),
            i64::from(r.dph),
            i64::from(r.mdp05),
            i64::from(r.mdp67),
            i64::from(r.sph),
            r.stack as i64,
            i64::from(r.loop_ctx),
            i64::from(r.rsa[0]),
            i64::from(r.rsa[1]),
            i64::from(r.rea[0]),
            i64::from(r.rea[1]),
            i64::from(r.flow.ibq[0]),
            i64::from(r.flow.ibq[1]),
            i64::from(ages[0]),
            i64::from(ages[1]),
            i64::from(ages[2]),
            i64::from(r.flow.mpnmc_seen),
            i64::from(r.intm_window),
            i64::from(r.flow.xcc),
        ])
    }

    /// The key a state would have whose [`KEY_FIELDS`] are `v`: a block repeat's addresses only while one runs, an
    /// age by whether it has saturated.
    #[inline(always)]
    #[must_use]
    pub fn pack(v: &[i64; 21]) -> Key {
        let u = |i: usize, bits: u32| (v[i] as u64) & ((1u64 << bits) - 1);
        let lc = u(8, 8);
        let block = lc & u64::from(BLOCK) != 0;
        let a = |i: usize| if block { u(i, 24) } else { 0 };
        let sat = u64::from(v[15] == 255) | u64::from(v[16] == 255) << 1 | u64::from(v[17] == 255) << 2 | u(18, 1) << 3;
        Key([
            u(0, 16) | u(1, 16) << 16 | u(2, 16) << 32 | lc << 48 | sat << 56,
            u(3, 8) | u(4, 8) << 8 | u(5, 8) << 16 | u(6, 8) << 24 | u(7, 8) << 32 | u(19, 8) << 40 | u(20, 8) << 48,
            a(9) | a(10) << 24,
            a(11) | a(12) << 24,
            u(13, 32) | u(14, 32) << 32,
        ])
    }

    /// The dispatcher's entry tag of (`pc`, this key): the key's words with the pc's 32 bits in the top 16 bits of
    /// words 2 and 3, which [`Key::pack`] leaves clear, so a tag compares the pair whole (no hash trusted). `None` for
    /// a key with a bit there.
    #[inline]
    #[must_use]
    pub const fn tag(self, pc: u32) -> Option<[u64; 5]> {
        let w = self.0;
        if (w[2] | w[3]) >> 48 != 0 {
            return None;
        }
        Some([
            w[0],
            w[1],
            w[2] | ((pc & 0xFFFF) as u64) << 48,
            w[3] | ((pc >> 16) as u64) << 48,
            w[4],
        ])
    }

    /// Whether `other` is this key on the bits of `mask` (a key whose words are masks: [`Key::mask_from`]).
    #[inline]
    #[must_use]
    pub fn matches(self, other: Key, mask: Key) -> bool {
        let (a, b, m) = (self.0, other.0, mask.0);
        ((a[0] ^ b[0]) & m[0])
            | ((a[1] ^ b[1]) & m[1])
            | ((a[2] ^ b[2]) & m[2])
            | ((a[3] ^ b[3]) & m[3])
            | ((a[4] ^ b[4]) & m[4])
            == 0
    }

    /// The key fields ([`KEY_FIELDS`]' indices, bit `i` the `i`-th) this mask holds bits of (a diagnostic).
    #[must_use]
    pub fn fields(self) -> u32 {
        let mut f = 0;
        for (i, &(w, sh, n)) in KEY_SLOTS.iter().enumerate() {
            let slot = if n >= 64 { u64::MAX } else { (1u64 << n) - 1 } << sh;
            if self.0[w] & slot != 0 {
                f |= 1 << i;
            }
        }
        f
    }

    /// This mask's bits that are `other`'s too.
    #[must_use]
    pub fn and(self, other: Key) -> Key {
        Key(core::array::from_fn(|w| self.0[w] & other.0[w]))
    }

    /// This mask less `other`'s bits.
    #[must_use]
    pub fn without(self, other: Key) -> Key {
        Key(core::array::from_fn(|w| self.0[w] & !other.0[w]))
    }

    /// Whether every bit of this mask is one of `outer`'s.
    #[must_use]
    pub fn within(self, outer: Key) -> bool {
        self.0.iter().zip(outer.0).all(|(a, b)| a & !b == 0)
    }

    /// The key's bits a block depends on, as a mask, from each key field's consulted bits `bits` (`Builder::deps`): a
    /// status register's bit by bit, any other field's whole slot (a block repeat's address with the loop context).
    #[must_use]
    pub fn mask_from(bits: &[u64; 21]) -> Key {
        let mut m = [0u64; 5];
        for (i, &b) in bits.iter().enumerate() {
            if b == 0 {
                continue;
            }
            let (w, sh, n) = KEY_SLOTS[i];
            let slot = if n >= 64 { u64::MAX } else { (1u64 << n) - 1 };
            m[w] |= (if i < 3 { b & slot } else { slot }) << sh;
            if (9..=12).contains(&i) {
                let (w8, sh8, n8) = KEY_SLOTS[8];
                m[w8] |= ((1u64 << n8) - 1) << sh8;
            }
        }
        Key(m)
    }

    /// A key known in part (an exit's, a resume point's): the values `known` on the bits `fixed` marks as determined
    /// (per field, as [`Key::mask_from`] takes them), and the mask of those bits.
    #[must_use]
    pub fn partial(known: &[Option<i64>], fixed: &[u64; 21]) -> (Key, Key) {
        let mut v = [0i64; 21];
        let mut bits = [0u64; 21];
        for i in 0..21 {
            if let Some(x) = known.get(i).copied().flatten()
                && fixed[i] != 0
            {
                v[i] = x;
                bits[i] = fixed[i];
            }
        }
        // a block repeat's addresses: in the key only while one runs (the loop context's low bits)
        let lc = (bits[8] != 0).then_some(v[8] as u64 & 0xFF);
        for i in 9..=12 {
            match lc {
                Some(lc) if lc & u64::from(BLOCK) == 0 => {
                    v[i] = 0;
                    bits[i] = u64::MAX;
                }
                Some(_) => {}
                None => bits[i] = 0,
            }
        }
        // an age is in the key by its saturation alone: known exactly or not at all
        let mask = Key::mask_from(&bits);
        let key = Key::pack(&v);
        (Key(core::array::from_fn(|w| key.0[w] & mask.0[w])), mask)
    }

    /// The modes and fields of the key, as the block assumes them.
    pub(super) fn unpack(self) -> Unpacked {
        let k = self.0;
        let sat = (k[0] >> 56) as u8;
        Unpacked {
            st: [
                (k[0] & 0xFFFF) as u16,
                ((k[0] >> 16) & 0xFFFF) as u16,
                ((k[0] >> 32) & 0xFFFF) as u16,
            ],
            dph: (k[1] & 0xFF) as u8,
            mdp05: ((k[1] >> 8) & 0xFF) as u8,
            mdp67: ((k[1] >> 16) & 0xFF) as u8,
            sph: ((k[1] >> 24) & 0xFF) as u8,
            intm_window: ((k[1] >> 40) & 0xFF) as u8,
            xcc: ((k[1] >> 48) & 0xFF) as u8,
            stack: match (k[1] >> 32) & 0xFF {
                0 => StackMode::DualFast,
                1 => StackMode::DualSlow,
                _ => StackMode::Single32,
            },
            loop_ctx: ((k[0] >> 48) & 0xFF) as u8,
            rsa: [(k[2] & 0xFF_FFFF) as u32, ((k[2] >> 24) & 0xFF_FFFF) as u32],
            rea: [(k[3] & 0xFF_FFFF) as u32, ((k[3] >> 24) & 0xFF_FFFF) as u32],
            ibq: [(k[4] & 0xFFFF_FFFF) as u32, (k[4] >> 32) as u32],
            brc_sat: [sat & 1 != 0, sat & 2 != 0],
            mpnmc_sat: sat & 4 != 0,
            mpnmc: sat & 8 != 0,
        }
    }

    /// Its words, where they lie.
    #[inline(always)]
    pub(crate) const fn words_ref(&self) -> &[u64; 5] {
        &self.0
    }

    /// Its words (a profile's record).
    #[must_use]
    pub const fn words(self) -> [u64; 5] {
        self.0
    }

    /// The key with these words ([`Key::words`]).
    #[must_use]
    pub const fn from_words(w: [u64; 5]) -> Key {
        Key(w)
    }

    /// A hash of the key (the dispatcher's tables).
    #[must_use]
    pub const fn hash(self) -> u64 {
        let k = self.0;
        (k[0] ^ k[1].rotate_left(13) ^ k[2].rotate_left(29) ^ k[3].rotate_left(41) ^ k[4].rotate_left(53))
            .wrapping_mul(0x9E37_79B9_7F4A_7C15)
    }
}

/// The register checks that a state's key is `key` on the bits `need`, for a link whose target depends on key bits
/// its source's exit does not determine: a status register on its bits, an age by its saturation, a block repeat's
/// address only where `key`'s loop context runs one.
#[must_use]
pub fn key_checks(key: Key, need: Key) -> Vec<KeyCheck> {
    let mut out = Vec::new();
    let lc = (key.0[0] >> 48) & 0xFF;
    for (i, &(w, sh, n)) in KEY_SLOTS.iter().enumerate() {
        let slot = if n >= 64 { u64::MAX } else { (1u64 << n) - 1 };
        let m = (need.0[w] >> sh) & slot;
        if m == 0 {
            continue;
        }
        let v = (key.0[w] >> sh) & slot;
        let field = KEY_FIELDS[i];
        let check = match i {
            // the status registers, bit by bit
            0..=2 => KeyCheck {
                field,
                mask: m as u32,
                value: (v & m) as u32,
                ne: false,
                high: false,
            },
            // a block repeat's addresses: the register's only while one runs
            9..=12 if lc & u64::from(BLOCK) == 0 => continue,
            9..=12 => KeyCheck {
                field,
                mask: 0xFF_FFFF,
                value: v as u32,
                ne: false,
                high: false,
            },
            // an age by its saturation
            15..=17 => KeyCheck {
                field,
                mask: 0xFF,
                value: 0xFF,
                ne: v == 0,
                high: false,
            },
            18 => KeyCheck {
                field,
                mask: 1,
                value: v as u32,
                ne: false,
                high: false,
            },
            _ => KeyCheck {
                field,
                mask: slot as u32,
                value: v as u32,
                ne: false,
                high: false,
            },
        };
        out.push(check);
    }
    out
}

/// The check that `field` holds `v`, a register wider than 32 bits in two halves; `None` for a value the register can't
/// hold, and for a wide register without `wide`.
#[must_use]
pub fn value_checks(field: Field, v: i64, wide: bool) -> Option<[Option<KeyCheck>; 2]> {
    let bits = field.width().bits();
    let check = |mask: u32, value: u32, high: bool| KeyCheck {
        field,
        mask,
        value,
        ne: false,
        high,
    };
    if bits > 32 {
        let v = v as u64;
        return wide.then(|| {
            [
                Some(check(u32::MAX, v as u32, false)),
                Some(check(u32::MAX, (v >> 32) as u32, true)),
            ]
        });
    }
    let mask = if bits >= 32 { u32::MAX } else { (1 << bits) - 1 };
    Some([Some(check(mask, u32::try_from(v).ok()?, false)), None])
}

/// A register file to make a profile entry's variant again (the warm start): the pc, the key's fields, the steady
/// state, the hints and the entry checks' values.
#[must_use]
pub fn state_of(pc: u32, key: Key, checks: &[(Field, i64)], hints: &[(Field, i64)]) -> Regs {
    let k = key.unpack();
    let mut r = Regs::zero();
    let mut fr = crate::frame::Frame::<crate::frame::Ram64K>::new();
    // a profile written before the buffers' starts were hints names none: no circular pointer of it is on an MMR
    r.bsa = [MMR_END as u16; 5];
    // the hints first, then the entry checks over them
    for &(f, v) in hints {
        if HINT_FIELDS.contains(&f) || PAGE_HINTS.contains(&f) {
            crate::field::set(&mut r, &mut fr, f, v);
        }
    }
    r.pc = pc;
    r.st[1] = k.st[0];
    r.st[2] = k.st[1];
    r.st[3] = k.st[2];
    r.dph = k.dph;
    r.mdp05 = k.mdp05;
    r.mdp67 = k.mdp67;
    r.sph = k.sph;
    r.stack = k.stack;
    r.loop_ctx = k.loop_ctx;
    r.rsa = k.rsa;
    r.rea = k.rea;
    r.flow.ibq = k.ibq;
    r.flow.brc_age = [if k.brc_sat[0] { 255 } else { 0 }, if k.brc_sat[1] { 255 } else { 0 }];
    r.flow.mpnmc_age = if k.mpnmc_sat { 255 } else { 0 };
    r.flow.mpnmc_seen = k.mpnmc;
    r.intm_window = k.intm_window;
    r.flow.xcc = k.xcc;
    r.sp_init = true;
    r.ssp_init = true;
    for &(f, v) in checks {
        crate::field::set(&mut r, &mut fr, f, v);
    }
    r
}

/// The registers translation consults beyond the key: the pointers whose entry value decides whether an access maps
/// to an MMR, RPTC, the circular buffers' sizes and starts. With the key they make the same block again, so a profile
/// entry keeps them ([`Block::hints`]).
pub const HINT_FIELDS: [Field; 20] = [
    Field::AR[0],
    Field::AR[1],
    Field::AR[2],
    Field::AR[3],
    Field::AR[4],
    Field::AR[5],
    Field::AR[6],
    Field::AR[7],
    Field::CDP,
    Field::DP,
    Field::SP,
    Field::RPTC,
    Field::BK[0],
    Field::BK[1],
    Field::BK[2],
    Field::BSA[0],
    Field::BSA[1],
    Field::BSA[2],
    Field::BSA[3],
    Field::BSA[4],
];

/// The registers translation consults beyond [`HINT_FIELDS`] for a core of revision 2's page model: each pointer's high
/// part, its page. All 0 under the Lead3's, whose entries keep none of them.
pub const PAGE_HINTS: [Field; 9] = [
    Field::ARH[0],
    Field::ARH[1],
    Field::ARH[2],
    Field::ARH[3],
    Field::ARH[4],
    Field::ARH[5],
    Field::ARH[6],
    Field::ARH[7],
    Field::CDPH,
];

/// [`HINT_FIELDS`] with plain values, for a profile that says nothing of the session it is from: no repeat, no circular
/// buffer, its starts and every pointer clear of the memory-mapped registers. A block made from them is the one made
/// from the session's own: a value that decides something of it is among its checks, which stand above these.
#[must_use]
pub fn plain_hints() -> Vec<(Field, i64)> {
    let plain = |f: Field| match f {
        f if f == Field::RPTC || Field::BK.contains(&f) => 0,
        f if Field::BSA.contains(&f) => i64::from(MMR_END),
        _ => 0x4000,
    };
    HINT_FIELDS.iter().map(|&f| (f, plain(f))).collect()
}

/// The values of [`HINT_FIELDS`] in `r`, for revision 2's `model` with [`PAGE_HINTS`]' that are not 0.
#[must_use]
pub fn hints_of(model: CoreModel, r: &Regs) -> Vec<(Field, i64)> {
    let fr = crate::frame::Frame::<crate::frame::Ram64K>::new();
    let of = |&f: &Field| (f, crate::field::get(r, &fr, f));
    let mut out: Vec<(Field, i64)> = HINT_FIELDS.iter().map(of).collect();
    if model.is_rev2() {
        out.extend(PAGE_HINTS.iter().map(of).filter(|&(_, v)| v != 0));
    }
    out
}

/// A key's fields.
pub(super) struct Unpacked {
    pub(super) intm_window: u8,
    pub(super) xcc: u8,
    pub(super) st: [u16; 3],
    pub(super) dph: u8,
    pub(super) mdp05: u8,
    pub(super) mdp67: u8,
    pub(super) sph: u8,
    pub(super) stack: StackMode,
    pub(super) loop_ctx: u8,
    pub(super) rsa: [u32; 2],
    pub(super) rea: [u32; 2],
    pub(super) ibq: [u32; 2],
    pub(super) brc_sat: [bool; 2],
    pub(super) mpnmc_sat: bool,
    pub(super) mpnmc: bool,
}

/// Why revision 2's C54x-compatible mode runs no block.
pub(super) const C54X: &str = "not enterable: the C54x-compatible mode (C54CM) of revision 2, the interpreter's";

/// The steady state a block may be entered in: no repeat being set up, no conditional single repeat running, not
/// idle, no NMI waiting, the tripwires' memory of BRC0, BRC1 and MPNMC up to date, both stack pointers written, and the
/// boundary quiet at `lines` (`ngfxe_cpu_c55x::xlat::boundary_quiet`); the core's `model` places the status bits. On
/// revision 2 the C54x-compatible mode off too: its loops are BRAF's and ASM follows T2 (SPRU371F §2.10.2), which no
/// test holds the translation to.
///
/// # Errors
/// Why the state is not steady.
#[inline]
pub fn entry_state(model: CoreModel, r: &Regs, lines: u64) -> Result<(), &'static str> {
    // each layout's bits known in its own copy, the Lead3's where it is asked
    if model.is_rev2() {
        rev2_entry_state(r, lines)
    } else {
        steady(StatusLayout::Lead3, r, lines)
    }
}

#[inline(never)]
fn rev2_entry_state(r: &Regs, lines: u64) -> Result<(), &'static str> {
    if status::get(StatusLayout::Rev2, r, Mode::C54cm) {
        return Err(C54X);
    }
    steady(StatusLayout::Rev2, r, lines)
}

/// [`entry_state`] under status layout `lay`.
#[inline(always)]
fn steady(lay: StatusLayout, r: &Regs, lines: u64) -> Result<(), &'static str> {
    if r.loop_ctx & (SINGLE | COND) == SINGLE | COND {
        Err("not enterable: a conditional single repeat running")
    } else if r.flow.rpt_new {
        Err("not enterable: a repeat set up")
    } else if r.idle {
        Err("not enterable: idle")
    } else if r.nmi_pending {
        Err("not enterable: an NMI pending")
    } else if r.flow.brc_seen != r.brc {
        Err("not enterable: a BRC change unseen")
    } else if r.flow.mpnmc_seen != status::get(lay, r, Mode::Mpnmc) {
        Err("not enterable: an MPNMC change unseen")
    } else if !(r.sp_init && r.ssp_init) {
        Err("not enterable: a stack pointer never written")
    } else if !core_x::boundary_quiet(r, lay, lines) {
        Err("not enterable: the boundary has work (an interrupt, an input)")
    } else {
        Ok(())
    }
}
