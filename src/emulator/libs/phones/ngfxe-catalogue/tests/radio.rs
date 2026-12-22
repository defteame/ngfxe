// SPDX-License-Identifier: MPL-2.0

//! A product's radio systems are a set: the emulated network serves a product when it serves one system the product
//! uses, names the members it serves only in part (RH-20's EGPRS as GPRS), and refuses a product none of whose systems
//! it serves: a CDMA phone (the 3105 RH-48 on a modelled UPP8M die) is never booted into GSM, whichever board it is
//! paired with.

#![cfg(feature = "upp")] // the products judged here are the upp family's

use ngfxe_catalogue::modelled::{radio, world_serves};
use ngfxe_catalogue::{CATALOGUE, Catalogue, FirmwareIdentity, RefusalKind};
use ngfxe_desc::{
    Abilities, DspDefaults, DspImpl, Ev, Fact, Family, FamilyStatus, FirmwarePairing, ImageIdentity, ImageRole,
    Product, RadioSystem,
};

#[test]
fn the_reference_products_are_served_and_rh20_s_egprs_as_gprs() {
    let rh20 = CATALOGUE.products().find(|p| p.designator == "RH-20").expect("RH-20");
    assert_eq!(radio(rh20), Ok(vec![(RadioSystem::Egprs, RadioSystem::Gprs)]));
    let rm37 = CATALOGUE.products().find(|p| p.designator == "RM-37").expect("RM-37");
    assert_eq!(radio(rm37), Ok(vec![]));
    assert_eq!(world_serves(RadioSystem::Gsm), Some(RadioSystem::Gsm));
    assert_eq!(world_serves(RadioSystem::CdmaIs95), None);
}

/// A CDMA product on RH-20's own board: its pairing is legal, its board modelled, its radio not served.
static CDMA: Product = Product {
    designator: "RH-48",
    names: &["a synthetic CDMA phone"],
    label: Fact::Unknown("a test product"),
    parent: None,
    aliases: &[],
    boards: &[&ngfxe_products_upp_rh20::RH20_0901],
    pairings: &[FirmwarePairing {
        images: &[ImageIdentity {
            role: ImageRole::Mcu,
            designator: "RH-48",
        }],
        boards: &[&ngfxe_products_upp_rh20::RH20_0901],
        package: None,
        landmarks: None,
        landmarks_path: None,
        absent: &[],
        dsp: DspDefaults::All(DspImpl::Lle),
        ev: Ev::c("ngfxe:synthetic"),
    }],
    builds: &[],
    variants: &[],
    reference_variant: None,
    default_skin: None,
    radio: Fact::c(&[RadioSystem::CdmaIs95, RadioSystem::Amps], "ngfxe:synthetic"),
    abilities: Abilities::unread("synthetic"),
    legality: &[],
};

static FAMILY: Family = Family {
    name: "synthetic",
    products: &[&CDMA],
    status: FamilyStatus::Sketch,
    machine_digests: &[],
    capabilities: ngfxe_products_upp::CAPABILITIES,
};

static SYN: Catalogue = Catalogue { families: &[&FAMILY] };

mod ngfxe_products_upp_rh20 {
    pub(crate) use ngfxe_products_upp::products::rh20::RH20_0901;
}

#[test]
fn a_cdma_product_is_refused_in_words() {
    assert_eq!(
        radio(&CDMA),
        Err(
            "product RH-48 cannot run in this build: it uses CDMA IS-95, AMPS, and the emulated network is GSM with \
             GPRS only"
                .to_owned()
        )
    );
    let r = SYN
        .resolve(
            &FirmwareIdentity {
                product: Some("RH-48"),
                version: Some("4.08"),
                product_type: None,
                key: None,
            },
            None,
        )
        .expect_err("refused");
    assert_eq!(r.kind, RefusalKind::Unmodelled);
    assert!(r.why.contains("CDMA IS-95"), "{}", r.why);
}
