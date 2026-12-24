//! The sequence diagram's parser: structures and refusals (06, "Structure: sequence
//! diagram" and "Bad source"). The sources are written for this project.

use std::time::{Duration, Instant};

use diagrove_mermaid::{structure, ErrorKind};
use serde_json::{json, Value};

fn parsed(source: &str) -> Value {
    match structure(source) {
        Ok(d) => serde_json::to_value(d).unwrap(),
        Err(e) => panic!("refused: {e}\n{source}"),
    }
}

fn refused(source: &str) -> (ErrorKind, usize) {
    match structure(source) {
        Ok(_) => panic!("accepted:\n{source}"),
        Err(e) => {
            assert!(!e.message.is_empty());
            (e.kind, e.line)
        }
    }
}

fn message(from: &str, to: &str, text: &str, line: &str, head: &str) -> Value {
    json!({"message": {"from": from, "to": to, "text": text, "line": line, "head": head,
                       "activate": false, "deactivate": false}})
}

#[test]
fn participants_are_declared_or_mentioned_in_order() {
    let d = parsed(
        "sequenceDiagram\n\
         participant W as Web app\n\
         actor U\n\
         U->>W: open\n\
         W->>Store: read\n\
         Note over Cache: cold\n\
         activate Queue\n\
         actor W as Site\n\
         Participant Long name here\n\
         ACTOR Ops as On call\n",
    );
    assert_eq!(
        d["participants"],
        json!([
            {"id": "W", "label": "Site", "kind": "participant"},
            {"id": "U", "label": "U", "kind": "actor"},
            {"id": "Store", "label": "Store", "kind": "participant"},
            {"id": "Cache", "label": "Cache", "kind": "participant"},
            {"id": "Queue", "label": "Queue", "kind": "participant"},
            {"id": "Long name here", "label": "Long name here", "kind": "participant"},
            {"id": "Ops", "label": "On call", "kind": "actor"},
        ])
    );
    assert_eq!(d["type"], "sequence");
    assert_eq!(d["autonumber"], false);
    assert_eq!(d["boxes"], json!([]));
}

#[test]
fn every_arrow_has_its_line_and_head() {
    let d = parsed(
        "sequenceDiagram\n\
         A->B: one\n\
         A-->B: two\n\
         A->>B: three\n\
         A-->>B: four\n\
         A-xB: five\n\
         A--xB: six\n\
         A-)B: seven\n\
         A--)B: eight\n\
         A<<->>B: nine\n\
         A<<-->>B: ten\n",
    );
    assert_eq!(
        d["items"],
        json!([
            message("A", "B", "one", "solid", "none"),
            message("A", "B", "two", "dotted", "none"),
            message("A", "B", "three", "solid", "arrow"),
            message("A", "B", "four", "dotted", "arrow"),
            message("A", "B", "five", "solid", "cross"),
            message("A", "B", "six", "dotted", "cross"),
            message("A", "B", "seven", "solid", "open"),
            message("A", "B", "eight", "dotted", "open"),
            message("A", "B", "nine", "solid", "both"),
            message("A", "B", "ten", "dotted", "both"),
        ])
    );
}

#[test]
fn plus_and_minus_activate_and_deactivate() {
    let d = parsed(
        "sequenceDiagram\n\
         A->>+B: ask\n\
         B-->>-A: answer\n\
         activate A\n\
         A->>A: think\n\
         deactivate A\n",
    );
    let items = d["items"].as_array().unwrap();
    assert_eq!(items[0]["message"]["activate"], true);
    assert_eq!(items[0]["message"]["deactivate"], false);
    assert_eq!(items[1]["message"]["activate"], false);
    assert_eq!(items[1]["message"]["deactivate"], true);
    assert_eq!(items[2], json!({"activate": "A"}));
    assert_eq!(items[3], message("A", "A", "think", "solid", "arrow"));
    assert_eq!(items[4], json!({"deactivate": "A"}));
}

#[test]
fn names_may_hold_spaces_and_hyphens() {
    let d = parsed(
        "sequenceDiagram\n\
         Front end ->> back-end : call\n\
         back-end -->> Front end: done\n",
    );
    assert_eq!(
        d["items"],
        json!([
            message("Front end", "back-end", "call", "solid", "arrow"),
            message("back-end", "Front end", "done", "dotted", "arrow"),
        ])
    );
    assert_eq!(d["participants"].as_array().unwrap().len(), 2);
}

#[test]
fn text_is_trimmed_with_breaks_and_entities() {
    let d = parsed(
        "sequenceDiagram\n\
         A->>B:   two<br>lines<BR/>and<br />more  \n\
         A->>B: a #35; and #quot;q#quot; and #9829;\n\
         A->>B: colons: stay, commas too\n\
         A->>B:\n\
         Note over A: wrap:kept as text after the setting\n\
         Note right of B: a<br/>b\n",
    );
    let items = d["items"].as_array().unwrap();
    assert_eq!(items[0]["message"]["text"], "two\nlines\nand\nmore");
    assert_eq!(items[1]["message"]["text"], "a # and \"q\" and \u{2665}");
    assert_eq!(items[2]["message"]["text"], "colons: stay, commas too");
    assert_eq!(items[3]["message"]["text"], "");
    assert_eq!(items[4]["note"]["text"], "kept as text after the setting");
    assert_eq!(items[5]["note"]["text"], "a\nb");
}

#[test]
fn notes_have_a_placement_and_one_or_two_participants() {
    let d = parsed(
        "sequenceDiagram\n\
         Note left of A: l\n\
         note right of B: r\n\
         NOTE OVER A: o\n\
         Note over A,B: both\n\
         Note over B , A: back\n",
    );
    assert_eq!(
        d["items"],
        json!([
            {"note": {"placement": "left", "participants": ["A"], "text": "l"}},
            {"note": {"placement": "right", "participants": ["B"], "text": "r"}},
            {"note": {"placement": "over", "participants": ["A"], "text": "o"}},
            {"note": {"placement": "over", "participants": ["A", "B"], "text": "both"}},
            {"note": {"placement": "over", "participants": ["B", "A"], "text": "back"}},
        ])
    );
}

#[test]
fn blocks_have_sections_and_nest() {
    let d = parsed(
        "sequenceDiagram\n\
         loop every minute\n\
           A->>B: ping\n\
           alt up\n\
             B-->>A: pong\n\
           else down\n\
             B--xA: nothing\n\
           else\n\
             opt\n\
               A->>A: wait\n\
             end\n\
           end\n\
         end\n\
         par first\n\
           A->>B: x\n\
         and second\n\
           A->>C: y\n\
         end\n\
         critical connect\n\
           A->>B: dial\n\
         option timeout\n\
           A->>A: log\n\
         option refused\n\
         end\n\
         break when lost\n\
           A->>B: bye\n\
         end\n\
         rect rgb(200, 220, 255)\n\
           A->>B: tinted\n\
         end\n",
    );
    let items = d["items"].as_array().unwrap();
    assert_eq!(items.len(), 5);
    let outer = &items[0]["block"];
    assert_eq!(outer["kind"], "loop");
    assert_eq!(outer["sections"][0]["label"], "every minute");
    let alt = &outer["sections"][0]["items"][1]["block"];
    assert_eq!(alt["kind"], "alt");
    let labels: Vec<&str> = alt["sections"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["label"].as_str().unwrap())
        .collect();
    assert_eq!(labels, ["up", "down", ""]);
    let opt = &alt["sections"][2]["items"][0]["block"];
    assert_eq!(
        opt,
        &json!({"kind": "opt", "sections": [{"label": "", "items": [
        message("A", "A", "wait", "solid", "arrow")]}]})
    );
    assert_eq!(items[1]["block"]["kind"], "par");
    assert_eq!(items[1]["block"]["sections"].as_array().unwrap().len(), 2);
    assert_eq!(items[1]["block"]["sections"][1]["label"], "second");
    assert_eq!(items[2]["block"]["kind"], "critical");
    assert_eq!(items[2]["block"]["sections"].as_array().unwrap().len(), 3);
    assert_eq!(
        items[2]["block"]["sections"][2],
        json!({"label": "refused", "items": []})
    );
    assert_eq!(items[3]["block"]["kind"], "break");
    assert_eq!(items[4]["block"]["kind"], "rect");
    assert_eq!(
        items[4]["block"]["sections"][0]["label"],
        "rgb(200, 220, 255)"
    );
}

#[test]
fn boxes_take_a_colour_and_a_label() {
    let d = parsed(
        "sequenceDiagram\n\
         box Aqua Front of house\n\
           participant A\n\
           actor B\n\
         end\n\
         box Back office\n\
           participant C\n\
         end\n\
         box rgb(10, 20, 30) Tinted\n\
           participant D\n\
         end\n\
         box rgba(1,2,3,0.5)\n\
           participant E\n\
         end\n\
         box transparent Clear\n\
           participant F\n\
         end\n\
         box\n\
           participant G\n\
         end\n\
         box Greenish things\n\
         end\n\
         A->>G: hi\n",
    );
    assert_eq!(
        d["boxes"],
        json!([
            {"label": "Front of house", "color": "Aqua", "participants": ["A", "B"]},
            {"label": "Back office", "color": null, "participants": ["C"]},
            {"label": "Tinted", "color": "rgb(10, 20, 30)", "participants": ["D"]},
            {"label": null, "color": "rgba(1,2,3,0.5)", "participants": ["E"]},
            {"label": "Clear", "color": "transparent", "participants": ["F"]},
            {"label": null, "color": null, "participants": ["G"]},
            {"label": "Greenish things", "color": null, "participants": []},
        ])
    );
}

#[test]
fn autonumber_is_on_off_or_numbered() {
    let on = |s: &str| parsed(&format!("sequenceDiagram\n{s}\nA->>B: x\n"))["autonumber"] == true;
    assert!(on("autonumber"));
    assert!(on("autonumber 10"));
    assert!(on("autonumber 10 5"));
    assert!(on("AutoNumber"));
    assert!(!on("autonumber off"));
    assert!(!on("autonumber\nautonumber off"));
    assert!(!on("%% autonumber"));
    assert_eq!(
        refused("sequenceDiagram\nautonumber now\n"),
        (ErrorKind::Parse, 2)
    );
}

#[test]
fn comments_separators_titles_and_directives_are_read_and_ignored() {
    let d = parsed(
        "---\ntitle: Front matter\n---\n\
         %%{init: {'theme': 'forest'}}%%\n\
         sequenceDiagram; A->>B: first; B->>A: second\n\
         %% a whole-line comment\n\
         title: Legacy title\n\
         title Plain title\n\
         accTitle: Accessible title\n\
         accDescr: One line\n\
         accDescr {\n\
           A->>B: not a message\n\
         }\n\
         A->>B: third # a trailing comment; C->>D: not read\n\
         A->>B: fourth;;  ; %% and a comment; C->>D: not read\n\
         # a hash comment\n\
         loop again # why\n\
         end\n",
    );
    let items = d["items"].as_array().unwrap();
    let texts: Vec<&str> = items[..4]
        .iter()
        .map(|i| i["message"]["text"].as_str().unwrap())
        .collect();
    assert_eq!(texts, ["first", "second", "third", "fourth"]);
    assert_eq!(items[4]["block"]["sections"][0]["label"], "again");
    assert_eq!(items.len(), 5);
    assert_eq!(d["participants"].as_array().unwrap().len(), 2);
}

#[test]
fn syntax_not_handled_yet_is_unsupported_with_its_line() {
    for (statement, line) in [
        ("create participant C", 3),
        ("create actor C", 3),
        ("destroy B", 3),
        ("link A: Dashboard @ https://example.org", 3),
        ("links A: {\"Dashboard\": \"https://example.org\"}", 3),
        ("properties A: {\"class\": \"internal\"}", 3),
        ("participant C@{ \"type\": \"database\" }", 3),
    ] {
        let source = format!("sequenceDiagram\nA->>B: hi\n{statement}\nB->>A: bye\n");
        assert_eq!(
            refused(&source),
            (ErrorKind::Unsupported, line),
            "{statement}"
        );
    }
}

#[test]
fn invalid_sources_are_parse_errors_naming_the_first_wrong_line() {
    for (source, line) in [
        // An unclosed block: the line that opens it.
        ("sequenceDiagram\nA->>B: x\nloop forever\nA->>B: y\n", 3),
        ("sequenceDiagram\nalt a\nloop b\nA->>B: y\nend\n", 2),
        ("sequenceDiagram\nbox Team\nparticipant A\n", 2),
        // `end` without a block.
        ("sequenceDiagram\nA->>B: x\nend\n", 3),
        ("sequenceDiagram\nloop a\nend\nend\n", 4),
        // Unknown arrows.
        ("sequenceDiagram\nA->>B: x\nA=>B: y\n", 3),
        ("sequenceDiagram\nA ~> B: y\n", 2),
        ("sequenceDiagram\nA->>>B: y\n", 2),
        ("sequenceDiagram\nA<->B: y\n", 2),
        // A message without its colon, sender or receiver.
        ("sequenceDiagram\nA->>B\n", 2),
        ("sequenceDiagram\n->>B: x\n", 2),
        ("sequenceDiagram\nA->>: x\n", 2),
        ("sequenceDiagram\njust words\n", 2),
        // Sections outside their block.
        ("sequenceDiagram\nelse x\n", 2),
        ("sequenceDiagram\nloop a\nelse b\nend\n", 3),
        ("sequenceDiagram\nalt a\nand b\nend\n", 3),
        ("sequenceDiagram\npar a\noption b\nend\n", 3),
        // Notes.
        ("sequenceDiagram\nNote over A,B,C: x\n", 2),
        ("sequenceDiagram\nNote left of A,B: x\n", 2),
        ("sequenceDiagram\nNote beside A: x\n", 2),
        ("sequenceDiagram\nNote over A\n", 2),
        ("sequenceDiagram\nNote over : x\n", 2),
        // Declarations.
        ("sequenceDiagram\nparticipant\n", 2),
        ("sequenceDiagram\nparticipant A: x\n", 2),
        ("sequenceDiagram\nactivate\n", 2),
        // Deactivating what is not active.
        ("sequenceDiagram\nA->>B: x\ndeactivate B\n", 3),
        ("sequenceDiagram\nA->>+B: x\nB-->>-A: y\nB-->>-A: z\n", 4),
        // Inside a box only participants are declared.
        ("sequenceDiagram\nbox Team\nA->>B: x\nend\n", 3),
        ("sequenceDiagram\nbox Team\nbox Inner\nend\nend\n", 3),
        (
            "sequenceDiagram\nbox One\nparticipant A\nend\nbox Two\nparticipant A\nend\n",
            6,
        ),
        ("sequenceDiagram\nloop x\nend now\n", 3),
        ("sequenceDiagram\naccDescr {\nnever closed\n", 2),
    ] {
        assert_eq!(refused(source), (ErrorKind::Parse, line), "{source}");
    }
}

#[test]
fn line_numbers_count_in_the_source_as_given() {
    let source = "---\ntitle: T\n---\n\n%% c\nsequenceDiagram\n\n  A->>B: x\n\n  end\n";
    assert_eq!(refused(source), (ErrorKind::Parse, 10));
}

#[test]
fn deep_nesting_is_refused_not_overflowed() {
    let mut closed = String::from("sequenceDiagram\n");
    for _ in 0..500 {
        closed.push_str("loop x\n");
    }
    closed.push_str("A->>B: hi\n");
    for _ in 0..500 {
        closed.push_str("end\n");
    }
    let (kind, line) = refused(&closed);
    assert_eq!(kind, ErrorKind::Unsupported);
    assert_eq!(line, 66);
    // Sixty-four deep is drawn.
    let mut fine = String::from("sequenceDiagram\n");
    for _ in 0..64 {
        fine.push_str("opt x\n");
    }
    fine.push_str("A->>B: hi\n");
    for _ in 0..64 {
        fine.push_str("end\n");
    }
    parsed(&fine);
}

fn megabyte(unit: &str) -> String {
    let mut s = String::with_capacity(1 << 20);
    s.push_str("sequenceDiagram\n");
    while s.len() + unit.len() <= 1 << 20 {
        s.push_str(unit);
    }
    s
}

#[test]
fn a_megabyte_is_answered_in_time() {
    let long_line = format!("A->>B: {}\n", "word ".repeat(200_000));
    let sources = [
        megabyte("A->>B: hello there\n"),
        megabyte("loop again\n"),
        megabyte("loop again\nend\n"),
        megabyte("end\n"),
        megabyte("alt a\nelse b\n"),
        megabyte("box Aqua Team\n"),
        megabyte("Note over A,B: text<br>more #35; ;; # c\n"),
        megabyte("activate A\n"),
        megabyte("A->>+A: again\n"),
        megabyte("---->>>>----<<<<++++::::"),
        megabyte("A-"),
        megabyte("#a;#b;#c"),
        megabyte(";"),
        megabyte("<br"),
        megabyte(&long_line),
        (0..70_000).fold(String::from("sequenceDiagram\n"), |mut s, i| {
            s.push_str(&format!("participant p{i}\n"));
            s
        }),
    ];
    for source in &sources {
        let started = Instant::now();
        let result = structure(source);
        let took = started.elapsed();
        assert!(
            took < Duration::from_secs(5),
            "{took:?} for a source starting {:?}",
            &source[..60]
        );
        if let Err(e) = result {
            assert!(e.line >= 1, "an error names a line");
        }
    }
}

#[test]
fn odd_inputs_do_not_panic() {
    for source in [
        "sequenceDiagram",
        "sequenceDiagram;",
        "sequenceDiagram\n\n\n",
        "sequenceDiagram\n:\n",
        "sequenceDiagram\n-\n",
        "sequenceDiagram\n#\n",
        "sequenceDiagram\n#;\n",
        "sequenceDiagram\nA->>B:#\n",
        "sequenceDiagram\nA->>B: \u{1F600}<br\n",
        "sequenceDiagram\n\u{e9}->>\u{fc}: \u{f1}\n",
        "sequenceDiagram\nNote\n",
        "sequenceDiagram\nnote over\n",
        "sequenceDiagram\nbox\nend\n",
        "sequenceDiagram\nparticipant as as as\n",
        "sequenceDiagram\nparticipant A as\n",
        "sequenceDiagram\nrect\nend\n",
        "sequenceDiagram\nA->>B: #0; #99999999999; #xyz; #1114112;\n",
        "sequenceDiagram\r\nA->>B: crlf\r\n",
        "sequenceDiagram\n\tA->>B: tab\n",
    ] {
        let _ = structure(source);
    }
}
