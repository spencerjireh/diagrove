//! Compares two PNG files pixel by pixel: `png_compare <a.png> <b.png>`.
//! Prints the number of differing pixels, their bounding box and the largest
//! channel difference; exits with 1 when the images differ in size or in any pixel.
//! Used by scripts/clipboard-spot-check.sh.

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [a, b] = args.as_slice() else {
        eprintln!("usage: png_compare <a.png> <b.png>");
        return ExitCode::from(2);
    };
    let load = |path: &str| image::open(path).map(|i| i.to_rgba8());
    let (a, b) = match (load(a), load(b)) {
        (Ok(a), Ok(b)) => (a, b),
        (a, b) => {
            eprintln!("cannot read: {:?} {:?}", a.err(), b.err());
            return ExitCode::from(2);
        }
    };
    if a.dimensions() != b.dimensions() {
        println!(
            "sizes differ: {:?} and {:?}",
            a.dimensions(),
            b.dimensions()
        );
        return ExitCode::from(1);
    }
    let (mut count, mut worst) = (0u64, 0u8);
    let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0, 0);
    for (x, y, pa) in a.enumerate_pixels() {
        let pb = b.get_pixel(x, y);
        if pa != pb {
            count += 1;
            for c in 0..4 {
                worst = worst.max(pa.0[c].abs_diff(pb.0[c]));
            }
            (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
        }
    }
    if count == 0 {
        println!("identical, {} x {}", a.width(), a.height());
        ExitCode::SUCCESS
    } else {
        println!(
            "{count} of {} pixels differ, within ({x0}, {y0}) to ({x1}, {y1}); largest channel difference {worst}",
            u64::from(a.width()) * u64::from(a.height())
        );
        ExitCode::from(1)
    }
}
