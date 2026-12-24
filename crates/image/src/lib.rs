//! Images embedded in diagrams as data URIs: PNG, JPEG and SVG
//! (docs/specs/05-rendering-and-text.md).
//!
//! [`decode`] turns the value of an `image=` style key into an [`Image`];
//! [`draw`] paints one into a pixmap. Nothing here reads a file or the network: an
//! image that is not a data URI is an error the caller reports, and references
//! inside an SVG image are not followed.
//!
//! Decoding is pure Rust and takes no platform-specific paths, so the same input
//! gives the same pixels everywhere; parity results depend on that.

use std::sync::Arc;

use base64::Engine as _;

/// Largest accepted payload, in bytes after base64 or percent decoding.
pub const MAX_BYTES: usize = 16 * 1024 * 1024;
/// Largest accepted raster dimension, in pixels.
pub const MAX_DIMENSION: u32 = 8192;

/// A decoded image. Cheap to clone.
#[derive(Clone, Debug)]
pub enum Image {
    Raster(Arc<Raster>),
    Svg(Arc<usvg::Tree>),
}

/// Pixels of a raster image, premultiplied RGBA, row by row.
#[derive(Debug)]
pub struct Raster {
    pub pixmap: tiny_skia::Pixmap,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// Not a data URI: a remote or relative address, which is never fetched.
    NotEmbedded,
    /// A data URI of a type that is not decoded (GIF, WebP and others).
    UnsupportedType(String),
    /// The payload is larger than [`MAX_BYTES`] or the image than [`MAX_DIMENSION`].
    TooLarge,
    /// The payload could not be decoded.
    Invalid(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::NotEmbedded => write!(f, "the image is not embedded in the file"),
            Error::UnsupportedType(t) => write!(f, "images of type {t:?} are not supported"),
            Error::TooLarge => write!(f, "the image is too large"),
            Error::Invalid(e) => write!(f, "the image could not be decoded: {e}"),
        }
    }
}

impl std::error::Error for Error {}

impl Image {
    /// Intrinsic size in CSS pixels.
    pub fn size(&self) -> (f64, f64) {
        match self {
            Image::Raster(r) => (f64::from(r.pixmap.width()), f64::from(r.pixmap.height())),
            Image::Svg(tree) => (
                f64::from(tree.size().width()),
                f64::from(tree.size().height()),
            ),
        }
    }
}

/// The media type and bytes of a data URI.
///
/// draw.io writes data URIs in styles without `;base64`, because `;` separates
/// style entries: `data:image/png,iVBOR...`. Such a payload is base64, except for
/// an SVG written as text (`data:image/svg+xml,<svg ...` or percent-encoded).
pub fn parse_data_uri(uri: &str) -> Result<(String, Vec<u8>), Error> {
    let uri = uri.trim();
    let rest = match uri.get(..5) {
        Some(prefix) if prefix.eq_ignore_ascii_case("data:") => &uri[5..],
        _ => return Err(Error::NotEmbedded),
    };
    let (meta, payload) = rest
        .split_once(',')
        .ok_or_else(|| Error::Invalid("the data URI has no payload".to_owned()))?;
    let mut parts = meta.split(';');
    let mime = parts.next().unwrap_or("").trim().to_ascii_lowercase();
    let mut base64 = false;
    let mut text = false;
    for p in parts {
        match p.trim().to_ascii_lowercase().as_str() {
            "base64" => base64 = true,
            "utf8" | "charset=utf-8" | "charset=utf8" => text = true,
            _ => {}
        }
    }
    if payload.len() > MAX_BYTES * 2 {
        return Err(Error::TooLarge);
    }
    if !base64 && !text {
        let start = payload.trim_start();
        let looks_like_text =
            start.starts_with('<') || start.starts_with("%3C") || start.starts_with("%3c");
        base64 = !(mime == "image/svg+xml" && looks_like_text);
    }
    let bytes = if base64 {
        let cleaned: String = payload
            .chars()
            .filter(|c| !c.is_ascii_whitespace())
            .collect();
        let cleaned = cleaned.trim_end_matches('=');
        base64::engine::general_purpose::STANDARD_NO_PAD
            .decode(cleaned)
            .or_else(|_| base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(cleaned))
            .map_err(|e| Error::Invalid(format!("base64: {e}")))?
    } else {
        percent_encoding::percent_decode_str(payload).collect()
    };
    if bytes.len() > MAX_BYTES {
        return Err(Error::TooLarge);
    }
    Ok((mime, bytes))
}

/// The data URI in the standard form, with the `;base64` marker draw.io's styles
/// leave out, for writing into a document. `None` when it is not a data URI of
/// an image type or cannot be read.
pub fn canonical_uri(uri: &str) -> Option<String> {
    use base64::Engine as _;
    let (mime, bytes) = parse_data_uri(uri).ok()?;
    let plain = mime.strip_prefix("image/")?;
    if plain.is_empty()
        || !plain
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
    {
        return None;
    }
    Some(format!(
        "data:{mime};base64,{}",
        base64::engine::general_purpose::STANDARD.encode(bytes)
    ))
}

/// Decodes the image a data URI holds.
pub fn decode(uri: &str) -> Result<Image, Error> {
    let (mime, bytes) = parse_data_uri(uri)?;
    // The declared type is a hint; the content decides for the raster formats.
    if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        return decode_png(&bytes);
    }
    if bytes.starts_with(&[0xff, 0xd8]) {
        return decode_jpeg(&bytes);
    }
    match mime.as_str() {
        "image/png" => decode_png(&bytes),
        "image/jpeg" | "image/jpg" => decode_jpeg(&bytes),
        "image/svg+xml" | "image/svg" => decode_svg(&bytes),
        other => Err(Error::UnsupportedType(other.to_owned())),
    }
}

fn check_size(width: u32, height: u32) -> Result<(), Error> {
    if width == 0 || height == 0 {
        return Err(Error::Invalid("the image has no pixels".to_owned()));
    }
    if width > MAX_DIMENSION || height > MAX_DIMENSION {
        return Err(Error::TooLarge);
    }
    Ok(())
}

fn decode_png(bytes: &[u8]) -> Result<Image, Error> {
    // The header gives the size before any pixel memory is allocated.
    if bytes.len() >= 24 && &bytes[12..16] == b"IHDR" {
        let w = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
        let h = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
        check_size(w, h)?;
    } else {
        return Err(Error::Invalid("not a PNG".to_owned()));
    }
    let pixmap =
        tiny_skia::Pixmap::decode_png(bytes).map_err(|e| Error::Invalid(format!("PNG: {e}")))?;
    check_size(pixmap.width(), pixmap.height())?;
    Ok(Image::Raster(Arc::new(Raster { pixmap })))
}

fn decode_jpeg(bytes: &[u8]) -> Result<Image, Error> {
    use zune_jpeg::zune_core::colorspace::ColorSpace;
    use zune_jpeg::zune_core::options::DecoderOptions;

    // No platform intrinsics: the scalar path gives the same pixels everywhere.
    let options = DecoderOptions::default()
        .set_use_unsafe(false)
        .set_max_width(MAX_DIMENSION as usize)
        .set_max_height(MAX_DIMENSION as usize)
        .jpeg_set_out_colorspace(ColorSpace::RGBA);
    let mut decoder = zune_jpeg::JpegDecoder::new_with_options(
        zune_jpeg::zune_core::bytestream::ZCursor::new(bytes),
        options,
    );
    decoder
        .decode_headers()
        .map_err(|e| Error::Invalid(format!("JPEG: {e}")))?;
    let info = decoder
        .info()
        .ok_or_else(|| Error::Invalid("JPEG: no header".to_owned()))?;
    let (w, h) = (u32::from(info.width), u32::from(info.height));
    check_size(w, h)?;
    let data = decoder
        .decode()
        .map_err(|e| Error::Invalid(format!("JPEG: {e}")))?;
    if data.len() != (w as usize) * (h as usize) * 4 {
        return Err(Error::Invalid("JPEG: unexpected pixel layout".to_owned()));
    }
    // JPEG has no alpha, so the pixels are already premultiplied.
    let size = tiny_skia::IntSize::from_wh(w, h)
        .ok_or_else(|| Error::Invalid("JPEG: bad size".to_owned()))?;
    let pixmap = tiny_skia::Pixmap::from_vec(data, size)
        .ok_or_else(|| Error::Invalid("JPEG: bad size".to_owned()))?;
    Ok(Image::Raster(Arc::new(Raster { pixmap })))
}

fn decode_svg(bytes: &[u8]) -> Result<Image, Error> {
    let text =
        std::str::from_utf8(bytes).map_err(|_| Error::Invalid("SVG: not UTF-8 text".to_owned()))?;
    // References inside the image are not followed: no files, no nested images.
    let options = usvg::Options {
        resources_dir: None,
        image_href_resolver: usvg::ImageHrefResolver {
            resolve_data: Box::new(|_, _, _| None),
            resolve_string: Box::new(|_, _| None),
        },
        ..usvg::Options::default()
    };
    let tree =
        usvg::Tree::from_str(text, &options).map_err(|e| Error::Invalid(format!("SVG: {e}")))?;
    let size = tree.size();
    if !(size.width() > 0.0 && size.height() > 0.0) {
        return Err(Error::Invalid("SVG: no size".to_owned()));
    }
    Ok(Image::Svg(Arc::new(tree)))
}

/// Where an image is painted: the box it is fitted into, in the coordinates that
/// `transform` maps to pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    /// Keep the aspect ratio and centre the image in the box (SVG's
    /// `xMidYMid meet`); otherwise stretch it to the box.
    pub aspect: bool,
    /// 0 to 1.
    pub opacity: f64,
}

impl Placement {
    /// The rectangle the image covers: the box, or the centred part of it that
    /// keeps the aspect ratio of an image of the given intrinsic size.
    pub fn fitted(&self, intrinsic: (f64, f64)) -> (f64, f64, f64, f64) {
        let (iw, ih) = intrinsic;
        if !self.aspect || !(iw > 0.0 && ih > 0.0) {
            return (self.x, self.y, self.width, self.height);
        }
        let s = (self.width / iw).min(self.height / ih);
        let (w, h) = (iw * s, ih * s);
        (
            self.x + (self.width - w) / 2.0,
            self.y + (self.height - h) / 2.0,
            w,
            h,
        )
    }
}

/// Paints `image` into `pixmap`.
pub fn draw(
    pixmap: &mut tiny_skia::Pixmap,
    image: &Image,
    place: &Placement,
    transform: tiny_skia::Transform,
) {
    let (x, y, w, h) = place.fitted(image.size());
    if !(w > 0.0 && h > 0.0 && [x, y, w, h].iter().all(|v| v.is_finite())) {
        return;
    }
    let opacity = place.opacity.clamp(0.0, 1.0) as f32;
    if opacity <= 0.0 || opacity.is_nan() {
        return;
    }
    match image {
        Image::Raster(raster) => {
            draw_raster(pixmap, &raster.pixmap, (x, y, w, h), opacity, transform)
        }
        Image::Svg(tree) => {
            let size = tree.size();
            let fit = tiny_skia::Transform::from_scale(
                (w / f64::from(size.width())) as f32,
                (h / f64::from(size.height())) as f32,
            )
            .post_translate(x as f32, y as f32)
            .post_concat(transform);
            if opacity >= 1.0 {
                resvg::render(tree, fit, &mut pixmap.as_mut());
            } else if let Some(mut layer) = tiny_skia::Pixmap::new(pixmap.width(), pixmap.height())
            {
                resvg::render(tree, fit, &mut layer.as_mut());
                let paint = tiny_skia::PixmapPaint {
                    opacity,
                    ..tiny_skia::PixmapPaint::default()
                };
                pixmap.draw_pixmap(
                    0,
                    0,
                    layer.as_ref(),
                    &paint,
                    tiny_skia::Transform::identity(),
                    None,
                );
            }
        }
    }
}

fn draw_raster(
    pixmap: &mut tiny_skia::Pixmap,
    source: &tiny_skia::Pixmap,
    (x, y, w, h): (f64, f64, f64, f64),
    opacity: f32,
    transform: tiny_skia::Transform,
) {
    if transform.is_scale_translate() && transform.sx > 0.0 && transform.sy > 0.0 {
        let (tsx, tsy) = (f64::from(transform.sx), f64::from(transform.sy));
        let (tx, ty) = (f64::from(transform.tx), f64::from(transform.ty));
        let device = (
            x * tsx + tx,
            y * tsy + ty,
            (x + w) * tsx + tx,
            (y + h) * tsy + ty,
        );
        if draw_upright(pixmap, source, device, opacity) {
            return;
        }
    }
    // How many source pixels land on one device pixel. Bilinear sampling reads
    // four of them, so a strongly reduced image is first halved until it is within
    // a factor of two, which is what a browser's high-quality scaling amounts to.
    let (sx, sy) = transform.get_scale();
    let device_w = (w * f64::from(sx.abs())).max(1e-6);
    let device_h = (h * f64::from(sy.abs())).max(1e-6);
    let mut reduced: Option<tiny_skia::Pixmap> = None;
    loop {
        let current = reduced.as_ref().unwrap_or(source);
        let (cw, ch) = (current.width(), current.height());
        let too_dense =
            f64::from(cw) / device_w > 2.0 && f64::from(ch) / device_h > 2.0 && cw >= 2 && ch >= 2;
        if !too_dense {
            break;
        }
        match halve(current) {
            Some(next) => reduced = Some(next),
            None => break,
        }
    }
    let current = reduced.as_ref().unwrap_or(source);
    let (cw, ch) = (current.width() as f32, current.height() as f32);
    let fit = tiny_skia::Transform::from_scale(w as f32 / cw, h as f32 / ch)
        .post_translate(x as f32, y as f32);
    let paint = tiny_skia::Paint {
        shader: tiny_skia::Pattern::new(
            current.as_ref(),
            tiny_skia::SpreadMode::Pad,
            tiny_skia::FilterQuality::Bilinear,
            opacity,
            fit,
        ),
        anti_alias: true,
        ..tiny_skia::Paint::default()
    };
    if let Some(rect) = tiny_skia::Rect::from_xywh(x as f32, y as f32, w as f32, h as f32) {
        pixmap.fill_rect(rect, &paint, transform, None);
    }
}

/// The colour of one image pixel, premultiplied, with the indices clamped.
fn texel(image: &tiny_skia::Pixmap, col: i64, row: i64) -> [f64; 4] {
    let (w, h) = (i64::from(image.width()), i64::from(image.height()));
    let at = (row.clamp(0, h - 1) * w + col.clamp(0, w - 1)) as usize * 4;
    let d = image.data();
    [
        f64::from(d[at]),
        f64::from(d[at + 1]),
        f64::from(d[at + 2]),
        f64::from(d[at + 3]),
    ]
}

/// The colour at (`u`, `v`), each from 0 to 1 across the image, interpolated
/// between the four nearest pixels. The weights are rounded down to sixteenths,
/// as in the browser's sampler (Skia keeps four bits below the pixel), which is
/// measurable along the edges of an enlarged picture.
fn bilinear(image: &tiny_skia::Pixmap, u: f64, v: f64) -> [f64; 4] {
    let x = (u * f64::from(image.width()) - 0.5).clamp(0.0, f64::from(image.width() - 1));
    let y = (v * f64::from(image.height()) - 0.5).clamp(0.0, f64::from(image.height() - 1));
    let (col, row) = (x.floor(), y.floor());
    let sixteenths = |t: f64| (t * 16.0).floor() / 16.0;
    let (tx, ty) = (sixteenths(x - col), sixteenths(y - row));
    let (col, row) = (col as i64, row as i64);
    let mut out = [0.0; 4];
    let (a, b) = (texel(image, col, row), texel(image, col + 1, row));
    let (c, d) = (texel(image, col, row + 1), texel(image, col + 1, row + 1));
    for i in 0..4 {
        let upper = a[i] + (b[i] - a[i]) * tx;
        let lower = c[i] + (d[i] - c[i]) * tx;
        out[i] = upper + (lower - upper) * ty;
    }
    out
}

/// Paints an image that is neither turned nor mirrored into the device rectangle
/// `(x0, y0, x1, y1)`, the way a browser does:
///
/// - each pixel takes the colour at its centre, interpolated between the four
///   nearest image pixels; an image reduced to less than half is first halved;
/// - a pixel the image covers in part gets exactly that part of the colour, where
///   the rasteriser's own edge smoothing works in quarter pixels.
///
/// False when nothing was painted because the numbers are out of range, so that
/// the caller can fall back.
fn draw_upright(
    pixmap: &mut tiny_skia::Pixmap,
    source: &tiny_skia::Pixmap,
    (x0, y0, x1, y1): (f64, f64, f64, f64),
    opacity: f32,
) -> bool {
    if ![x0, y0, x1, y1]
        .iter()
        .all(|v| v.is_finite() && v.abs() < 1e7)
        || x1 <= x0
        || y1 <= y0
    {
        return false;
    }
    // The device pixels the image touches, cut to the target.
    let left = (x0.floor() as i64).max(0);
    let top = (y0.floor() as i64).max(0);
    let right = (x1.ceil() as i64).min(i64::from(pixmap.width()));
    let bottom = (y1.ceil() as i64).min(i64::from(pixmap.height()));
    if left >= right || top >= bottom {
        return true;
    }
    let (lw, lh) = ((right - left) as u32, (bottom - top) as u32);
    let Some(mut layer) = tiny_skia::Pixmap::new(lw, lh) else {
        return false;
    };

    // An image reduced to less than half its size is halved first, as often as
    // it takes, so that the four pixels read cover what lands on one.
    let mut copies: Vec<tiny_skia::Pixmap> = Vec::new();
    loop {
        let current = copies.last().unwrap_or(source);
        let (cw, ch) = (current.width(), current.height());
        let dense = f64::from(cw) / (x1 - x0) > 2.0
            && f64::from(ch) / (y1 - y0) > 2.0
            && cw >= 2
            && ch >= 2
            && copies.len() < 16;
        if !dense {
            break;
        }
        match halve(current) {
            Some(next) => copies.push(next),
            None => break,
        }
    }
    let image = copies.last().unwrap_or(source);

    let cover = |from: f64, to: f64, device: i64| -> f64 {
        let p = device as f64;
        (to.min(p + 1.0) - from.max(p)).clamp(0.0, 1.0)
    };
    let stride = lw as usize * 4;
    let data = layer.data_mut();
    for (r, y) in (top..bottom).enumerate() {
        let v = (y as f64 + 0.5 - y0) / (y1 - y0);
        let row_cover = cover(y0, y1, y);
        for (c, x) in (left..right).enumerate() {
            let u = (x as f64 + 0.5 - x0) / (x1 - x0);
            let part = row_cover * cover(x0, x1, x);
            let color = bilinear(image, u, v);
            for (channel, value) in color.iter().enumerate() {
                data[r * stride + c * 4 + channel] = (value * part).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    let paint = tiny_skia::PixmapPaint {
        opacity,
        ..tiny_skia::PixmapPaint::default()
    };
    pixmap.draw_pixmap(
        left as i32,
        top as i32,
        layer.as_ref(),
        &paint,
        tiny_skia::Transform::identity(),
        None,
    );
    true
}

/// `source` at half the size, each pixel the mean of a 2x2 block.
fn halve(source: &tiny_skia::Pixmap) -> Option<tiny_skia::Pixmap> {
    let (w, h) = (source.width() / 2, source.height() / 2);
    let mut out = tiny_skia::Pixmap::new(w, h)?;
    let src = source.data();
    let stride = source.width() as usize * 4;
    let dst = out.data_mut();
    for y in 0..h as usize {
        for x in 0..w as usize {
            for c in 0..4 {
                let a = usize::from(src[(2 * y) * stride + (2 * x) * 4 + c]);
                let b = usize::from(src[(2 * y) * stride + (2 * x + 1) * 4 + c]);
                let d = usize::from(src[(2 * y + 1) * stride + (2 * x) * 4 + c]);
                let e = usize::from(src[(2 * y + 1) * stride + (2 * x + 1) * 4 + c]);
                dst[(y * w as usize + x) * 4 + c] = ((a + b + d + e + 2) / 4) as u8;
            }
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 2x1 PNG: one red pixel, one blue pixel.
    fn png_bytes() -> Vec<u8> {
        let mut p = tiny_skia::Pixmap::new(2, 1).unwrap();
        p.pixels_mut()[0] = tiny_skia::PremultipliedColorU8::from_rgba(255, 0, 0, 255).unwrap();
        p.pixels_mut()[1] = tiny_skia::PremultipliedColorU8::from_rgba(0, 0, 255, 255).unwrap();
        p.encode_png().unwrap()
    }

    fn b64(bytes: &[u8]) -> String {
        base64::engine::general_purpose::STANDARD.encode(bytes)
    }

    #[test]
    fn png_with_and_without_the_base64_marker() {
        let data = b64(&png_bytes());
        for uri in [
            format!("data:image/png;base64,{data}"),
            format!("data:image/png,{data}"),
        ] {
            let image = decode(&uri).unwrap();
            assert_eq!(image.size(), (2.0, 1.0));
        }
    }

    #[test]
    fn svg_as_text_percent_encoded_and_base64() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="10"><rect width="20" height="10" fill="#ff0000"/></svg>"##;
        let encoded: String =
            percent_encoding::utf8_percent_encode(svg, percent_encoding::NON_ALPHANUMERIC)
                .to_string();
        for uri in [
            format!("data:image/svg+xml,{svg}"),
            format!("data:image/svg+xml,{encoded}"),
            format!("data:image/svg+xml,{}", b64(svg.as_bytes())),
            format!("data:image/svg+xml;base64,{}", b64(svg.as_bytes())),
        ] {
            let image = decode(&uri).unwrap();
            assert_eq!(image.size(), (20.0, 10.0), "{uri}");
            let mut pixmap = tiny_skia::Pixmap::new(40, 40).unwrap();
            let place = Placement {
                x: 0.0,
                y: 0.0,
                width: 40.0,
                height: 40.0,
                aspect: true,
                opacity: 1.0,
            };
            draw(
                &mut pixmap,
                &image,
                &place,
                tiny_skia::Transform::identity(),
            );
            // Fitted to 40x20, centred vertically: rows 10..30 are red.
            let at = |x: u32, y: u32| pixmap.pixel(x, y).unwrap();
            assert_eq!(at(20, 20).red(), 255);
            assert_eq!(at(20, 20).alpha(), 255);
            assert_eq!(at(20, 4).alpha(), 0);
            assert_eq!(at(20, 36).alpha(), 0);
        }
    }

    #[test]
    fn raster_is_stretched_without_aspect() {
        let image = decode(&format!("data:image/png,{}", b64(&png_bytes()))).unwrap();
        let mut pixmap = tiny_skia::Pixmap::new(20, 20).unwrap();
        let place = Placement {
            x: 0.0,
            y: 0.0,
            width: 20.0,
            height: 20.0,
            aspect: false,
            opacity: 1.0,
        };
        draw(
            &mut pixmap,
            &image,
            &place,
            tiny_skia::Transform::identity(),
        );
        let left = pixmap.pixel(2, 10).unwrap();
        let right = pixmap.pixel(17, 2).unwrap();
        assert!(left.red() > 200 && left.blue() < 50 && left.alpha() == 255);
        assert!(right.blue() > 200 && right.red() < 50);
    }

    #[test]
    fn remote_and_unknown_and_broken_images_are_errors() {
        assert_eq!(
            decode("https://example.com/a.png").unwrap_err(),
            Error::NotEmbedded
        );
        assert_eq!(decode("img/a.png").unwrap_err(), Error::NotEmbedded);
        assert!(matches!(
            decode("data:image/gif;base64,R0lGODlhAQABAAAAACw=").unwrap_err(),
            Error::UnsupportedType(_)
        ));
        assert!(matches!(
            decode("data:image/png;base64,!!!!").unwrap_err(),
            Error::Invalid(_)
        ));
        assert!(matches!(
            decode("data:image/png;base64,AAAA").unwrap_err(),
            Error::Invalid(_)
        ));
        assert!(matches!(
            decode("data:image/jpeg;base64,/9j/AAAA").unwrap_err(),
            Error::Invalid(_)
        ));
        assert!(matches!(
            decode("data:image/svg+xml,<svg").unwrap_err(),
            Error::Invalid(_)
        ));
        assert!(matches!(
            decode("data:image/png").unwrap_err(),
            Error::Invalid(_)
        ));
    }

    #[test]
    fn oversized_png_header_is_refused_before_decoding() {
        let mut bytes = png_bytes();
        bytes[16..20].copy_from_slice(&100_000u32.to_be_bytes());
        assert_eq!(
            decode(&format!("data:image/png,{}", b64(&bytes))).unwrap_err(),
            Error::TooLarge
        );
    }

    #[test]
    fn svg_references_are_not_followed() {
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="10" height="10"><image width="10" height="10" xlink:href="/etc/hosts"/><image width="10" height="10" href="Cargo.toml"/></svg>"#;
        // Decodes; the images inside are dropped.
        assert!(decode(&format!("data:image/svg+xml,{svg}")).is_ok());
    }

    #[test]
    fn halving_averages_blocks() {
        let mut p = tiny_skia::Pixmap::new(2, 2).unwrap();
        for (i, v) in [0u8, 100, 100, 200].iter().enumerate() {
            p.pixels_mut()[i] = tiny_skia::PremultipliedColorU8::from_rgba(*v, 0, 0, 255).unwrap();
        }
        let h = halve(&p).unwrap();
        assert_eq!(h.pixel(0, 0).unwrap().red(), 100);
    }
}
