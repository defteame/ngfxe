// SPDX-License-Identifier: MPL-2.0

//! The flash check makes "never patch the firmware" falsifiable: the SHA-256 of the **guest's** view of the MCU span,
//! read through the address space at reset, compared with an optional expectation (`--expect-flash-sha256`), and
//! its bytes with the region's backing (what the core fetches from).
//!
//! The node calls [`check`] once, at assembly, after the CPU is reset at the entry and before the first step, over its
//! bus as a [`FlashSpace`]. It prints the report ([`FlashCheck::lines`]) and applies the exit rule
//! ([`FlashCheck::fails_run`]).
//!
//! **The reads are counted** in the view's `n_reads` (about 7 MB of them), which is saved state. None is traced: at
//! reset the flash is backed memory of FLASH kind, with no device or observer. [`FlashSpace::read_span`] reads such
//! plain memory at once, with the same bytes and count (byte loads were ~45 % of the phone's start).

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use ngfxe_digest::{Hex, sha256, unhex};
use ngfxe_emu_core::{AccessCtx, ResultCode, Time};

/// A digest's length.
pub const SHA256_LEN: usize = 32;

/// What the flash check reads: the guest's address space.
pub trait FlashSpace {
    /// The region `addr` falls in: its base and size, or `None`.
    fn region_span(&self, addr: u32) -> Option<(u32, u32)>;
    /// One byte through the address space as the harness reads it: a zeroed access context (pc 0, not the CPU's),
    /// counted like any access.
    fn read8(&mut self, addr: u32) -> u8;
    /// Reads `out.len()` bytes from `addr` at once, exactly as that many [`FlashSpace::read8`] calls would read and
    /// count them, and returns `true`. Returns `false` with nothing read or counted where the space cannot (the
    /// default); the check then reads byte by byte.
    fn read_span(&mut self, addr: u32, out: &mut [u8]) -> bool {
        let _ = (addr, out);
        false
    }
    /// `len` bytes from `addr` of the backing of the region `addr` falls in (what the core fetches from), or `None`
    /// when the region has no backing.
    fn backing(&self, addr: u32, len: u32) -> Option<&[u8]>;
}

/// What the flash check found.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct FlashCheck {
    /// The first guest address hashed.
    pub base: u32,
    /// Bytes hashed.
    pub len: u32,
    /// The digest (zeros when the span did not decode).
    pub digest: [u8; SHA256_LEN],
    /// Its hex (empty when the span did not decode).
    pub hex: String,
    /// An expectation was supplied.
    pub checked: bool,
    /// … and it held.
    pub matched: bool,
    /// The expectation was not 64 hex characters.
    pub bad_expectation: bool,
    /// The backing over the same span holds the same bytes: fetch and data see the same.
    pub fetch_agrees: bool,
    /// The result: [`ResultCode::Ok`], `ErrState` (the span does not decode), `ErrInval` (a bad expectation),
    /// `ErrMismatch` (the expectation failed, or fetch and data disagree).
    pub code: ResultCode,
}

impl Default for FlashCheck {
    fn default() -> Self {
        FlashCheck {
            base: 0,
            len: 0,
            digest: [0; SHA256_LEN],
            hex: String::new(),
            checked: false,
            matched: false,
            bad_expectation: false,
            fetch_agrees: false,
            code: ResultCode::Ok,
        }
    }
}

impl FlashCheck {
    /// The report, one line per element, without newlines. Printed on stdout unless `--quiet`, also with no
    /// expectation and when the span did not decode (the hex is then empty and the fetch line follows).
    #[must_use]
    pub fn lines(&self) -> Vec<String> {
        let mut out = Vec::with_capacity(4);
        out.push(alloc::format!("flash check sha256 {}", self.hex));
        out.push(alloc::format!(
            "            span   0x{:08X} + {} bytes, read through the address space",
            self.base,
            self.len
        ));
        if self.bad_expectation {
            out.push(String::from(
                "            EXPECTED <unparseable> -- 64 hex characters required; nothing was compared",
            ));
        } else if !self.checked {
            out.push(String::from(
                "            no expectation supplied (--expect-flash-sha256) -- computed, not checked",
            ));
        } else {
            out.push(alloc::format!(
                "            expectation {}",
                if self.matched { "HELD" } else { "FAILED" }
            ));
        }
        if !self.fetch_agrees {
            out.push(String::from(
                "            \u{26A0} FETCH PATH DISAGREES: region->backing over the same span holds other bytes, so \
                 instruction fetch and data reads do not see the same bytes",
            ));
        }
        out
    }

    /// The runner's rule: the run ends with exit 6 (after `ngfxe: flash check failed: <code>` on stderr) when the check
    /// did not pass and either an expectation was given or the span did not decode.
    #[must_use]
    pub fn fails_run(&self, expectation_given: bool) -> bool {
        self.code != ResultCode::Ok && (expectation_given || self.code == ResultCode::ErrState)
    }
}

/// The flash check over `len` bytes from guest address `base`; `expect` is `--expect-flash-sha256` (`None` or empty
/// for none). `len == 0` is [`ResultCode::ErrInval`], with nothing read.
pub fn check<S: FlashSpace + ?Sized>(sp: &mut S, base: u32, len: u32, expect: Option<&str>) -> FlashCheck {
    let mut out = FlashCheck {
        base,
        len,
        ..FlashCheck::default()
    };
    if len == 0 {
        out.code = ResultCode::ErrInval;
        return out;
    }
    // a span that does not decode is a finding, never a reason to skip (the region table is what it checks)
    match sp.region_span(base) {
        Some((rb, rs)) if u64::from(base) + u64::from(len) <= u64::from(rb) + u64::from(rs) => {}
        _ => {
            out.code = ResultCode::ErrState;
            return out;
        }
    }
    // the data path, as the CPU reads it: at once where the loads would only count and copy (plain memory), else load
    // by load
    let mut buf = alloc::vec![0u8; len as usize];
    if !sp.read_span(base, &mut buf) {
        for (i, b) in (0..len).zip(buf.iter_mut()) {
            *b = sp.read8(base.wrapping_add(i));
        }
    }
    out.digest = sha256(&buf);
    out.hex = Hex(&out.digest).to_string();
    // the fetch path: the core fetches from the backing, bypassing the bus. The bytes themselves are compared: a second
    // digest of the same megabytes would only hold up the phone's start
    out.fetch_agrees = sp.backing(base, len).is_none_or(|b| b == buf);
    if let Some(e) = expect.filter(|e| !e.is_empty()) {
        out.checked = true;
        let Some(want) = unhex::<SHA256_LEN>(e) else {
            out.bad_expectation = true;
            out.code = ResultCode::ErrInval;
            return out;
        };
        out.matched = want == out.digest;
        if !out.matched {
            out.code = ResultCode::ErrMismatch;
            return out;
        }
    }
    out.code = if out.fetch_agrees {
        ResultCode::Ok
    } else {
        ResultCode::ErrMismatch
    };
    out
}

impl<D, O> FlashSpace for ngfxe_emu_bus::Bus<'_, D, O>
where
    D: ngfxe_emu_bus::DeviceSet + ?Sized,
    O: ngfxe_emu_bus::BusObserver + ?Sized,
{
    fn region_span(&self, addr: u32) -> Option<(u32, u32)> {
        let v = self.cur();
        let r = v.region(v.region_at(addr)?)?;
        Some((r.base, r.size))
    }

    fn read8(&mut self, addr: u32) -> u8 {
        let ac = AccessCtx::harness(Time::ZERO);
        ngfxe_emu_bus::Bus::read8(self, &ac, addr)
    }

    /// [`ngfxe_emu_bus::Bus::read_plain_span`]: plain memory's byte loads reach no device or observer and only count,
    /// so the bytes and the count are the same.
    fn read_span(&mut self, addr: u32, out: &mut [u8]) -> bool {
        ngfxe_emu_bus::Bus::read_plain_span(self, addr, out)
    }

    fn backing(&self, addr: u32, len: u32) -> Option<&[u8]> {
        let v = self.cur();
        let r = v.region(v.region_at(addr)?)?;
        let b = r.backing?;
        let at = b.offset.wrapping_add(addr.wrapping_sub(r.base)) as usize;
        self.stores.bytes(b.store).get(at..at.checked_add(len as usize)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An expectation (`--expect-flash-sha256`) parses with `ngfxe_digest::unhex`.
    #[test]
    fn an_expectation_reads_back() {
        let d = sha256(b"abc");
        let h = Hex(&d).to_string();
        let parse = unhex::<SHA256_LEN>;
        assert_eq!(parse(&h), Some(d));
        assert_eq!(
            parse("BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD"),
            Some(d),
            "uppercase parses"
        );
        assert_eq!(parse("deadbeef"), None, "too short");
        assert_eq!(
            parse("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015adX"),
            None,
            "too long"
        );
        assert_eq!(
            parse("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015a?"),
            None
        );
    }

    /// A space of one flash region over `mem` at `base`: reads count, and a byte can be shadowed (a device over the
    /// data path the fetch path does not see).
    struct Fix {
        base: u32,
        mem: Vec<u8>,
        reads: u64,
        shadow: Option<(u32, u8)>,
    }

    impl FlashSpace for Fix {
        fn region_span(&self, addr: u32) -> Option<(u32, u32)> {
            let size = self.mem.len() as u32;
            (addr.wrapping_sub(self.base) < size).then_some((self.base, size))
        }
        fn read8(&mut self, addr: u32) -> u8 {
            self.reads += 1;
            if let Some((a, v)) = self.shadow
                && a == addr
            {
                return v;
            }
            self.mem[(addr - self.base) as usize]
        }
        fn backing(&self, addr: u32, len: u32) -> Option<&[u8]> {
            let o = (addr - self.base) as usize;
            self.mem.get(o..o + len as usize)
        }
    }

    const C2_BASE: u32 = 0x0100_0000;
    const C2_SIZE: u32 = 0x0001_0000;

    fn fix(base: u32) -> Fix {
        Fix {
            base,
            mem: (0..C2_SIZE)
                .map(|i| (i.wrapping_mul(31).wrapping_add(7)) as u8)
                .collect(),
            reads: 0,
            shadow: None,
        }
    }

    #[test]
    fn c2_matches_a_direct_digest() {
        let mut f = fix(C2_BASE);
        let rep = check(&mut f, C2_BASE, C2_SIZE, None);
        assert_eq!(rep.code, ResultCode::Ok);
        assert_eq!(rep.digest, sha256(&f.mem));
        assert!(rep.fetch_agrees);
        assert!(!rep.checked);
        assert_eq!(f.reads, u64::from(C2_SIZE), "every byte through the space");
        assert_eq!(rep.lines()[0], alloc::format!("flash check sha256 {}", rep.hex));
        assert_eq!(
            rep.lines()[0].find("sha256"),
            rep.lines()[1].find("span"),
            "the digest's word in the column of the lines below it"
        );
        assert_eq!(
            rep.lines()[2],
            "            no expectation supplied (--expect-flash-sha256) -- computed, not checked"
        );
    }

    #[test]
    fn c2_expectation_holds_and_fails() {
        let mut f = fix(C2_BASE);
        let good = check(&mut f, C2_BASE, C2_SIZE, None).hex;
        let r2 = check(&mut f, C2_BASE, C2_SIZE, Some(&good));
        assert_eq!(r2.code, ResultCode::Ok);
        assert!(r2.checked && r2.matched);
        assert_eq!(r2.lines()[2], "            expectation HELD");
        let r3 = check(&mut f, C2_BASE, C2_SIZE, Some(&"0".repeat(64)));
        assert_eq!(r3.code, ResultCode::ErrMismatch);
        assert!(r3.checked && !r3.matched);
        assert!(r3.fails_run(true));
        let r4 = check(&mut f, C2_BASE, C2_SIZE, Some("deadbeef"));
        assert_eq!(r4.code, ResultCode::ErrInval, "a typo is not 'no expectation'");
        assert!(r4.bad_expectation && !r4.matched);
        let r5 = check(&mut f, C2_BASE, C2_SIZE, Some(""));
        assert!(!r5.checked, "an empty expectation is none");
    }

    #[test]
    fn c2_sees_a_wrongly_based_region() {
        let mut a = fix(C2_BASE);
        let ra = check(&mut a, C2_BASE, C2_SIZE, None);
        // based one page lower: the span runs past the region's end -- reported, never skipped
        let mut b = fix(C2_BASE - 0x1000);
        let rb = check(&mut b, C2_BASE, C2_SIZE, None);
        assert_eq!(rb.code, ResultCode::ErrState);
        assert!(
            rb.fails_run(false),
            "a span that does not decode fails the run without an expectation"
        );
        assert_eq!(b.reads, 0);
        assert_eq!(rb.lines()[0], "flash check sha256 ", "the empty hex is printed");
        assert!(rb.lines()[3].contains("FETCH PATH DISAGREES"), "and the fetch line");
        // one byte anywhere moves the digest
        let mut c = fix(C2_BASE);
        c.mem[(C2_SIZE / 2) as usize] ^= 0xFF;
        let rc = check(&mut c, C2_BASE, C2_SIZE, None);
        assert_ne!(ra.digest, rc.digest);
        // a device shadowing the data path: fetch and data disagree, a mismatch without an expectation
        let mut d = fix(C2_BASE);
        d.shadow = Some((C2_BASE + 5, 0xAA ^ d.mem[5]));
        let rd = check(&mut d, C2_BASE, C2_SIZE, None);
        assert!(!rd.fetch_agrees);
        assert_eq!(rd.code, ResultCode::ErrMismatch);
        assert!(
            !rd.fails_run(false),
            "a disagreement ends the run only with an expectation"
        );
        assert_eq!(check(&mut d, C2_BASE, 0, None).code, ResultCode::ErrInval);
    }
}
