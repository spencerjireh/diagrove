//! Painting the embedded images of a scene, in their place between its paths.

use std::fmt::Write as _;

use diagrove_geom::{Path, Rect};
use diagrove_scene::{ImageItem, Item, Scene};

/// The images to paint before the item with the index `index`, advancing `next`
/// past them. Pass `usize::MAX` after the last item for the remaining ones.
pub(crate) fn due<'a>(scene: &'a Scene, next: &mut usize, index: usize) -> &'a [ImageItem] {
    let start = (*next).min(scene.images.len());
    let mut end = start;
    while end < scene.images.len() && scene.images[end].before <= index {
        end += 1;
    }
    *next = end;
    &scene.images[start..end]
}

/// The area the image can cover, in scene coordinates.
pub(crate) fn bounds(image: &ImageItem) -> Rect {
    Path::rect(image.rect)
        .transformed(&image.transform)
        .bounds()
        .unwrap_or(image.rect)
}

/// A path item standing for the image, for filters that are written for items.
pub(crate) fn probe(image: &ImageItem) -> Item {
    Item {
        path: Path::rect(image.rect).transformed(&image.transform),
        fill: None,
        stroke: None,
        element: image.element.clone(),
        ..Item::default()
    }
}

/// Paints the image; `transform` maps scene coordinates to pixels.
pub(crate) fn draw(
    pixmap: &mut tiny_skia::Pixmap,
    image: &ImageItem,
    transform: tiny_skia::Transform,
) {
    let t = image.transform;
    let values = [t.a, t.b, t.c, t.d, t.e, t.f];
    if values.iter().any(|v| !v.is_finite() || v.abs() > 1e9) {
        return;
    }
    let own = tiny_skia::Transform::from_row(
        t.a as f32, t.b as f32, t.c as f32, t.d as f32, t.e as f32, t.f as f32,
    );
    let place = diagrove_image::Placement {
        x: image.rect.x,
        y: image.rect.y,
        width: image.rect.width,
        height: image.rect.height,
        aspect: image.aspect,
        opacity: image.opacity,
    };
    diagrove_image::draw(pixmap, &image.image, &place, own.post_concat(transform));
}

/// Writes the image as an SVG `<image>` element.
pub(crate) fn svg(out: &mut String, image: &ImageItem) {
    let Some(href) = diagrove_image::canonical_uri(&image.uri) else {
        return;
    };
    let r = image.rect;
    let num = crate::svg_number;
    let _ = write!(
        out,
        "  <image x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\"",
        num(r.x),
        num(r.y),
        num(r.width),
        num(r.height)
    );
    if !image.aspect {
        out.push_str(" preserveAspectRatio=\"none\"");
    }
    if image.opacity < 1.0 {
        let _ = write!(out, " opacity=\"{}\"", num(image.opacity.max(0.0)));
    }
    let t = image.transform;
    if t != diagrove_geom::Affine::IDENTITY {
        let _ = write!(
            out,
            " transform=\"matrix({} {} {} {} {} {})\"",
            num(t.a),
            num(t.b),
            num(t.c),
            num(t.d),
            num(t.e),
            num(t.f)
        );
    }
    let _ = writeln!(out, " href=\"{href}\"/>");
}

#[cfg(test)]
mod tests {
    use diagrove_geom::{Affine, Path, Rect};
    use diagrove_scene::{ImageItem, Item, Scene};
    use diagrove_style::Color;

    /// A 16 by 16 picture made for the tests: a red triangle on transparency.
    const PNG: &str = "data:image/png,iVBORw0KGgoAAAANSUhEUgAAABAAAAAQCAYAAAAf8/9hAAAAWklEQVR42mNgoDXYERLwH588EzGa8RnCRKkLmYh1Oi5X0MYFuGzDJk6xCxhx2eI+r2YhsvjOpJZ4GNtjzQZG2oQBoUSDTR31woBY25GBx5oNjNRxATm2Uw0AAHQRI6bFtYr6AAAAAElFTkSuQmCC";

    fn scene() -> Scene {
        let filled = |rect: Rect, color: Color, element: &str| Item {
            path: Path::rect(rect),
            fill: Some(color),
            stroke: None,
            element: element.into(),
            ..Item::default()
        };
        Scene {
            bounds: Rect::new(0.0, 0.0, 40.0, 20.0),
            items: vec![
                filled(Rect::new(0.0, 0.0, 40.0, 20.0), Color::WHITE, "back"),
                filled(
                    Rect::new(30.0, 0.0, 10.0, 20.0),
                    Color::rgb(0, 0, 255),
                    "front",
                ),
            ],
            images: vec![ImageItem {
                image: diagrove_image::decode(PNG).unwrap(),
                rect: Rect::new(2.0, 2.0, 32.0, 16.0),
                aspect: true,
                opacity: 1.0,
                transform: Affine::IDENTITY,
                before: 1,
                element: "picture".into(),
                uri: PNG.into(),
            }],
            ..Scene::default()
        }
    }

    fn pixel(png: &[u8], x: u32, y: u32) -> [u8; 4] {
        let pixmap = tiny_skia::Pixmap::decode_png(png).unwrap();
        let p = pixmap.pixel(x, y).unwrap();
        [p.red(), p.green(), p.blue(), p.alpha()]
    }

    #[test]
    fn the_image_is_painted_between_its_neighbours() {
        let png = crate::to_png(&scene(), crate::PngOptions::default()).unwrap();
        // Kept in proportion: 16 by 16 in the middle of the 32 by 16 box, so the
        // triangle's base is around x 18, y 15.
        let inside = pixel(&png, 18, 15);
        assert!(
            inside[0] > 150 && inside[1] < 120 && inside[2] < 120,
            "{inside:?}"
        );
        // Left of the fitted picture the background shows.
        assert_eq!(pixel(&png, 5, 15), [255, 255, 255, 255]);
        // The item after the image covers it.
        assert_eq!(pixel(&png, 32, 15), [0, 0, 255, 255]);
    }

    #[test]
    fn regions_and_filters_see_the_image() {
        let scene = scene();
        let whole = crate::to_png(&scene, crate::PngOptions::default()).unwrap();
        let region = crate::rasterize_region(&scene, 1.0, (0, 0), (40, 20), &[0, 1]).unwrap();
        let at = (15 * 40 + 18) * 4;
        assert_eq!(&region.data[at..at + 4], &pixel(&whole, 18, 15));

        let mut kept = tiny_skia::Pixmap::new(40, 20).unwrap();
        crate::paint_into(&mut kept, &scene, 1.0, (0.0, 0.0), &|item| {
            item.element == "picture"
        })
        .unwrap();
        assert!(kept.pixel(18, 15).unwrap().alpha() > 0);
        assert_eq!(kept.pixel(5, 15).unwrap().alpha(), 0);
    }

    #[test]
    fn the_svg_carries_the_image_in_order() {
        let svg = crate::to_svg(&scene());
        let image = svg.find("<image ").unwrap();
        assert!(svg.contains("href=\"data:image/png;base64,iVBOR"));
        assert!(svg.contains("x=\"2\" y=\"2\" width=\"32\" height=\"16\""));
        let paths: Vec<usize> = svg.match_indices("<path ").map(|(i, _)| i).collect();
        assert!(paths[0] < image && image < paths[1]);
    }
}
