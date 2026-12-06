// SPDX-License-Identifier: MPL-2.0

//! The derive's compile-fail cases: each file under `tests/ui/` must fail with its `.stderr` message. Covered: a field
//! with no state attribute or two, a fact without a reason, an unknown skip reason or encoding, an encoding on a
//! skipped field, `#[whole]` on a scalar or a `Vec`, `#[state]` on a type with no visit, a `#[schema(…)]` key where it
//! does not belong, and an enum. The toolchain is pinned (`rust-toolchain.toml`); after a pin move,
//! `TRYBUILD=overwrite` regenerates the output, to be read before it is committed.

#[test]
fn derive_refuses_what_it_must() {
    let t = trybuild::TestCases::new();
    t.compile_fail("tests/ui/*.rs");
}
