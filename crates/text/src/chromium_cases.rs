//! Word boxes measured in the reference browser for label markup, used as layout
//! regression tests. Each case is the markup of a wrapping, centred 12px Helvetica
//! label, the width of its flex container, and for every word fragment its text
//! and box (x, y, width, height) relative to the container's origin.

pub(crate) type Case = (
    &'static str,
    f64,
    &'static [(&'static str, f64, f64, f64, f64)],
);

#[rustfmt::skip]
pub(crate) const CASES: &[Case] = &[
        // t3 label 0
        ("<font size=\"1\">s1</font> <font size=\"2\">s2</font> <font size=\"4\">s4</font> <font size=\"5\">s5</font> <font size=\"6\">s6</font>", 158.0, &[("s1", 21.078, 2.313, 10.563, 11.0), ("s2", 34.984, -0.687, 13.734, 15.0), ("s4", 52.063, -4.687, 19.016, 20.0), ("s5", 74.422, -10.687, 25.359, 27.0), ("s6", 103.125, -17.687, 33.797, 36.0)]),
        // t3 label 1
        ("<font color=\"#ff0000\" face=\"Courier New\" style=\"color: light-dark(rgb(255, 0.0, 0.0), rgb(255, 144.0, 144.0));\">red courier</font> <font face=\"Times New Roman\" style=\"font-size: 18px\">times 18</font>", 158.0, &[("red", 6.969, -4.297, 21.609, 14.0), ("courier", 35.766, -4.297, 50.422, 14.0), ("times", 89.531, -10.297, 39.0, 20.0), ("18", 133.016, -10.297, 18.016, 20.0)]),
        // t3 label 5
        ("line one<br>line two<br><br>line four", 158.0, &[("line", 57.969, -28.281, 18.688, 14.0), ("one", 79.969, -28.281, 20.047, 14.0), ("line", 58.641, -13.891, 18.688, 14.0), ("two", 80.641, -13.891, 18.688, 14.0), ("line", 57.641, 14.891, 18.688, 14.0), ("four", 79.641, 14.891, 20.703, 14.0)]),
        // t3 label 6
        ("<span style=\"line-height:2\">tall line</span> then<br>normal", 158.0, &[("tall", 46.969, -13.687, 15.344, 14.0), ("line", 65.641, -13.687, 18.688, 14.0), ("then", 87.656, -13.687, 23.375, 14.0), ("normal", 60.656, 5.313, 36.688, 14.0)]),
        // t3 label 7
        ("<div style=\"line-height:1.8\">div lh 1.8 wraps to two lines surely</div>", 158.0, &[("div", 5.625, -18.094, 15.344, 14.0), ("lh", 24.297, -18.094, 9.344, 14.0), ("1.8", 36.969, -18.094, 16.688, 14.0), ("wraps", 56.984, -18.094, 32.016, 14.0), ("to", 92.328, -18.094, 10.016, 14.0), ("two", 105.672, -18.094, 18.688, 14.0), ("lines", 127.672, -18.094, 24.703, 14.0), ("surely", 62.984, 3.5, 32.016, 14.0)]),
        // t3 label 8
        ("<span style=\"vertical-align:top;font-size:8px\">top</span> base <span style=\"vertical-align:bottom;font-size:8px\">bot</span> <span style=\"vertical-align:middle;font-size:8px\">mid</span> <span style=\"font-size:24px\">Big</span>", 158.0, &[("top", 24.391, -13.891, 11.125, 9.0), ("base", 38.844, -2.891, 26.031, 14.0), ("bot", 68.219, 5.313, 11.125, 9.0), ("mid", 82.688, 0.141, 12.891, 9.0), ("Big", 98.922, -13.891, 34.688, 27.0)]),
        // t3 label 9
        ("<b><i><u>biu</u></i></b> <s>strike</s> <strike>st2</strike> <del>del</del> <em>em</em> <strong>strong</strong>", 158.0, &[("biu", 4.281, -6.687, 18.0, 14.0), ("strike", 25.625, -6.687, 28.672, 14.0), ("st2", 57.641, -6.687, 16.016, 14.0), ("del", 77.0, -6.687, 16.016, 14.0), ("em", 96.359, -6.687, 16.672, 14.0), ("strong", 116.375, -6.687, 37.344, 14.0)]),
        // t3 label 10
        ("&lt;tag&gt; &amp; \"q\" \u{00a9} \u{20ac} &nbsp;&nbsp;x\u{2014}y", 158.0, &[("<tag>", 20.625, -6.687, 30.703, 14.0), ("&", 54.656, -6.687, 8.016, 14.0), ("\"q\"", 65.984, -6.687, 15.203, 14.0), ("\u{00a9}", 84.516, -6.687, 8.859, 14.0), ("\u{20ac}", 96.688, -6.687, 6.688, 14.0), ("x\u{2014}y", 113.359, -6.687, 24.016, 14.0)]),
        // t3 label 11
        ("multiple    spaces   and  newline tab collapse", 158.0, &[("multiple", 3.953, -13.891, 41.359, 14.0), ("spaces", 48.625, -13.891, 38.047, 14.0), ("and", 89.984, -13.891, 20.031, 14.0), ("newline", 113.344, -13.891, 40.703, 14.0), ("tab", 46.969, 0.5, 16.688, 14.0), ("collapse", 66.984, 0.5, 44.031, 14.0)]),
        // t3 label 12
        ("<div>div one</div><div>div two</div>plain<div>div three</div>", 158.0, &[("div", 59.641, -28.281, 15.344, 14.0), ("one", 78.313, -28.281, 20.031, 14.0), ("div", 60.313, -13.891, 15.344, 14.0), ("two", 78.984, -13.891, 18.688, 14.0), ("plain", 66.313, 0.5, 25.359, 14.0), ("div", 55.984, 14.891, 15.344, 14.0), ("three", 74.656, 14.891, 27.359, 14.0)]),
        // t3 label 13
        ("<p>para one</p><p>para two</p>", 158.0, &[("para", 55.313, -19.891, 24.031, 14.0), ("one", 82.656, -19.891, 20.031, 14.0), ("para", 55.984, 6.5, 24.031, 14.0), ("two", 83.328, 6.5, 18.688, 14.0)]),
        // t3 label 14
        ("<h2>Head 2</h2>text after", 158.0, &[("Head", 49.484, -17.484, 44.016, 20.0), ("2", 98.5, -17.484, 10.016, 20.0), ("text", 55.656, 19.047, 19.344, 14.0), ("after", 78.328, 19.047, 24.016, 14.0)]),
        // t3 label 15
        ("<blockquote>quoted text here wraps</blockquote>after", 158.0, &[("quoted", 49.297, -21.078, 36.703, 14.0), ("text", 89.328, -21.078, 19.359, 14.0), ("here", 49.313, -6.687, 24.031, 14.0), ("wraps", 76.656, -6.687, 32.031, 14.0), ("after", 66.984, 19.703, 24.016, 14.0)]),
        // t3 label 16
        ("before<hr>after", 158.0, &[("before", 61.984, -20.891, 34.031, 14.0), ("after", 66.984, 7.5, 24.016, 14.0)]),
        // t3 label 18
        ("<ul><li>alpha</li><li>beta<ul><li>nested one</li><li>nested two<ul><li>deep</li></ul></li></ul></li></ul>", 178.0, &[("alpha", 94.297, -35.469, 29.375, 14.0), ("beta", 97.313, -21.078, 23.359, 14.0), ("nested", 99.297, -6.687, 36.031, 14.0), ("one", 138.656, -6.687, 20.031, 14.0), ("nested", 99.969, 7.703, 36.031, 14.0), ("two", 139.328, 7.703, 18.688, 14.0), ("deep", 135.641, 22.094, 26.703, 14.0)]),
        // t3 label 19
        ("<ol><li>one</li><li>two</li><li>three</li></ol><ol type=\"a\" start=\"3\"><li>c</li><li>d</li></ol><ol type=\"I\"><li>r</li></ol>", 158.0, &[("one", 88.969, -54.672, 20.031, 14.0), ("two", 89.641, -40.281, 18.688, 14.0), ("three", 85.313, -25.891, 27.359, 14.0), ("c", 95.984, 0.5, 6.0, 14.0), ("d", 95.641, 14.891, 6.688, 14.0), ("r", 96.984, 41.281, 4.0, 14.0)]),
        // t3 label 20
        ("<div style=\"text-align:left\">left</div><div style=\"text-align:right\">right</div><div style=\"text-align:center\">center</div>", 158.0, &[("left", 62.313, -21.078, 16.016, 14.0), ("right", 72.328, -6.687, 23.344, 14.0), ("center", 62.313, 7.703, 33.359, 14.0)]),
        // t3 label 21
        ("<div align=\"right\">attr right</div><center>centered</center>", 158.0, &[("attr", 58.328, -13.891, 17.344, 14.0), ("right", 79.0, -13.891, 23.344, 14.0), ("centered", 55.641, 0.5, 46.703, 14.0)]),
        // t3 label 23
        ("<div style=\"margin: 10px; padding: 5px; border: 2px solid light-dark(rgb(0, 0.0, 255.0), rgb(205, 205.0, 255.0)); background: light-dark(rgb(238, 238.0, 238.0), rgb(32, 32.0, 32.0));\">boxed div</div>", 158.0, &[("boxed", 53.313, -6.687, 32.703, 14.0), ("div", 89.328, -6.687, 15.359, 14.0)]),
        // t3 label 24
        ("<span style=\"border: 1px solid light-dark(red, rgb(255, 144.0, 144.0)); padding: 2px 6px;\">inline box</span> text", 158.0, &[("inline", 42.297, -6.687, 28.031, 14.0), ("box", 73.641, -6.687, 19.359, 14.0), ("text", 103.328, -6.687, 19.359, 14.0)]),
        // t3 label 25
        ("Verylongwordwithoutanybreakopportunityatall and more", 98.0, &[("Verylongwordwithoutanybreakopportunityatall", -71.734, -13.891, 241.484, 14.0), ("and", 23.656, 0.5, 20.031, 14.0), ("more", 47.0, 0.5, 27.359, 14.0)]),
        // t3 label 26
        ("url http://example.com/a/b/c-d_e?x=1&amp;y=2 end", 98.0, &[("url", 42.328, -21.078, 13.344, 14.0), ("http://example.com/a/b/c-d_e?x=1&y=2", -18.359, -6.687, 134.734, 14.0), ("http://example.com/a/b/c-d_e?x=1&y=2", 0.297, 7.703, 74.063, 14.0), ("end", 77.688, 7.703, 20.031, 14.0)]),
        // t3 label 27
        ("<small>small</small> normal <big>big</big>", 158.0, &[("small", 36.031, -4.141, 23.344, 11.0), ("normal", 62.703, -6.141, 36.688, 14.0), ("big", 102.734, -8.141, 19.219, 16.0)]),
        // t3 label 28
        ("<p style=\"margin:0\">no margin p</p><p style=\"margin-top:20px;margin-bottom:0\">20 top</p>", 158.0, &[("no", 47.313, -23.891, 13.359, 14.0), ("margin", 63.984, -23.891, 36.703, 14.0), ("p", 104.0, -23.891, 6.688, 14.0), ("20", 62.313, 10.5, 13.359, 14.0), ("top", 78.984, 10.5, 16.703, 14.0)]),
        // t3 label 29
        ("<font style=\"font-size:10pt\">10pt</font> <font style=\"font-size:1.5em\">1.5em</font> <font style=\"font-size:150%\">150%</font> <font style=\"font-size:x-large\">xl</font>", 158.0, &[("10pt", 4.297, -3.891, 25.953, 15.0), ("1.5em", 33.594, -7.891, 50.031, 20.0), ("150%", 86.969, -7.891, 46.047, 20.0), ("xl", 136.359, -13.891, 17.344, 27.0)]),
        // t3 label 30
        ("<div><b>Title</b></div><div><br></div><div>body text</div>", 158.0, &[("Title", 66.766, -21.078, 24.453, 14.0), ("body", 54.641, 7.703, 26.031, 14.0), ("text", 83.984, 7.703, 19.359, 14.0)]),
        // t3 label 33
        ("<u>under <span style=\"font-size:20px\">mixed</span> sizes</u> <span style=\"text-decoration:overline\">over</span>", 158.0, &[("under", 6.609, -3.5, 30.703, 14.0), ("mixed", 40.641, -10.5, 53.359, 22.0), ("sizes", 97.328, -3.5, 27.359, 14.0), ("over", 128.031, -3.5, 23.344, 14.0)]),
        // t3 label 34
        ("<div style=\"text-indent:20px\">indented first line of a paragraph that wraps</div>", 158.0, &[("indented", 31.953, -13.891, 46.047, 14.0), ("first", 81.328, -13.891, 19.344, 14.0), ("line", 103.984, -13.891, 18.703, 14.0), ("of", 126.0, -13.891, 10.016, 14.0), ("a", 139.344, -13.891, 6.688, 14.0), ("paragraph", 22.297, 0.5, 54.719, 14.0), ("that", 80.328, 0.5, 20.031, 14.0), ("wraps", 103.688, 0.5, 32.016, 14.0)]),
        // t3 label 35
        ("<span style=\"letter-spacing:2px\">spaced</span> <span style=\"word-spacing:6px\">a b c</span> <span style=\"text-transform:uppercase\">upper</span>", 158.0, &[("spaced", 10.625, -6.687, 50.703, 14.0), ("a", 64.672, -6.687, 6.688, 14.0), ("b", 80.672, -6.687, 6.688, 14.0), ("c", 96.688, -6.687, 6.0, 14.0), ("upper", 106.031, -6.687, 41.344, 14.0)]),
        // t3 label 36
        ("<table><tbody><tr><td>a</td><td>b</td></tr></tbody></table>", 158.0, &[("a", 70.313, -6.687, 6.688, 14.0), ("b", 81.0, -6.687, 6.688, 14.0)]),
        // t4 label 24
        ("<table width=\"100%\"><tbody><tr><td>l</td><td align=\"right\">r</td></tr></tbody></table>", 198.0, &[("l", 93.656, -6.687, 2.672, 14.0), ("r", 100.328, -6.687, 4.0, 14.0)]),
        // t4 label 25
        ("<table border=\"1\" style=\"border-collapse:collapse\" cellpadding=\"2\"><tbody><tr><td>a</td><td>b</td></tr></tbody></table>", 198.0, &[("a", 89.813, -6.687, 6.688, 14.0), ("b", 101.5, -6.687, 6.688, 14.0)]),
        // t1 label 5
        ("line one<br>line two line three", 118.0, &[("line", 37.969, -13.891, 18.688, 14.0), ("one", 59.969, -13.891, 20.047, 14.0), ("line", 12.297, 0.5, 18.688, 14.0), ("two", 34.297, 0.5, 18.688, 14.0), ("line", 56.313, 0.5, 18.688, 14.0), ("three", 78.328, 0.5, 27.359, 14.0)]),
        // t1 label 6
        ("spaces   collapse  <b> here </b>  x", 198.0, &[("spaces", 37.297, -6.687, 38.031, 14.0), ("collapse", 78.641, -6.687, 44.047, 14.0), ("here", 126.016, -6.687, 25.359, 14.0), ("x", 154.703, -6.687, 6.0, 14.0)]),
];
