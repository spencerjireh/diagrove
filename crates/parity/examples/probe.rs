//! Development aid: prints a region of a PNG as text, one character per pixel,
//! for calibrating renders against references.
//! Usage: cargo run -p diagrove-parity --example probe -- <png> [x y w h]

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let Some(path) = args.get(1) else {
        eprintln!("usage: probe <png> [x y w h]");
        std::process::exit(2);
    };
    let img = match image::open(path) {
        Ok(i) => i.to_rgba8(),
        Err(e) => {
            eprintln!("cannot open {path}: {e}");
            std::process::exit(1);
        }
    };
    let n = |i: usize, d: u32| args.get(i).and_then(|v| v.parse().ok()).unwrap_or(d);
    let (x0, y0) = (n(2, 0), n(3, 0));
    let (w, h) = (
        n(4, img.width()).min(img.width() - x0.min(img.width())),
        n(5, img.height()),
    );
    println!("{}x{}", img.width(), img.height());
    for y in y0..(y0 + h).min(img.height()) {
        let mut line = format!("{y:4} ");
        for x in x0..x0 + w {
            let p = img.get_pixel(x, y).0;
            let a = u32::from(p[3]);
            // Darkness of the pixel composited on white, 0 (white) to 9 (black).
            let lum = (u32::from(p[0]) + u32::from(p[1]) + u32::from(p[2])) / 3;
            let on_white = (lum * a + 255 * (255 - a)) / 255;
            let d = (255 - on_white) * 9 / 255;
            line.push(if a == 0 {
                '.'
            } else {
                char::from_digit(d, 10).unwrap_or('?')
            });
        }
        println!("{line}");
    }
}
