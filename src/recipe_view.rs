//! Display-ready values derived from a parsed Cooklang recipe.
//!
//! Everything here is a pure interpretation of a `cooklang::Recipe` (or a
//! `RecipeFile` holding one): metadata summary, the ingredients shown in
//! the ingredients list, and the plain-text form of a step item. Keeping
//! this in the library — instead of in the Dioxus UI — makes the Cooklang
//! surface unit-testable on the host and leaves the UI to rendering only.

use cooklang::{
    Converter, Item, Recipe,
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

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use cooklang::{CooklangParser, Extensions};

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
}
