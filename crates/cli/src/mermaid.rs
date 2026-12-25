//! `diagrove mermaid`: a Mermaid source to its structure or to a `.drawio` file
//! (docs/specs/06-mermaid.md, "Contract (M5)").

use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;

use diagrove_model::{Document, Element, ElementKind, Geometry, Page};
use diagrove_style::Style;
use diagrove_text::Fonts;

/// Exit status when the source is refused.
const REFUSED: u8 = 2;

#[derive(clap::Args)]
pub struct Args {
    /// A Mermaid source file (.mmd)
    input: PathBuf,
    /// Write the diagram as a .drawio file of one page
    #[arg(short, long)]
    output: Option<PathBuf>,
    /// Print the structure as JSON; for a refused source, the error as JSON
    #[arg(long)]
    structure: bool,
    /// With --output: write a page holding one live block (the source, with its
    /// diagram derived from it) instead of the generated shapes
    #[arg(long, requires = "output")]
    block: bool,
}

pub fn run(args: &Args) -> Result<ExitCode, String> {
    if args.output.is_none() && !args.structure {
        return Err("nothing to do: give --output, --structure or both".to_owned());
    }
    let source = fs::read_to_string(&args.input)
        .map_err(|e| format!("cannot read {}: {e}", args.input.display()))?;
    let refused = |e: &diagrove_mermaid::Error| {
        if args.structure {
            println!("{}", json(&ErrorBody { error: e }));
        }
        eprintln!("{}: {e}", args.input.display());
        Ok(ExitCode::from(REFUSED))
    };
    let Some(output) = &args.output else {
        return match diagrove_mermaid::structure(&source) {
            Ok(d) => {
                println!("{}", json(&d));
                Ok(ExitCode::SUCCESS)
            }
            Err(e) => refused(&e),
        };
    };
    match diagrove_mermaid::render(&source, &Fonts::bundled()) {
        Ok(r) => {
            let page = if args.block {
                match block_page(&source) {
                    Ok(page) => page,
                    Err(e) => return refused(&e),
                }
            } else {
                r.page
            };
            let document = Document {
                pages: vec![page],
                ..Document::default()
            };
            fs::write(output, diagrove_compat_drawio::export(&document))
                .map_err(|e| format!("cannot write {}: {e}", output.display()))?;
            if args.structure {
                println!("{}", json(&r.structure));
            }
            Ok(ExitCode::SUCCESS)
        }
        Err(e) => refused(&e),
    }
}

/// A page with a root, one layer and one live block at 0,0 with its natural size,
/// the editor's style and the ID `block` (06, "File form").
fn block_page(source: &str) -> Result<Page, diagrove_mermaid::Error> {
    let natural = diagrove_mermaid::live::check(source)?;
    let element = |id: &str, parent: Option<&str>, kind: ElementKind| Element {
        id: id.to_owned(),
        parent: parent.map(str::to_owned),
        kind,
        label: String::new(),
        style: Style::default(),
        geometry: None,
        source: None,
        target: None,
        visible: true,
        connectable: true,
        collapsed: false,
        metadata: Vec::new(),
        passthrough: Vec::new(),
    };
    let mut page = Page::new("mermaid".to_owned(), "Page-1".to_owned());
    page.root = Some("0".to_owned());
    page.push(element("0", None, ElementKind::Structural));
    page.push(element("1", Some("0"), ElementKind::Structural));
    page.push(Element {
        label: source.to_owned(),
        style: Style::parse("fillColor=none;strokeColor=none;"),
        geometry: Some(Geometry {
            width: natural.width,
            height: natural.height,
            ..Geometry::default()
        }),
        metadata: vec![(
            diagrove_mermaid::ROLE.to_owned(),
            diagrove_mermaid::live::BLOCK.to_owned(),
        )],
        ..element("block", Some("1"), ElementKind::Shape)
    });
    Ok(page)
}

#[derive(serde::Serialize)]
struct ErrorBody<'a> {
    error: &'a diagrove_mermaid::Error,
}

fn json<T: serde::Serialize>(v: &T) -> String {
    serde_json::to_string_pretty(v).expect("the structure serialises")
}
