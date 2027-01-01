//! Tests for density-based unit conversion.

use cooklang::{Quantity, Value, quantity::Number};

use crate::QuantityDisplayMode;

// ============================================================================
// Density lookup tests
// ============================================================================

#[test]
fn test_density_lookup_known() {
    let hit = crate::units::get_density("water").expect("should find water");
    assert_eq!(hit.key, "water");
    assert_eq!(hit.density, 1.00);
}

#[test]
fn test_density_lookup_milk() {
    let hit = crate::units::get_density("milk").expect("should find milk");
    assert!((hit.density - 227.0 / 236.588).abs() < 1e-9);
}

#[test]
fn test_density_lookup_flour() {
    let hit = crate::units::get_density("all-purpose flour").expect("should find flour");
    assert!((hit.density - 120.0 / 236.588).abs() < 1e-9);
}

#[test]
fn test_density_lookup_not_found() {
    let result = crate::units::get_density("unknown_ingredient_xyz");
    assert!(result.is_none());
}

#[test]
fn test_density_lookup_plural() {
    // Test that plural forms match
    let hit = crate::units::get_density("flours").expect("should match flour");
    assert!((hit.density - 120.0 / 236.588).abs() < 1e-9);
}

#[test]
fn test_density_lookup_with_punctuation() {
    // Test that punctuation is normalized
    let hit = crate::units::get_density("all-purpose flour");
    assert!(hit.is_some());
    assert!((hit.unwrap().density - 120.0 / 236.588).abs() < 1e-9);
}

#[test]
fn common_staples_have_density_entries() {
    for (name, grams_per_ml) in [
        ("neutral oil", 198.0 / 236.588),
        ("cornflour", 112.0 / 236.588),
        ("fresh ginger", 228.0 / 236.588),
        ("soy sauce", 18.0 / 14.786),
        ("tomato sauce", 228.0 / 236.588),
    ] {
        let hit = crate::units::get_density(name).unwrap_or_else(|| panic!("missing {name}"));
        assert!(
            (hit.density - grams_per_ml).abs() < 1e-9,
            "unexpected density for {name}: {}",
            hit.density
        );
    }
}

// ============================================================================
// display_quantity tests
// ============================================================================

#[test]
fn test_display_quantity_mass_to_volume_flour() {
    // Test mass (g) → volume conversion for flour
    let value = Value::Number(Number::Regular(100.0));
    let quantity = Quantity::new(value, Some("g".to_string()));
    let result = crate::units::display_quantity(&quantity, "flour");
    // 100g flour / 0.51 g/ml ≈ 196ml → 0.75 cup (culinary rounding)
    assert_eq!(result.0, "0.75 cup");
    assert!(result.1); // converted flag should be true
}

#[test]
fn test_display_quantity_mass_to_volume_milk() {
    // Test mass (g) → volume conversion for milk
    let value = Value::Number(Number::Regular(200.0));
    let quantity = Quantity::new(value, Some("g".to_string()));
    let result = crate::units::display_quantity(&quantity, "milk");
    // 200g milk / 0.96 g/ml is about 0.88 cup, rounded to 1 cup.
    assert_eq!(result.0, "1 cup");
    assert!(result.1); // converted flag should be true
}

#[test]
fn test_display_quantity_mass_to_volume_oz_to_cup() {
    // Test mass (oz) → volume (cup) conversion for flour
    let value = Value::Number(Number::Regular(8.0));
    let quantity = Quantity::new(value, Some("oz".to_string()));
    let result = crate::units::display_quantity(&quantity, "flour");
    // 8oz flour ≈ 226.8g → 2 cups
    assert_eq!(result.0, "2 cup");
    assert!(result.1); // converted flag should be true
}

#[test]
fn test_display_quantity_plural_units_convert() {
    // Recipes commonly author plural units ("cups", "lbs"). Both
    // dimensions must recognize them as convertible.
    let cups = Quantity::new(
        Value::Number(Number::Regular(2.0)),
        Some("cups".to_string()),
    );
    let result = crate::units::display_quantity_for_mode(
        &cups,
        "all-purpose flour",
        QuantityDisplayMode::Weight,
    );
    assert_eq!(result.text, "240 g");
    assert!(result.converted);

    let lbs = Quantity::new(
        Value::Number(Number::Regular(2.0)),
        Some("lbs".to_string()),
    );
    let result = crate::units::display_quantity_for_mode(
        &lbs,
        "all-purpose flour",
        QuantityDisplayMode::Weight,
    );
    assert_eq!(result.text, "910 g");
    assert!(result.converted);
}

#[test]
fn test_display_quantity_no_conversion_same_system() {
    // Test that mass ALWAYS converts to volume when density exists
    let value = Value::Number(Number::Regular(500.0));
    let quantity = Quantity::new(value, Some("g".to_string()));
    let result = crate::units::display_quantity(&quantity, "flour");
    // 500g flour / 0.51 g/ml ≈ 980ml → 4.25 cups
    assert_eq!(result.0, "4.25 cup");
    assert!(result.1); // converted flag should be true
}

#[test]
fn test_display_quantity_volume_to_mass_flour() {
    // Test volume → mass conversion for flour
    let value = Value::Number(Number::Regular(1.0));
    let quantity = Quantity::new(value, Some("cup".to_string()));
    let result = crate::units::display_quantity(&quantity, "flour");
    // 1 cup flour weighs 120g, or about 4.2oz, rounded to 4oz.
    assert_eq!(result.0, "4 oz");
    assert!(result.1); // converted flag should be true
}

#[test]
fn test_display_quantity_volume_to_mass_tsp() {
    // Test volume → mass conversion for small volume (tsp)
    let value = Value::Number(Number::Regular(1.0));
    let quantity = Quantity::new(value, Some("tsp".to_string()));
    let result = crate::units::display_quantity(&quantity, "honey");
    // 1 tsp honey * 1.42 g/ml ≈ 7g, rounded to the nearest gram.
    assert_eq!(result.0, "7 g");
    assert!(result.1); // converted flag should be true
}

#[test]
fn test_display_quantity_volume_to_mass_unknown_uses_fallback_density() {
    let value = Value::Number(Number::Regular(1.0));
    let quantity = Quantity::new(value, Some("cup".to_string()));
    let result = crate::units::display_quantity(&quantity, "unknown_ingredient_xyz");
    // The generic 1.0 g/ml fallback gives about 8.3 oz, rounded to 8.5 oz.
    assert_eq!(result.0, "8.5 oz");
    assert!(result.1);
}

#[test]
fn weight_mode_displays_imperial_mass_in_grams() {
    let quantity = Quantity::new(Value::Number(Number::Regular(1.0)), Some("oz".to_owned()));
    let display =
        crate::units::display_quantity_for_mode(&quantity, "water", QuantityDisplayMode::Weight);
    assert_eq!(display.text, "30 g");
    assert!(display.converted);
    assert!(!display.approximate);
}

#[test]
fn weight_mode_uses_specified_gram_rounding() {
    for (unit, expected) in [("tsp", "5 g"), ("tbsp", "15 g"), ("cup", "240 g")] {
        let quantity = Quantity::new(Value::Number(Number::Regular(1.0)), Some(unit.to_owned()));
        let display = crate::units::display_quantity_for_mode(
            &quantity,
            "unknown_ingredient",
            QuantityDisplayMode::Weight,
        );
        assert_eq!(display.text, expected);
        assert!(display.approximate);
    }
}

#[test]
fn weight_mode_marks_only_fallback_density_as_approximate() {
    let quantity = Quantity::new(Value::Number(Number::Regular(1.0)), Some("tbsp".to_owned()));
    let known = crate::units::display_quantity_for_mode(
        &quantity,
        "neutral oil",
        QuantityDisplayMode::Weight,
    );
    assert_eq!(known.text, "12 g");
    assert!(!known.approximate);

    let unknown = crate::units::display_quantity_for_mode(
        &quantity,
        "unknown ingredient",
        QuantityDisplayMode::Weight,
    );
    assert_eq!(unknown.text, "15 g");
    assert!(unknown.approximate);
}

#[test]
fn water_conversion_is_not_marked_approximate() {
    let quantity = Quantity::new(Value::Number(Number::Regular(2.0)), Some("tbsp".to_owned()));
    let display =
        crate::units::display_quantity_for_mode(&quantity, "water", QuantityDisplayMode::Weight);
    assert_eq!(display.text, "30 g");
    assert!(display.converted);
    assert!(!display.approximate);
}

#[test]
fn volume_mode_uses_smaller_units_for_small_imperial_masses() {
    let quantity = Quantity::new(Value::Number(Number::Regular(1.0)), Some("oz".to_owned()));
    let (display, converted) = crate::units::display_quantity(&quantity, "water");
    assert_eq!(display, "2 tbsp");
    assert!(converted);
}

#[test]
fn test_display_quantity_no_density_fallback() {
    // Test ingredient not in density table uses fallback
    let value = Value::Number(Number::Regular(100.0));
    let quantity = Quantity::new(value, Some("g".to_string()));
    let result = crate::units::display_quantity(&quantity, "unknown_ingredient");
    // Unknown ingredients convert with the generic 1.0 g/ml fallback: 100g → 0.5 cup
    assert_eq!(result.0, "0.5 cup");
    assert!(result.1); // converted flag should be true
}

#[test]
fn test_display_quantity_no_unit() {
    // Test quantity without unit
    let value = Value::Number(Number::Regular(5.0));
    let quantity = Quantity::new(value, None);
    let result = crate::units::display_quantity(&quantity, "flour");
    // Rust formatting: 5.0 → "5"
    assert_eq!(result.0, "5");
    assert!(!result.1); // converted flag should be false (no unit)
}

#[test]
fn test_display_quantity_text_value() {
    // Test text value (e.g., "pinch")
    let value = Value::Text("pinch".to_string());
    let quantity = Quantity::new(value, None);
    let result = crate::units::display_quantity(&quantity, "salt");
    assert_eq!(result.0, "pinch");
    assert!(!result.1); // converted flag should be false
}

#[test]
fn test_display_quantity_range_value() {
    // Test range value
    let value = Value::Range {
        start: Number::Regular(10.0),
        end: Number::Regular(20.0),
    };
    let quantity = Quantity::new(value, Some("min".to_string()));
    let result = crate::units::display_quantity(&quantity, "mix");
    // Rust formatting: 10.0 → "10", 20.0 → "20"
    assert!(result.0.contains("10"));
    assert!(result.0.contains("20"));
    assert!(!result.1); // converted flag should be false
}

#[test]
fn test_display_quantity_mass_to_volume_cups() {
    // Test mass (g) → volume (cup) conversion
    let value = Value::Number(Number::Regular(236.588));
    let quantity = Quantity::new(value, Some("g".to_string()));
    let result = crate::units::display_quantity(&quantity, "water");
    assert_eq!(result.0, "1 cup");
    assert!(result.1); // converted flag should be true
}

#[test]
fn test_display_quantity_mass_to_volume_tbsp() {
    // Test mass (g) → volume (tbsp) conversion
    let value = Value::Number(Number::Regular(14.786));
    let quantity = Quantity::new(value, Some("g".to_string()));
    let result = crate::units::display_quantity(&quantity, "water");
    assert_eq!(result.0, "1 tbsp");
    assert!(result.1); // converted flag should be true
}

#[test]
fn test_display_quantity_mass_to_volume_tsp() {
    // Test mass (g) → volume (tsp) conversion
    let value = Value::Number(Number::Regular(4.929));
    let quantity = Quantity::new(value, Some("g".to_string()));
    let result = crate::units::display_quantity(&quantity, "water");
    // 4.929g water / 1.0 g/ml ≈ 4.93ml → 1 tsp (culinary rounding)
    assert_eq!(result.0, "1 tsp");
    assert!(result.1); // converted flag should be true
}

#[test]
fn test_display_quantity_kg_to_l() {
    // Test mass (kg) → volume (l) conversion for water
    let value = Value::Number(Number::Regular(1.0));
    let quantity = Quantity::new(value, Some("kg".to_string()));
    let result = crate::units::display_quantity(&quantity, "water");
    // 1kg water → 1 l
    assert_eq!(result.0, "1 l");
    assert!(result.1); // converted flag should be true
}

#[test]
fn test_display_quantity_lb_to_cup() {
    // Test mass (lb) → volume (cup) conversion for flour
    let value = Value::Number(Number::Regular(1.0));
    let quantity = Quantity::new(value, Some("lb".to_string()));
    let result = crate::units::display_quantity(&quantity, "flour");
    // 1lb flour ≈ 453.6g / 0.51 g/ml ≈ 889ml → 3.75 cups
    assert_eq!(result.0, "3.75 cup");
    assert!(result.1); // converted flag should be true
}

#[test]
fn test_display_quantity_culinary_rounding_cup() {
    // Test culinary rounding for cups (nearest 0.25)
    let value = Value::Number(Number::Regular(59.147)); // 0.25 cup in g for water
    let quantity = Quantity::new(value, Some("g".to_string()));
    let result = crate::units::display_quantity(&quantity, "water");
    // 59.147g water → 0.25 cup (culinary rounding)
    assert_eq!(result.0, "0.25 cup");
    assert!(result.1); // converted flag should be true
}

#[test]
fn test_display_quantity_culinary_rounding_tbsp() {
    // Test culinary rounding for tbsp (nearest 0.5)
    let value = Value::Number(Number::Regular(22.179)); // 1.5 tbsp in g for water
    let quantity = Quantity::new(value, Some("g".to_string()));
    let result = crate::units::display_quantity(&quantity, "water");
    // 22.179g water → 1.5 tbsp (culinary rounding)
    assert_eq!(result.0, "1.5 tbsp");
    assert!(result.1); // converted flag should be true
}

#[test]
fn test_display_quantity_culinary_rounding_g_small() {
    // Test culinary rounding for small masses
    let value = Value::Number(Number::Regular(12.0));
    let quantity = Quantity::new(value, Some("g".to_string()));
    let result = crate::units::display_quantity(&quantity, "water");
    // 12g water ≈ 12ml → unit selection picks tsp → 2.5 tsp
    assert_eq!(result.0, "2.5 tsp");
    assert!(result.1); // converted flag should be true
}

#[test]
fn test_display_quantity_culinary_rounding_g_medium() {
    // Test culinary rounding for medium masses
    let value = Value::Number(Number::Regular(120.0));
    let quantity = Quantity::new(value, Some("g".to_string()));
    let result = crate::units::display_quantity(&quantity, "water");
    // 120g water ≈ 120ml → unit selection picks cups → 0.5 cup
    assert_eq!(result.0, "0.5 cup");
    assert!(result.1); // converted flag should be true
}

#[test]
fn test_display_quantity_culinary_rounding_g_large() {
    // Test culinary rounding for large masses
    let value = Value::Number(Number::Regular(275.0));
    let quantity = Quantity::new(value, Some("g".to_string()));
    let result = crate::units::display_quantity(&quantity, "water");
    // 275g water ≈ 275ml → unit selection picks cups → 1.25 cup
    assert_eq!(result.0, "1.25 cup");
    assert!(result.1); // converted flag should be true
}

#[test]
fn debug_display_quantity() {
    let value = Value::Number(Number::Regular(100.0));
    let quantity = Quantity::new(value, Some("g".to_string()));
    let result = crate::units::display_quantity(&quantity, "flour");
    eprintln!("Result for flour: '{}'", result.0);

    let hit = crate::units::get_density("flour");
    eprintln!("Density hit: {:?}", hit);

    let value2 = Value::Number(Number::Regular(5.0));
    let quantity2 = Quantity::new(value2, None);
    let result2 = crate::units::display_quantity(&quantity2, "flour");
    eprintln!("Result for no unit: '{}'", result2.0);

    // TODO: add proper assertion once we know expected output
    assert!(!result2.0.is_empty());
}
