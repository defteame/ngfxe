// SPDX-License-Identifier: MPL-2.0

//! SVG's path data, the whole grammar (SVG 1.1 §8.3 and SVG 2's path chapter): `M L H V C S Q T A Z`, absolute and
//! relative, a command's letter left out where it repeats (after `M`, a repeat is an `L`), numbers in any of SVG's
//! spellings (`-.5e2`, `0.5.5` as two numbers) and an arc's flags written without a separator (`a10 10 0 0120 0`).
//! Read into absolute [`Seg`]s, one list a subpath, each closed.

use super::{Seg, Xy};

/// The text's subpaths, each its segments from where it starts, absolute, closed: where a subpath ends away from its
/// start (at `Z`, at the next `M`, or at the end of the text), a straight side back to its start is added. A subpath
/// that draws nothing (an `M` alone, or a `Z` straight after it) is left out.
///
/// # Errors
/// What is wrong: a text that does not start with `M`, a number missing or malformed, a flag not 0 or 1,
/// numbers after `Z`, a letter that is not a command.
pub fn parse(d: &str) -> Result<Vec<Vec<Seg>>, String> {
    let mut r = Reader { t: d.as_bytes(), i: 0 };
    let mut out: Vec<Vec<Seg>> = Vec::new();
    let mut segs: Vec<Seg> = Vec::new();
    let mut cur: Xy = [0.0, 0.0];
    let mut start: Xy = [0.0, 0.0];
    // the last cubic's second control point (for `S`), the last quadratic's control point (for `T`)
    let mut last_c2: Option<Xy> = None;
    let mut last_q: Option<Xy> = None;
    let mut cmd: Option<u8> = None;
    let mut started = false;
    let close = |segs: &mut Vec<Seg>, out: &mut Vec<Vec<Seg>>, cur: Xy, start: Xy| {
        if segs.is_empty() {
            return;
        }
        if gap(cur, start) {
            segs.push(Seg::Line { from: cur, to: start });
        }
        out.push(std::mem::take(segs));
    };
    while !r.at_end() {
        if let Some(c) = r.peek_cmd() {
            r.i += 1;
            cmd = Some(c);
        } else {
            match cmd {
                None => return Err("a path starts with `M x y`".to_owned()),
                Some(b'Z' | b'z') => return Err(format!("a number after `Z`, at {}", r.i)),
                Some(_) => {}
            }
        }
        let Some(c) = cmd else {
            return Err("a path starts with `M x y`".to_owned());
        };
        if !started && !matches!(c, b'M' | b'm') {
            return Err("a path starts with `M x y`".to_owned());
        }
        let rel = c.is_ascii_lowercase();
        let o = if rel { cur } else { [0.0, 0.0] };
        match c.to_ascii_uppercase() {
            b'M' => {
                let p = [r.num()? + o[0], r.num()? + o[1]];
                close(&mut segs, &mut out, cur, start);
                started = true;
                cur = p;
                start = p;
                last_c2 = None;
                last_q = None;
                // a repeat after M is a line
                cmd = Some(if rel { b'l' } else { b'L' });
                continue;
            }
            b'Z' => {
                close(&mut segs, &mut out, cur, start);
                cur = start;
                last_c2 = None;
                last_q = None;
                cmd = Some(b'Z');
                continue;
            }
            b'L' => {
                let p = [r.num()? + o[0], r.num()? + o[1]];
                segs.push(Seg::Line { from: cur, to: p });
                last_c2 = None;
                last_q = None;
            }
            b'H' => {
                let p = [r.num()? + o[0], cur[1]];
                segs.push(Seg::Line { from: cur, to: p });
                last_c2 = None;
                last_q = None;
            }
            b'V' => {
                let p = [cur[0], r.num()? + o[1]];
                segs.push(Seg::Line { from: cur, to: p });
                last_c2 = None;
                last_q = None;
            }
            b'C' => {
                let c1 = [r.num()? + o[0], r.num()? + o[1]];
                let c2 = [r.num()? + o[0], r.num()? + o[1]];
                let p = [r.num()? + o[0], r.num()? + o[1]];
                segs.push(Seg::Cubic {
                    from: cur,
                    c1,
                    c2,
                    to: p,
                });
                last_c2 = Some(c2);
                last_q = None;
            }
            b'S' => {
                let c1 = last_c2.map_or(cur, |q| [2.0 * cur[0] - q[0], 2.0 * cur[1] - q[1]]);
                let c2 = [r.num()? + o[0], r.num()? + o[1]];
                let p = [r.num()? + o[0], r.num()? + o[1]];
                segs.push(Seg::Cubic {
                    from: cur,
                    c1,
                    c2,
                    to: p,
                });
                last_c2 = Some(c2);
                last_q = None;
            }
            b'Q' => {
                let q = [r.num()? + o[0], r.num()? + o[1]];
                let p = [r.num()? + o[0], r.num()? + o[1]];
                segs.push(Seg::Quad { from: cur, c: q, to: p });
                last_c2 = None;
                last_q = Some(q);
            }
            b'T' => {
                let q = last_q.map_or(cur, |q| [2.0 * cur[0] - q[0], 2.0 * cur[1] - q[1]]);
                let p = [r.num()? + o[0], r.num()? + o[1]];
                segs.push(Seg::Quad { from: cur, c: q, to: p });
                last_c2 = None;
                last_q = Some(q);
            }
            b'A' => {
                let rx = r.num()?.abs();
                let ry = r.num()?.abs();
                let rot = r.num()?;
                let large = r.flag()?;
                let sweep = r.flag()?;
                let p = [r.num()? + o[0], r.num()? + o[1]];
                segs.push(Seg::Arc {
                    from: cur,
                    r: [rx, ry],
                    rot,
                    large,
                    sweep,
                    to: p,
                });
                last_c2 = None;
                last_q = None;
            }
            _ => return Err(format!("`{}` is not a path command", char::from(c))),
        }
        cur = segs.last().map_or(cur, Seg::to);
    }
    close(&mut segs, &mut out, cur, start);
    Ok(out)
}

/// Whether two points are apart (more than 10⁻⁹ px in either coordinate).
pub(crate) fn gap(a: Xy, b: Xy) -> bool {
    (a[0] - b[0]).abs() > 1e-9 || (a[1] - b[1]).abs() > 1e-9
}

struct Reader<'a> {
    t: &'a [u8],
    i: usize,
}

impl Reader<'_> {
    fn skip(&mut self) {
        while self
            .t
            .get(self.i)
            .is_some_and(|c| matches!(c, b' ' | b',' | b'\t' | b'\n' | b'\r' | b'\x0c'))
        {
            self.i += 1;
        }
    }

    fn at_end(&mut self) -> bool {
        self.skip();
        self.i >= self.t.len()
    }

    fn peek_cmd(&mut self) -> Option<u8> {
        self.skip();
        self.t
            .get(self.i)
            .copied()
            .filter(|c| b"MmLlHhVvCcSsQqTtAaZz".contains(c))
    }

    fn byte(&self, at: usize) -> u8 {
        self.t.get(at).copied().unwrap_or(0)
    }

    /// A number: `[+-]? (digits ('.' digits?)? | '.' digits) ([eE][+-]? digits)?`.
    fn num(&mut self) -> Result<f64, String> {
        self.skip();
        let s = self.i;
        let mut j = s;
        if matches!(self.byte(j), b'+' | b'-') {
            j += 1;
        }
        let int = j;
        while self.byte(j).is_ascii_digit() {
            j += 1;
        }
        let mut digits = j > int;
        if self.byte(j) == b'.' {
            let f = j + 1;
            let mut k = f;
            while self.byte(k).is_ascii_digit() {
                k += 1;
            }
            if k > f || digits {
                digits = true;
                j = k;
            }
        }
        if !digits {
            return Err(if self.i >= self.t.len() {
                "the path ends where a number was wanted".to_owned()
            } else {
                format!("a number was wanted at {s}")
            });
        }
        if matches!(self.byte(j), b'e' | b'E') {
            let mut k = j + 1;
            if matches!(self.byte(k), b'+' | b'-') {
                k += 1;
            }
            let e = k;
            while self.byte(k).is_ascii_digit() {
                k += 1;
            }
            if k > e {
                j = k;
            }
        }
        let word = std::str::from_utf8(self.t.get(s..j).unwrap_or_default()).unwrap_or_default();
        let v: f64 = word.parse().map_err(|_| format!("`{word}` is not a number"))?;
        if !v.is_finite() {
            return Err(format!("`{word}` is not a finite number"));
        }
        self.i = j;
        Ok(v)
    }

    /// An arc's flag: `0` or `1`, alone (no separator needed after it).
    fn flag(&mut self) -> Result<bool, String> {
        self.skip();
        match self.byte(self.i) {
            b'0' => {
                self.i += 1;
                Ok(false)
            }
            b'1' => {
                self.i += 1;
                Ok(true)
            }
            _ => Err(format!("an arc's flag (0 or 1) was wanted at {}", self.i)),
        }
    }
}
