// SPDX-License-Identifier: MPL-2.0

//! The phone as the network's operator knows it (`ngfxe_emu_session::open::handset`), by the build its image resolves
//! to: the form of settings its descriptor says the build takes, none where the phone has no browser, a push-to-talk
//! client where its board has the push-to-talk key, an e-mail program, a Sync program and a streaming player that take
//! the settings, and how long its programs take to be up after it registers. A build no product lists has no form the
//! operator knows.

use ngfxe_assembly::config::{Handset, Takes};
use ngfxe_emu_session::open::handset;

/// The phone an image of `product` at `version` resolves to, as the operator knows it.
fn of(product: &str, version: &str) -> Handset {
    let id = ngfxe_catalogue::FirmwareIdentity {
        product: Some(product),
        version: Some(version),
        product_type: None,
        key: None,
    };
    handset(&ngfxe_catalogue::resolve(&id, None).expect("a machine"))
}

#[test]
fn each_phone_is_sent_the_form_its_build_takes() {
    let cp = |poc, mail, sync_alone| Handset {
        takes: Some(Takes::Cp),
        poc,
        mail,
        stream: false,
        port_wait_s: 0,
        sync: true,
        sync_alone,
    };
    let ota = |sync| Handset {
        takes: Some(Takes::Ota),
        poc: false,
        mail: false,
        stream: false,
        port_wait_s: 0,
        sync,
        sync_alone: false,
    };
    // its e-mail program finds a server's address only in an APPADDR
    let apart = |poc| Handset {
        takes: Some(Takes::CpAppAddr),
        ..cp(poc, true, true)
    };
    let waits = Handset {
        port_wait_s: 15,
        ..cp(false, false, true)
    };
    for (product, version, want) in [
        // (its e-mail program takes none: a person types them in)
        ("RH-20", "4.08", waits),
        ("RH-20", "6.34", waits),
        ("RH-37", "6.22", apart(false)),
        ("RM-30", "3.52", apart(true)),
        ("RM-30", "5.22", apart(true)),
        ("NPL-5", "3.17", cp(true, true, true)),
        ("RM-37", "4.40", ota(true)),
        ("NHL-4JX", "5.41", ota(true)),
        ("RH-19", "6.31", ota(false)),
        ("RH-19", "3.10", ota(false)),
    ] {
        assert_eq!(of(product, version), want, "{product} {version}");
    }
    // where the build has their family, the phones that make an access point of each part of the settings, and a
    // mailbox and a Sync profile of theirs; the first gives its player the streaming part's access point
    for (product, version, stream, port_wait_s) in [("RH-51", "4.0421.4", true, 15), ("NHL-10", "5.53.0", false, 0)] {
        if !ngfxe_catalogue::CATALOGUE.products().any(|p| p.designator == product) {
            continue;
        }
        let by_name = Handset {
            takes: Some(Takes::CpByName),
            poc: false,
            mail: true,
            stream,
            port_wait_s,
            sync: true,
            sync_alone: false,
        };
        assert_eq!(of(product, version), by_name, "{product} {version}");
    }
    if ngfxe_catalogue::CATALOGUE.products().any(|p| p.designator == "RH-12") {
        let want = Handset {
            stream: true,
            ..cp(false, true, true)
        };
        assert_eq!(of("RH-12", "05.50"), want);
    }
    // a build with no table of content (an early phone's): no form known, so the operator sends its own, the OTA settings
    assert_eq!(of("NHM-7", "6.20").takes, None);
    // a build its product does not list: no form known, the client as its board has it
    assert_eq!(of("NPL-5", "3.10").takes, None);
    // a phone without a browser is sent nothing
    assert_eq!(
        of("RM-4", "8.11"),
        Handset {
            takes: Some(Takes::Nothing),
            poc: false,
            mail: false,
            stream: false,
            port_wait_s: 0,
            sync: false,
            sync_alone: false,
        }
    );
}
