// SPDX-License-Identifier: MPL-2.0

//! Pictures decoded and encoded (`docs/architecture/apps.md#phone-skins`): a picture file's bytes decoded to sRGB
//! pixels ([`Picture`]) (JPEG, PNG, WebP, or an uncompressed TIFF whose CMYK samples are converted through its embedded
//! ICC profile), and a picture written as a PNG or a lossless WebP (a skin's cutout). Behind the feature `picture`: the
//! skin tools (`ngfxe skin`, `cargo xtask skins`) and the desktop (a person's own TIFF skin shown as a PNG) turn it on;
//! the web core's modules link `ngfxe-skin` for its manifests and never carry the decoders.
//!
//! - [`decode`]: JPEG through `zune-jpeg` (baseline and progressive, YCbCr or greyscale); PNG through `png` (any colour
//!   type and depth: a person's own skin is most often a PNG) with its transparency kept ([`Picture::alpha`]: a skin's
//!   picture is a cutout, its ground and its display transparent); TIFF read here (8 bits a sample, uncompressed,
//!   chunky: greyscale, RGB with or without an extra sample, CMYK). CMYK goes through the profile's `A2B0` table
//!   ([`icc`]); a CMYK TIFF without a profile the table can be read from takes the naive `(1 - c)(1 - k)` conversion,
//!   its colours approximate. WebP through `image-webp`: lossless or lossy, its alpha channel kept; one
//!   frame (an animation is refused).
//! - [`encode_png`], [`encode_webp`]: a picture as a PNG, or as a lossless WebP (`image-webp`'s encoder: `VP8L`, its
//!   alpha channel where it has transparency): `ngfxe skin cutout`'s file, in the format its manifest names. A WebP's
//!   bytes are the same on every build, a PNG's only within one build (flate2's backend follows the build's
//!   features); the cutout's check compares pixels, never bytes.
//!
//! Host-free and deterministic but for the floats of the colour conversion (the `float` group is lifted for this
//! crate); the same code runs on every target, so a photo looks the same everywhere.

pub mod icc;
pub mod tiff;

use crate::image::{Format, Picture};

/// Why a picture was not read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PictureError(pub String);

impl core::fmt::Display for PictureError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for PictureError {}

/// The largest picture decoded, in pixels: its width times its height (a phone's press photo is a few megapixels).
pub const MAX_DECODED_PIXELS: usize = 64 << 20;

/// Decodes a picture file's bytes.
///
/// # Errors
/// A file that is not of `format`, or a kind of it this reader does not take.
pub fn decode(bytes: &[u8], format: Format) -> Result<Picture, PictureError> {
    match format {
        Format::Jpeg => decode_jpeg(bytes),
        Format::Tiff => tiff::decode(bytes),
        Format::Png => decode_png(bytes),
        Format::Webp => decode_webp(bytes),
    }
}

/// Decodes a WebP (`image-webp`: lossless or lossy, one frame), to RGB and, when it has an alpha channel, each
/// pixel's opacity.
///
/// # Errors
/// The decoder's words, an animation, or a picture too large.
pub fn decode_webp(bytes: &[u8]) -> Result<Picture, PictureError> {
    let err = |e: image_webp::DecodingError| PictureError(format!("not a WebP this reader takes: {e}"));
    let mut d = image_webp::WebPDecoder::new(std::io::Cursor::new(bytes)).map_err(err)?;
    if d.is_animated() {
        return Err(PictureError("an animated WebP: a picture is one frame".to_owned()));
    }
    let (w, h) = d.dimensions();
    let (w, h) = (w as usize, h as usize);
    if w.saturating_mul(h) > MAX_DECODED_PIXELS {
        return Err(PictureError(format!("{w} x {h} pixels: too large")));
    }
    let size = d
        .output_buffer_size()
        .ok_or_else(|| PictureError(format!("{w} x {h} pixels: too large")))?;
    let mut buf = vec![0u8; size];
    d.read_image(&mut buf).map_err(err)?;
    let wrong = || PictureError("the WebP decoded to the wrong number of bytes".to_owned());
    if d.has_alpha() {
        Picture::from_rgba(w, h, &buf).ok_or_else(wrong)
    } else {
        Picture::new(w, h, buf).ok_or_else(wrong)
    }
}

/// A picture as a lossless WebP (`image-webp`'s encoder: one `VP8L` image, RGBA where it has transparency, else RGB;
/// no metadata, so a simple file). One picture, one file: the encoder is deterministic. Its colours are sRGB, as a WebP
/// without a colour profile is read.
///
/// # Errors
/// The encoder's words (a side longer than WebP's 16,384 pixels).
pub fn encode_webp(p: &Picture) -> Result<Vec<u8>, PictureError> {
    let err = |e: image_webp::EncodingError| PictureError(format!("the WebP not written: {e}"));
    let (w, h) = (
        u32::try_from(p.width).map_err(|_| PictureError("too wide".to_owned()))?,
        u32::try_from(p.height).map_err(|_| PictureError("too tall".to_owned()))?,
    );
    let mut out = Vec::new();
    let e = image_webp::WebPEncoder::new(&mut out);
    if p.has_alpha() {
        e.encode(&p.rgba(), w, h, image_webp::ColorType::Rgba8).map_err(err)?;
    } else {
        e.encode(&p.rgb, w, h, image_webp::ColorType::Rgb8).map_err(err)?;
    }
    Ok(out)
}

/// A picture written in `format`: a PNG ([`encode_png`]) or a lossless WebP ([`encode_webp`]) — what a cutout's
/// picture may be.
///
/// # Errors
/// Another format (a JPEG or a TIFF carries no transparency), or the encoder's words.
pub fn encode(p: &Picture, format: Format) -> Result<Vec<u8>, PictureError> {
    match format {
        Format::Png => encode_png(p),
        Format::Webp => encode_webp(p),
        Format::Jpeg | Format::Tiff => Err(PictureError(format!(
            "a picture is written as a PNG or a WebP, not a {}",
            format.name()
        ))),
    }
}

/// Decodes a PNG (`png`: palettes expanded, 16-bit samples taken to 8), to RGB and, when it has transparency (an alpha
/// channel, or a `tRNS` chunk), each pixel's opacity.
///
/// # Errors
/// The decoder's words.
pub fn decode_png(bytes: &[u8]) -> Result<Picture, PictureError> {
    let err = |e: png::DecodingError| PictureError(format!("not a PNG this reader takes: {e}"));
    let mut d = png::Decoder::new(std::io::Cursor::new(bytes));
    d.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut r = d.read_info().map_err(err)?;
    let (w, h) = (r.info().width as usize, r.info().height as usize);
    if w.saturating_mul(h) > MAX_DECODED_PIXELS {
        return Err(PictureError(format!("{w} x {h} pixels: too large")));
    }
    let size = r
        .output_buffer_size()
        .ok_or_else(|| PictureError(format!("{w} x {h} pixels: too large")))?;
    let mut buf = vec![0u8; size];
    let out = r.next_frame(&mut buf).map_err(err)?;
    let (colour, depth) = r.output_color_type();
    if depth != png::BitDepth::Eight {
        return Err(PictureError(format!("a PNG of {depth:?} samples after expansion")));
    }
    let mut rgb = Vec::with_capacity(w * h * 3);
    let mut alpha = Vec::new();
    for row in buf.chunks(out.line_size).take(h) {
        match colour {
            png::ColorType::Rgb => rgb.extend_from_slice(row.get(..w * 3).unwrap_or(&[])),
            png::ColorType::Rgba => {
                for p in row.chunks_exact(4).take(w) {
                    rgb.extend_from_slice(&p[..3]);
                    alpha.push(p[3]);
                }
            }
            png::ColorType::Grayscale => {
                for &g in row.iter().take(w) {
                    rgb.extend_from_slice(&[g, g, g]);
                }
            }
            png::ColorType::GrayscaleAlpha => {
                for p in row.chunks_exact(2).take(w) {
                    rgb.extend_from_slice(&[p[0], p[0], p[0]]);
                    alpha.push(p[1]);
                }
            }
            png::ColorType::Indexed => return Err(PictureError("a PNG palette left unexpanded".to_owned())),
        }
    }
    let wrong = || PictureError("the PNG decoded to the wrong number of bytes".to_owned());
    if alpha.is_empty() {
        Picture::new(w, h, rgb).ok_or_else(wrong)
    } else {
        Picture::with_alpha(w, h, rgb, alpha).ok_or_else(wrong)
    }
}

/// A picture as a PNG (`png`): RGB, or RGBA when it has transparency; 8 bits a sample, marked sRGB, every row's filter
/// chosen adaptively and deflated as far as the encoder goes. The same picture gives the same bytes within one build,
/// not across builds: flate2's backend follows the build's features.
///
/// # Errors
/// The encoder's words.
pub fn encode_png(p: &Picture) -> Result<Vec<u8>, PictureError> {
    let err = |e: png::EncodingError| PictureError(format!("the PNG not written: {e}"));
    let (w, h) = (
        u32::try_from(p.width).map_err(|_| PictureError("too wide".to_owned()))?,
        u32::try_from(p.height).map_err(|_| PictureError("too tall".to_owned()))?,
    );
    let mut out = Vec::new();
    {
        let mut e = png::Encoder::new(&mut out, w, h);
        e.set_color(if p.has_alpha() {
            png::ColorType::Rgba
        } else {
            png::ColorType::Rgb
        });
        e.set_depth(png::BitDepth::Eight);
        e.set_source_srgb(png::SrgbRenderingIntent::Perceptual);
        e.set_compression(png::Compression::High);
        e.set_filter(png::Filter::Adaptive);
        let mut wr = e.write_header().map_err(err)?;
        if p.has_alpha() {
            wr.write_image_data(&p.rgba()).map_err(err)?;
        } else {
            wr.write_image_data(&p.rgb).map_err(err)?;
        }
    }
    Ok(out)
}

/// Decodes a JPEG (`zune-jpeg`), to RGB.
///
/// # Errors
/// The decoder's words.
#[allow(
    clippy::large_stack_frames,
    reason = "zune-jpeg's decoder is a 29 KB value; a photo is decoded once, on a tool's or the desktop's thread (MiB \
              stacks)"
)]
pub fn decode_jpeg(bytes: &[u8]) -> Result<Picture, PictureError> {
    use zune_core::bytestream::ZCursor;
    use zune_core::colorspace::ColorSpace;
    use zune_core::options::DecoderOptions;

    let options = DecoderOptions::default()
        .jpeg_set_out_colorspace(ColorSpace::RGB)
        .set_max_width(1 << 15)
        .set_max_height(1 << 15);
    let mut d = zune_jpeg::JpegDecoder::new_with_options(ZCursor::new(bytes), options);
    let rgb = d
        .decode()
        .map_err(|e| PictureError(format!("not a JPEG this reader takes: {e:?}")))?;
    let info = d
        .info()
        .ok_or_else(|| PictureError("a JPEG without a frame header".to_owned()))?;
    let (w, h) = (usize::from(info.width), usize::from(info.height));
    if w * h > MAX_DECODED_PIXELS {
        return Err(PictureError(format!("{w} x {h} pixels: too large")));
    }
    Picture::new(w, h, rgb).ok_or_else(|| PictureError("the JPEG decoded to the wrong number of bytes".to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_know_their_size() {
        assert!(Picture::new(2, 2, vec![0; 12]).is_some());
        assert!(Picture::new(2, 2, vec![0; 11]).is_none());
        let p = Picture::new(2, 1, vec![1, 2, 3, 4, 5, 6]).unwrap();
        assert_eq!(p.pixel(1, 0), [4, 5, 6]);
        assert_eq!(p.pixel(2, 0), [0, 0, 0]);
        assert!(decode(b"not a picture", Format::Jpeg).is_err());
        assert!(decode(b"not a picture", Format::Tiff).is_err());
        assert!(decode(b"not a picture", Format::Png).is_err());
        assert!(decode(b"not a picture", Format::Webp).is_err());
    }

    /// A PNG of `w × 1` pixels in `colour`, its samples `data`.
    fn png_of(w: u32, colour: png::ColorType, data: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        {
            let mut e = png::Encoder::new(&mut out, w, 1);
            e.set_color(colour);
            e.set_depth(png::BitDepth::Eight);
            let mut wr = e.write_header().unwrap();
            wr.write_image_data(data).unwrap();
        }
        out
    }

    #[test]
    fn a_png_reads_in_every_colour_type_its_transparency_kept() {
        let rgb = decode(&png_of(2, png::ColorType::Rgb, &[1, 2, 3, 4, 5, 6]), Format::Png).unwrap();
        assert!(!rgb.has_alpha());
        assert_eq!((rgb.width, rgb.height, rgb.rgb), (2, 1, vec![1, 2, 3, 4, 5, 6]));
        let rgba = decode(
            &png_of(2, png::ColorType::Rgba, &[10, 20, 30, 255, 0, 0, 0, 0]),
            Format::Png,
        )
        .unwrap();
        assert_eq!(rgba.rgb, vec![10, 20, 30, 0, 0, 0], "the colours as stored");
        assert_eq!(rgba.alpha, vec![255, 0], "opaque and transparent");
        assert_eq!(
            (rgba.alpha_at(0, 0), rgba.alpha_at(1, 0), rgba.alpha_at(2, 0)),
            (255, 0, 0)
        );
        assert_eq!(rgba.rgba(), vec![10, 20, 30, 255, 0, 0, 0, 0]);
        let solid = decode(&png_of(1, png::ColorType::Rgba, &[7, 8, 9, 255]), Format::Png).unwrap();
        assert!(
            !solid.has_alpha(),
            "an alpha channel that is all opaque is an opaque picture"
        );
        assert_eq!(solid.alpha_at(0, 0), 255);
        let grey = decode(&png_of(2, png::ColorType::Grayscale, &[9, 200]), Format::Png).unwrap();
        assert_eq!(grey.rgb, vec![9, 9, 9, 200, 200, 200]);
        let ga = decode(&png_of(1, png::ColorType::GrayscaleAlpha, &[40, 128]), Format::Png).unwrap();
        assert_eq!((ga.rgb, ga.alpha), (vec![40, 40, 40], vec![128]));
        assert!(Picture::with_alpha(1, 1, vec![0; 3], vec![0; 2]).is_none());
    }

    #[test]
    fn a_picture_round_trips_through_its_png() {
        let cut = Picture::with_alpha(2, 2, vec![1, 2, 3, 4, 5, 6, 7, 8, 9, 0, 0, 0], vec![255, 128, 1, 0]).unwrap();
        let png = encode_png(&cut).unwrap();
        assert_eq!(decode(&png, Format::Png).unwrap(), cut);
        assert_eq!(encode_png(&cut).unwrap(), png, "one picture, one file");
        let opaque = Picture::new(1, 2, vec![9, 8, 7, 6, 5, 4]).unwrap();
        assert_eq!(decode(&encode_png(&opaque).unwrap(), Format::Png).unwrap(), opaque);
    }

    #[test]
    fn a_picture_round_trips_through_its_lossless_webp() {
        // every pixel kept, the transparent ones' colours too (lossless), in RGBA and in RGB
        let cut =
            Picture::with_alpha(3, 2, (0u8..18).map(|i| i * 13).collect(), vec![255, 128, 1, 0, 255, 77]).unwrap();
        let webp = encode_webp(&cut).unwrap();
        assert_eq!(Format::sniff(&webp), Some(Format::Webp));
        assert_eq!(Format::Webp.size_of(&webp), Some([3, 2]));
        assert_eq!(crate::image::webp_lossless(&webp), Some(true));
        assert_eq!(decode(&webp, Format::Webp).unwrap(), cut);
        assert_eq!(encode_webp(&cut).unwrap(), webp, "one picture, one file");
        let opaque = Picture::new(2, 2, vec![9, 8, 7, 6, 5, 4, 3, 2, 1, 0, 255, 128]).unwrap();
        let w = encode(&opaque, Format::Webp).unwrap();
        assert_eq!(decode(&w, Format::Webp).unwrap(), opaque);
        assert!(!decode(&w, Format::Webp).unwrap().has_alpha());
        assert_eq!(decode(&encode(&cut, Format::Png).unwrap(), Format::Png).unwrap(), cut);
        assert!(encode(&cut, Format::Jpeg).unwrap_err().0.contains("PNG or a WebP"));
    }
}
