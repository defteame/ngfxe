// SPDX-License-Identifier: MPL-2.0

//! Which firmware an image is, as the image says it: the identity block and the product strings.
//!
//! The identity block is `ngfxe_fw_mcu::ident`'s (`V <version>`, the build date, the type designator, each on its
//! line): its DCT-4 grammar first, its wider one (versions of letters, digits and dots; four-digit years) when the
//! first finds nothing \[C:fw\]. An image whose blocks name two designators is read at its first block, and both
//! designators are recorded.
//!
//! A TIKU image spells its designator field as its flash files are named (`RH12_28_-` for the 6230's), which neither
//! grammar of `ngfxe_fw_mcu::ident` takes (they are held, rule for rule, to that crate's goldens). So a third reading
//! follows them here (`loose_block`: that crate's loose reading under its wide rule, `LooseRule::WIDE`): the same three
//! lines with a designator field of 3 to 16 letters, digits and `_ / + -`, taken only when the knowledge base's grammar
//! finds a designator in it, the field kept as spelled \[C:fw\]. The same reading
//! takes the date some builds of 2004 and 2005 spell with the month's name (`02-Apr-04`: the 7210 line's last
//! builds, the 6230i's first) \[C:fw\].
//!
//! The emulator reads a TIKU image's block by another rule, `ngfxe_fw_mcu::tiku::ident`: the DCT-4 grammar, then the
//! loose reading under `LooseRule::TIKU` (dashed dates only, a field of letters, digits, `_` and `-`), every `_`/`-`
//! segment of the field another product of the first's series. Where the two differ, the census keeps the knowledge
//! base's reading: the field `RM47_-48` names RM-47 here, and RM-47 and RM-48 there.
//!
//! The designators are the field's own (a shared build spells `RH-30/31`), normalised by the knowledge base's
//! grammar, then those of the image's product strings ([`super::names`]): a build made for two products names both
//! there even when its identity field names one (the 6230's image names `RH-12` and `RH-28`) \[C:fw\].

use ngfxe_fw_mcu::ident::{FwIdent, LooseRule, Rule, blocks, loose_blocks};

use super::Image;
use super::names::Found;
use crate::push_unique;
use crate::record::Identity;

/// The first identity block of `bytes` under `rule`, and a second designator when a later block names another, read
/// only where the first block's designator line is the first in the image spelled so (a line before the block that
/// spells the designator leaves the image unread under `rule`).
fn first_block(bytes: &[u8], base: u32, rule: Rule) -> Option<(FwIdent, Option<String>)> {
    let mut found = blocks(bytes, base, rule);
    let first = found.next()?;
    let Some(second) = found.find(|id| id.product != first.product).map(|id| id.product) else {
        return Some((first, None));
    };
    let needle = format!("\n{}\n", first.product);
    let line = bytes.windows(needle.len()).position(|w| w == needle.as_bytes())?;
    let at = usize::try_from(first.va.wrapping_sub(base)).ok()?;
    (line >= at).then_some((first, Some(second)))
}

/// The first block of `bytes` whose designator field is a compound the strict grammars refuse, or whose date names its
/// month: the loose reading under [`LooseRule::WIDE`], the field the knowledge base's grammar finds a designator in,
/// kept as spelled.
fn loose_block(bytes: &[u8], base: u32) -> Option<FwIdent> {
    let block = loose_blocks(bytes, base, &LooseRule::WIDE, |f| {
        !ngfxe_fw_kb::designators(f).is_empty()
    })
    .next()?;
    Some(FwIdent {
        va: block.va,
        version: block.version,
        date: block.date,
        product: block.field,
    })
}

/// The identity of `img`, with the designators and model names of its product strings (`found`).
#[must_use]
pub fn read(img: &Image<'_>, found: &Found) -> Option<Identity> {
    let (id, second) = first_block(img.bytes, img.base, Rule::Dct4)
        .or_else(|| first_block(img.bytes, img.base, Rule::Bb5))
        .or_else(|| loose_block(img.bytes, img.base).map(|id| (id, None)))?;
    let mut designators: Vec<String> = Vec::new();
    for d in ngfxe_fw_kb::designators(&id.product) {
        push_unique(&mut designators, d.as_str().to_owned());
    }
    if let Some(d) = second.as_deref().and_then(ngfxe_fw_kb::normalise) {
        push_unique(&mut designators, d.as_str().to_owned());
    }
    let mut models: Vec<[String; 2]> = Vec::new();
    for (model, designator) in &found.products {
        if let Some(d) = ngfxe_fw_kb::normalise(designator) {
            push_unique(&mut designators, d.as_str().to_owned());
            push_unique(&mut models, [model.clone(), d.as_str().to_owned()]);
        }
    }
    Some(Identity {
        source: "identity-block".to_owned(),
        version: id.version,
        date: id.date,
        product: id.product,
        designators,
        models,
    })
}

#[cfg(test)]
mod tests {
    use super::read;
    use crate::probe::Image;
    use crate::probe::names::scan;
    use crate::record::Platform;

    fn image(text: &[u8]) -> Vec<u8> {
        let mut b = vec![0u8; 0x200];
        b.extend_from_slice(text);
        b.extend_from_slice(&[0u8; 64]);
        b
    }

    #[test]
    fn a_shared_build_names_every_product_it_serves() {
        let b = image(b"V 05.35   \n10-02-05\nRH-900\n(c) Nokia\0Nokia 9990RH-900\0Nokia 9990RH-901\0");
        let id = read(&Image::new(&b, Platform::Tiku), &scan(&b)).unwrap();
        assert_eq!(
            (id.version.as_str(), id.date.as_str(), id.product.as_str()),
            ("05.35", "10-02-05", "RH-900")
        );
        assert_eq!(id.designators, ["RH-900", "RH-901"]);
        assert_eq!(
            id.models,
            [
                ["Nokia 9990".to_owned(), "RH-900".to_owned()],
                ["Nokia 9990".to_owned(), "RH-901".to_owned()]
            ]
        );
        assert_eq!(id.source, "identity-block");
    }

    #[test]
    fn a_compound_field_and_a_wide_version_are_read() {
        let b = image(b"V a4.08\n15-03-04\nRH-902/903\n(c) NMP");
        let id = read(&Image::new(&b, Platform::Dct4), &scan(&b)).unwrap();
        assert_eq!((id.version.as_str(), id.product.as_str()), ("a4.08", "RH-902/903"));
        assert_eq!(id.designators, ["RH-902", "RH-903"]);
        let b = image(b"V 7.0642.0\n10-11-06\nRH-904\n(c) NMP");
        let id = read(&Image::new(&b, Platform::Wd2), &scan(&b)).unwrap();
        assert_eq!(
            (id.version.as_str(), id.designators.as_slice()),
            ("7.0642.0", &["RH-904".to_owned()][..])
        );
    }

    #[test]
    fn a_compound_designator_field_is_read_by_the_loose_grammar() {
        let b = image(
            b"\x14\x1cu\0V 05.35\n03-02-05\nRH900_901_-\nGSM P1.1\n(c) NMP.\0\0Nokia 9990RH-900\0Nokia 9990RH-901\0",
        );
        let id = read(&Image::new(&b, Platform::Tiku), &scan(&b)).unwrap();
        assert_eq!(
            (id.version.as_str(), id.date.as_str(), id.product.as_str()),
            ("05.35", "03-02-05", "RH900_901_-")
        );
        assert_eq!(id.designators, ["RH-900", "RH-901"]);
        // a field that names no designator is not an identity
        let b = image(b"V 1.2.3\n01-02-03\nhello_world\n");
        assert!(read(&Image::new(&b, Platform::Tiku), &scan(&b)).is_none());
    }

    #[test]
    fn a_date_that_names_its_month_is_read_by_the_loose_grammar() {
        let b = image(b"PR\0V 5.62\n02-Apr-04\nNHL-900\n(c) Nokia\0\0");
        let id = read(&Image::new(&b, Platform::Dct4), &scan(&b)).unwrap();
        assert_eq!(
            (id.version.as_str(), id.date.as_str(), id.product.as_str()),
            ("5.62", "02-Apr-04", "NHL-900")
        );
        assert_eq!(id.designators, ["NHL-900"]);
        // a dotted date with a compound field: the wide rule's alone
        let b = image(b"V 5.62\n03.02.05\nRH900_901_-\n(c) NMP");
        let id = read(&Image::new(&b, Platform::Dct4), &scan(&b)).unwrap();
        assert_eq!((id.date.as_str(), id.product.as_str()), ("03.02.05", "RH900_901_-"));
        // what is not a date in the date's line is not an identity
        let b = image(b"V 5.62\nhello-you\nNHL-900\n");
        assert!(read(&Image::new(&b, Platform::Dct4), &scan(&b)).is_none());
    }

    #[test]
    fn two_blocks_naming_two_products_read_as_the_first_with_both_designators() {
        let b = image(b"V 03.12\n01-02-04\nRH-902\n(c) NMP\0\0V 03.12\n01-02-04\nRH-903\n(c) NMP");
        let id = read(&Image::new(&b, Platform::Dct4), &scan(&b)).unwrap();
        assert_eq!((id.version.as_str(), id.product.as_str()), ("03.12", "RH-902"));
        assert_eq!(id.designators, ["RH-902", "RH-903"]);
        assert!(read(&Image::new(&[0u8; 0x300], Platform::Dct4), &scan(&[])).is_none());
        // the first designator's line spelled before its block: the strict grammars' reading is left, the loose one
        // reads the first block alone
        let b = image(b"\nRH-902\n\0V 03.12\n01-02-04\nRH-902\n(c) NMP\0\0V 03.12\n01-02-04\nRH-903\n(c) NMP");
        let id = read(&Image::new(&b, Platform::Dct4), &scan(&b)).unwrap();
        assert_eq!(
            (id.product.as_str(), id.designators.as_slice()),
            ("RH-902", &["RH-902".to_owned()][..])
        );
    }
}
