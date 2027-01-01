use std::path::PathBuf;

use super::*;
use crate::QuantityDisplayMode;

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
    let rows: Vec<_> = listed_ingredients(&recipe, QuantityDisplayMode::Auto)
        .into_iter()
        .map(|row| {
            (
                row.amount().to_owned(),
                row.converted,
                row.approximate,
                row.name,
                row.note,
                row.optional,
            )
        })
        .collect();
    assert_eq!(
        rows,
        vec![
            (
                "1 tsp".to_owned(),
                false,
                false,
                "salt".to_owned(),
                Some("fine sea salt".to_owned()),
                false
            ),
            (
                "1 tsp".to_owned(),
                false,
                false,
                "sesame oil".to_owned(),
                None,
                true
            ),
            (
                "2".to_owned(),
                false,
                false,
                "spring onions".to_owned(),
                None,
                false
            ),
        ]
    );
}

#[test]
fn volume_and_weight_modes_convert_only_toward_the_selected_dimension() {
    let recipe = parse("@flour{1%cup}, @flour{120%g}, and @unknown sauce{2%tbsp}.");

    let volume = listed_ingredients(&recipe, QuantityDisplayMode::Volume);
    assert_eq!(
        volume
            .iter()
            .map(|row| { (row.amount().to_owned(), row.converted, row.approximate,) })
            .collect::<Vec<_>>(),
        vec![
            ("1 cup".to_owned(), false, false),
            ("1 cup".to_owned(), true, false),
            ("2 tbsp".to_owned(), false, false),
        ]
    );

    let weight = listed_ingredients(&recipe, QuantityDisplayMode::Weight);
    assert_eq!(
        weight
            .iter()
            .map(|row| { (row.amount().to_owned(), row.converted, row.approximate,) })
            .collect::<Vec<_>>(),
        vec![
            ("120 g".to_owned(), true, false),
            ("120 g".to_owned(), false, false),
            ("30 g".to_owned(), true, true),
        ]
    );

    let auto = listed_ingredients(&recipe, QuantityDisplayMode::Auto);
    assert_eq!(
        auto.iter()
            .map(|row| { (row.amount().to_owned(), row.converted, row.approximate,) })
            .collect::<Vec<_>>(),
        vec![
            ("1 cup".to_owned(), false, false),
            ("120 g".to_owned(), false, false),
            ("2 tbsp".to_owned(), false, false),
        ]
    );
}

#[test]
fn selected_modes_convert_range_endpoints() {
    let recipe = parse("@flour{100-200%g} and @flour{1-2%cup}.");
    let volume = listed_ingredients(&recipe, QuantityDisplayMode::Volume);
    assert_eq!(volume[0].amount(), "0.75 cup - 1.75 cup");

    let weight = listed_ingredients(&recipe, QuantityDisplayMode::Weight);
    assert_eq!(weight[1].amount(), "120 g - 240 g");
    assert!(!weight[1].approximate);
}

#[test]
fn weight_mode_marks_only_fallback_density_as_approximate() {
    let recipe = parse("@water{1%kg}, @water{1%oz}, and @mystery ingredient{1%cup}.");
    let weight = listed_ingredients(&recipe, QuantityDisplayMode::Weight);
    assert_eq!(weight[0].amount(), "1000 g");
    assert!(weight[0].converted);
    assert!(!weight[0].approximate);
    assert_eq!(weight[1].amount(), "30 g");
    assert!(!weight[1].approximate);
    assert_eq!(weight[2].amount(), "240 g");
    assert!(weight[2].approximate);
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

/// Expected plain-prose note segment.
fn text(segment: &str) -> NoteSegment {
    NoteSegment::Text(segment.to_owned())
}

/// Expected link note segment with display `label` and target `href`.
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

#[test]
fn method_sections_and_notes_come_from_the_parsed_structure() {
    let recipe = parse(
        "= Sauce\n\
         Add @salt{1%tsp}.\n\
         \n\
         > A note with @?sesame oil{1%tsp}.\n\
         \n\
         >\n\
         \n\
         = Finish\n\
         Serve in #bowl{}.\n",
    );
    let sections = method_sections(&recipe);
    let names_steps: Vec<_> = sections
        .iter()
        .map(|section| (section.name, section.steps.len()))
        .collect();
    assert_eq!(names_steps, vec![(Some("Sauce"), 1), (Some("Finish"), 1)]);
    // Empty text blocks are dropped; note contents stay raw here and are
    // rendered by render_note_text.
    assert_eq!(
        note_texts(&recipe),
        vec!["A note with @?sesame oil{1%tsp}."]
    );
}

#[test]
fn step_fragments_detect_explicit_fan_range_and_gas_mark_temps() {
    let recipe = parse(
        "Preheat oven to 200°C (180°C fan, gas mark 4) or 180–200°C and bake @bread{1} for ~bake{20%minutes}.",
    );
    let step = method_sections(&recipe)[0].steps[0];
    let fragments = step_fragments(&recipe, step);
    assert_eq!(
        fragments,
        vec![
            StepFragment::Text("Preheat oven to ".to_owned()),
            StepFragment::Temp(DetectedTemp {
                raw: "200°C".to_owned(),
                unit: TempUnit::Celsius,
                value: 200,
                range_end: None,
                fan: false,
            }),
            StepFragment::Text(" (".to_owned()),
            StepFragment::Temp(DetectedTemp {
                raw: "180°C fan".to_owned(),
                unit: TempUnit::Celsius,
                value: 180,
                range_end: None,
                fan: true,
            }),
            StepFragment::Text(", ".to_owned()),
            StepFragment::Temp(DetectedTemp {
                raw: "gas mark 4".to_owned(),
                unit: TempUnit::GasMark,
                value: 4,
                range_end: None,
                fan: false,
            }),
            StepFragment::Text(") or ".to_owned()),
            StepFragment::Temp(DetectedTemp {
                raw: "180–200°C".to_owned(),
                unit: TempUnit::Celsius,
                value: 180,
                range_end: Some(200),
                fan: false,
            }),
            StepFragment::Text(" and bake ".to_owned()),
            StepFragment::Ingredient("bread".to_owned()),
            StepFragment::Text(" for ".to_owned()),
            StepFragment::Timer(0),
            StepFragment::Text(".".to_owned()),
        ]
    );
}

#[test]
fn step_fragments_ignore_bare_numbers_and_non_temp_units() {
    let recipe = parse("Bake at 200 for 20 minutes with 100 cups and 50 calories.");
    let step = method_sections(&recipe)[0].steps[0];
    assert_eq!(
        step_fragments(&recipe, step),
        vec![StepFragment::Text(
            "Bake at 200 for 20 minutes with 100 cups and 50 calories.".to_owned()
        )]
    );
}

#[test]
fn step_fragments_detect_fahrenheit_and_dual_unit_ranges() {
    let recipe = parse("Roast at 392°F or 180°C-200°C, or 350 to 375°F.");
    let step = method_sections(&recipe)[0].steps[0];
    let temps: Vec<_> = step_fragments(&recipe, step)
        .into_iter()
        .filter_map(|fragment| match fragment {
            StepFragment::Temp(temp) => Some(temp),
            _ => None,
        })
        .collect();
    assert_eq!(
        temps,
        vec![
            DetectedTemp {
                raw: "392°F".to_owned(),
                unit: TempUnit::Fahrenheit,
                value: 392,
                range_end: None,
                fan: false,
            },
            DetectedTemp {
                raw: "180°C-200°C".to_owned(),
                unit: TempUnit::Celsius,
                value: 180,
                range_end: Some(200),
                fan: false,
            },
            DetectedTemp {
                raw: "350 to 375°F".to_owned(),
                unit: TempUnit::Fahrenheit,
                value: 350,
                range_end: Some(375),
                fan: false,
            },
        ]
    );
}

#[test]
fn summary_converts_authored_time_units_to_minutes() {
    // Authored units resolve to minutes; with no `time` key the total
    // composes prep and cook.
    let recipe = parse(">> prep time: 1 hour\n>> cook time: 90 minutes\n\n@salt{1}\n");
    let summary = RecipeSummary::from_recipe(&recipe);
    assert_eq!(summary.prep_time, Some(60));
    assert_eq!(summary.cook_time, Some(90));
    assert_eq!(summary.total_time, Some(150));

    // An authored total stands alone, as in `time: 8 hours` recipes
    // from the test collection.
    let recipe = parse(">> time: 8 hours\n\n@salt{1}\n");
    let summary = RecipeSummary::from_recipe(&recipe);
    assert_eq!(summary.prep_time, None);
    assert_eq!(summary.cook_time, None);
    assert_eq!(summary.total_time, Some(480));
}

#[test]
fn summary_converts_compound_and_subminute_times() {
    // Compound authored times sum their parts.
    let recipe = parse(">> time: 1 hour 30 minutes\n\n@salt{1}\n");
    assert_eq!(RecipeSummary::from_recipe(&recipe).total_time, Some(90));

    // Sub-minute values round to whole minutes; fractional hours
    // convert exactly.
    let recipe = parse(">> prep time: 90 seconds\n>> cook time: 1.5 hours\n\n@salt{1}\n");
    let summary = RecipeSummary::from_recipe(&recipe);
    assert_eq!(summary.prep_time, Some(2));
    assert_eq!(summary.cook_time, Some(90));
    assert_eq!(summary.total_time, Some(92));
}

#[test]
fn listed_ingredients_format_mixed_decimal_and_fraction_amounts() {
    let recipe =
        parse("@a{1 1/2%lbs} @b{1.5%cup} @c{1/2} @d{2.25%kg} @e{10%minutes} @f{0.5} @g{100%g}\n");
    let amounts: Vec<_> = listed_ingredients(&recipe, QuantityDisplayMode::Auto)
        .into_iter()
        .map(|row| row.amount().to_owned())
        .collect();
    assert_eq!(
        amounts.iter().map(String::as_str).collect::<Vec<_>>(),
        vec![
            "1.5 lbs",
            "1.5 cup",
            "0.5",
            "2.25 kg",
            "10 minutes",
            "0.5",
            "100 g"
        ]
    );
}
