// SPDX-License-Identifier: MPL-2.0

//! **What the catalogue's tests tell the resolver and read back**, shared by the test binaries that include it: an
//! image's identity as the resolver is told it, and a board's lines in a `--board list`.

#![allow(dead_code)] // each test binary that includes this module reads part of it

use ngfxe_catalogue::FirmwareIdentity;

/// An image's identity as the resolver is told it: its designator and version, and what the caller knows beside the
/// image (a product-type hint, the image's key) where it has them.
pub(crate) fn told<'a>(
    product: &'a str,
    version: &'a str,
    product_type: Option<&'a str>,
    key: Option<&'a str>,
) -> FirmwareIdentity<'a> {
    FirmwareIdentity {
        product: Some(product),
        version: Some(version),
        product_type,
        key,
    }
}

/// A board's lines in a `--board list`: from its id's line up to the next board's (a board's own lines are indented
/// deeper).
pub(crate) fn list_lines<'a>(list: &'a str, id: &str) -> Option<&'a str> {
    let start = list.find(&format!("  {id} "))?;
    let rest = &list[start..];
    let mut end = 0;
    for (i, line) in rest.split_inclusive('\n').enumerate() {
        if i > 0 && !line.starts_with("   ") {
            break;
        }
        end += line.len();
    }
    Some(&rest[..end])
}
