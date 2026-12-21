//! Strict graded image comparison (docs/specs/12-evals.md, "Strict diff").
//!
//! Unlike [`crate::diff::diff`], nothing here forgives a one-pixel shift. A pixel
//! may differ only by what two anti-aliasing rasterisers can disagree on, text is
//! scored apart from everything else, and the result carries a similarity score in
//! `[0, 1]` next to the pass or fail verdict.

use image::{Rgba, RgbaImage};

/// Where the renderer under test drew label glyphs, one flag per pixel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextMask {
    pub width: u32,
    pub height: u32,
    bits: Vec<bool>,
}

impl TextMask {
    /// Every pixel of `labels` with any coverage counts as text. `labels` is a
    /// render of the page's label glyphs alone on a transparent background.
    pub fn from_label_render(labels: &RgbaImage) -> Self {
        Self {
            width: labels.width(),
            height: labels.height(),
            bits: labels.pixels().map(|p| p.0[3] > 0).collect(),
        }
    }

    pub fn is_empty(&self) -> bool {
        !self.bits.iter().any(|b| *b)
    }

    /// The mask on a `width` x `height` canvas, grown by `radius` pixels each way.
    fn dilated(&self, width: u32, height: u32, radius: u32) -> Vec<bool> {
        let (w, h) = (width as usize, height as usize);
        let r = radius as usize;
        // Separable box dilation: rows, then columns.
        let mut rows = vec![false; w * h];
        for y in 0..(self.height as usize).min(h) {
            for x in 0..(self.width as usize).min(w) {
                if self.bits[y * self.width as usize + x] {
                    for nx in x.saturating_sub(r)..=(x + r).min(w - 1) {
                        rows[y * w + nx] = true;
                    }
                }
            }
        }
        let mut out = vec![false; w * h];
        for y in 0..h {
            for x in 0..w {
                if rows[y * w + x] {
                    for ny in y.saturating_sub(r)..=(y + r).min(h - 1) {
                        out[ny * w + x] = true;
                    }
                }
            }
        }
        out
    }
}

/// Thresholds of the strict diff. The defaults are the ones the seeded-defect suite
/// is run against; see the spec before changing any of them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StrictOptions {
    /// Largest per-channel difference that counts as the same colour anywhere.
    pub flat_tolerance: u8,
    /// Largest per-channel difference that may still be anti-aliasing. A pixel
    /// beyond it differs whatever its neighbours do.
    pub edge_tolerance: u8,
    /// Largest net difference a connected group of differing pixels may carry, in
    /// units of one fully differing pixel. Anti-aliasing moves ink between
    /// neighbours, so its differences cancel; a recolour, a wider stroke or a
    /// missing gradient do not.
    pub max_imbalance: f64,
    /// Largest accepted connected group of differing non-text pixels.
    pub max_cluster: usize,
    /// Largest accepted share of differing pixels among the non-text content pixels.
    pub max_shape_error: f64,
    /// Pixels by which the glyph mask is grown to form text regions.
    pub text_dilate: u32,
    /// Radius of the blur applied to a text region's column and row ink profiles
    /// before they are compared.
    pub text_blur: u32,
    /// Largest accepted profile mismatch of one text region, in `[0, 1]`.
    pub max_text_mismatch: f64,
    /// Largest accepted ratio between the ink of a text region in the two images
    /// (the larger over the smaller).
    pub max_ink_ratio: f64,
}

impl Default for StrictOptions {
    fn default() -> Self {
        Self {
            flat_tolerance: 2,
            edge_tolerance: 96,
            max_imbalance: 2.0,
            max_cluster: 4,
            max_shape_error: 0.001,
            text_dilate: 3,
            text_blur: 1,
            max_text_mismatch: 0.075,
            max_ink_ratio: 1.12,
        }
    }
}

/// One connected text region and how well its ink matched.
#[derive(Clone, Debug, PartialEq)]
pub struct TextRegion {
    /// Bounding box: x, y, width, height.
    pub bounds: (u32, u32, u32, u32),
    /// The larger of the column-profile and row-profile mismatches, in `[0, 1]`:
    /// 0 when the ink is distributed identically, 1 when it does not overlap.
    pub mismatch: f64,
    /// Ink in our render over ink in the reference; 1 when both are empty.
    pub ink_ratio: f64,
    /// Whether the label's background colour is the same in both images.
    pub background_matches: bool,
    pub pass: bool,
}

#[derive(Clone, Debug)]
pub struct StrictResult {
    pub pass: bool,
    /// Why the page failed, when it did.
    pub reason: Option<String>,
    /// Overall similarity in `[0, 1]`: the shape score, or the mean of shape and
    /// text scores when the page has text.
    pub score: f64,
    pub shape_score: f64,
    /// `None` when the page has no text regions.
    pub text_score: Option<f64>,
    pub same_size: bool,
    /// Non-text pixels that differ beyond what anti-aliasing explains.
    pub hard_pixels: usize,
    /// Non-text pixels that are not background in at least one image.
    pub content_pixels: usize,
    pub largest_cluster: usize,
    pub text_regions: Vec<TextRegion>,
    /// The reference in grey; differing non-text pixels in red; text regions
    /// outlined in blue when they pass and filled orange when they fail.
    pub overlay: RgbaImage,
}

impl StrictResult {
    pub fn failed_text_regions(&self) -> usize {
        self.text_regions.iter().filter(|r| !r.pass).count()
    }
}

fn on_white(p: Rgba<u8>) -> [u8; 3] {
    let a = u32::from(p.0[3]);
    let mix = |c: u8| ((u32::from(c) * a + 255 * (255 - a) + 127) / 255) as u8;
    [mix(p.0[0]), mix(p.0[1]), mix(p.0[2])]
}

struct Flat {
    width: usize,
    px: Vec<[u8; 3]>,
}

impl Flat {
    fn new(img: &RgbaImage, width: u32, height: u32) -> Self {
        let (w, h) = (width as usize, height as usize);
        let mut px = vec![[255u8; 3]; w * h];
        for (x, y, p) in img.enumerate_pixels() {
            px[(y as usize) * w + x as usize] = on_white(*p);
        }
        Self { width: w, px }
    }
}

fn delta(a: [u8; 3], b: [u8; 3]) -> u8 {
    a.iter()
        .zip(b)
        .map(|(x, y)| x.abs_diff(y))
        .max()
        .unwrap_or(0)
}

/// Compares `ours` with `reference`. `text` marks where the renderer under test drew
/// label glyphs; without it every pixel is held to the non-text rule.
pub fn strict_diff(
    reference: &RgbaImage,
    ours: &RgbaImage,
    text: Option<&TextMask>,
    options: StrictOptions,
) -> StrictResult {
    let width = reference.width().max(ours.width()).max(1);
    let height = reference.height().max(ours.height()).max(1);
    let (w, h) = (width as usize, height as usize);
    let r = Flat::new(reference, width, height);
    let o = Flat::new(ours, width, height);
    let text_mask = match text {
        Some(mask) => mask.dilated(width, height, options.text_dilate),
        None => vec![false; w * h],
    };

    // Non-text pixels. A pixel beyond the edge tolerance differs outright. One
    // within it may be anti-aliasing: two rasterisers spread the same coverage over
    // neighbouring pixels differently, which moves ink around without adding or
    // removing any. So the differing pixels are grouped, and a group whose
    // differences do not cancel out differs as a whole.
    let mut differing = vec![false; w * h];
    let mut content_pixels = 0usize;
    let background_limit = 255 - options.flat_tolerance;
    let is_content = |p: [u8; 3]| p.iter().any(|c| *c < background_limit);
    for i in 0..w * h {
        if text_mask[i] {
            continue;
        }
        let (rp, op) = (r.px[i], o.px[i]);
        let differs = delta(rp, op) > options.flat_tolerance;
        differing[i] = differs;
        if differs || is_content(rp) || is_content(op) {
            content_pixels += 1;
        }
    }
    let mut hard = vec![false; w * h];
    let mut hard_pixels = 0usize;
    let mut error = 0.0f64;
    for group in components(&differing, w, h) {
        let mut net = [0i64; 3];
        for &i in &group {
            for (c, sum) in net.iter_mut().enumerate() {
                *sum += i64::from(r.px[i][c]) - i64::from(o.px[i][c]);
            }
        }
        let imbalance = net.iter().map(|n| n.unsigned_abs()).max().unwrap_or(0) as f64 / 255.0;
        let whole = imbalance > options.max_imbalance;
        for &i in &group {
            let d = delta(r.px[i], o.px[i]);
            if whole || d > options.edge_tolerance {
                hard[i] = true;
                hard_pixels += 1;
                error += f64::from(d) / 255.0;
            }
        }
    }
    let largest_cluster = components(&hard, w, h)
        .iter()
        .map(|c| c.len())
        .max()
        .unwrap_or(0);
    let shape_score = if content_pixels == 0 {
        1.0
    } else {
        (1.0 - error / content_pixels as f64).clamp(0.0, 1.0)
    };
    let shape_error = if content_pixels == 0 {
        0.0
    } else {
        hard_pixels as f64 / content_pixels as f64
    };

    // Text regions.
    let mut text_regions = Vec::new();
    let mut region_pixels: Vec<Vec<usize>> = Vec::new();
    let mut weighted = 0.0f64;
    let mut weight = 0.0f64;
    for pixels in components(&text_mask, w, h) {
        let (region, mass) = score_region(&r, &o, &pixels, options);
        weighted += (1.0 - region.mismatch) * mass;
        weight += mass;
        text_regions.push(region);
        region_pixels.push(pixels);
    }
    let text_score = if text_regions.is_empty() {
        None
    } else if weight > 0.0 {
        Some((weighted / weight).clamp(0.0, 1.0))
    } else {
        Some(1.0)
    };
    let failed_regions = text_regions.iter().filter(|t| !t.pass).count();

    let same_size = reference.dimensions() == ours.dimensions();
    let reason = if !same_size {
        Some(format!(
            "size differs: reference {}x{}, ours {}x{}",
            reference.width(),
            reference.height(),
            ours.width(),
            ours.height()
        ))
    } else if largest_cluster > options.max_cluster {
        Some(format!(
            "a region of {largest_cluster} differing pixels outside text"
        ))
    } else if shape_error > options.max_shape_error {
        Some(format!(
            "{:.2}% of non-text content pixels differ",
            shape_error * 100.0
        ))
    } else if failed_regions > 0 {
        let worst = text_regions
            .iter()
            .filter(|t| !t.pass)
            .max_by(|a, b| a.mismatch.total_cmp(&b.mismatch))
            .expect("a failed region exists");
        Some(format!(
            "{failed_regions} of {} text region(s) differ (worst: mismatch {:.2}, ink ratio {:.2}{})",
            text_regions.len(),
            worst.mismatch,
            worst.ink_ratio,
            if worst.background_matches {
                ""
            } else {
                ", background differs"
            }
        ))
    } else {
        None
    };

    let mut overlay = RgbaImage::new(width, height);
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            let px = if hard[i] {
                Rgba([230, 0, 0, 255])
            } else {
                let [rr, g, b] = r.px[i];
                let grey = ((u32::from(rr) + u32::from(g) + u32::from(b)) / 3) as u8;
                let light = 160 + (u32::from(grey) * 95 / 255) as u8;
                Rgba([light, light, light, 255])
            };
            overlay.put_pixel(x as u32, y as u32, px);
        }
    }
    for (region, pixels) in text_regions.iter().zip(&region_pixels) {
        for &i in pixels {
            let (x, y) = (i % w, i / w);
            let edge = x == 0
                || y == 0
                || x + 1 == w
                || y + 1 == h
                || !text_mask[i - 1]
                || !text_mask[i + 1]
                || !text_mask[i - w]
                || !text_mask[i + w];
            let base = overlay.get_pixel(x as u32, y as u32).0;
            let tint = |c: [u8; 3], amount: u32| {
                let mix = |a: u8, b: u8| {
                    ((u32::from(a) * (100 - amount) + u32::from(b) * amount) / 100) as u8
                };
                Rgba([
                    mix(base[0], c[0]),
                    mix(base[1], c[1]),
                    mix(base[2], c[2]),
                    255,
                ])
            };
            if !region.pass {
                overlay.put_pixel(
                    x as u32,
                    y as u32,
                    tint([255, 140, 0], if edge { 100 } else { 45 }),
                );
            } else if edge {
                overlay.put_pixel(x as u32, y as u32, tint([40, 110, 220], 70));
            }
        }
    }

    let score = match text_score {
        Some(t) => (shape_score + t) / 2.0,
        None => shape_score,
    };
    StrictResult {
        pass: reason.is_none(),
        reason,
        score,
        shape_score,
        text_score,
        same_size,
        hard_pixels,
        content_pixels,
        largest_cluster,
        text_regions,
        overlay,
    }
}

/// Scores one text region; also returns its ink mass, the weight of its score.
fn score_region(r: &Flat, o: &Flat, pixels: &[usize], options: StrictOptions) -> (TextRegion, f64) {
    let w = r.width;
    let (mut x0, mut y0, mut x1, mut y1) = (usize::MAX, usize::MAX, 0usize, 0usize);
    for &i in pixels {
        let (x, y) = (i % w, i / w);
        x0 = x0.min(x);
        y0 = y0.min(y);
        x1 = x1.max(x);
        y1 = y1.max(y);
    }
    let (bw, bh) = (x1 - x0 + 1, y1 - y0 + 1);
    let background = |img: &Flat| -> [u8; 3] {
        let mut colours: Vec<[u8; 3]> = pixels.iter().map(|&i| img.px[i]).collect();
        colours.sort_unstable();
        let mut best = (0usize, [255u8; 3]);
        let mut start = 0;
        for i in 1..=colours.len() {
            if i == colours.len() || colours[i] != colours[start] {
                if i - start > best.0 {
                    best = (i - start, colours[start]);
                }
                start = i;
            }
        }
        best.1
    };
    let (bg_r, bg_o) = (background(r), background(o));
    let ink = |img: &Flat, bg: [u8; 3]| -> Vec<f64> {
        let mut map = vec![0.0f64; bw * bh];
        for &i in pixels {
            let (x, y) = (i % w, i / w);
            map[(y - y0) * bw + (x - x0)] = f64::from(delta(img.px[i], bg)) / 255.0;
        }
        map
    };
    let (ink_r, ink_o) = (ink(r, bg_r), ink(o, bg_o));
    let (mass_r, mass_o): (f64, f64) = (ink_r.iter().sum(), ink_o.iter().sum());
    // Glyph pixels from two text rasterisers never line up, but the ink in each
    // column and in each row does. The profiles are compared after a small blur.
    let profile = |ink: &[f64], along_x: bool| -> Vec<f64> {
        let mut sums = vec![0.0f64; if along_x { bw } else { bh }];
        for y in 0..bh {
            for x in 0..bw {
                sums[if along_x { x } else { y }] += ink[y * bw + x];
            }
        }
        blur_line(&sums, options.text_blur as usize)
    };
    let profile_mismatch = |along_x: bool| -> f64 {
        let (a, b) = (profile(&ink_r, along_x), profile(&ink_o, along_x));
        let difference: f64 = a.iter().zip(&b).map(|(x, y)| (x - y).abs()).sum();
        let total: f64 = a.iter().sum::<f64>() + b.iter().sum::<f64>();
        if total <= 0.0 {
            0.0
        } else {
            (difference / total).clamp(0.0, 1.0)
        }
    };
    // Less than one fully inked pixel in both images: nothing to compare.
    let empty = mass_r < 1.0 && mass_o < 1.0;
    let mismatch = if empty {
        0.0
    } else {
        profile_mismatch(true).max(profile_mismatch(false))
    };
    let ink_ratio = if empty {
        1.0
    } else if mass_r <= 0.0 {
        f64::INFINITY
    } else {
        mass_o / mass_r
    };
    let background_matches = delta(bg_r, bg_o) <= options.flat_tolerance;
    let ratio_ok = ink_ratio <= options.max_ink_ratio && ink_ratio >= 1.0 / options.max_ink_ratio;
    let region = TextRegion {
        bounds: (x0 as u32, y0 as u32, bw as u32, bh as u32),
        mismatch,
        ink_ratio,
        background_matches,
        pass: background_matches && ratio_ok && mismatch <= options.max_text_mismatch,
    };
    (region, mass_r + mass_o)
}

/// Mean over a window of `2 * radius + 1` entries, treating outside as zero.
fn blur_line(src: &[f64], radius: usize) -> Vec<f64> {
    if radius == 0 || src.is_empty() {
        return src.to_vec();
    }
    let n = (2 * radius + 1) as f64;
    (0..src.len())
        .map(|i| {
            let (lo, hi) = (i.saturating_sub(radius), (i + radius).min(src.len() - 1));
            src[lo..=hi].iter().sum::<f64>() / n
        })
        .collect()
}

/// The 8-connected groups of set cells, each as a list of cell indices.
fn components(mask: &[bool], width: usize, height: usize) -> Vec<Vec<usize>> {
    let mut seen = vec![false; mask.len()];
    let mut out = Vec::new();
    let mut stack = Vec::new();
    for start in 0..mask.len() {
        if !mask[start] || seen[start] {
            continue;
        }
        let mut group = Vec::new();
        seen[start] = true;
        stack.push(start);
        while let Some(i) = stack.pop() {
            group.push(i);
            let (x, y) = (i % width, i / width);
            for ny in y.saturating_sub(1)..=(y + 1).min(height - 1) {
                for nx in x.saturating_sub(1)..=(x + 1).min(width - 1) {
                    let j = ny * width + nx;
                    if mask[j] && !seen[j] {
                        seen[j] = true;
                        stack.push(j);
                    }
                }
            }
        }
        out.push(group);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn canvas(w: u32, h: u32) -> RgbaImage {
        RgbaImage::from_pixel(w, h, Rgba([255, 255, 255, 255]))
    }

    fn rect(img: &mut RgbaImage, x0: u32, y0: u32, w: u32, h: u32, grey: u8) {
        for y in y0..y0 + h {
            for x in x0..x0 + w {
                img.put_pixel(x, y, Rgba([grey, grey, grey, 255]));
            }
        }
    }

    fn strict(a: &RgbaImage, b: &RgbaImage) -> StrictResult {
        strict_diff(a, b, None, StrictOptions::default())
    }

    #[test]
    fn identical_images_score_one() {
        let mut a = canvas(60, 40);
        rect(&mut a, 10, 10, 30, 15, 0);
        let d = strict(&a, &a.clone());
        assert!(d.pass);
        assert_eq!(d.score, 1.0);
        assert_eq!(d.hard_pixels, 0);
        assert_eq!(d.text_score, None);
    }

    #[test]
    fn transparent_equals_white_and_empty_pages_pass() {
        let a = RgbaImage::from_pixel(10, 10, Rgba([0, 0, 0, 0]));
        let d = strict(&a, &canvas(10, 10));
        assert!(d.pass);
        assert_eq!(d.score, 1.0);
        assert_eq!(d.content_pixels, 0);
    }

    #[test]
    fn a_one_pixel_shift_fails() {
        let mut a = canvas(80, 40);
        let mut b = canvas(80, 40);
        rect(&mut a, 10, 10, 40, 1, 0);
        rect(&mut b, 10, 11, 40, 1, 0);
        let d = strict(&a, &b);
        assert!(!d.pass);
        assert!(d.reason.unwrap().contains("differing pixels"));
        assert!(d.score < 1.0);
        // The tolerant diff lets this through; that is the point of the strict one.
        assert!(crate::diff::diff(&a, &b, crate::diff::DiffOptions::default()).pass);
    }

    #[test]
    fn anti_aliasing_that_moves_ink_between_neighbours_passes() {
        // A thin line whose coverage is split differently between two rows, as two
        // rasterisers do on a curve: the ink in each column is the same.
        let mut a = canvas(80, 20);
        let mut b = canvas(80, 20);
        for x in 10..70 {
            a.put_pixel(x, 8, Rgba([86, 86, 86, 255]));
            a.put_pixel(x, 9, Rgba([169, 169, 169, 255]));
            b.put_pixel(x, 8, Rgba([54, 54, 54, 255]));
            b.put_pixel(x, 9, Rgba([201, 201, 201, 255]));
        }
        let d = strict(&a, &b);
        assert!(d.pass, "{:?}", d.reason);
        assert_eq!(d.hard_pixels, 0);
        assert_eq!(d.score, 1.0);
    }

    #[test]
    fn a_slight_recolour_fails() {
        let mut a = canvas(80, 40);
        let mut b = canvas(80, 40);
        rect(&mut a, 10, 10, 40, 20, 200);
        rect(&mut b, 10, 10, 40, 20, 204);
        let d = strict(&a, &b);
        assert!(!d.pass);
        assert_eq!(d.hard_pixels, 800);
        // Graded: a faint recolour costs little.
        assert!(d.score > 0.98 && d.score < 1.0);

        // A thin stroke recoloured by less than the edge tolerance is still caught,
        // because nothing balances the change.
        let mut a = canvas(80, 40);
        let mut b = canvas(80, 40);
        rect(&mut a, 10, 10, 60, 1, 100);
        rect(&mut b, 10, 10, 60, 1, 116);
        assert!(!strict(&a, &b).pass);
    }

    #[test]
    fn a_missing_shape_fails_and_scores_by_how_much_is_missing() {
        let mut a = canvas(200, 200);
        rect(&mut a, 10, 10, 100, 100, 0);
        rect(&mut a, 150, 150, 10, 10, 0);
        let mut small_gone = canvas(200, 200);
        rect(&mut small_gone, 10, 10, 100, 100, 0);
        let mut big_gone = canvas(200, 200);
        rect(&mut big_gone, 150, 150, 10, 10, 0);
        let (small, big) = (strict(&a, &small_gone), strict(&a, &big_gone));
        assert!(!small.pass && !big.pass);
        assert!(small.score > big.score);
        assert!((0.0..=1.0).contains(&big.score));
    }

    #[test]
    fn any_size_difference_fails() {
        let d = strict(&canvas(10, 10), &canvas(11, 10));
        assert!(!d.pass);
        assert!(!d.same_size);
        assert!(d.reason.unwrap().contains("size differs"));
    }

    /// Some blocky "glyphs" at `(x, y)` and a mask covering them.
    fn label(x: u32, y: u32, grey: u8, heavy: bool) -> (RgbaImage, RgbaImage) {
        let mut page = canvas(120, 40);
        let mut glyphs = RgbaImage::from_pixel(120, 40, Rgba([0, 0, 0, 0]));
        for i in 0..8 {
            let gx = x + i * 7;
            let width = if heavy { 3 } else { 2 };
            rect(&mut page, gx, y, width, 9, grey);
            rect(&mut page, gx, y + 4, 5, 1, grey);
            rect(&mut glyphs, gx, y, width, 9, 0);
            rect(&mut glyphs, gx, y + 4, 5, 1, 0);
        }
        (page, glyphs)
    }

    #[test]
    fn text_is_scored_apart_from_shapes() {
        let (reference, glyphs) = label(20, 12, 0, false);
        let mask = TextMask::from_label_render(&glyphs);
        assert!(!mask.is_empty());
        let options = StrictOptions::default();

        let same = strict_diff(&reference, &reference, Some(&mask), options);
        assert!(same.pass);
        assert_eq!(same.text_score, Some(1.0));
        assert_eq!(same.text_regions.len(), 1);

        // Glyph pixels may disagree: softer edges with the same ink per column.
        let mut soft = reference.clone();
        for i in 0..8 {
            let gx = 20 + i * 7;
            soft.put_pixel(gx, 11, Rgba([225, 225, 225, 255]));
            soft.put_pixel(gx, 12, Rgba([30, 30, 30, 255]));
        }
        let d = strict_diff(&reference, &soft, Some(&mask), options);
        assert!(d.pass, "{:?}", d.reason);
        assert!(d.text_score.unwrap() > 0.95);

        // The label one pixel to the right, or down.
        for (x, y) in [(21, 12), (20, 13)] {
            let (moved, moved_glyphs) = label(x, y, 0, false);
            let moved_mask = TextMask::from_label_render(&moved_glyphs);
            let d = strict_diff(&reference, &moved, Some(&moved_mask), options);
            assert!(!d.pass, "a label moved to {x},{y} passed");
            assert!(d.reason.as_deref().unwrap().contains("text region"));
            assert_eq!(d.failed_text_regions(), 1);
        }

        // Heavier strokes, as bold is to regular.
        let (bold, _) = label(20, 12, 0, true);
        let d = strict_diff(&bold, &reference, Some(&mask), options);
        assert!(!d.pass);
        assert!(d.text_regions[0].ink_ratio < 0.9);

        // Paler text.
        let (pale, _) = label(20, 12, 60, false);
        assert!(!strict_diff(&reference, &pale, Some(&mask), options).pass);

        // A label on the wrong background.
        let mut tinted = reference.clone();
        for p in tinted.pixels_mut() {
            if p.0 == [255, 255, 255, 255] {
                *p = Rgba([240, 240, 255, 255]);
            }
        }
        let d = strict_diff(&reference, &tinted, Some(&mask), options);
        assert!(!d.text_regions[0].background_matches);

        // A label the renderer did not draw is not in its mask, so the reference's
        // glyphs count as shapes that are missing.
        let d = strict_diff(&reference, &canvas(120, 40), None, options);
        assert!(!d.pass);
        assert!(d.reason.unwrap().contains("outside text"));
    }

    #[test]
    fn the_mask_is_padded_to_the_larger_image() {
        let (reference, glyphs) = label(20, 12, 0, false);
        let mask = TextMask::from_label_render(&glyphs);
        let d = strict_diff(
            &reference,
            &canvas(130, 50),
            Some(&mask),
            StrictOptions::default(),
        );
        assert!(!d.pass);
        assert_eq!(d.overlay.dimensions(), (130, 50));
    }
}
