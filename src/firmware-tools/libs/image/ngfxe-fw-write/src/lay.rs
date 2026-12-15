// SPDX-License-Identifier: MPL-2.0

//! The laid die: what `ngfxe run --firmware|--flash [--pmm F [--pmm-base A]] [--ppm W]` puts on the board's NOR before
//! the machine runs (the 16 MiB image `--steps 0 --nor-out` saves), laid as the reference implementation lays it.
//!
//! The steps \[C\], cited by number below:
//!
//! 1. stage the image (`1..=`[`STAGE_MAX`] bytes);
//! 2. resolve the machine from it (the catalogue's job, between [`stage`] and [`lay`]);
//! 3. check the image fits the board's NOR, and that `--flash` is exactly the NOR;
//! 4. fill the NOR with `0xFF` and copy the image to its start;
//! 5. read the MCU span from the image's header (`ngfxe_fw_mcu::span`);
//! 6. lay the PMM at its base (refused before the MCU span's end);
//! 7. erase the PPM window and lay the window image in it, which must start `PPM\0` or `PPMV` (the firmware's own test,
//!    made loud); a PMM laid into the window is erased;
//! 8. after the attach, compare the NOR with the PMM as laid.
//!
//! The layout ([`DieLayout`], [`crate::layout`]): the window's base is the image's header `+0x8C` where it names one on
//! the die (`DieLayout::of_image`: `0x01800000` on every registered build, `0x01820000` on the 3220's latest builds),
//! unless the caller gives the layout its containers make ([`Spec::with_layout`], the factory's `dct4-image`
//! procedure). A content image ([`Spec::with_content`]: a later package's content, laid at its own address, such as the
//! 3220's `0x01A40000`) is laid last: its area (the layout's, else its own span) is erased and the image copied; a PMM
//! in the area is erased with it.
//!
//! Host-free: files come in as [`Content`] (the bytes, or what the host found instead), so each refusal lands at its
//! point in the sequence with its recorded words and exit status ([`Refusal`]). The run's stdout lines come back as
//! data ([`Laid::lines`]); a refusal carries the lines printed before it ([`Refused::printed`]).
//!
//! Where the image names nothing else, the reference implementation's constants hold: the window at `0x01800000`, the
//! PMM base `0x01A00000`, the 64 MiB staging bound.
//!
//! Where the reference procedure's behaviour is undefined, the Rust never writes out of bounds. It refuses as the
//! reference implementation was measured to, or with a refusal of its own where no input reaches the case (a change is
//! a golden move, `CONTRIBUTING.md#golden-moves`):
//!
//! - D-1: the PMM's fit check sums `poff + psz` in 32 bits \[C\] (step 6; an `unsigned long` on the reference
//!   implementation's LLP64 build), so a flat PMM of 16 MiB + 1 or more at a base within 16 MiB of 4 GiB passes it and
//!   the read lands 4 GiB past the staging buffer. Measured (16 MiB and 16 bytes at `0xFFFFFFF0`), that read came back
//!   short and the run refused "short read" (exit 2). The Rust keeps the 32-bit check and gives that refusal,
//!   [`Refusal::PmmShortRead`], without the write.
//! - D-2: the window is erased without a bound of its own \[C\] (step 7), so a NOR that ends inside the window would
//!   overrun (no board has one: both are 16 MiB). The Rust refuses with [`Refusal::PpmWindowOffDie`].
//! - D-3: the window's erase follows the PMM \[C\] (steps 6, 7), so a window that covers the PMM erases it. On an image
//!   whose header names its own window (`DieLayout::of_image`), that window takes the default size, which on an 8 MiB
//!   die runs over the permanent memory the containers put right above the window (the 3100's `0x01550000` + 2 MiB
//!   past `0x01680000`). There the Rust refuses with [`Refusal::PpmWindowOverPmm`] rather than erase the PMM; a layout
//!   its containers give bounds the window by its own erase area, and the reference implementation's fixed window
//!   keeps the recorded behaviour.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt;

use ngfxe_fw_mcu::span::{DIE_HDR_END, mcu_bytes};

use crate::layout::{Area, DieLayout, LayoutBasis, Nor, PMM_BASE};

/// The staging bound: an image longer than this is refused before the machine is known \[C\] (step 1).
pub const STAGE_MAX: u32 = 0x0400_0000;

/// The window magics the firmware's PPM accessor takes (04.08 `0x0145D0B4`) \[C\]; to the firmware anything else is no
/// PPM. [`crate::die`]'s window check holds a window to them too.
pub const PPM_MAGICS: [[u8; 4]; 2] = [*b"PPM\0", *b"PPMV"];

/// What the laying needs of the resolved machine, as plain data \[C\] (step 2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DieBoard<'a> {
    /// The board's id, named in the refusal of an image larger than its NOR.
    pub id: &'a str,
    /// Its NOR: the base where the silicon decodes chip select 0 (anything but `0x01000000` is refused before the
    /// laying) and the size in bytes.
    pub nor: Nor,
}

/// A file named on the command line, as the host found it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Content<'a> {
    /// The whole file.
    Bytes(&'a [u8]),
    /// It could not be opened (absent, a directory, no access).
    CannotOpen,
    /// It opened and is this long, but its bytes are not here: a read came back short, or the host did not read a
    /// file the laying refuses by its size anyway (longer than [`STAGE_MAX`], the NOR or the window).
    Unread(u64),
}

impl Content<'_> {
    /// The length the refusals report, a 32-bit `long`: `-1` past `i32::MAX` (\[D\] `ftell` on the reference
    /// implementation's LLP64 build, MSVC's); `None` when the file did not open.
    fn reported_len(&self) -> Option<i64> {
        let len = match *self {
            Content::Bytes(b) => b.len() as u64,
            Content::Unread(n) => n,
            Content::CannotOpen => return None,
        };
        Some(
            i64::try_from(len)
                .ok()
                .filter(|&n| n <= i64::from(i32::MAX))
                .unwrap_or(-1),
        )
    }
}

/// A file and its name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Input<'a> {
    /// The name, as given on the command line (the refusals print it).
    pub name: &'a str,
    /// What the host found.
    pub content: Content<'a>,
}

/// Which flag named the image \[C\].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ImageFlag {
    /// `--firmware`: an MCU image (or a whole die), laid at the flash base, the rest of the NOR erased.
    Firmware,
    /// `--flash`: a whole die, exactly the NOR's size.
    Flash,
}

/// What to lay.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Spec<'a> {
    /// The flag that named the image.
    pub flag: ImageFlag,
    /// The image: an MCU image or a whole die.
    pub image: Input<'a>,
    /// `--pmm`: a flat PMM image.
    pub pmm: Option<Input<'a>>,
    /// `--pmm-base`: where `--pmm` is laid (PMM category 2's base \[C\], step 6); [`PMM_BASE`] unless moved.
    pub pmm_base: u32,
    /// `--ppm`: a window image (a language pack, or a UCP while the factory extracts content).
    pub ppm: Option<Input<'a>>,
    /// A content image and the address it is laid at (its container's CPU base).
    pub content: Option<(Input<'a>, u32)>,
    /// The layout its containers give; `None`: the image's own (`DieLayout::of_image`).
    pub layout: Option<DieLayout>,
}

impl<'a> Spec<'a> {
    /// `--firmware <image>`, nothing else laid.
    #[must_use]
    pub fn firmware(name: &'a str, image: &'a [u8]) -> Self {
        Spec {
            flag: ImageFlag::Firmware,
            image: Input {
                name,
                content: Content::Bytes(image),
            },
            pmm: None,
            pmm_base: PMM_BASE,
            ppm: None,
            content: None,
            layout: None,
        }
    }

    /// `--flash <die>`, nothing else laid.
    #[must_use]
    pub fn flash(name: &'a str, die: &'a [u8]) -> Self {
        Spec {
            flag: ImageFlag::Flash,
            ..Spec::firmware(name, die)
        }
    }

    /// With `--pmm <name>` at the default base.
    #[must_use]
    pub fn with_pmm(self, name: &'a str, pmm: &'a [u8]) -> Self {
        Spec {
            pmm: Some(Input {
                name,
                content: Content::Bytes(pmm),
            }),
            ..self
        }
    }

    /// With `--ppm <name>`.
    #[must_use]
    pub fn with_ppm(self, name: &'a str, ppm: &'a [u8]) -> Self {
        Spec {
            ppm: Some(Input {
                name,
                content: Content::Bytes(ppm),
            }),
            ..self
        }
    }

    /// With `--pmm-base <base>`.
    #[must_use]
    pub fn with_pmm_base(self, pmm_base: u32) -> Self {
        Spec { pmm_base, ..self }
    }

    /// With a content image `name` laid at `base` (its container's CPU base).
    #[must_use]
    pub fn with_content(self, name: &'a str, image: &'a [u8], base: u32) -> Self {
        Spec {
            content: Some((
                Input {
                    name,
                    content: Content::Bytes(image),
                },
                base,
            )),
            ..self
        }
    }

    /// With the layout a package's containers give (`DieLayout::with_areas`) in place of the image's own.
    #[must_use]
    pub fn with_layout(self, layout: DieLayout) -> Self {
        Spec {
            layout: Some(layout),
            ..self
        }
    }
}

/// The PMM as laid: what the NOR is compared with after the attach (step 8).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PmmLaid {
    /// The name it was given by.
    pub name: String,
    /// Its base address.
    pub base: u32,
    /// Its length in bytes.
    pub len: u32,
}

/// The window image as laid.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PpmLaid {
    /// The name it was given by.
    pub name: String,
    /// Its length in bytes (the rest of the window is erased).
    pub len: u32,
}

/// The content image as laid.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContentLaid {
    /// The name it was given by.
    pub name: String,
    /// Its base.
    pub base: u32,
    /// Its length in bytes.
    pub len: u32,
    /// The area erased before it was laid.
    pub area: Area,
}

/// The laid die.
#[derive(Clone, PartialEq, Eq)]
pub struct Laid {
    /// The NOR's bytes, `flash_size` of them, index 0 at [`Laid::base`].
    pub die: Vec<u8>,
    /// The flash base.
    pub base: u32,
    /// The image file's length, laid at the flash base.
    pub image_len: u32,
    /// The MCU span (`ngfxe_fw_mcu::span`), which C2, the firmware hash, the identity and the landmarks cover: the
    /// image's length for a bare MCU image, the header's extent (`+0xFC`) for a whole die.
    pub mcu_bytes: u32,
    /// The PMM, when one was laid.
    pub pmm: Option<PmmLaid>,
    /// The window image, when one was laid.
    pub ppm: Option<PpmLaid>,
    /// The content image, when one was laid.
    pub content: Option<ContentLaid>,
    /// The layout the die was laid by.
    pub layout: DieLayout,
    /// The laying's stdout lines, in order, without their newlines (the caller drops them under `--quiet`).
    pub lines: Vec<String>,
}

impl fmt::Debug for Laid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Laid")
            .field("die", &format_args!("[{} bytes]", self.die.len()))
            .field("base", &format_args!("{:#010x}", self.base))
            .field("image_len", &self.image_len)
            .field("mcu_bytes", &self.mcu_bytes)
            .field("pmm", &self.pmm)
            .field("ppm", &self.ppm)
            .field("content", &self.content)
            .field("layout", &self.layout)
            .field("lines", &self.lines)
            .finish()
    }
}

impl Laid {
    /// The MCU span of the die: what C2 hashes and the entry, identity and landmarks are read from.
    #[must_use]
    pub fn mcu(&self) -> &[u8] {
        self.die.get(..self.mcu_bytes as usize).unwrap_or(&self.die)
    }

    /// The check after the NOR is attached \[C\] (step 8): `nor` (the attached NOR's array, index 0 at the flash base)
    /// must hold the PMM where the laying put it. `Ok(None)` without `--pmm`, else the line the run prints (the caller
    /// drops it under `--quiet`).
    ///
    /// # Errors
    /// [`Refusal::PmmNotOnDie`] (exit status 4).
    pub fn pmm_on_die(&self, nor: &[u8]) -> Result<Option<String>, Refusal> {
        let Some(p) = &self.pmm else { return Ok(None) };
        let off = p.base.wrapping_sub(self.base) as usize;
        let range = off..off.saturating_add(p.len as usize);
        match (nor.get(range.clone()), self.die.get(range)) {
            (Some(a), Some(b)) if a == b => Ok(Some(format!(
                "pmm       on the die: 0x{:08X} + {} bytes == {}",
                p.base, p.len, p.name
            ))),
            _ => Err(Refusal::PmmNotOnDie { base: p.base }),
        }
    }
}

/// The line `--nor-out` prints once the die is written \[C\] (by `ngfxe run --nor-out` and `ngfxe-fw die lay`): `name`
/// as given, `size` the die's length.
#[must_use]
pub fn nor_out_line(name: &str, size: usize) -> String {
    format!("nor-out   {name} ({size} bytes)")
}

/// Why the laying refuses \[C\]. [`fmt::Display`] gives the recorded words, without the program's `ngfxe: ` prefix and
/// newline. Each refusal is an input that does not open or fit, or an internal failure ([`Refusal::is_internal`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The image could not be opened \[C\] (step 1).
    ImageCannotOpen {
        /// The name given.
        name: String,
    },
    /// The image's length is outside `1..=`[`STAGE_MAX`] \[C\] (step 1).
    ImageSize {
        /// The name given.
        name: String,
        /// Its length as a 32-bit `long` (`-1` past `i32::MAX`).
        len: i64,
    },
    /// A buffer could not be allocated \[C\] (exit status 4).
    OutOfMemory,
    /// The image read came back short \[C\] (step 1).
    ImageShortRead {
        /// The name given.
        name: String,
    },
    /// The image is larger than the board's NOR \[C\] (step 3).
    ImageLargerThanNor {
        /// The name given.
        name: String,
        /// Its length.
        len: u32,
        /// The board's id.
        board: String,
        /// The NOR's size.
        flash_size: u32,
    },
    /// `--flash` is not exactly the NOR's size \[C\] (step 3).
    FlashNotWholeDie {
        /// The name given.
        name: String,
        /// Its length.
        len: u32,
        /// The NOR's size.
        flash_size: u32,
    },
    /// The PMM could not be opened \[C\] (step 6).
    PmmCannotOpen {
        /// The name given.
        name: String,
    },
    /// The PMM is empty, below the flash base, or runs past the NOR \[C\] (step 6; summed in 32 bits: D-1).
    PmmDoesNotFit {
        /// The name given.
        name: String,
        /// Its length as a 32-bit `long`.
        len: i64,
        /// The base it was to be laid at.
        base: u32,
    },
    /// The PMM's base lies inside the MCU span \[C\] (step 6).
    PmmOverwritesMcu {
        /// The base it was to be laid at.
        base: u32,
        /// One past the MCU span's last byte.
        mcu_end: u32,
    },
    /// The PMM read came back short \[C\] (step 6; and D-1's wrapped case, as measured).
    PmmShortRead {
        /// The name given.
        name: String,
    },
    /// The PPM window lies inside the MCU span \[C\] (step 7).
    PpmInsideMcu {
        /// The window's base.
        window: u32,
        /// One past the MCU span's last byte.
        mcu_end: u32,
    },
    /// The window does not lie on the NOR (D-2: the Rust's own refusal; every registered board holds the window).
    PpmWindowOffDie {
        /// The window's base.
        window: u32,
        /// The window's size.
        window_size: u32,
        /// The board's id.
        board: String,
        /// The flash base.
        flash_base: u32,
        /// The NOR's size.
        flash_size: u32,
    },
    /// The window, the default size at the image header's base, would erase the PMM laid before it (D-3: the Rust's
    /// own refusal; no registered build's layout has one).
    PpmWindowOverPmm {
        /// The window's base.
        window: u32,
        /// The window's size.
        window_size: u32,
        /// The PMM's base.
        pmm_base: u32,
        /// The PMM's length.
        pmm_len: u32,
    },
    /// The window image could not be read \[C\] (step 7).
    PpmCannotRead {
        /// The name given.
        name: String,
        /// The length reported (0: it is reset first and set only for a size refusal).
        len: u32,
        /// The window's size.
        window_size: u32,
    },
    /// The window image is empty or longer than the window \[C\] (step 7).
    PpmDoesNotFit {
        /// The name given.
        name: String,
        /// Its length, or 0 when the length reported is none (0 or `-1`).
        len: u32,
        /// The window's size.
        window_size: u32,
    },
    /// The window does not start `PPM\0` or `PPMV` \[C\] (step 7).
    PpmNoMagic {
        /// The name given.
        name: String,
    },
    /// After the attach, the NOR does not hold the PMM \[C\] (step 8; exit status 4).
    PmmNotOnDie {
        /// The PMM's base.
        base: u32,
    },
    /// The content image could not be read (the Rust's own words, as the window's).
    ContentCannotRead {
        /// The name given.
        name: String,
    },
    /// The content image is empty, does not lie on the NOR, or does not lie inside its area.
    ContentDoesNotFit {
        /// The name given.
        name: String,
        /// Its length (0 when none is reported).
        len: u32,
        /// Its base.
        base: u32,
        /// The area it must lie in.
        area: Area,
    },
    /// The content image's area lies inside the MCU span.
    ContentInsideMcu {
        /// The area's base.
        base: u32,
        /// One past the MCU span's last byte.
        mcu_end: u32,
    },
}

impl Refusal {
    /// Whether it is an internal failure \[C\] (the reference implementation's exit status 4): a buffer not allocated,
    /// or the NOR not holding the PMM after the attach. Every other refusal is an input (status 2). Each program maps
    /// the two to its own exit codes.
    #[must_use]
    pub fn is_internal(&self) -> bool {
        matches!(self, Refusal::OutOfMemory | Refusal::PmmNotOnDie { .. })
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Refusal::ImageCannotOpen { name } | Refusal::PmmCannotOpen { name } => write!(f, "cannot open {name}"),
            Refusal::ImageSize { name, len } => write!(f, "{name} is {len} bytes; expected 1..{STAGE_MAX}"),
            Refusal::OutOfMemory => f.write_str("out of memory"),
            Refusal::ImageShortRead { name } | Refusal::PmmShortRead { name } => write!(f, "short read on {name}"),
            Refusal::ImageLargerThanNor {
                name,
                len,
                board,
                flash_size,
            } => write!(f, "{name} is {len} bytes; board {board}'s NOR is {flash_size}"),
            Refusal::FlashNotWholeDie { name, len, flash_size } => write!(
                f,
                "--flash {name} is {len} bytes; a whole die is exactly {flash_size} (an MCU image goes to --firmware)"
            ),
            Refusal::PmmDoesNotFit { name, len, base } => {
                write!(f, "{name} ({len} bytes) does not fit at 0x{base:08X}")
            }
            Refusal::PmmOverwritesMcu { base, mcu_end } => write!(
                f,
                "--pmm at 0x{base:08X} would overwrite the MCU image (ends 0x{mcu_end:08X})"
            ),
            Refusal::PpmInsideMcu { window, mcu_end } => write!(
                f,
                "the PPM window 0x{window:08X} lies inside the MCU image (ends 0x{mcu_end:08X})"
            ),
            Refusal::PpmWindowOffDie {
                window,
                window_size,
                board,
                flash_base,
                flash_size,
            } => write!(
                f,
                "the PPM window 0x{window:08X} + {window_size} does not lie on board {board}'s NOR \
                 (0x{flash_base:08X} + {flash_size})"
            ),
            Refusal::PpmWindowOverPmm {
                window,
                window_size,
                pmm_base,
                pmm_len,
            } => write!(
                f,
                "the PPM window 0x{window:08X} + {window_size}, the default size at the image header's base, would \
                 erase the PMM laid at 0x{pmm_base:08X} + {pmm_len} bytes: lay the die by its containers' areas \
                 (ngfxe-fw die lay with the language pack's container)"
            ),
            Refusal::PpmCannotRead { name, len, window_size } => write!(
                f,
                "--ppm {name}: cannot read ({len} bytes; the window is {window_size})"
            ),
            Refusal::PpmDoesNotFit { name, len, window_size } => write!(
                f,
                "--ppm {name}: does not fit ({len} bytes; the window is {window_size})"
            ),
            Refusal::PpmNoMagic { name } => write!(
                f,
                "--ppm {name} does not start \"PPM\\0\"/\"PPMV\" -- a Data Package container?  Flatten it first, or lay it with\n       \
                 ngfxe-fw die lay --ppm {name} (it takes the container)"
            ),
            Refusal::PmmNotOnDie { base } => write!(f, "--pmm did not reach the NOR die at 0x{base:08X}"),
            Refusal::ContentCannotRead { name } => write!(f, "the content image {name}: cannot read"),
            Refusal::ContentDoesNotFit { name, len, base, area } => write!(
                f,
                "the content image {name} ({len} bytes at 0x{base:08X}) does not fit its area 0x{:08X} + {} on the NOR",
                area.base, area.bytes
            ),
            Refusal::ContentInsideMcu { base, mcu_end } => write!(
                f,
                "the content image's area 0x{base:08X} lies inside the MCU image (ends 0x{mcu_end:08X})"
            ),
        }
    }
}

/// A refusal and the stdout lines printed before it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refused {
    /// Why.
    pub refusal: Refusal,
    /// The laying's lines printed before the refusal (none under `--quiet`).
    pub printed: Vec<String>,
}

impl From<Refusal> for Refused {
    fn from(refusal: Refusal) -> Self {
        Refused {
            refusal,
            printed: Vec::new(),
        }
    }
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.refusal.fmt(f)
    }
}

impl core::error::Error for Refusal {}

impl core::error::Error for Refused {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        Some(&self.refusal)
    }
}

/// Stages the image before the machine is known \[C\] (step 1): it must open, be `1..=`[`STAGE_MAX`] bytes long and
/// read whole. The caller resolves the machine from the staged bytes; [`lay`] repeats this check, so a caller that
/// resolves nothing may skip it.
///
/// # Errors
/// [`Refusal::ImageCannotOpen`], [`Refusal::ImageSize`], [`Refusal::ImageShortRead`].
pub fn stage<'a>(image: &Input<'a>) -> Result<&'a [u8], Refusal> {
    let Some(len) = image.content.reported_len() else {
        return Err(Refusal::ImageCannotOpen {
            name: image.name.to_string(),
        });
    };
    if len <= 0 || len > i64::from(STAGE_MAX) {
        return Err(Refusal::ImageSize {
            name: image.name.to_string(),
            len,
        });
    }
    match image.content {
        Content::Bytes(b) => Ok(b),
        Content::Unread(_) | Content::CannotOpen => Err(Refusal::ImageShortRead {
            name: image.name.to_string(),
        }),
    }
}

/// Steps 3 and 4 over a staged image \[C\]: checks that the image fits `board`'s NOR (`--flash`: exactly), then returns
/// the blank NOR (`0xFF`, never `0x00`) with the image at its start. Every platform's laying starts so; [`lay`] goes on
/// with DCT-4's.
///
/// # Errors
/// [`Refusal::ImageLargerThanNor`], [`Refusal::FlashNotWholeDie`], [`Refusal::OutOfMemory`].
pub fn blank_nor(board: &DieBoard<'_>, flag: ImageFlag, name: &str, image: &[u8]) -> Result<Vec<u8>, Refusal> {
    // [C] step 3
    let fsz = u32::try_from(image.len()).unwrap_or(u32::MAX);
    if fsz > board.nor.size {
        return Err(Refusal::ImageLargerThanNor {
            name: name.to_string(),
            len: fsz,
            board: board.id.to_string(),
            flash_size: board.nor.size,
        });
    }
    if flag == ImageFlag::Flash && fsz != board.nor.size {
        return Err(Refusal::FlashNotWholeDie {
            name: name.to_string(),
            len: fsz,
            flash_size: board.nor.size,
        });
    }
    // [C] step 4: blank is 0xFF, never 0x00
    let size = board.nor.size as usize;
    let mut die = Vec::new();
    die.try_reserve_exact(size).map_err(|_| Refusal::OutOfMemory)?;
    die.resize(size, 0xFF);
    if let Some(dst) = die.get_mut(..image.len()) {
        dst.copy_from_slice(image);
    }
    Ok(die)
}

/// Lays `spec` on `board`'s NOR (the module's doc has the order).
///
/// # Errors
/// A [`Refused`] with the refusal and the lines printed before it.
pub fn lay(board: &DieBoard<'_>, spec: &Spec<'_>) -> Result<Laid, Refused> {
    let image = stage(&spec.image)?;
    let name = spec.image.name;
    let mut die = blank_nor(board, spec.flag, name, image)?;
    let fsz = u32::try_from(image.len()).unwrap_or(u32::MAX); // at most STAGE_MAX after `stage`
    // [C] step 5 -- the MCU span, from the image's own header
    let span = mcu_bytes(&die, board.nor.base, fsz).bytes;
    let layout = spec.layout.unwrap_or_else(|| DieLayout::of_image(image, board.nor));
    let mcu_end = board.nor.base.wrapping_add(span);
    let mut lines = Vec::new();
    if span != fsz {
        lines.push(format!(
            "flash     {name}: {fsz} bytes; MCU span 0x{:08X} + {span} (header +0x{DIE_HDR_END:02X})",
            board.nor.base
        ));
    }
    let refused = |refusal: Refusal, printed: &[String]| Refused {
        refusal,
        printed: printed.to_vec(),
    };
    let pmm = match &spec.pmm {
        None => None,
        Some(input) => {
            Some(lay_pmm(&mut die, board, span, mcu_end, spec.pmm_base, input).map_err(|r| refused(r, &lines))?)
        }
    };
    if let Some(p) = &pmm {
        lines.push(format!("pmm       {} -> 0x{:08X} + {} bytes", p.name, p.base, p.len));
    }
    let ppm = match &spec.ppm {
        None => None,
        Some(input) => {
            let over = (layout.window_basis == LayoutBasis::Header)
                .then_some(pmm.as_ref())
                .flatten();
            Some(lay_ppm(&mut die, board, span, mcu_end, layout.window, over, input).map_err(|r| refused(r, &lines))?)
        }
    };
    if let Some(p) = &ppm {
        lines.push(format!(
            "ppm       {} -> 0x{:08X} + {} bytes (window erased first)",
            p.name, layout.window.base, p.len
        ));
    }
    let content = match &spec.content {
        None => None,
        Some((input, base)) => Some(
            lay_content(&mut die, board, span, mcu_end, layout.content, input, *base)
                .map_err(|r| refused(r, &lines))?,
        ),
    };
    if let Some(c) = &content {
        lines.push(format!(
            "content   {} -> 0x{:08X} + {} bytes (area 0x{:08X} + {} erased first)",
            c.name, c.base, c.len, c.area.base, c.area.bytes
        ));
    }
    Ok(Laid {
        die,
        base: board.nor.base,
        image_len: fsz,
        mcu_bytes: span,
        pmm,
        ppm,
        content,
        layout,
        lines,
    })
}

/// `--pmm` \[C\] (step 6): laid over whatever the image left at its base (no erase), never before the
/// MCU span's end.
fn lay_pmm(
    die: &mut [u8],
    board: &DieBoard<'_>,
    span: u32,
    mcu_end: u32,
    base: u32,
    input: &Input<'_>,
) -> Result<PmmLaid, Refusal> {
    let name = input.name.to_string();
    let Some(psz) = input.content.reported_len() else {
        return Err(Refusal::PmmCannotOpen { name });
    };
    let poff = base.wrapping_sub(board.nor.base);
    // the reference implementation's fit check: `poff + psz > flash_size` summed in 32 bits (kept: D-1)
    let len32 = u32::try_from(psz).unwrap_or(u32::MAX);
    if psz <= 0 || base < board.nor.base || poff.wrapping_add(len32) > board.nor.size {
        return Err(Refusal::PmmDoesNotFit { name, len: psz, base });
    }
    if poff < span {
        return Err(Refusal::PmmOverwritesMcu { base, mcu_end });
    }
    let at = poff as usize;
    let dst = at.checked_add(len32 as usize).and_then(|end| die.get_mut(at..end));
    let (Some(dst), Content::Bytes(bytes)) = (dst, input.content) else {
        // an unread file, or D-1's wrapped sum: refused as measured
        return Err(Refusal::PmmShortRead { name });
    };
    if bytes.len() != dst.len() {
        return Err(Refusal::PmmShortRead { name });
    }
    dst.copy_from_slice(bytes);
    Ok(PmmLaid {
        name,
        base,
        len: u32::try_from(bytes.len()).unwrap_or(u32::MAX),
    })
}

/// `--ppm` \[C\] (step 7): the window erased, the image laid at its base, the firmware's magic required. `pmm`: the PMM
/// laid before it when the window is the header's at the default size, which it must not erase (D-3).
fn lay_ppm(
    die: &mut [u8],
    board: &DieBoard<'_>,
    span: u32,
    mcu_end: u32,
    area: Area,
    pmm: Option<&PmmLaid>,
    input: &Input<'_>,
) -> Result<PpmLaid, Refusal> {
    let name = input.name.to_string();
    let window_size = area.bytes;
    let woff = area.base.wrapping_sub(board.nor.base);
    if woff < span {
        return Err(Refusal::PpmInsideMcu {
            window: area.base,
            mcu_end,
        });
    }
    let at = woff as usize;
    // D-2: the window must lie on the NOR
    let Some(window) = at
        .checked_add(window_size as usize)
        .and_then(|end| die.get_mut(at..end))
    else {
        return Err(Refusal::PpmWindowOffDie {
            window: area.base,
            window_size,
            board: board.id.to_string(),
            flash_base: board.nor.base,
            flash_size: board.nor.size,
        });
    };
    // D-3: a header's window of the default size erases no PMM laid before it
    if let Some(p) = pmm
        && area.overlaps(&Area {
            base: p.base,
            bytes: p.len,
        })
    {
        return Err(Refusal::PpmWindowOverPmm {
            window: area.base,
            window_size,
            pmm_base: p.base,
            pmm_len: p.len,
        });
    }
    // [C] step 7 -- erased first, whatever the image held there: PPM and UCP never coexist
    window.fill(0xFF);
    // [C] the file must open, be 1..=limit bytes and fit the die past the window's base, and read whole
    let Some(n) = input.content.reported_len() else {
        return Err(Refusal::PpmCannotRead {
            name,
            len: 0,
            window_size,
        });
    };
    if n <= 0 {
        return Err(Refusal::PpmDoesNotFit {
            name,
            len: 0,
            window_size,
        });
    }
    let room = board.nor.size.saturating_sub(woff);
    let len = u32::try_from(n).unwrap_or(u32::MAX);
    if len > window_size || len > room {
        return Err(Refusal::PpmDoesNotFit { name, len, window_size });
    }
    let Content::Bytes(bytes) = input.content else {
        return Err(Refusal::PpmCannotRead {
            name,
            len: 0,
            window_size,
        });
    };
    if let Some(dst) = window.get_mut(..bytes.len()) {
        dst.copy_from_slice(bytes);
    }
    // [C] the firmware's own test, made loud
    let head = window.get(..4).unwrap_or(&[]);
    if !PPM_MAGICS.iter().any(|m| head == m) {
        return Err(Refusal::PpmNoMagic { name });
    }
    Ok(PpmLaid { name, len })
}

/// Lays a content image: its area (the layout's, which must hold it, else its own span) erased, the image at its base.
fn lay_content(
    die: &mut [u8],
    board: &DieBoard<'_>,
    span: u32,
    mcu_end: u32,
    area: Option<Area>,
    input: &Input<'_>,
    base: u32,
) -> Result<ContentLaid, Refusal> {
    let name = input.name.to_string();
    let Content::Bytes(bytes) = input.content else {
        return Err(Refusal::ContentCannotRead { name });
    };
    let len = u32::try_from(bytes.len()).unwrap_or(u32::MAX);
    let area = area.unwrap_or(Area { base, bytes: len });
    let does_not_fit = || Refusal::ContentDoesNotFit {
        name: input.name.to_string(),
        len,
        base,
        area,
    };
    if len == 0 || !area.holds(base, u64::from(len)) {
        return Err(does_not_fit());
    }
    let aoff = area.base.wrapping_sub(board.nor.base);
    if area.base < board.nor.base || aoff < span {
        return Err(Refusal::ContentInsideMcu {
            base: area.base,
            mcu_end,
        });
    }
    let at = aoff as usize;
    let Some(dst) = at.checked_add(area.bytes as usize).and_then(|end| die.get_mut(at..end)) else {
        return Err(does_not_fit());
    };
    dst.fill(0xFF);
    let from = base.wrapping_sub(area.base) as usize;
    match dst.get_mut(from..from.saturating_add(bytes.len())) {
        Some(d) if d.len() == bytes.len() => d.copy_from_slice(bytes),
        _ => return Err(does_not_fit()),
    }
    Ok(ContentLaid { name, base, len, area })
}
