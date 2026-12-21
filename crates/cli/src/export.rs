//! `diagrove export`: SVG and PNG export with draw.io's options
//! (docs/specs/05-rendering-and-text.md, "Image export").

use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;

use diagrove_export::{Embed, Frame, Options, PngChunk};
use diagrove_text::Fonts;

#[derive(clap::Args)]
pub struct Args {
    /// A .drawio file, or a PNG or SVG that holds a diagram
    input: PathBuf,
    /// Output file; .png or .svg
    #[arg(short, long)]
    output: PathBuf,
    /// Page to export, starting at 1 (draw.io: --page-index). When given, an
    /// embedded copy holds this page only, as draw.io's command line does
    #[arg(short = 'p', long, visible_alias = "page-index")]
    page: Option<usize>,
    /// SVG: every page in one image, the first (or --page) shown, the others as
    /// SVG views. Both formats: the embedded copy holds every page
    #[arg(short = 'a', long, visible_alias = "all-pages")]
    all: bool,
    /// Zoom: 1 is 100%
    #[arg(short = 's', long, default_value_t = 1.0)]
    scale: f64,
    /// Border width around the drawing
    #[arg(short = 'b', long, default_value_t = 0.0)]
    border: f64,
    /// Transparent background instead of the page background
    #[arg(short = 't', long)]
    transparent: bool,
    /// Include a copy of the diagram (editable PNG or SVG) (draw.io: --embed-diagram)
    #[arg(short = 'e', long, visible_alias = "embed-diagram")]
    embed: bool,
    /// Export only these cells (and everything below them), cropped to them
    #[arg(long, value_delimiter = ',')]
    ids: Option<Vec<String>>,
    /// With --ids: keep the size of the whole diagram instead of cropping
    #[arg(long)]
    no_crop: bool,
    /// Shadow under the drawing (default: the page's own setting)
    #[arg(long)]
    shadow: bool,
    /// Draw the page grid
    #[arg(long)]
    grid: bool,
    /// PNG: dots per inch to record in the file
    #[arg(long)]
    dpi: Option<f64>,
    /// PNG: store the copy compressed (zTXt) instead of as text (tEXt)
    #[arg(long)]
    compressed: bool,
    /// Size the picture as draw.io's command line does (cli) or as its export
    /// dialogs do (dialog)
    #[arg(long, value_enum, default_value_t = FrameArg::Cli)]
    frame: FrameArg,
}

#[derive(Clone, Copy, clap::ValueEnum)]
enum FrameArg {
    Cli,
    Dialog,
}

pub fn run(args: Args) -> Result<ExitCode, String> {
    let import = crate::load(&args.input)?;
    let document = &import.document;
    let number = args.page.unwrap_or(1);
    crate::page(document, number)?;
    let ext = args
        .output
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if ext != "png" && ext != "svg" {
        return Err(format!(
            "output must end in .png or .svg, got {}",
            args.output.display()
        ));
    }
    let options = Options {
        scale: args.scale,
        border: args.border,
        transparent: args.transparent,
        shadow: args.shadow.then_some(true),
        grid: args.grid,
        embed: args.embed.then(|| Embed {
            all_pages: args.all || args.page.is_none(),
            chunk: if args.compressed {
                PngChunk::Compressed
            } else {
                PngChunk::Text
            },
            ..Embed::default()
        }),
        selection: args.ids.clone(),
        crop: !args.no_crop,
        all_pages: args.all && ext == "svg",
        dpi: args.dpi,
        frame: match args.frame {
            FrameArg::Cli => Frame::Cli,
            FrameArg::Dialog => Frame::Dialog,
        },
    };
    let fonts = Fonts::bundled();
    let index = number - 1;
    let bytes = if ext == "png" {
        diagrove_export::png(document, index, &fonts, &options)
    } else {
        diagrove_export::svg(document, index, &fonts, &options).map(String::into_bytes)
    }
    .map_err(|e| e.to_string())?;
    fs::write(&args.output, bytes)
        .map_err(|e| format!("cannot write {}: {e}", args.output.display()))?;
    let notes = diagrove_scene::build(&document.pages[index], &fonts)
        .notes
        .len();
    if notes > 0 {
        eprintln!(
            "{notes} feature(s) were not rendered faithfully; run `diagrove info` for details"
        );
    }
    Ok(ExitCode::SUCCESS)
}
