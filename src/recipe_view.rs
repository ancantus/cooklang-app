//! Display-ready values derived from a parsed Cooklang recipe.
//!
//! Everything here is a pure interpretation of a `cooklang::Recipe` (or a
//! `RecipeFile` holding one): metadata summary, the ingredients shown in
//! the ingredients list, the plain-text form of a step item, and the
//! rendering of text-block notes (which `cooklang-rs` returns as raw
//! strings without tokenising their components) with collapsed links.
//! Keeping this in the library — instead of in the Dioxus UI — makes the
//! Cooklang surface unit-testable on the host and leaves the UI to
//! rendering only.

use cooklang::{
    Content, Converter, CooklangParser, Extensions, Item, Quantity, Recipe,
    metadata::{CooklangValueExt, StdKey},
};

use crate::repository::RecipeFile;

/// Metadata shown on the recipe list and detail views.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct RecipeSummary {
    pub tags: Option<Vec<String>>,
    pub description: Option<String>,
    pub servings: Option<String>,
    pub prep_time: Option<u32>,
    pub cook_time: Option<u32>,
    pub total_time: Option<u32>,
}

impl RecipeSummary {
    pub fn from_recipe(recipe: &Recipe) -> Self {
        let converter = Converter::default();
        Self {
            tags: recipe.metadata.tags().map(|tags| {
                tags.into_iter()
                    .map(|tag| tag.into_owned())
                    .collect::<Vec<_>>()
            }),
            description: recipe.metadata.description().map(str::to_owned),
            servings: recipe.metadata.servings().map(|value| value.to_string()),
            prep_time: recipe
                .metadata
                .get(StdKey::PrepTime)
                .and_then(|value| value.as_minutes(&converter)),
            cook_time: recipe
                .metadata
                .get(StdKey::CookTime)
                .and_then(|value| value.as_minutes(&converter)),
            total_time: recipe.metadata.time(&converter).map(|value| value.total()),
        }
    }
}

/// Summary of a recipe file, empty when the file failed to parse.
pub fn recipe_summary(recipe: &RecipeFile) -> RecipeSummary {
    recipe
        .recipe
        .as_ref()
        .map(RecipeSummary::from_recipe)
        .unwrap_or_default()
}

/// One row of the ingredients list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListedIngredient {
    pub amount: String,
    pub name: String,
    pub note: Option<String>,
    pub optional: bool,
}

/// Ingredients shown in the ingredients list, in authored order.
pub fn listed_ingredients(recipe: &Recipe) -> Vec<ListedIngredient> {
    recipe
        .ingredients
        .iter()
        .filter(|ingredient| ingredient.modifiers().should_be_listed())
        .map(|ingredient| ListedIngredient {
            amount: ingredient
                .quantity
                .as_ref()
                .map(ToString::to_string)
                .unwrap_or_default(),
            name: ingredient.display_name().into_owned(),
            note: ingredient.note.clone(),
            optional: ingredient.modifiers().is_optional(),
        })
        .collect()
}

/// Plain-text fragment for a step item. Timers resolve to empty text here:
/// the UI renders them as interactive elements instead.
pub fn step_item_text(recipe: &Recipe, item: &Item) -> String {
    match item {
        Item::Text { value } => value.clone(),
        Item::Ingredient { index } => recipe
            .ingredients
            .get(*index)
            .map(|ingredient| ingredient.display_name().into_owned())
            .unwrap_or_default(),
        Item::Cookware { index } => recipe
            .cookware
            .get(*index)
            .map(|cookware| cookware.display_name().to_owned())
            .unwrap_or_default(),
        Item::InlineQuantity { index } => recipe
            .inline_quantities
            .get(*index)
            .map(ToString::to_string)
            .unwrap_or_default(),
        Item::Timer { .. } => String::new(),
    }
}

/// Render a text-block (`>`) note as readable prose.
///
/// `cooklang-rs` returns text blocks as raw strings: unlike steps, it does
/// not tokenise components inside them, so interpolating the string
/// verbatim leaks Cooklang markup (e.g. `@?sesame oil{1%tsp}`) into the UI.
/// Delegate parsing back to the cooklang library by re-parsing the note
/// text as a recipe (with the same extensions the app parses recipes
/// with) and rendering the resulting step items, so component syntax
/// (modifiers, quantities, notes) is handled by the one parser instead of
/// a subset reimplementation here.
///
/// The text is first forced into the shape of a single step — collapsed
/// to one line so it cannot split into several blocks or sections, with
/// leading text-block (`>`) and section (`=`) markers stripped so the
/// parser cannot take those paths either — and the one parsed step is
/// then extracted directly. Note text is user input from recipe files, so
/// it must never panic the render: a hard parser error (which yields no
/// output at all) renders [`NOTE_PARSE_ERROR`] in the note field instead.
/// Recoverable input still yields output and is rendered best-effort by
/// the parser, exactly as in a method step.
pub fn render_note_text(text: &str) -> String {
    let forced = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let forced = forced.trim_start_matches(['>', '=']).trim_start();
    let parser = CooklangParser::new(Extensions::RANGE_VALUES, Converter::default());
    let result = parser.parse(forced);
    let Some(recipe) = result.output() else {
        return NOTE_PARSE_ERROR.to_owned();
    };
    let Some(step) = recipe
        .sections
        .iter()
        .flat_map(|section| &section.content)
        .find_map(|content| {
            if let Content::Step(step) = content {
                Some(step)
            } else {
                None
            }
        })
    else {
        return NOTE_PARSE_ERROR.to_owned();
    };
    let rendered: String = step
        .items
        .iter()
        .map(|item| render_note_item(recipe, item))
        .collect();
    if rendered.is_empty() {
        NOTE_PARSE_ERROR.to_owned()
    } else {
        rendered
    }
}

/// Shown in a note whose text the parser hard-rejects (no output), in
/// place of panicking on user-authored recipe content.
pub const NOTE_PARSE_ERROR: &str = "⚠ This note could not be parsed.";

/// Plain-text form of one note step item, as "quantity name" with any
/// authored note in parentheses — the quantity is the point of a swap
/// suggestion in a note, unlike in a method step where it lives in the
/// ingredients list.
fn render_note_item(recipe: &Recipe, item: &Item) -> String {
    match item {
        Item::Text { value } => value.clone(),
        Item::Ingredient { index } => recipe
            .ingredients
            .get(*index)
            .map(|ingredient| {
                with_note(
                    quantity_name(ingredient.quantity.as_ref(), &ingredient.display_name()),
                    &ingredient.note,
                )
            })
            .unwrap_or_default(),
        Item::Cookware { index } => recipe
            .cookware
            .get(*index)
            .map(|cookware| {
                with_note(
                    quantity_name(cookware.quantity.as_ref(), cookware.display_name()),
                    &cookware.note,
                )
            })
            .unwrap_or_default(),
        Item::Timer { index } => recipe
            .timers
            .get(*index)
            .map(|timer| {
                quantity_name(timer.quantity.as_ref(), timer.name.as_deref().unwrap_or(""))
            })
            .unwrap_or_default(),
        Item::InlineQuantity { index } => recipe
            .inline_quantities
            .get(*index)
            .map(ToString::to_string)
            .unwrap_or_default(),
    }
}

fn quantity_name(quantity: Option<&Quantity>, name: &str) -> String {
    match quantity {
        Some(quantity) if name.is_empty() => quantity.to_string(),
        Some(quantity) => format!("{quantity} {name}"),
        None => name.to_owned(),
    }
}

fn with_note(mut rendered: String, note: &Option<String>) -> String {
    if let Some(note) = note
        .as_deref()
        .map(str::trim)
        .filter(|note| !note.is_empty())
    {
        rendered.push_str(&format!(" ({note})"));
    }
    rendered
}

/// One fragment of a rendered note: plain prose or a collapsed link.
#[derive(Debug, PartialEq)]
pub enum NoteSegment {
    Text(String),
    Link { href: String, label: String },
}

/// Split a rendered note into prose and clickable links.
///
/// URLs are collapsed to their base (just the host, e.g.
/// `nutrition.va.gov/…`) because the full run-on URL is unreadable in a
/// note; the segment's `href` keeps the complete URL.
/// Trailing sentence punctuation and the closing paren of a parenthesised
/// citation `(https://…)` stay in the surrounding prose, not the link.
pub fn note_segments(text: &str) -> Vec<NoteSegment> {
    let rendered = render_note_text(text);
    let mut segments = Vec::new();
    let mut rest = rendered.as_str();
    while let Some((start, scheme_len)) = ["https://", "http://"]
        .iter()
        .filter_map(|scheme| rest.find(scheme).map(|pos| (pos, scheme.len())))
        .min()
    {
        let after_scheme = start + scheme_len;
        let mut end = rest[start..]
            .find(|ch: char| ch.is_whitespace() || matches!(ch, '"' | '\'' | '<' | '>'))
            .map(|offset| start + offset)
            .unwrap_or(rest.len());
        while end > after_scheme {
            let candidate = &rest[start..end];
            let Some(last) = candidate.chars().last() else {
                break;
            };
            let unmatched_paren =
                last == ')' && candidate.matches(')').count() > candidate.matches('(').count();
            if matches!(last, '.' | ',' | ';' | ':' | '!' | '?') || unmatched_paren {
                end -= last.len_utf8();
            } else {
                break;
            }
        }
        if end <= after_scheme {
            // A bare scheme is not a link; keep it as prose and move on.
            segments.push(NoteSegment::Text(rest[..after_scheme].to_owned()));
            rest = &rest[after_scheme..];
            continue;
        }
        if start > 0 {
            segments.push(NoteSegment::Text(rest[..start].to_owned()));
        }
        let href = rest[start..end].to_owned();
        segments.push(NoteSegment::Link {
            label: collapsed_url_label(&href),
            href,
        });
        rest = &rest[end..];
    }
    if !rest.is_empty() {
        segments.push(NoteSegment::Text(rest.to_owned()));
    }
    segments
}

/// Display text for a note link: just the base URL — the host (without a
/// leading `www.`) followed by `/…` when the URL has a path.
fn collapsed_url_label(url: &str) -> String {
    let after_scheme = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .unwrap_or(url);
    let host = after_scheme.split('/').next().unwrap_or(after_scheme);
    if host.is_empty() {
        return after_scheme.to_owned();
    }
    let host = host.strip_prefix("www.").unwrap_or(host);
    if after_scheme.contains('/') {
        format!("{host}/…")
    } else {
        host.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    /// Parse a snippet the same way recipe files are parsed.
    fn parse(source: &str) -> Recipe {
        CooklangParser::new(Extensions::RANGE_VALUES, Converter::default())
            .parse(source)
            .into_result()
            .expect("snippet parses")
            .0
    }

    #[test]
    fn summary_reads_metadata_from_a_snippet() {
        let recipe = parse(
            ">> description: Tasty\n\
             >> servings: 4\n\
             >> prep time: 10\n\
             >> cook time: 20\n\
             >> tags: quick, vegan\n\
             \n\
             @salt{1%tsp}\n",
        );
        assert_eq!(
            RecipeSummary::from_recipe(&recipe),
            RecipeSummary {
                tags: Some(vec!["quick".to_owned(), "vegan".to_owned()]),
                description: Some("Tasty".to_owned()),
                servings: Some("4".to_owned()),
                prep_time: Some(10),
                cook_time: Some(20),
                total_time: Some(30),
            }
        );
    }

    #[test]
    fn summary_of_an_unparsable_file_is_empty() {
        let file = RecipeFile {
            path: PathBuf::from("broken.cook"),
            title: "Broken".to_owned(),
            source: "@{".to_owned(),
            recipe: Err("parse failed".to_owned()),
        };
        assert_eq!(recipe_summary(&file), RecipeSummary::default());
    }

    #[test]
    fn listed_ingredients_keep_amount_name_note_and_optional() {
        let recipe = parse(
            "Season with @salt{1%tsp}(fine sea salt), \
             @?sesame oil{1%tsp} and @spring onions{2}.\n",
        );
        assert_eq!(
            listed_ingredients(&recipe),
            vec![
                ListedIngredient {
                    amount: "1 tsp".to_owned(),
                    name: "salt".to_owned(),
                    note: Some("fine sea salt".to_owned()),
                    optional: false,
                },
                ListedIngredient {
                    amount: "1 tsp".to_owned(),
                    name: "sesame oil".to_owned(),
                    note: None,
                    optional: true,
                },
                ListedIngredient {
                    amount: "2".to_owned(),
                    name: "spring onions".to_owned(),
                    note: None,
                    optional: false,
                },
            ]
        );
    }

    #[test]
    fn step_items_resolve_to_their_display_text() {
        let recipe = parse("Add @salt{1%tsp} in #frying pan{} for ~simmer{10%minutes}.");
        let step = recipe
            .sections
            .iter()
            .flat_map(|section| &section.content)
            .find_map(|content| {
                if let cooklang::Content::Step(step) = content {
                    Some(step)
                } else {
                    None
                }
            })
            .expect("one step");
        let fragments: Vec<_> = step
            .items
            .iter()
            .map(|item| step_item_text(&recipe, item))
            .collect();
        // Timers are rendered as UI controls, so their text fragment is empty.
        assert_eq!(
            fragments,
            vec!["Add ", "salt", " in ", "frying pan", " for ", "", "."]
        );
    }

    fn text(segment: &str) -> NoteSegment {
        NoteSegment::Text(segment.to_owned())
    }

    fn link(label: &str, href: &str) -> NoteSegment {
        NoteSegment::Link {
            href: href.to_owned(),
            label: label.to_owned(),
        }
    }

    #[test]
    fn swaps_note_components_render_as_quantity_name() {
        assert_eq!(
            render_note_text(
                "Swaps to consider: Add @?pineapple juice{2%tbsp} in place of the water, \
                 @?sesame oil{1%tsp} at the end, @?chilli flakes{1/2%tsp} for heat, or \
                 @?spring onions{2}(sliced) as a garnish."
            ),
            "Swaps to consider: Add 2 tbsp pineapple juice in place of the water, \
             1 tsp sesame oil at the end, 1/2 tsp chilli flakes for heat, or \
             2 spring onions (sliced) as a garnish."
        );
    }

    #[test]
    fn cookware_timer_and_single_word_components_render() {
        assert_eq!(
            render_note_text("Cook #frying pan{} then @salt for ~simmer{10%minutes}."),
            "Cook frying pan then salt for 10 minutes simmer."
        );
        assert_eq!(
            render_note_text("Range @rice{1-2%cup} done"),
            "Range 1-2 cup rice done"
        );
    }

    #[test]
    fn textual_input_is_forced_into_a_single_step() {
        let expected = "Add 1 tsp sesame oil at the end for aroma.";
        assert_eq!(
            render_note_text("> Add @?sesame oil{1%tsp} at the end for aroma."),
            expected
        );
        assert_eq!(
            render_note_text("= Add @?sesame oil{1%tsp} at the end for aroma."),
            expected
        );
        assert_eq!(
            render_note_text("Add @?sesame oil{1%tsp}\nat the end\n\nfor aroma."),
            expected
        );
    }

    #[test]
    fn hard_parser_errors_render_error_text_instead_of_panicking() {
        // Snippets the parser hard-rejects (no output at all): empty-name
        // components, a division by zero quantity, and degenerate input.
        for snippet in [
            "Use @{qty} as a placeholder",
            "@{2}",
            "@?{2}",
            "#{} pan",
            "~{}",
            "@salt{1/0%g} now",
            "@selbst{1} and @{2}",
            "=",
            "-- just a comment",
        ] {
            assert_eq!(render_note_text(snippet), NOTE_PARSE_ERROR, "{snippet}");
        }
    }

    #[test]
    fn recoverable_input_renders_best_effort_through_the_parser() {
        assert_eq!(
            render_note_text("Salt @salt{1%tsp} and @broken{"),
            "Salt 1 tsp salt and broken{"
        );
    }

    #[test]
    fn plain_text_is_unchanged() {
        assert_eq!(
            render_note_text("No markup here at all."),
            "No markup here at all."
        );
    }

    #[test]
    fn citation_urls_collapse_to_host_with_full_href() {
        assert_eq!(
            note_segments(
                "Source blend: BBC Food's Sweet and Sour Chicken \
                 (https://bbc.com.im/food/recipes/sweet_and_sour_chicken) using vinegar. \
                 Metro South Health's Chicken Stir Fry \
                 (https://www.metrosouth.health.qld.gov.au/__data/assets/stir-fry.pdf) supports it."
            ),
            vec![
                text("Source blend: BBC Food's Sweet and Sour Chicken ("),
                link(
                    "bbc.com.im/…",
                    "https://bbc.com.im/food/recipes/sweet_and_sour_chicken"
                ),
                text(") using vinegar. Metro South Health's Chicken Stir Fry ("),
                link(
                    "metrosouth.health.qld.gov.au/…",
                    "https://www.metrosouth.health.qld.gov.au/__data/assets/stir-fry.pdf"
                ),
                text(") supports it."),
            ]
        );
    }

    #[test]
    fn short_host_only_and_balanced_paren_urls() {
        assert_eq!(
            note_segments("See https://example.com/a."),
            vec![
                text("See "),
                link("example.com/…", "https://example.com/a"),
                text("."),
            ]
        );
        assert_eq!(
            note_segments("See https://example.com today."),
            vec![
                text("See "),
                link("example.com", "https://example.com"),
                text(" today."),
            ]
        );
        assert_eq!(
            note_segments("(https://en.wikipedia.org/wiki/Foo_(bar)) end"),
            vec![
                text("("),
                link(
                    "en.wikipedia.org/…",
                    "https://en.wikipedia.org/wiki/Foo_(bar)"
                ),
                text(") end"),
            ]
        );
    }

    #[test]
    fn bare_scheme_is_not_a_link() {
        let segments = note_segments("the https:// scheme");
        assert!(
            segments
                .iter()
                .all(|segment| matches!(segment, NoteSegment::Text(_)))
        );
    }
}
