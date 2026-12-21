//! Hand-written hostile-but-valid inputs, and checks that the comparison used by the
//! round-trip tests does notice differences.

mod common;

use common::{check_round_trip, deflate, semantic_diff};
use diagrove_compat_drawio::{
    export, export_with, import_str, ExportOptions, Layout, PageEncoding,
};

const CELLS: &str = r#"<mxCell id="0"/><mxCell id="1" parent="0"/><mxCell id="2" value="A" style="rounded=1;" vertex="1" parent="1"><mxGeometry x="10" y="20" width="120" height="60" as="geometry"/></mxCell>"#;

fn file(body: &str) -> String {
    format!(
        r#"<mxfile host="h"><diagram id="p" name="P"><mxGraphModel dx="1" grid="1"><root>{body}</root></mxGraphModel></diagram></mxfile>"#
    )
}

fn ok(text: &str) {
    if let Err(e) = check_round_trip(text) {
        panic!(
            "{e}\n--- input\n{text}\n--- output\n{}",
            export(&import_str(text).unwrap().document)
        );
    }
}

#[test]
fn comparison_notices_differences() {
    let base = file(CELLS);
    assert!(semantic_diff(&base, &base, true).is_ok());
    // Attribute order, quotes, entity spelling and layout whitespace do not matter.
    let same = base
        .replace(r#"id="2" value="A""#, "value='&#65;'\n id='2'")
        .replace("<root>", "<root>\n  ");
    semantic_diff(&base, &same, true).unwrap();
    for (from, to) in [
        (r#"value="A""#, r#"value="B""#),
        (r#"value="A""#, r#"value="A ""#),
        (r#"style="rounded=1;""#, r#"style="rounded=1""#),
        (r#" dx="1""#, ""),
        (r#" grid="1""#, r#" grid="1" page="1""#),
        (r#"x="10""#, r#"x="10.0""#),
        (r#"<mxCell id="1" parent="0"/>"#, ""),
        (r#"host="h""#, r#"host="i""#),
        (r#"name="P""#, r#"name="Q""#),
        ("<root>", "<root><!-- c -->"),
        ("<root>", "<root><?pi x?>"),
        ("<root>", "<root>text"),
        ("<mxGeometry", "<mxRectangle"),
    ] {
        let changed = base.replace(from, to);
        assert_ne!(changed, base, "{from}");
        assert!(
            semantic_diff(&base, &changed, true).is_err(),
            "{from} -> {to}"
        );
    }
    // Cell order matters.
    let a = file(r#"<mxCell id="0"/><mxCell id="1" parent="0"/>"#);
    let b = file(r#"<mxCell id="1" parent="0"/><mxCell id="0"/>"#);
    assert!(semantic_diff(&a, &b, true).is_err());
    // Encoding matters unless it was changed on purpose.
    let model = r#"<mxGraphModel><root><mxCell id="0"/></root></mxGraphModel>"#;
    let plain = format!("<mxfile><diagram>{model}</diagram></mxfile>");
    let packed = format!("<mxfile><diagram>{}</diagram></mxfile>", deflate(model));
    assert!(semantic_diff(&plain, &packed, true).is_err());
    semantic_diff(&plain, &packed, false).unwrap();
    let other = format!(
        "<mxfile><diagram>{}</diagram></mxfile>",
        deflate(&model.replace("\"0\"", "\"9\""))
    );
    assert!(semantic_diff(&packed, &other, true).is_err());
}

#[test]
fn plain_file_is_reproduced_byte_for_byte() {
    let text = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!-- head -->\n<mxfile host='x' \n  agent=\"a &amp; b\" version=\"26.0.1\" etag='e' weird:k=\"1\" xmlns:weird=\"urn:w\">\n  <diagram name=\"One\"   id=\"abc\">\n    <mxGraphModel dx=\"01\" dy=\"1e2\" grid=\"1\" gridSize=\"10\" guides=\"1\" page=\"1\" pageWidth=\"850.0\" pageHeight=\"1100\" math=\"0\" shadow=\"0\" background=\"#ffffff\" foo=\"bar\">\n      <root>\n        <mxCell id=\"0\" />\n        <mxCell id=\"1\" parent=\"0\"/>\n      </root>\n    </mxGraphModel>\n  </diagram>\n</mxfile>\n<!-- tail -->\n";
    ok(text);
    assert_eq!(export(&import_str(text).unwrap().document), text);
}

#[test]
fn values_with_odd_whitespace_and_entities() {
    ok(&file(
        "<mxCell id=\"0\"/><mxCell id=\"1\" parent=\"0\"/>\
         <mxCell id=\"a\" value=\"  lead &amp;amp; trail  \" vertex=\"1\" parent=\"1\"/>\
         <mxCell id=\"b\" value=\"line&#10;break&#xa;tab&#9;cr&#13;\" vertex=\"1\" parent=\"1\"/>\
         <mxCell id=\"c\" value=\"literal\nnewline\tand tab\" vertex=\"1\" parent=\"1\"/>\
         <mxCell id=\"d\" value='single &quot; and \" and &apos;' vertex=\"1\" parent=\"1\"/>\
         <mxCell id=\"e\" value=\"&lt;b&gt;bold&lt;/b&gt; &#x1F600; &#169; \u{a0}\u{2003}\" style=\"html=1;;a;=;b==c; d = e ;\" vertex=\"1\" parent=\"1\"/>\
         <mxCell id=\"f\" value=\"\" style=\"\" vertex=\"1\" parent=\"1\"/>\
         <mxCell id=\"g\" value=\"%3Cb%3E + &amp;lt; &amp;#10;\" vertex=\"1\" parent=\"1\"/>",
    ));
}

#[test]
fn wrappers_in_every_shape() {
    ok(&file(
        r#"<mxCell id="0"/><mxCell id="1" parent="0"/>
        <UserObject label="L %name%" name="n" link="https://example.com/?a=1&amp;b=2" placeholders="1" tooltip="t" id="u1"><mxCell style="a" vertex="1" parent="1"><mxGeometry width="1" height="1" as="geometry"/></mxCell></UserObject>
        <object id="o1" label="" empty=""><mxCell vertex="1" parent="1"/></object>
        <object label="inner id wins?" ><mxCell id="o2" value="cell value" vertex="1" parent="1"/></object>
        <object id="o3"><mxCell id="other" value="only cell value" vertex="1" parent="1"/></object>
        <object id="o4" label="x"><!-- before --><mxCell vertex="1" parent="1"/><mxCell id="second" vertex="1" parent="1"/>tail text</object>
        <object id="o5" label="nested"><UserObject id="o6"><mxCell vertex="1" parent="1"/></UserObject></object>
        <UserObject id="o7" label="no cell"/>
        <UserObject id="o8" label="no cell either"></UserObject>
        <object label="no id anywhere"><mxCell vertex="1" parent="1"/></object>
        <object id="o9" LABEL="case" Id="x" label="l" xml:lang="en"><mxCell vertex="1" parent="1"/></object>"#,
    ));
}

#[test]
fn geometry_in_every_shape() {
    ok(&file(
        r#"<mxCell id="0"/><mxCell id="1" parent="0"/>
        <mxCell id="g1" vertex="1" parent="1"><mxGeometry x="1.50" y="-0" width="1e2" height=" 7 " relative="1" as="geometry"><mxPoint x="5" y="-5" as="offset"/><mxRectangle x="1" y="2" width="30" height="40" as="alternateBounds"/></mxGeometry></mxCell>
        <mxCell id="g2" edge="1" parent="1" source="g1" target="missing"><mxGeometry width="50" height="50" relative="1" as="geometry"><mxPoint y="80" as="sourcePoint"/><mxPoint x="50" as="targetPoint"/><Array as="points"><mxPoint x="1" y="2"/><mxPoint/><mxPoint x="NaN" y="abc" z="9"/></Array><mxPoint as="offset"/></mxGeometry></mxCell>
        <mxCell id="g3" edge="1" parent="1"><mxGeometry as="geometry"><Array as="points"/><Array as="points"><mxPoint x="3"/></Array><Array as="controlPoints"><mxPoint x="3"/></Array><mxPoint x="1" as="sourcePoint"/><mxPoint x="2" as="sourcePoint"/></mxGeometry></mxCell>
        <mxCell id="g4" vertex="1" parent="1"><mxGeometry x="1" as="geometry"/><mxGeometry x="2" as="geometry"/></mxCell>
        <mxCell id="g5" vertex="1" parent="1"><mxGeometry/></mxCell>
        <mxCell id="g6" vertex="1" parent="1"><mxGeometry x="0" y="0" width="0" height="0" relative="0" as="geometry" TRANSLATE_CONTROL_POINTS="1"></mxGeometry></mxCell>
        <mxCell id="g7" vertex="1" parent="1"><other/><mxGeometry x="1" as="notgeometry"/>text</mxCell>"#,
    ));
}

#[test]
fn unknown_content_everywhere() {
    ok(concat!(
        "\u{feff}<?xml version=\"1.0\"?><?pi before?><!--c0-->\n",
        r#"<mxfile xmlns:x="urn:x" xmlns="urn:default" x:attr="1" host="h" modified="2026-01-01T00:00:00.000Z" agent="Mozilla/5.0 (X11)" etag="abc-_" version="24.7.17" type="device" pages="3" compressed="false">"#,
        "<!--c1--><?pi in file?><x:extra a='1'>text <b/> more</x:extra>",
        r#"<diagram id="p1" name="A &amp; B" x:custom="1" other="2"><!--c2--><mxGraphModel x:m="1" dx="1" dy="2" grid="0" gridSize="5" guides="1" tooltips="1" connect="1" arrows="1" fold="1" page="1" pageScale="1.5" pageWidth="827" pageHeight="1169" background="none" math="1" shadow="1" extFonts="A^https://x"><!--c3--><extra/><root x:r="1"><!--c4--><mxCell id="0" x:c="1" unknown="u"><unknownChild a="1">t</unknownChild></mxCell><?pi in root?><mxCell id="1" parent="0"/><notACell id="n"/><x:mxCell id="pref" parent="1" vertex="1"/><mxCell parent="1"/><mxCell id="1" parent="0" value="dup"/><!--c5--></root><!--c6--><root><mxCell id="second-root"/></root><trailer/></mxGraphModel><!--c7--></diagram>"#,
        "<!--c8--><other/>",
        r#"<diagram name="no id"><mxGraphModel><root/></mxGraphModel></diagram>"#,
        r#"<diagram id="noname"><mxGraphModel/></diagram>"#,
        r#"<diagram id="noroot" name="x"><mxGraphModel grid="1"><notroot/></mxGraphModel></diagram>"#,
        "<!--c9--></mxfile ><!--c10-->\n<?pi after?>\n",
    ));
}

#[test]
fn mixed_compressed_and_plain_pages() {
    let model = |id: &str| {
        format!(
            "<!-- inner {id} --><mxGraphModel dx=\"1\" grid=\"1\"><root><mxCell id=\"0\"/><mxCell id=\"1\" parent=\"0\"/><mxCell id=\"{id}\" value=\"v &lt;b&gt; &amp;amp; \u{e9}\u{65e5}\u{1F600} %20+\" vertex=\"1\" parent=\"1\"><mxGeometry width=\"10\" height=\"10\" as=\"geometry\"/></mxCell></root></mxGraphModel><?after?>"
        )
    };
    let declared = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n{}\n",
        model("decl")
    );
    let text = format!(
        "<mxfile compressed=\"true\">\n<diagram id=\"a\" name=\"a\">{}</diagram>\n<diagram id=\"b\" name=\"b\">{}</diagram>\n<diagram id=\"c\" name=\"c\">\n  {}\n  </diagram><diagram id=\"d\" name=\"d\"><!-- note -->{}<?pi?></diagram><diagram id=\"e\" name=\"e\">{}</diagram></mxfile>",
        deflate(&model("p1")),
        model("p2"),
        deflate(&model("p3")),
        deflate(&model("p4")),
        deflate(&declared),
    );
    ok(&text);
    // Default options keep each page's encoding.
    let out = export(&import_str(&text).unwrap().document);
    let kinds: Vec<bool> = roxmltree::Document::parse(&out)
        .unwrap()
        .root_element()
        .children()
        .filter(|n| n.is_element())
        .map(|d| d.children().any(|c| c.is_element()))
        .collect();
    assert_eq!(kinds, [false, true, false, false, false]);
}

#[test]
fn empty_and_bare_files() {
    ok("<mxfile/>");
    ok("<mxfile></mxfile>");
    ok("<mxfile host=\"x\"><diagram id=\"e\" name=\"empty\"/><diagram>  </diagram><diagram id=\"c\"><!-- only a comment --></diagram></mxfile>");
    ok("<mxGraphModel/>");
    ok("<!-- c --><mxGraphModel dx=\"1\"><root><mxCell id=\"0\"/><mxCell id=\"1\" parent=\"0\"/></root></mxGraphModel>\n");
    let bare = "<mxGraphModel><root><mxCell id=\"0\"/></root></mxGraphModel>";
    assert_eq!(export(&import_str(bare).unwrap().document), bare);
}

#[test]
fn cells_out_of_order_and_huge_ids() {
    let huge = "x".repeat(70_000);
    ok(&file(&format!(
        r#"<mxCell id="child" vertex="1" parent="late"/><mxCell id="e" edge="1" parent="1" source="child" target="{huge}"/><mxCell id="late" vertex="1" parent="1"/><mxCell id="1" parent="0"/><mxCell id="{huge}" vertex="1" parent="1"/><mxCell id="0"/><mxCell id="" vertex="1" parent="1"/><mxCell id=" spaced id " vertex="1" parent="1"/><mxCell id="&#10;&lt;&quot;" vertex="1" parent="&#10;&lt;&quot;"/><mxCell id="18446744073709551616" vertex="1" parent="1"/><mxCell id="-1" vertex="1" parent="1"/><mxCell id="é日本😀" vertex="1" parent="1"/>"#
    )));
}

#[test]
fn flags_in_every_spelling() {
    ok(&file(
        r#"<mxCell id="0"/><mxCell id="1" parent="0" visible="0"/>
        <mxCell id="a" vertex="1" edge="1" parent="1"/><mxCell id="b" vertex="0" edge="0" parent="1"/>
        <mxCell id="c" vertex="true" connectable="1" visible="1" collapsed="0" parent="1"/>
        <mxCell id="d" vertex="1" connectable="0" visible="0" collapsed="1" parent="1"/>
        <mxCell id="e" vertex="1" connectable="false" visible="false" collapsed="true" parent="1"/>
        <mxCell id="f" edge="1" parent="1" source="" target=""/>
        <mxCell id="g" vertex="1" parent=""/>"#,
    ));
}

#[test]
fn cdata_and_text_in_odd_places() {
    ok(&file(
        r#"<mxCell id="0"/>stray text &amp; <![CDATA[ <cdata> & ]]><mxCell id="1" parent="0"><![CDATA[inside]]></mxCell>"#,
    ));
}

#[test]
fn encoding_options_convert_pages_and_keep_namespaces() {
    let text = r#"<mxfile xmlns:x="urn:x"><diagram id="p" name="P" xmlns:y="urn:y">  <mxGraphModel><root><mxCell id="0" x:a="1" y:b="2"/></root></mxGraphModel>  </diagram></mxfile>"#;
    ok(text);
    let doc = import_str(text).unwrap().document;
    let packed = export_with(
        &doc,
        &ExportOptions {
            pages: PageEncoding::Compressed,
            layout: Layout::Keep,
        },
    );
    assert!(!packed.contains("<mxGraphModel"));
    // The inner document parses on its own: the prefixes are declared on its root.
    let payload = packed.split("xmlns:y=\"urn:y\">").nth(1).unwrap();
    let inner = common::inflate(payload.split('<').next().unwrap()).unwrap();
    let parsed = roxmltree::Document::parse(&inner).unwrap();
    assert_eq!(parsed.root_element().tag_name().name(), "mxGraphModel");
    let back = export_with(
        &import_str(&packed).unwrap().document,
        &ExportOptions {
            pages: PageEncoding::Plain,
            layout: Layout::Compact,
        },
    );
    semantic_diff(
        &text.replace(
            "<mxGraphModel>",
            r#"<mxGraphModel xmlns:x="urn:x" xmlns:y="urn:y">"#,
        ),
        &back,
        true,
    )
    .unwrap();
}

#[test]
fn pretty_and_compact_layouts() {
    let text = file(CELLS);
    let doc = import_str(&text).unwrap().document;
    let pretty = export_with(
        &doc,
        &ExportOptions {
            pages: PageEncoding::Keep,
            layout: Layout::Pretty,
        },
    );
    assert!(pretty.starts_with("<mxfile host=\"h\">\n  <diagram id=\"p\" name=\"P\">\n    <mxGraphModel dx=\"1\" grid=\"1\">\n      <root>\n        <mxCell id=\"0\"/>\n"));
    assert!(pretty.ends_with("</mxfile>\n"));
    let compact = export_with(
        &import_str(&pretty).unwrap().document,
        &ExportOptions {
            pages: PageEncoding::Keep,
            layout: Layout::Compact,
        },
    );
    assert_eq!(compact, text);
}

#[test]
fn deep_nesting_does_not_overflow_the_stack() {
    let depth = 200_000;
    let text = file(&format!(
        r#"<mxCell id="0"/><mxCell id="1" parent="0">{}{}</mxCell>"#,
        "<a>".repeat(depth),
        "</a>".repeat(depth)
    ));
    let doc = import_str(&text).unwrap().document;
    assert_eq!(export(&doc), text);
    for layout in [Layout::Pretty, Layout::Compact] {
        let out = export_with(
            &doc,
            &ExportOptions {
                pages: PageEncoding::Compressed,
                layout,
            },
        );
        // Past the reflow depth limit the elements are written as they were.
        let back = import_str(&out).unwrap().document;
        let plain = export_with(
            &back,
            &ExportOptions {
                pages: PageEncoding::Plain,
                layout: Layout::Keep,
            },
        );
        assert_eq!(plain.matches("<a>").count(), depth);
        assert_eq!(plain.matches("</a>").count(), depth);
    }
}

#[test]
fn text_beside_an_inline_model_survives_everything_but_compression() {
    let text = r#"<mxfile><diagram id="p">stray<mxGraphModel><root><mxCell id="0"/></root></mxGraphModel> text</diagram></mxfile>"#;
    ok(text);
    let doc = import_str(text).unwrap().document;
    assert_eq!(export(&doc), text);
    let packed = export_with(
        &doc,
        &ExportOptions {
            pages: PageEncoding::Compressed,
            layout: Layout::Keep,
        },
    );
    let back = export_with(
        &import_str(&packed).unwrap().document,
        &ExportOptions {
            pages: PageEncoding::Plain,
            layout: Layout::Keep,
        },
    );
    assert_eq!(back, text.replace("stray", "").replace(" text", ""));
}
