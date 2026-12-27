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
    Content, Converter, CooklangParser, Extensions, Item, Quantity, Recipe, Step,
    metadata::{CooklangValueExt, StdKey},
};

use crate::repository::RecipeFile;

/// Metadata shown on the recipe list and detail views.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct RecipeSummary {
    /// Authored `tags` metadata, split into individual tags.
    pub tags: Option<Vec<String>>,
    /// Authored `description` metadata.
    pub description: Option<String>,
    /// Authored `servings` metadata, kept as written (e.g. `"4"` or `"4-6"`).
    pub servings: Option<String>,
    /// `prep time` metadata in minutes, with any authored unit resolved.
    pub prep_time: Option<u32>,
    /// `cook time` metadata in minutes, with any authored unit resolved.
    pub cook_time: Option<u32>,
    /// Total time in minutes (prep + cook) as resolved by the parser.
    pub total_time: Option<u32>,
}

impl RecipeSummary {
    /// Summarize a parsed recipe's metadata; times are normalized to
    /// minutes through the default [`Converter`], so an authored
    /// `1h` prep time reads as 60.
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
    /// Formatted quantity (amount + unit), empty when none was authored.
    pub amount: String,
    /// Display name of the ingredient (alias resolved, marker stripped).
    pub name: String,
    /// Authored note in parentheses, if any (e.g. `prepared` in `@egg{}(prepared)`).
    pub note: Option<String>,
    /// Whether the ingredient was marked optional (`?` modifier).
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

/// One named (or unnamed) section of the method, with its steps.
pub struct MethodSection<'a> {
    /// Section heading (`=` aisle), or `None` for the leading unnamed part.
    pub name: Option<&'a str>,
    /// Steps in authored order; text blocks are excluded (see [`note_texts`]).
    pub steps: Vec<&'a Step>,
}

/// Sections of the method in authored order, steps only (text blocks are
/// exposed separately via [`note_texts`]).
pub fn method_sections(recipe: &Recipe) -> Vec<MethodSection<'_>> {
    recipe
        .sections
        .iter()
        .map(|section| MethodSection {
            name: section.name.as_deref(),
            steps: section
                .content
                .iter()
                .filter_map(|content| {
                    if let Content::Step(step) = content {
                        Some(step)
                    } else {
                        None
                    }
                })
                .collect(),
        })
        .collect()
}

/// Raw text-block note contents in authored order, skipping empty blocks.
pub fn note_texts(recipe: &Recipe) -> Vec<&str> {
    recipe
        .sections
        .iter()
        .flat_map(|section| &section.content)
        .filter_map(|content| {
            if let Content::Text(text) = content {
                Some(text.as_str())
            } else {
                None
            }
        })
        .filter(|text| !text.trim().is_empty())
        .collect()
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

/// Render a component as `"quantity name"`, omitting whichever part is
/// absent (or an empty name, for anonymous timers).
fn quantity_name(quantity: Option<&Quantity>, name: &str) -> String {
    match quantity {
        Some(quantity) if name.is_empty() => quantity.to_string(),
        Some(quantity) => format!("{quantity} {name}"),
        None => name.to_owned(),
    }
}

/// Append an authored note as `" (note)"`; a missing or whitespace-only
/// note leaves `rendered` unchanged.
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
    /// Plain prose between links.
    Text(String),
    Link {
        /// Complete URL to open when the link is tapped.
        href: String,
        /// Compact display text (host, plus `/…` when the URL has a path).
        label: String,
    },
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

#[cfg(any(test, docsrs))]
#[path = "recipe_view_tests.rs"]
mod tests;
