// SPDX-License-Identifier: MPL-2.0

//! The access gate. The edge's WAF rule turns away requests without the code before the tunnel; the gateway checks
//! again. It holds SHA-256 hashes of the access code, never the code: the current one and the previous (a rotation's
//! overlap), from `NGFXE_GW_GATE` (the chart's `gate.value`, or a Secret). It compares the cookie's hash with each in
//! constant time. A hash of a 128-bit random code opens nothing, so the hashes need no secret. `public`: no code asked,
//! the limits alone. Off only on a loopback origin (a local gateway, [`crate::Config`]).

use ngfxe_digest::{Hex, sha256, unhex_lower};

/// What admits a request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Gate {
    /// The code's hashes: the current first, then the previous (one or two).
    Hashes(Vec<[u8; 32]>),
    /// Open: the public release (`"gate": "public"`).
    Public,
    /// No gate: a local gateway on a loopback origin only.
    Off,
}

impl Gate {
    /// Whether the `Cookie` header `cookies` carries a value of the cookie `name` whose SHA-256 is one of the hashes.
    /// Every value of that name is compared with every hash, so the time does not tell which matched.
    #[must_use]
    pub fn admits(&self, cookies: Option<&str>, name: &str) -> bool {
        let hashes = match self {
            Gate::Public | Gate::Off => return true,
            Gate::Hashes(h) => h,
        };
        let mut ok = false;
        for value in cookies.into_iter().flat_map(|c| cookie_values(c, name)) {
            let got = sha256(value.as_bytes());
            for h in hashes {
                ok |= same(&got, h);
            }
        }
        ok
    }

    /// What `GET` reports of it, so a rotation can wait for the new one: the current hash's first 16 hexadecimal digits
    /// (the hash is public: the site's `gateway.json` carries it), `public` or `off`.
    #[must_use]
    pub fn fingerprint(&self) -> String {
        match self {
            Gate::Hashes(h) => h.first().map_or_else(String::new, |h| Hex(&h[..8]).to_string()),
            Gate::Public => String::from("public"),
            Gate::Off => String::from("off"),
        }
    }

    /// The gate a `gateway.json`'s `gate` names: `public`, or one or two SHA-256 hashes in hexadecimal, comma-separated.
    ///
    /// # Errors
    ///
    /// Why it is not one.
    pub fn parse(s: &str) -> Result<Gate, String> {
        let s = s.trim();
        if s == "public" {
            return Ok(Gate::Public);
        }
        let mut out = Vec::new();
        for part in s.split(',').map(str::trim) {
            match unhex_lower::<32>(part) {
                Some(h) => out.push(h),
                None => return Err(format!("{part:?} is not a SHA-256 in lower-case hexadecimal")),
            }
        }
        match out.len() {
            1 | 2 => Ok(Gate::Hashes(out)),
            n => Err(format!(
                "{n} hashes: the gate takes the current and at most the previous"
            )),
        }
    }
}

/// Every value of the cookie `name` in a `Cookie` header (RFC 6265 §5.4's `name=value; name2=value2`): a browser may
/// send two of one name (a host-only cookie beside the domain's).
fn cookie_values<'a>(header: &'a str, name: &'a str) -> impl Iterator<Item = &'a str> + 'a {
    header.split(';').filter_map(move |pair| {
        let (k, v) = pair.split_once('=')?;
        (k.trim() == name).then(|| v.trim().trim_matches('"'))
    })
}

/// Two digests equal, in a time that does not depend on where they differ.
fn same(a: &[u8; 32], b: &[u8; 32]) -> bool {
    let mut d = 0u8;
    for (x, y) in a.iter().zip(b) {
        d |= x ^ y;
    }
    std::hint::black_box(d) == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_gate_takes_the_current_and_the_previous_code() {
        let cur = Hex(&sha256(b"current-code")).to_string();
        let old = Hex(&sha256(b"old-code")).to_string();
        let g = Gate::parse(&format!("{cur},{old}")).unwrap();
        let name = "__Secure-ngfxe_code_prod";
        assert!(g.admits(Some("__Secure-ngfxe_code_prod=current-code"), name));
        assert!(g.admits(Some("a=b; __Secure-ngfxe_code_prod=old-code; c=d"), name));
        assert!(g.admits(
            Some("__Secure-ngfxe_code_prod=x; __Secure-ngfxe_code_prod=current-code"),
            name
        ));
        assert!(!g.admits(Some("__Secure-ngfxe_code_prod=other"), name));
        assert!(
            !g.admits(Some("__Secure-ngfxe_code_dev=current-code"), name),
            "another environment's cookie"
        );
        assert!(!g.admits(Some("x__Secure-ngfxe_code_prod=current-code"), name));
        assert!(!g.admits(None, name));
        assert_eq!(g.fingerprint(), cur[..16]);
        assert!(Gate::Public.admits(None, name) && Gate::Off.admits(None, name));
        assert_eq!(Gate::parse("public"), Ok(Gate::Public));
        for bad in ["", "abc", &cur.to_uppercase(), &format!("{cur},{old},{cur}")] {
            assert!(Gate::parse(bad).is_err(), "{bad}");
        }
    }
}
