//! Image comparison tolerant of anti-aliasing and one-pixel shifts.

use image::{Rgba, RgbaImage};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DiffOptions {
    /// Largest per-channel difference (after compositing on white) that still counts
    /// as the same colour.
    pub threshold: u8,
    /// A page passes only if at most this fraction of its pixels differ.
    pub max_fraction: f64,
    /// A page passes only if no connected group of differing pixels is larger than
    /// this, so a missing shape cannot hide inside the fraction budget.
    pub max_cluster: usize,
    /// Largest accepted difference in image width or height, in pixels.
    pub max_size_delta: u32,
}

impl Default for DiffOptions {
    fn default() -> Self {
        Self {
            threshold: 64,
            max_fraction: 0.01,
            max_cluster: 48,
            max_size_delta: 1,
        }
    }
}

#[derive(Clone, Debug)]
pub struct DiffResult {
    pub reference_size: (u32, u32),
    pub ours_size: (u32, u32),
    pub differing: usize,
    pub fraction: f64,
    pub largest_cluster: usize,
    pub pass: bool,
    /// Why the page failed, when it did.
    pub reason: Option<String>,
    /// The reference in grey with differing pixels in red.
    pub overlay: RgbaImage,
}

fn on_white(p: Rgba<u8>) -> [u8; 3] {
    let a = u32::from(p.0[3]);
    let mix = |c: u8| ((u32::from(c) * a + 255 * (255 - a) + 127) / 255) as u8;
    [mix(p.0[0]), mix(p.0[1]), mix(p.0[2])]
}

struct Flat {
    width: u32,
    height: u32,
    px: Vec<[u8; 3]>,
}

impl Flat {
    /// Composites `img` on white, padded with white to `width` x `height`.
    fn new(img: &RgbaImage, width: u32, height: u32) -> Self {
        let mut px = vec![[255u8; 3]; (width as usize) * (height as usize)];
        for (x, y, p) in img.enumerate_pixels() {
            px[(y as usize) * (width as usize) + x as usize] = on_white(*p);
        }
        Self { width, height, px }
    }

    fn at(&self, x: u32, y: u32) -> [u8; 3] {
        self.px[(y as usize) * (self.width as usize) + x as usize]
    }

    /// True if any pixel in the 3x3 neighbourhood of `(x, y)` is close to `color`.
    fn has_close_neighbour(&self, x: u32, y: u32, color: [u8; 3], threshold: u8) -> bool {
        let x0 = x.saturating_sub(1);
        let y0 = y.saturating_sub(1);
        let x1 = (x + 1).min(self.width - 1);
        let y1 = (y + 1).min(self.height - 1);
        (y0..=y1).any(|ny| (x0..=x1).any(|nx| close(self.at(nx, ny), color, threshold)))
    }
}

fn close(a: [u8; 3], b: [u8; 3], threshold: u8) -> bool {
    a.iter().zip(b).all(|(x, y)| x.abs_diff(y) <= threshold)
}

pub fn diff(reference: &RgbaImage, ours: &RgbaImage, options: DiffOptions) -> DiffResult {
    let width = reference.width().max(ours.width()).max(1);
    let height = reference.height().max(ours.height()).max(1);
    let r = Flat::new(reference, width, height);
    let o = Flat::new(ours, width, height);

    let mut mask = vec![false; (width as usize) * (height as usize)];
    let mut differing = 0usize;
    for y in 0..height {
        for x in 0..width {
            let (rp, op) = (r.at(x, y), o.at(x, y));
            if close(rp, op, options.threshold) {
                continue;
            }
            // A pixel differs when either image has a colour here that the other
            // does not have anywhere in the surrounding 3x3 block.
            if !r.has_close_neighbour(x, y, op, options.threshold)
                || !o.has_close_neighbour(x, y, rp, options.threshold)
            {
                mask[(y as usize) * (width as usize) + x as usize] = true;
                differing += 1;
            }
        }
    }

    let largest_cluster = largest_cluster(&mask, width as usize, height as usize);
    let fraction = differing as f64 / mask.len() as f64;

    let dw = reference.width().abs_diff(ours.width());
    let dh = reference.height().abs_diff(ours.height());
    let reason = if dw > options.max_size_delta || dh > options.max_size_delta {
        Some(format!(
            "size differs: reference {}x{}, ours {}x{}",
            reference.width(),
            reference.height(),
            ours.width(),
            ours.height()
        ))
    } else if fraction > options.max_fraction {
        Some(format!("{:.2}% of pixels differ", fraction * 100.0))
    } else if largest_cluster > options.max_cluster {
        Some(format!("a region of {largest_cluster} differing pixels"))
    } else {
        None
    };

    let mut overlay = RgbaImage::new(width, height);
    for y in 0..height {
        for x in 0..width {
            let px = if mask[(y as usize) * (width as usize) + x as usize] {
                Rgba([230, 0, 0, 255])
            } else {
                let [rr, g, b] = r.at(x, y);
                let grey = ((u32::from(rr) + u32::from(g) + u32::from(b)) / 3) as u8;
                // Lighten so the red stands out.
                let light = 160 + (u32::from(grey) * 95 / 255) as u8;
                Rgba([light, light, light, 255])
            };
            overlay.put_pixel(x, y, px);
        }
    }

    DiffResult {
        reference_size: reference.dimensions(),
        ours_size: ours.dimensions(),
        differing,
        fraction,
        largest_cluster,
        pass: reason.is_none(),
        reason,
        overlay,
    }
}

/// Size of the largest 8-connected group of set cells.
fn largest_cluster(mask: &[bool], width: usize, height: usize) -> usize {
    let mut seen = vec![false; mask.len()];
    let mut best = 0;
    let mut stack = Vec::new();
    for start in 0..mask.len() {
        if !mask[start] || seen[start] {
            continue;
        }
        let mut size = 0;
        seen[start] = true;
        stack.push(start);
        while let Some(i) = stack.pop() {
            size += 1;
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
        best = best.max(size);
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    fn canvas(w: u32, h: u32) -> RgbaImage {
        RgbaImage::from_pixel(w, h, Rgba([255, 255, 255, 255]))
    }

    fn rect(img: &mut RgbaImage, x0: u32, y0: u32, w: u32, h: u32) {
        for y in y0..y0 + h {
            for x in x0..x0 + w {
                img.put_pixel(x, y, Rgba([0, 0, 0, 255]));
            }
        }
    }

    #[test]
    fn identical_images_pass() {
        let mut a = canvas(50, 50);
        rect(&mut a, 10, 10, 20, 20);
        let d = diff(&a, &a.clone(), DiffOptions::default());
        assert!(d.pass);
        assert_eq!(d.differing, 0);
    }

    #[test]
    fn one_pixel_shift_is_tolerated() {
        let mut a = canvas(60, 60);
        let mut b = canvas(60, 60);
        rect(&mut a, 10, 10, 30, 1);
        rect(&mut b, 10, 11, 30, 1);
        assert!(diff(&a, &b, DiffOptions::default()).pass);
    }

    #[test]
    fn missing_shape_fails_on_cluster_size() {
        let mut a = canvas(400, 400);
        rect(&mut a, 10, 10, 12, 12);
        let d = diff(&a, &canvas(400, 400), DiffOptions::default());
        // 144 of 160000 pixels is under 1%, but it is one solid region.
        assert!(d.fraction < 0.01);
        assert!(!d.pass);
        assert!(d.reason.unwrap().contains("region"));
    }

    #[test]
    fn transparent_equals_white() {
        let a = RgbaImage::from_pixel(10, 10, Rgba([0, 0, 0, 0]));
        assert!(diff(&a, &canvas(10, 10), DiffOptions::default()).pass);
    }

    #[test]
    fn size_mismatch_fails() {
        let d = diff(&canvas(10, 10), &canvas(20, 10), DiffOptions::default());
        assert!(!d.pass);
        assert!(d.reason.unwrap().contains("size differs"));
        assert!(diff(&canvas(10, 10), &canvas(11, 10), DiffOptions::default()).pass);
    }
}
