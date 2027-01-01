//! Density-based unit conversion for ingredient equivalents.

use cooklang::{Quantity, Value};
use std::collections::HashMap;
use std::sync::OnceLock;

use crate::QuantityDisplayMode;

static DENSITY_TABLE: OnceLock<HashMap<String, f64>> = OnceLock::new();

/// Density hit from the lookup table.
#[derive(Debug, Clone, PartialEq)]
pub struct DensityHit {
    pub key: String,
    pub density: f64,
}

/// Formatted quantity and the semantics of its display conversion.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct DisplayQuantity {
    pub text: String,
    pub converted: bool,
    pub approximate: bool,
}

// ============================================================================
// Conversion Constants
// ============================================================================

/// Milliliters per cup (US).
const ML_PER_CUP: f64 = 236.588;

/// Milliliters per tablespoon.
const ML_PER_TBSP: f64 = 14.786;

/// Milliliters per teaspoon.
const ML_PER_TSP: f64 = 4.929;

/// Grams per ounce.
const GRAMS_PER_OZ: f64 = 28.3495;

/// Grams per pound.
const GRAMS_PER_LB: f64 = 453.592;

// ============================================================================
// Unit Classification
// ============================================================================

/// Check if a unit is mass-based.
fn is_mass_unit(unit: &str) -> bool {
    matches!(
        unit.to_lowercase().as_str(),
        "g" | "kg" | "oz" | "ounce" | "ounces" | "lb" | "lbs" | "pound" | "pounds"
    )
}

/// Check if a unit is volume-based.
fn is_volume_unit(unit: &str) -> bool {
    matches!(
        unit.to_lowercase().as_str(),
        "cup" | "cups" | "tbsp" | "tbsps" | "tsp" | "tsps" | "ml" | "l"
    )
}

/// Get the base mass unit (g) for a mass unit.
fn mass_to_grams(value: f64, unit: &str) -> f64 {
    match unit.to_lowercase().as_str() {
        "g" => value,
        "kg" => value * 1000.0,
        "oz" | "ounce" | "ounces" => value * GRAMS_PER_OZ,
        "lb" | "lbs" | "pound" | "pounds" => value * GRAMS_PER_LB,
        _ => value,
    }
}

/// Display a quantity converted to the other dimension when possible.
pub fn display_quantity(quantity: &Quantity, ingredient_name: &str) -> (String, bool) {
    let unit = quantity.unit().map(|s| s.to_string()).unwrap_or_default();
    let display = match quantity.value() {
        Value::Text(_) => return (quantity.to_string(), false),
        Value::Number(number) => display_numeric(number.value(), &unit, ingredient_name),
        Value::Range { start, end } => {
            let start = display_numeric(start.value(), &unit, ingredient_name);
            let end = display_numeric(end.value(), &unit, ingredient_name);
            merge_range_displays(start, end)
        }
    };
    (display.text, display.converted)
}

/// Format a quantity for the selected ingredient display mode.
pub fn display_quantity_for_mode(
    quantity: &Quantity,
    ingredient_name: &str,
    display_mode: QuantityDisplayMode,
) -> DisplayQuantity {
    let unit = quantity.unit().unwrap_or_default();
    match quantity.value() {
        Value::Text(_) => unchanged(quantity.to_string()),
        Value::Number(number) => {
            display_numeric_for_mode(number.value(), unit, ingredient_name, display_mode)
        }
        Value::Range { start, end } => {
            let start =
                display_numeric_for_mode(start.value(), unit, ingredient_name, display_mode);
            let end = display_numeric_for_mode(end.value(), unit, ingredient_name, display_mode);
            merge_range_displays(start, end)
        }
    }
}

fn display_numeric(value: f64, unit: &str, ingredient_name: &str) -> DisplayQuantity {
    let unit_lower = unit.to_lowercase();
    if is_mass_unit(&unit_lower) {
        convert_mass_to_volume(value, &unit_lower, ingredient_name)
    } else if is_volume_unit(&unit_lower) {
        convert_volume_to_mass(value, &unit_lower, ingredient_name)
    } else {
        unchanged(format_quantity(value, unit))
    }
}

fn display_numeric_for_mode(
    value: f64,
    unit: &str,
    ingredient_name: &str,
    display_mode: QuantityDisplayMode,
) -> DisplayQuantity {
    let unit_lower = unit.to_lowercase();

    match display_mode {
        QuantityDisplayMode::Auto => unchanged(format_quantity(value, unit)),
        QuantityDisplayMode::Volume if is_volume_unit(&unit_lower) => {
            unchanged(format_quantity(value, unit))
        }
        QuantityDisplayMode::Weight if unit_lower == "g" => unchanged(format_quantity(value, unit)),
        QuantityDisplayMode::Weight if is_mass_unit(&unit_lower) => {
            convert_mass_to_grams(value, &unit_lower)
        }
        QuantityDisplayMode::Weight if is_volume_unit(&unit_lower) => {
            convert_volume_to_grams(value, &unit_lower, ingredient_name)
        }
        QuantityDisplayMode::Volume if is_mass_unit(&unit_lower) => {
            convert_mass_to_volume(value, &unit_lower, ingredient_name)
        }
        QuantityDisplayMode::Volume | QuantityDisplayMode::Weight => {
            unchanged(format_quantity(value, unit))
        }
    }
}

fn unchanged(text: String) -> DisplayQuantity {
    DisplayQuantity {
        text,
        converted: false,
        approximate: false,
    }
}

fn merge_range_displays(start: DisplayQuantity, end: DisplayQuantity) -> DisplayQuantity {
    let text = if start.text == end.text {
        start.text.clone()
    } else {
        format!("{} - {}", start.text, end.text)
    };
    DisplayQuantity {
        text,
        converted: start.converted || end.converted,
        approximate: start.approximate || end.approximate,
    }
}

/// Format a numeric value with its unit.
fn format_quantity(value: f64, unit: &str) -> String {
    if unit.is_empty() {
        format!("{}", value)
    } else {
        format!("{} {}", value, unit)
    }
}

/// Convert mass to volume using ingredient density.
///
/// Returns a density-derived volume equivalent.
fn convert_mass_to_volume(value: f64, unit: &str, ingredient_name: &str) -> DisplayQuantity {
    // Convert input mass to grams
    let grams = mass_to_grams(value, unit);

    let (density, approximate) = density_for_ingredient(ingredient_name);

    // Convert grams to milliliters (ml = grams / density)
    let ml = grams / density;

    // Select appropriate volume unit and convert
    let (volume_unit, volume) = select_volume_unit(ml, unit);

    // Round to culinary-friendly precision
    let rounded = culinary_round(volume, volume_unit);

    DisplayQuantity {
        text: format!("{} {}", rounded, volume_unit),
        converted: true,
        approximate,
    }
}

/// Convert volume to mass using ingredient density.
///
/// Returns a density-derived mass equivalent.
fn convert_volume_to_mass(value: f64, unit: &str, ingredient_name: &str) -> DisplayQuantity {
    let (grams, approximate) = volume_to_grams(value, unit, ingredient_name);

    // Select appropriate mass unit and convert
    let (mass_unit, mass) = select_mass_unit(grams);

    // Round to culinary-friendly precision
    let rounded = culinary_round(mass, mass_unit);

    DisplayQuantity {
        text: format!("{} {}", rounded, mass_unit),
        converted: true,
        approximate,
    }
}

fn convert_volume_to_grams(value: f64, unit: &str, ingredient_name: &str) -> DisplayQuantity {
    let (grams, approximate) = volume_to_grams(value, unit, ingredient_name);
    let rounded = culinary_round(grams, "g");
    DisplayQuantity {
        text: format!("{} g", rounded),
        converted: true,
        approximate,
    }
}

fn convert_mass_to_grams(value: f64, unit: &str) -> DisplayQuantity {
    let grams = mass_to_grams(value, unit);
    let rounded = culinary_round(grams, "g");
    DisplayQuantity {
        text: format!("{} g", rounded),
        converted: true,
        approximate: false,
    }
}

fn volume_to_grams(value: f64, unit: &str, ingredient_name: &str) -> (f64, bool) {
    let (density, approximate) = density_for_ingredient(ingredient_name);

    // Convert volume to milliliters first
    let ml = match unit {
        "ml" => value,
        "l" => value * 1000.0,
        "cup" | "cups" => value * ML_PER_CUP,
        "tbsp" | "tbsps" => value * ML_PER_TBSP,
        "tsp" | "tsps" => value * ML_PER_TSP,
        _ => value,
    };

    // Convert milliliters to grams (grams = ml * density)
    (ml * density, approximate)
}

fn density_for_ingredient(ingredient_name: &str) -> (f64, bool) {
    match get_density(ingredient_name) {
        Some(hit) => (hit.density, false),
        None => (1.0, true),
    }
}

/// Select the most appropriate mass unit based on the gram value.
fn select_mass_unit(grams: f64) -> (&'static str, f64) {
    let kg = grams / 1000.0;
    let oz = grams / GRAMS_PER_OZ;

    // Choose unit based on value size (culinary conventions)
    if kg >= 0.5 {
        ("kg", kg)
    } else if oz >= 1.0 {
        ("oz", oz)
    } else {
        ("g", grams)
    }
}

/// Select the most appropriate volume unit based on the milliliter value.
///
/// Uses culinary conventions: larger values use larger units.
fn select_volume_unit(ml: f64, input_mass_unit: &str) -> (&'static str, f64) {
    match input_mass_unit {
        // Kilograms → liters
        "kg" if ml >= 1000.0 => ("l", ml / 1000.0),

        // Use a size-appropriate unit for grams and small imperial quantities.
        "g" | "kg" | "oz" | "lb" => select_volume_unit_by_size(ml),

        _ => ("ml", ml),
    }
}

fn select_volume_unit_by_size(ml: f64) -> (&'static str, f64) {
    let cups = ml / ML_PER_CUP;
    let tbsp = ml / ML_PER_TBSP;
    let tsp = ml / ML_PER_TSP;

    if cups >= 0.25 {
        ("cup", cups)
    } else if tbsp >= 1.0 {
        ("tbsp", tbsp)
    } else if tsp >= 1.0 {
        ("tsp", tsp)
    } else {
        ("ml", ml)
    }
}

/// Normalize a string for comparison: lowercase, punctuation→spaces, singularize.
fn normalize_for_lookup(s: &str) -> String {
    let mut normalized: String = s
        .to_lowercase()
        .chars()
        .map(|c| {
            if c.is_ascii_punctuation() || c.is_whitespace() {
                ' '
            } else {
                c
            }
        })
        .collect();
    // Normalize multiple spaces
    normalized = normalized
        .split_whitespace()
        .collect::<Vec<&str>>()
        .join(" ");
    // Simple singularization: -ies → -y
    if normalized.ends_with("ies") {
        normalized.truncate(normalized.len() - 3);
        normalized.push('y');
    } else if normalized.ends_with("es") {
        normalized.truncate(normalized.len() - 2);
    } else if normalized.ends_with("s") && !normalized.ends_with("us") {
        normalized.truncate(normalized.len() - 1);
    }
    normalized
}

/// Build the density lookup table.
fn build_density_table() -> HashMap<String, f64> {
    let mut table = HashMap::new();

    // Volume weights are based on King Arthur Baking's ingredient chart:
    // https://www.kingarthurbaking.com/learn/ingredient-weight-chart
    // Store aliases in the same normalized form used by lookups.
    let mut add_cup = |grams: f64, names: &[&str]| {
        add_density(&mut table, grams / ML_PER_CUP, names);
    };

    add_cup(ML_PER_CUP, &["water"]);

    // Liquids, dairy, and spreads.
    add_cup(
        227.0,
        &[
            "milk",
            "fresh milk",
            "whole milk",
            "buttermilk",
            "heavy cream",
            "light cream",
            "half and half",
            "half-and-half",
            "cream",
            "yogurt",
            "plain yogurt",
            "sour cream",
            "cream cheese",
            "ricotta",
            "mascarpone",
        ],
    );
    add_cup(226.0, &["butter", "melted butter"]);
    add_cup(
        198.0,
        &[
            "vegetable oil",
            "neutral oil",
            "canola oil",
            "sunflower oil",
        ],
    );
    add_cup(200.0, &["olive oil"]);
    add_cup(176.0, &["ghee", "clarified butter"]);
    add_cup(226.0, &["coconut oil"]);
    add_cup(226.0, &["mayonnaise", "mayo"]);
    add_cup(270.0, &["peanut butter"]);
    add_cup(272.0, &["almond butter"]);
    add_cup(256.0, &["tahini", "tahini paste"]);
    add_cup(241.0, &["coconut milk"]);
    add_cup(114.0, &["coconut milk powder"]);
    add_cup(284.0, &["coconut cream"]);
    // USDA FoodData Central SR Legacy entry 174278 reports 18g per tablespoon.
    add_cup(18.0 * ML_PER_CUP / ML_PER_TBSP, &["soy sauce", "tamari"]);
    add_cup(21.0 * ML_PER_CUP / ML_PER_TBSP, &["honey"]);
    add_cup(312.0, &["maple syrup", "corn syrup"]);
    add_cup(336.0, &["agave syrup"]);
    add_cup(340.0, &["molasses"]);
    add_cup(340.0, &["jam", "preserves"]);
    add_cup(228.0, &["pizza sauce", "tomato sauce"]);
    add_cup(29.0 * ML_PER_CUP / (2.0 * ML_PER_TBSP), &["tomato paste"]);
    add_cup(
        14.0 * ML_PER_CUP / ML_PER_TBSP,
        &["lemon juice", "lime juice"],
    );
    add_cup(
        18.0 * ML_PER_CUP / ML_PER_TBSP,
        &["salt", "table salt", "fine salt", "fine sea salt"],
    );
    add_cup(
        8.0 * ML_PER_CUP / ML_PER_TBSP,
        &["diamond crystal kosher salt"],
    );
    add_cup(16.0 * ML_PER_CUP / ML_PER_TBSP, &["morton kosher salt"]);

    // Flours, grains, sugars, and baking staples.
    add_cup(
        120.0,
        &[
            "flour",
            "all purpose flour",
            "plain flour",
            "bread flour",
            "buckwheat flour",
            "glutinous rice flour",
        ],
    );
    add_cup(116.0, &["00 pizza flour"]);
    add_cup(113.0, &["self rising flour"]);
    add_cup(114.0, &["cake flour"]);
    add_cup(
        113.0,
        &[
            "whole wheat flour",
            "golden wheat flour",
            "sprouted wheat flour",
        ],
    );
    add_cup(
        112.0,
        &[
            "nonfat dry milk",
            "dried nonfat milk",
            "nonfat milk powder",
            "powdered milk",
            "milk powder",
            "dry milk",
        ],
    );
    add_cup(100.0, &["whole milk powder"]);
    add_cup(106.0, &["pastry flour", "rye flour", "white rye flour"]);
    add_cup(
        96.0,
        &[
            "whole wheat pastry flour",
            "graham flour",
            "almond flour",
            "toasted almond flour",
        ],
    );
    add_cup(84.0, &["almond meal"]);
    add_cup(85.0, &["chickpea flour", "barley flour"]);
    add_cup(92.0, &["oat flour"]);
    add_cup(128.0, &["brown rice flour", "coconut flour"]);
    add_cup(142.0, &["rice flour"]);
    add_cup(138.0, &["cornmeal", "whole cornmeal", "sorghum flour"]);
    add_cup(84.0, &["cocoa powder", "unsweetened cocoa"]);
    add_cup(163.0, &["semolina flour", "polenta"]);
    add_cup(113.0, &["tapioca starch", "tapioca flour"]);
    add_cup(110.0, &["quinoa flour"]);
    add_cup(198.0, &["rice", "long grain rice", "dry rice"]);
    add_cup(170.0, &["buckwheat"]);
    add_cup(177.0, &["quinoa", "whole quinoa"]);
    add_cup(184.0, &["cooked quinoa"]);
    add_cup(170.0, &["cooked brown rice"]);
    add_cup(213.0, &["pearled barley"]);
    add_cup(215.0, &["cooked barley"]);
    add_cup(152.0, &["bulgur"]);
    add_cup(
        89.0,
        &["oats", "rolled oats", "old fashioned oats", "quick oats"],
    );
    add_cup(113.0, &["king arthur rolled oats"]);
    add_cup(140.0, &["steel cut oats"]);
    add_cup(198.0, &["granulated sugar", "white sugar"]);
    add_cup(213.0, &["brown sugar"]);
    add_cup(113.0, &["powdered sugar", "confectioners sugar"]);
    add_cup(220.0, &["demerara sugar"]);
    add_cup(180.0, &["turbinado sugar", "raw sugar"]);
    add_cup(154.0, &["coconut sugar"]);
    add_cup(
        112.0,
        &["cornstarch", "corn starch", "cornflour", "maize starch"],
    );
    add_cup(152.0, &["potato starch"]);
    add_cup(4.0 * ML_PER_CUP / ML_PER_TSP, &["baking powder"]);
    add_cup(
        3.0 * ML_PER_CUP / (0.5 * ML_PER_TSP),
        &["baking soda", "bicarbonate of soda"],
    );
    add_cup(42.0 * 8.0, &["barley malt syrup"]);

    // Nuts, seeds, produce, and common additions.
    add_cup(96.0, &["almond flour"]);
    add_cup(142.0, &["whole almonds", "almonds", "peanuts", "hazelnuts"]);
    add_cup(113.0, &["cashews", "chopped walnuts"]);
    add_cup(128.0, &["whole walnuts"]);
    add_cup(105.0, &["pecans"]);
    add_cup(142.0, &["sesame seeds"]);
    add_cup(148.0, &["chia seeds"]);
    add_cup(140.0, &["flaxseed"]);
    add_cup(100.0, &["flax meal"]);
    add_cup(140.0, &["sunflower seeds"]);
    add_cup(149.0, &["sliced garlic", "peeled garlic"]);
    add_cup(28.0 * ML_PER_CUP / (2.0 * ML_PER_TBSP), &["minced garlic"]);
    add_cup(
        228.0,
        &["ginger", "fresh ginger", "ginger root", "sliced ginger"],
    );
    add_cup(
        142.0,
        &[
            "onion",
            "diced onion",
            "bell pepper",
            "carrot",
            "diced carrot",
        ],
    );
    add_cup(99.0, &["grated carrot"]);
    add_cup(64.0, &["scallions", "spring onions", "green onions"]);
    add_cup(227.0, &["pumpkin puree", "pumpkin purée", "mashed banana"]);
    add_cup(255.0, &["applesauce", "apple sauce"]);
    add_cup(113.0, &["sliced apple", "peeled apple"]);
    add_cup(170.0, &["diced peaches", "peeled peaches"]);
    add_cup(149.0, &["raisins"]);
    add_cup(170.0, &["chocolate chips", "chocolate"]);

    table
}

fn add_density(table: &mut HashMap<String, f64>, density: f64, names: &[&str]) {
    for name in names {
        table.insert(normalize_for_lookup(name), density);
    }
}

/// Get density hit for an ingredient name.
pub fn get_density(ingredient_name: &str) -> Option<DensityHit> {
    let table = DENSITY_TABLE.get_or_init(build_density_table);
    let normalized = normalize_for_lookup(ingredient_name);

    // Try exact match first
    if let Some(&density) = table.get(&normalized) {
        return Some(DensityHit {
            key: normalized,
            density,
        });
    }

    // Try suffix match (longest wins) - match against original normalized string
    let mut best_match: Option<(String, f64)> = None;
    for (key, density) in table {
        if normalized.ends_with(key)
            && key.len() > best_match.as_ref().map(|(k, _)| k.len()).unwrap_or(0)
        {
            best_match = Some((key.clone(), *density));
        }
    }

    best_match.map(|(key, density)| DensityHit { key, density })
}

/// Culinary rounding rules for converted values.
fn culinary_round(value: f64, unit: &str) -> f64 {
    match unit.to_lowercase().as_str() {
        // Small volumes: round to nearest 0.25 tsp
        "tsp" => {
            let v = value / 0.25;
            v.round() * 0.25
        }
        // tbsp: round to nearest 0.5 tbsp
        "tbsp" => {
            let v = value / 0.5;
            v.round() * 0.5
        }
        // cup: round to nearest 0.25 cup
        "cup" => {
            let v = value / 0.25;
            v.round() * 0.25
        }
        // Mass: retain gram precision for small amounts; coarsen as amounts grow.
        "g" => {
            if value < 20.0 {
                value.round()
            } else if value < 100.0 {
                (value / 5.0).round() * 5.0
            } else {
                (value / 10.0).round() * 10.0
            }
        }
        // kg: round to nearest 0.05 kg
        "kg" => {
            let v = value / 0.05;
            v.round() * 0.05
        }
        // oz: round to nearest 0.5 oz
        "oz" => {
            let v = value / 0.5;
            v.round() * 0.5
        }
        // lb: round to nearest 0.25 lb
        "lb" => {
            let v = value / 0.25;
            v.round() * 0.25
        }
        _ => value,
    }
}
