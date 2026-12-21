//! The catalogue of built-in shapes for the shape panel (docs/specs/10-ui.md,
//! "Shape library"; tracker M2-6, data half).
//!
//! An [`Entry`] is one thing a person can drop on the canvas: a name, a category,
//! search keywords, and the style, label and size the new element starts with.
//! The entries are the ones of the General and UML sidebar palettes of the
//! draw.io editor that Diagrove can draw; the data is in [`catalogue`]. There is
//! no UI here.
//!
//! ```
//! use diagrove_geom::Point;
//!
//! let hits = diagrove_library::search("decision");
//! assert_eq!(hits[0].name, "Diamond");
//! let init = hits[0].init_at(Point::new(40.0, 40.0));
//! assert_eq!(init.style, "rhombus;whiteSpace=wrap;html=1;shapeInside=1;");
//! ```

mod catalogue;

use diagrove_geom::{Point, Rect};
use diagrove_model::{ElementKind, Geometry};
use diagrove_replica::ElementInit;

/// The palette an entry belongs to. All five palettes the catalogue is drawn
/// from are named, although Basic, Arrows and Flowchart have no entry yet:
/// their shapes are stencils or shapes Diagrove does not draw.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Category {
    General,
    Basic,
    Arrows,
    Flowchart,
    Uml,
}

impl Category {
    /// In the order of the sidebar.
    pub const ALL: [Category; 5] = [
        Category::General,
        Category::Basic,
        Category::Arrows,
        Category::Flowchart,
        Category::Uml,
    ];

    /// The title shown for the category.
    pub fn title(self) -> &'static str {
        match self {
            Category::General => "General",
            Category::Basic => "Basic",
            Category::Arrows => "Arrows",
            Category::Flowchart => "Flowchart",
            Category::Uml => "UML",
        }
    }

    /// The entries of this category, in palette order.
    pub fn entries(self) -> impl Iterator<Item = &'static Entry> {
        catalogue().iter().filter(move |e| e.category == self)
    }
}

/// What kind of element an entry makes and, for an edge, where it runs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Template {
    Shape,
    Edge {
        /// The free end points, relative to the point the entry is dropped at.
        source: (f64, f64),
        target: (f64, f64),
        /// Position of the edge's own label (`x` along the edge from -1 to 1,
        /// `y` across it in pixels), as draw.io stores it in the geometry.
        label_at: (f64, f64),
        /// Whether the geometry carries the entry's width and height, as the
        /// edges made by the palette's edge template do.
        sized: bool,
    },
}

/// One entry of the shape panel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Entry {
    /// A stable key, unique in the catalogue: `<category>.<name>`.
    pub id: &'static str,
    /// The name shown; not unique (the UML palette has two entries called Object).
    pub name: &'static str,
    pub category: Category,
    /// Search keywords, separated by spaces. The name is searched as well.
    pub keywords: &'static str,
    /// The style string of the new element.
    pub style: &'static str,
    /// The label of the new element: plain text, or HTML when the style has `html=1`.
    pub label: &'static str,
    /// The default size. For an edge, the box its end points span.
    pub width: f64,
    pub height: f64,
    pub template: Template,
}

impl Entry {
    pub fn kind(&self) -> ElementKind {
        match self.template {
            Template::Shape => ElementKind::Shape,
            Template::Edge { .. } => ElementKind::Edge,
        }
    }

    /// The new element with its top-left corner at `at` (for an edge: its end
    /// points moved by `at`), ready for `Op::CreateElement`.
    pub fn init_at(&self, at: Point) -> ElementInit {
        match self.template {
            Template::Shape => ElementInit::shape(
                self.style,
                self.label,
                Rect::new(at.x, at.y, self.width, self.height),
            ),
            Template::Edge {
                source,
                target,
                label_at,
                sized,
            } => {
                let mut init = ElementInit::edge(self.style, None, None);
                init.label = self.label.to_owned();
                let (width, height) = if sized {
                    (self.width, self.height)
                } else {
                    (0.0, 0.0)
                };
                init.geometry = Some(Geometry {
                    x: label_at.0,
                    y: label_at.1,
                    width,
                    height,
                    relative: true,
                    source_point: Some(Point::new(at.x + source.0, at.y + source.1)),
                    target_point: Some(Point::new(at.x + target.0, at.y + target.1)),
                    ..Geometry::default()
                });
                init
            }
        }
    }

    /// The new element centred on `at`, which is where a click on the entry
    /// (rather than a drag) puts it.
    pub fn init_centred(&self, at: Point) -> ElementInit {
        self.init_at(Point::new(
            at.x - self.width / 2.0,
            at.y - self.height / 2.0,
        ))
    }
}

/// Every entry, grouped by category in sidebar order.
pub fn catalogue() -> &'static [Entry] {
    catalogue::ENTRIES
}

/// The entry with this [`Entry::id`].
pub fn entry(id: &str) -> Option<&'static Entry> {
    catalogue().iter().find(|e| e.id == id)
}

/// How well one query term matches one word.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Match {
    Substring = 1,
    Prefix = 2,
    Whole = 3,
}

fn match_word(term: &str, word: &str) -> Option<Match> {
    if word == term {
        Some(Match::Whole)
    } else if word.starts_with(term) {
        Some(Match::Prefix)
    } else if word.contains(term) {
        Some(Match::Substring)
    } else {
        None
    }
}

fn words(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
}

/// The score of `entry` for the query terms, or `None` when a term matches
/// nothing. A match in the name counts double a match in the keywords.
fn score(entry: &Entry, terms: &[String]) -> Option<u32> {
    let name: Vec<String> = words(entry.name).collect();
    let keywords: Vec<String> = words(entry.keywords).collect();
    let mut total = 0;
    for term in terms {
        let best = |list: &[String]| list.iter().filter_map(|w| match_word(term, w)).max();
        let in_name = best(&name).map_or(0, |m| 2 * m as u32);
        let in_keywords = best(&keywords).map_or(0, |m| m as u32);
        let s = in_name.max(in_keywords);
        if s == 0 {
            return None;
        }
        total += s;
    }
    // A name that is exactly the query comes before longer names holding it.
    if name == terms {
        total += 1;
    }
    Some(total)
}

/// Searches `entries`. The query is split into words; an entry matches when
/// every word is found in a word of its name or keywords, as the whole word, a
/// prefix of it or anywhere inside it, ignoring case. Results are ranked: whole
/// words before prefixes before substrings, the name before the keywords, then
/// shorter names first, then catalogue order. An empty query matches nothing.
pub fn search_in<'a>(entries: &'a [Entry], query: &str) -> Vec<&'a Entry> {
    let terms: Vec<String> = words(query).collect();
    if terms.is_empty() {
        return Vec::new();
    }
    let mut hits: Vec<(u32, usize, usize, &Entry)> = entries
        .iter()
        .enumerate()
        .filter_map(|(i, e)| score(e, &terms).map(|s| (s, words(e.name).count(), i, e)))
        .collect();
    hits.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
    hits.into_iter().map(|(_, _, _, e)| e).collect()
}

/// [`search_in`] over the whole catalogue.
pub fn search(query: &str) -> Vec<&'static Entry> {
    search_in(catalogue(), query)
}
