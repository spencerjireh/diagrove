//! G3: image and export (09 "Pages": `image`; "Documents, import and
//! export"). Sizes, types and limits are judged, and that a picture changes
//! when the document does; pixels are not compared with any renderer.

use diagrove_authjudge::http::Response;
use diagrove_authjudge::judge::Browser;
use serde_json::{json, Value};

use super::fixtures as fx;
use super::{
    case, ensure, expect_error, need, ops_ok, page_path, png_size, short, Case, Check, Ctx, Fail,
};

fn image(b: &mut Browser, doc: &str, page: &str, query: &str) -> Response {
    let sep = if query.is_empty() { "" } else { "?" };
    b.get(&format!("{}{sep}{query}", page_path(doc, page, "image")))
}

fn is_type(r: &Response, kind: &str) -> bool {
    r.header("content-type")
        .is_some_and(|c| c.to_ascii_lowercase().starts_with(kind))
}

/// A PNG answer's size, which must be within `tol` pixels of `w` by `h`.
fn png_about(r: &Response, w: f64, h: f64, tol: f64, what: &str) -> Check {
    ensure!(
        r.status == 200,
        "{what}: answered {} {}",
        r.status,
        short(r)
    );
    ensure!(
        is_type(r, "image/png"),
        "{what}: Content-Type is {:?} (expected image/png)",
        r.header("content-type")
    );
    let (pw, ph) = need(png_size(&r.body), &format!("{what}: a PNG"))?;
    ensure!(
        (f64::from(pw) - w).abs() <= tol && (f64::from(ph) - h).abs() <= tol,
        "{what}: the PNG is {pw} by {ph} (expected {w} by {h}, within {tol})"
    );
    Ok(())
}

fn png_default(ctx: &Ctx) -> Check {
    let mut s = ctx.scene("g3 png", &fx::basic())?;
    // Page p1 draws a (40,40 120x60), b (300,40 120x60) and the edge between.
    let r = image(&mut s.agent, &s.doc, "p1", "");
    png_about(&r, 380.0, 60.0, 2.0, "image of p1")?;
    let r = image(&mut s.agent, &s.doc, "@2", "format=png");
    png_about(&r, 200.0, 100.0, 2.0, "image of @2 with format=png")?;
    let mut owner = s.owner.b.clone();
    let r = image(&mut owner, &s.doc, "p1", "");
    png_about(&r, 380.0, 60.0, 2.0, "image of p1 by the owner's session")
}

fn scale(ctx: &Ctx) -> Check {
    let mut s = ctx.scene("g3 scale", &fx::basic())?;
    png_about(
        &image(&mut s.agent, &s.doc, "p1", "scale=2"),
        760.0,
        120.0,
        4.0,
        "scale=2",
    )?;
    png_about(
        &image(&mut s.agent, &s.doc, "p1", "scale=0.5"),
        190.0,
        30.0,
        2.0,
        "scale=0.5",
    )?;
    png_about(
        &image(&mut s.agent, &s.doc, "p1", "scale=4"),
        1520.0,
        240.0,
        8.0,
        "scale=4",
    )?;
    png_about(
        &image(&mut s.agent, &s.doc, "p1", "scale=0.1"),
        38.0,
        6.0,
        2.0,
        "scale=0.1",
    )?;
    for bad in ["0.05", "4.5", "0", "-1", "abc"] {
        let r = image(&mut s.agent, &s.doc, "p1", &format!("scale={bad}"));
        expect_error(&r, 400, "invalid", &format!("scale={bad}"))?;
    }
    Ok(())
}

fn ids(ctx: &Ctx) -> Check {
    let mut s = ctx.scene("g3 ids", &fx::basic())?;
    png_about(
        &image(&mut s.agent, &s.doc, "p1", "ids=a"),
        120.0,
        60.0,
        2.0,
        "ids=a",
    )?;
    png_about(
        &image(&mut s.agent, &s.doc, "p1", "ids=a,b"),
        380.0,
        60.0,
        2.0,
        "ids=a,b",
    )?;
    png_about(
        &image(&mut s.agent, &s.doc, "p1", "ids=b&scale=2"),
        240.0,
        120.0,
        4.0,
        "ids=b at scale 2",
    )?;
    let r = image(&mut s.agent, &s.doc, "p1", "ids=ghost");
    expect_error(&r, 404, "not_found", "image with an unknown id")
}

fn region(ctx: &Ctx) -> Check {
    let mut s = ctx.scene("g3 region", &fx::basic())?;
    png_about(
        &image(&mut s.agent, &s.doc, "p1", "region=0,0,100,50"),
        100.0,
        50.0,
        1.0,
        "region=0,0,100,50",
    )?;
    png_about(
        &image(&mut s.agent, &s.doc, "p1", "region=20,30,300,200&scale=2"),
        600.0,
        400.0,
        2.0,
        "region at scale 2",
    )?;
    png_about(
        &image(&mut s.agent, &s.doc, "p1", "region=-100,-100,250,80"),
        250.0,
        80.0,
        1.0,
        "a region with negative corner",
    )?;
    for bad in ["1,2,3", "a,b,c,d", "0,0,-5,10", "1,2,3,4,5"] {
        let r = image(&mut s.agent, &s.doc, "p1", &format!("region={bad}"));
        expect_error(&r, 400, "invalid", &format!("region={bad}"))?;
    }
    Ok(())
}

fn both(ctx: &Ctx) -> Check {
    let mut s = ctx.scene("g3 both", &fx::basic())?;
    let r = image(&mut s.agent, &s.doc, "p1", "ids=a&region=0,0,100,50");
    expect_error(&r, 400, "invalid", "ids and region together")
}

fn pixel_cap(ctx: &Ctx) -> Check {
    let mut s = ctx.scene("g3 cap", &fx::basic())?;
    let r = image(&mut s.agent, &s.doc, "p1", "region=0,0,4001,4000");
    expect_error(&r, 413, "too_large", "a picture of 4001 by 4000 pixels")?;
    let r = image(&mut s.agent, &s.doc, "p1", "region=0,0,1001,1000&scale=4");
    expect_error(&r, 413, "too_large", "a region of 1001 by 1000 at scale 4")?;
    let r = image(&mut s.agent, &s.doc, "p1", "region=0,0,400,300&scale=4");
    png_about(&r, 1600.0, 1200.0, 2.0, "a picture under the cap")
}

fn transparent_pixel(r: &Response, what: &str) -> Check {
    ensure!(
        r.status == 200,
        "{what}: answered {} {}",
        r.status,
        short(r)
    );
    ensure!(is_type(r, "image/png"), "{what}: not image/png");
    let img = image::load_from_memory_with_format(&r.body, image::ImageFormat::Png)
        .map_err(|e| Fail::Mismatch(format!("{what}: the PNG does not decode: {e}")))?
        .to_rgba8();
    ensure!(
        img.width() == 1 && img.height() == 1,
        "{what}: the picture is {} by {} (expected 1 by 1)",
        img.width(),
        img.height()
    );
    ensure!(
        img.get_pixel(0, 0).0[3] == 0,
        "{what}: the pixel has alpha {} (expected transparent)",
        img.get_pixel(0, 0).0[3]
    );
    Ok(())
}

fn empty(ctx: &Ctx) -> Check {
    let mut s = ctx.scene("g3 empty", &fx::basic())?;
    transparent_pixel(
        &image(&mut s.agent, &s.doc, "p3", ""),
        "image of the empty page",
    )?;
    transparent_pixel(
        &image(&mut s.agent, &s.doc, "p3", "scale=3"),
        "image of the empty page at scale 3",
    )?;
    transparent_pixel(
        &image(&mut s.agent, &s.doc, "p1", "region=0,0,0,0"),
        "image of an empty region",
    )
}

fn svg_root(r: &Response, what: &str) -> Check {
    ensure!(
        r.status == 200,
        "{what}: answered {} {}",
        r.status,
        short(r)
    );
    ensure!(
        is_type(r, "image/svg+xml"),
        "{what}: Content-Type is {:?} (expected image/svg+xml)",
        r.header("content-type")
    );
    let text = r.text_body();
    let doc = roxmltree::Document::parse(&text)
        .map_err(|e| Fail::Mismatch(format!("{what}: not well-formed XML: {e}")))?;
    ensure!(
        doc.root_element().tag_name().name() == "svg",
        "{what}: the root element is {:?} (expected svg)",
        doc.root_element().tag_name().name()
    );
    Ok(())
}

fn svg(ctx: &Ctx) -> Check {
    let mut s = ctx.scene("g3 svg", &fx::basic())?;
    svg_root(
        &image(&mut s.agent, &s.doc, "p1", "format=svg"),
        "format=svg",
    )?;
    svg_root(
        &image(&mut s.agent, &s.doc, "p1", "format=svg&ids=a"),
        "format=svg with ids",
    )?;
    let r = image(&mut s.agent, &s.doc, "p1", "format=gif");
    expect_error(&r, 400, "invalid", "format=gif")
}

fn changes(ctx: &Ctx) -> Check {
    let mut s = ctx.scene("g3 changes", &fx::basic())?;
    let q = "region=0,0,500,200";
    let first = image(&mut s.agent, &s.doc, "p1", q);
    png_about(&first, 500.0, 200.0, 1.0, "the picture before")?;
    let again = image(&mut s.agent, &s.doc, "p1", q);
    ensure!(
        first.body == again.body,
        "two pictures of one live state differ"
    );
    ops_ok(
        &mut s.agent,
        &s.doc,
        json!([fx::op_shape(
            "p1",
            "n",
            "1",
            "New",
            "whiteSpace=wrap;html=1;fillColor=#d5e8d4;",
            (200.0, 120.0, 80.0, 40.0)
        )]),
    )?;
    let second = image(&mut s.agent, &s.doc, "p1", q);
    png_about(
        &second,
        500.0,
        200.0,
        1.0,
        "the picture after adding a shape",
    )?;
    ensure!(
        second.body != first.body,
        "the picture did not change when a shape was added inside it"
    );
    ops_ok(
        &mut s.agent,
        &s.doc,
        json!([{"SetStyle": {"page": "p1", "id": "a", "key": "fillColor", "value": {"Value": "#f8cecc"}}}]),
    )?;
    let third = image(&mut s.agent, &s.doc, "p1", q);
    ensure!(
        third.body != second.body,
        "the picture did not change when a shape's fill colour changed"
    );
    let with = image(&mut s.agent, &s.doc, "p1", "region=0,0,200,150");
    let without = image(&mut s.agent, &s.doc, "p1", "region=2000,2000,200,150");
    png_about(&without, 200.0, 150.0, 1.0, "a region with nothing in it")?;
    ensure!(
        with.body != without.body,
        "a region holding a shape and an empty region of the same size give the same picture"
    );
    let svg1 = image(&mut s.agent, &s.doc, "p1", "format=svg");
    ops_ok(
        &mut s.agent,
        &s.doc,
        json!([fx::op_move("p1", "b", 300.0, 300.0)]),
    )?;
    let svg2 = image(&mut s.agent, &s.doc, "p1", "format=svg");
    ensure!(
        svg1.body != svg2.body,
        "the SVG did not change when a shape moved"
    );
    Ok(())
}

fn attachment(r: &Response, title: &str, what: &str) -> Check {
    let d = need(
        r.header("content-disposition").map(str::to_owned),
        &format!("{what}: a Content-Disposition header"),
    )?;
    ensure!(
        d.to_ascii_lowercase().starts_with("attachment"),
        "{what}: Content-Disposition is {d:?} (expected attachment)"
    );
    ensure!(
        d.contains(title),
        "{what}: Content-Disposition is {d:?} (expected the title {title:?} as the file name)"
    );
    Ok(())
}

fn export(b: &mut Browser, doc: &str, query: &str) -> Response {
    b.get(&format!("/api/documents/{doc}/export?{query}"))
}

fn export_drawio(ctx: &Ctx) -> Check {
    let mut owner = ctx.sync.user("g3 export")?;
    let doc = ctx.create(&mut owner, "judge-export", &fx::basic())?;
    let (_, token) = ctx.sync.token(&mut owner, "edit", None, None)?;
    let mut agent = ctx.agent(&token);
    // An edit that no version holds yet: the export is of the live document.
    ops_ok(
        &mut agent,
        &doc,
        json!([fx::op_shape(
            "p1",
            "x9",
            "1",
            "Unsealed",
            "whiteSpace=wrap;html=1;",
            (40.0, 200.0, 120.0, 60.0)
        )]),
    )?;
    let r = export(&mut agent, &doc, "format=drawio");
    ensure!(
        r.status == 200,
        "export?format=drawio answered {} {}",
        r.status,
        short(&r)
    );
    attachment(&r, "judge-export", "export?format=drawio")?;
    let import = diagrove_compat_drawio::import(&r.body)
        .map_err(|e| Fail::Mismatch(format!("the exported text does not import: {e:?}")))?;
    let d = import.document;
    ensure!(
        d.pages.len() == 3,
        "the export has {} pages (expected all 3)",
        d.pages.len()
    );
    let names: Vec<&str> = d.pages.iter().map(|p| p.name.as_str()).collect();
    ensure!(
        names == ["Page-1", "Second", "Empty"],
        "the export's pages are {names:?}"
    );
    let x9 = d.pages[0].get("x9");
    ensure!(
        x9.is_some_and(|e| e.label == "Unsealed"),
        "the export lacks the element added by the last batch (it must be the live document)"
    );
    ensure!(
        d.pages[0].get("a").is_some()
            && d.pages[0].get("e").is_some()
            && d.pages[1].get("c").is_some(),
        "the export lacks elements of the document"
    );
    let r = export(&mut agent, &doc, "format=drawio&page=@1");
    expect_error(&r, 400, "invalid", "export?format=drawio with page")
}

fn export_pictures(ctx: &Ctx) -> Check {
    let mut owner = ctx.sync.user("g3 export pictures")?;
    let doc = ctx.create(&mut owner, "judge-pictures", &fx::basic())?;
    let (_, token) = ctx.sync.token(&mut owner, "read", None, None)?;
    let mut agent = ctx.agent(&token);
    let r = export(&mut agent, &doc, "format=svg");
    svg_root(&r, "export?format=svg")?;
    attachment(&r, "judge-pictures", "export?format=svg")?;
    let r = export(&mut agent, &doc, "format=png");
    png_about(
        &r,
        380.0,
        60.0,
        2.0,
        "export?format=png (page defaults to @1)",
    )?;
    attachment(&r, "judge-pictures", "export?format=png")?;
    let r = export(&mut agent, &doc, "format=png&page=@2");
    png_about(&r, 200.0, 100.0, 2.0, "export?format=png&page=@2")?;
    let r = export(&mut agent, &doc, "format=png&page=p2&scale=2");
    png_about(&r, 400.0, 200.0, 4.0, "export?format=png&page=p2&scale=2")?;
    let r = export(&mut agent, &doc, "format=pdf");
    expect_error(&r, 400, "invalid", "export?format=pdf")?;
    let r = export(&mut agent, &doc, "format=png&page=@9");
    expect_error(&r, 404, "not_found", "export of an unknown page")
}

fn storage(ctx: &Ctx, doc: &str) -> Result<(u64, bool), Fail> {
    let v = ctx.sync.storage(doc)?;
    Ok((
        need(v.get("version").and_then(Value::as_u64), "storage.version")?,
        need(
            v.get("unsealed").and_then(Value::as_bool),
            "storage.unsealed",
        )?,
    ))
}

fn no_seal(ctx: &Ctx) -> Check {
    let mut s = ctx.scene("g3 seal", &fx::basic())?;
    ops_ok(
        &mut s.agent,
        &s.doc,
        json!([fx::op_label("p1", "a", "edited")]),
    )?;
    let before = storage(ctx, &s.doc)?;
    ensure!(
        before.1,
        "after a batch the storage test route says unsealed false (a batch does not seal)"
    );
    let doc = s.doc.clone();
    let reads = [
        format!("/api/documents/{doc}/pages"),
        page_path(&doc, "p1", "outline"),
        page_path(&doc, "p1", "elements"),
        page_path(&doc, "p1", "image"),
        format!("{}?format=svg", page_path(&doc, "p1", "image")),
        format!("/api/documents/{doc}/export?format=drawio"),
        format!("/api/documents/{doc}/export?format=png"),
        format!("/api/documents/{doc}/export?format=svg"),
    ];
    for path in reads {
        let r = s.agent.get(&path);
        ensure!(r.status == 200, "GET {path} answered {}", r.status);
        let after = storage(ctx, &doc)?;
        ensure!(
            after == before,
            "GET {path} sealed a version: the latest version went from {} to {}, unsealed from {} to {}",
            before.0,
            after.0,
            before.1,
            after.1
        );
    }
    Ok(())
}

pub fn cases() -> Vec<Case> {
    let c = |area, name: &str, cites, run: fn(&Ctx) -> Check| case("G3", area, name, cites, run);
    vec![
        c(
            "image",
            "the image is a PNG by default, the size of the page's bounds",
            "09 Pages: GET .../image; `format` defaults to `png`",
            png_default,
        ),
        c(
            "image",
            "scale multiplies the PNG's size; outside 0.1 to 4 is 400",
            "09 Pages: `scale` 0.1 to 4, default 1",
            scale,
        ),
        c(
            "image",
            "ids limits the picture to the box of those elements",
            "09 Pages: `ids` limits the picture to the box of those elements",
            ids,
        ),
        c(
            "image",
            "region limits the picture to that box in page coordinates",
            "09 Pages: `region` to that box in page coordinates",
            region,
        ),
        c(
            "image",
            "both ids and region is 400 invalid",
            "09 Pages: at most one of the two; both is 400 `invalid`",
            both,
        ),
        c(
            "image",
            "the pixel cap: a picture over 16,000,000 pixels is 413 too_large",
            "09 Pages: a picture over 16,000,000 pixels is 413 `too_large`",
            pixel_cap,
        ),
        c(
            "image",
            "an empty page or box is a 1 by 1 transparent picture",
            "09 Pages: an empty page or box is a 1 by 1 transparent picture",
            empty,
        ),
        c(
            "image",
            "format=svg is image/svg+xml; an unknown format is 400",
            "09 Pages: 200 `image/png` or `image/svg+xml`",
            svg,
        ),
        c(
            "image",
            "the picture changes when the document changes",
            "09 Pages: the page as the viewer draws it",
            changes,
        ),
        c(
            "export",
            "export as .drawio is the live document, as an attachment named by the title",
            "09 Documents, import and export: the live document as `.drawio` text",
            export_drawio,
        ),
        c(
            "export",
            "export of one page as SVG or PNG; page defaults to @1",
            "09 Documents, import and export: one page as SVG or PNG (`page` defaults to `@1`)",
            export_pictures,
        ),
        c(
            "export",
            "reading through the agent routes does not seal a version",
            "09 Live state: They do not seal a version; export: does not seal",
            no_seal,
        ),
    ]
}
