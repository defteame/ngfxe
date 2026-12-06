// SPDX-License-Identifier: MPL-2.0

//! The die's layout on synthetic images (`ngfxe_testkit::synth::mcu`, built from the documented layouts, never cut from
//! firmware): the window from the header, the containers' areas, the die-size rule and the reference constants.

use ngfxe_fw_write::layout::{
    Area, ContainerAreas, DieLayout, LayoutBasis, LayoutError, Nor, PPM_BASE, PPM_SIZE, Placed, die_bytes,
};
use ngfxe_testkit::synth::mcu::{BASE, McuSpec, image};

#[test]
fn the_die_map_of_record() {
    // the reference implementation's constants (a change is a golden move)
    assert_eq!((PPM_BASE, PPM_SIZE), (0x0180_0000, 0x0020_0000));
}

/// The die's layout: the window from the header where it names one on the die past the span, else the fixed one; with
/// the containers' areas, the window's, the content image's and the permanent memory's (the 3220 06.22's containers'
/// areas: addresses, no byte of firmware).
#[test]
fn the_die_layout_from_the_header_and_the_containers() {
    const NOR: Nor = Nor {
        base: BASE,
        size: 0x0100_0000,
    };
    let of = |base: u32| {
        let img = image(&McuSpec {
            ppm_window: (base, 0x0200_0000),
            ..McuSpec::typical(5)
        });
        DieLayout::of_image(&img, NOR)
    };
    // the default base, as every registered build's header names it: the reference layout
    assert_eq!(of(0x0180_0000), DieLayout::RECORD);
    assert_eq!(
        DieLayout::RECORD.window,
        Area {
            base: PPM_BASE,
            bytes: PPM_SIZE
        }
    );
    assert_eq!(
        DieLayout::RECORD.pmm,
        Area {
            base: 0x01A0_0000,
            bytes: 0x005F_0000
        }
    );
    // another base on the die: the header's
    let later = of(0x0182_0000);
    assert_eq!(
        (later.window.base, later.window.bytes, later.window_basis),
        (0x0182_0000, PPM_SIZE, LayoutBasis::Header)
    );
    assert_eq!((later.content, later.pmm), (None, DieLayout::RECORD.pmm));
    // none on the die, inside the span, off a 64 KiB boundary, without room for a window: the reference layout
    for base in [0xFFFF_FFFF, 0, 0x0100_0000, 0x0182_0100, 0x01F0_0000] {
        assert_eq!(of(base), DieLayout::RECORD, "{base:#x}");
    }
    assert_eq!(DieLayout::of_image(&[], NOR), DieLayout::RECORD);
    // the containers' areas
    let mcu = [
        (0x0100_0000, 0x0101_FFFF),
        (0x0102_0000, 0x0181_FFFF),
        (0x01E6_0000, 0x01FD_FFFF),
    ];
    let win = [(0x0182_0000, 0x01A3_FFFF)];
    let content = [(0x01D0_0000, 0x01E5_FFFF), (0x01A4_0000, 0x01CF_FFFF)];
    let areas = ContainerAreas {
        mcu: &mcu,
        window: Some(Placed {
            base: 0x0182_0000,
            len: 0x0018_07D4,
            areas: &win,
        }),
        content: Some(Placed {
            base: 0x01A4_0000,
            len: 0x0037_0000,
            areas: &content,
        }),
    };
    let l = later.with_areas(&areas).unwrap();
    assert_eq!(
        l.window,
        Area {
            base: 0x0182_0000,
            bytes: 0x0022_0000
        }
    );
    assert_eq!(
        l.content,
        Some(Area {
            base: 0x01A4_0000,
            bytes: 0x0042_0000
        })
    );
    assert_eq!(
        (l.pmm, l.pmm_basis),
        (
            Area {
                base: 0x01E6_0000,
                bytes: 0x0018_0000
            },
            LayoutBasis::Containers
        )
    );
    assert_eq!(
        die_bytes(&[l.window, l.pmm, l.content.unwrap()], BASE),
        Some(0x0100_0000)
    );
    // the 5140's: the MCU container's areas back to back, the window's among them -- the permanent memory its own area
    // after the window's, not joined into it
    let back_to_back = [
        (0x0100_0000, 0x0100_FFFF),
        (0x0101_0000, 0x017F_FFFF),
        (0x0180_0000, 0x019A_FFFF),
        (0x019B_0000, 0x01FE_FFFF),
    ];
    let l = DieLayout::RECORD
        .with_areas(&ContainerAreas {
            mcu: &back_to_back,
            window: Some(Placed {
                base: 0x0180_0000,
                len: 0x0014_6AB0,
                areas: &[(0x0180_0000, 0x019A_FFFF)],
            }),
            content: None,
        })
        .unwrap();
    assert_eq!(
        (l.window, l.pmm, l.pmm_basis),
        (
            Area {
                base: 0x0180_0000,
                bytes: 0x001B_0000
            },
            Area {
                base: 0x019B_0000,
                bytes: 0x0064_0000
            },
            LayoutBasis::Containers
        )
    );
    // the MCU's areas alone on the reference layout: the default category 2
    let six = DieLayout::RECORD
        .with_areas(&ContainerAreas {
            mcu: &[(0x0100_0000, 0x017F_FFFF), (0x01A0_0000, 0x01FE_FFFF)],
            ..ContainerAreas::default()
        })
        .unwrap();
    assert_eq!((six.window, six.pmm), (DieLayout::RECORD.window, DieLayout::RECORD.pmm));
    // refusals
    assert_eq!(
        DieLayout::RECORD.with_areas(&areas),
        Err(LayoutError::WindowNotAtHeader {
            container: 0x0182_0000,
            window: 0x0180_0000
        })
    );
    let out = ContainerAreas {
        content: Some(Placed {
            base: 0x01A4_0000,
            len: 0x0050_0000,
            areas: &content,
        }),
        ..areas
    };
    assert_eq!(
        later.with_areas(&out),
        Err(LayoutError::ContentArea {
            base: 0x01A4_0000,
            len: 0x0050_0000
        })
    );
}
