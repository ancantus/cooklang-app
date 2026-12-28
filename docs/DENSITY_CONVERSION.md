# Ingredient Density Conversion — Display-Equivalents Feature

Status: prep/spec, ready to implement. Recorded 2026-12-29.
Origin: brainstorm in `FEATURE_BRAINSTORM.md` (Feature area 1/2: density
table, generic fallback, culinary rounding). This slice is deliberately the
smallest useful piece: **display only, no file mutation, no editing.**

## Goal

When a recipe ingredient is authored by mass (e.g. `200 g` flour) or by volume
(e.g. `1 cup` flour), show a secondary equivalent in the other dimension in
the ingredient list, e.g.:

- `200 g` flour  →  `200 g (≈ 390 ml) flour`
- `1 cup` flour  →  `1 cup (≈ 120 g) flour`

The authored quantity always stays primary and unchanged. The equivalent is a
reading aid for cooks whose measuring habit differs from the recipe's.

## Non-goals (later slices)

- Metric↔imperial *primary* conversion and any units settings UI/toggle.
  (Brainstormed as a separate, later display-units slice; the conversion core
  built here will be reused by it.)
- Editing quantities, write-back to `.cook`, prep/step phases.
- Step inline quantities (`Item::InlineQuantity` has no ingredient context to
  look a density up against; ingredient mentions in steps carry no amount).
  v1 covers the ingredients list only — which is also where amounts matter
  most pre-cook.
- Temperatures (separate brainstorm item; temps live in prose, not quantities).

## Settled decisions (from brainstorm)

- Density comes from a **built-in ingredient density table**, accepting
  approximation.
- Ingredients missing from the table use a **generic fallback density of
  1.0 g/ml** (water-like), and the result is marked approximate.
- **Culinary rounding**: converted values snap to numbers a cook would use
  (e.g. 200°C→400°F style thinking applied to ml/g/cups).
- Density-derived equivalents are always shown with `≈`.

## Current code state (verified 2026-12-29)

- `cooklang` 0.19 ships a `Converter` with a bundled units file
  (mass/volume/time/temperature/length, metric + imperial, SI expansion,
  imperial fraction-fitting). **But this app disables it**: `Cargo.toml` uses
  `cooklang = { default-features = false, features = ["aisle"] }`, so
  `Converter::default()` is the *empty* converter (used in the parser at
  `src/repository.rs` `read_recipes` and for metadata times in `src/ui.rs`
  `RecipeDetail`).
- The bundled `Converter` converts **within** a physical quantity only
  (g→kg, ml→cup); cross-dimension (volume↔mass) returns
  `ConvertError::MixedQuantities`. Density bridging is our layer on top.
- Ingredient amounts render today as the `Quantity`'s `Display` at
  `src/ui.rs` (ingredients list, `ingredient-amount` span). No settings
  persistence for display preferences exists yet.
- `Quantity` values can be `Number` (regular or fraction), `Range`, or
  `Text`; unit is an optional free string. Only numeric/range values with a
  known mass/volume unit are convertible.

## Design

### New module: `src/units.rs` (library crate, host-testable like `timers.rs`)

Free of Dioxus so `cargo test --no-default-features` covers it.

```rust
/// Result of a density lookup for an ingredient name.
pub struct DensityHit {
    pub grams_per_ml: f64,
    pub approximate: bool, // true when the generic fallback was used
}

/// Display form for one authored quantity: authored text unchanged,
/// plus an optional opposite-dimension equivalent.
pub fn display_quantity(
    quantity: &Quantity,
    ingredient_name: &str,   // display_name(), raw name tried by caller/inside
) -> String;
```

- Registered in `src/lib.rs` next to `timers`/`repository`.
- Owns a single cached `Converter` (`OnceLock<Converter>`, from
  `Converter::bundled()` after enabling the feature) — never rebuilt per
  ingredient or per render. The parser and metadata-time code should reuse
  the same accessor instead of `Converter::default()`.

### Enabling the bundled converter

- `Cargo.toml`: add `"bundled_units"` to the `cooklang` features.
- Verify: host tests still pass (metadata `as_minutes` now has real time
  units — behaviour should only improve), Android build size/time acceptable.
- Parsing impact is minimal: the parser runs with `Extensions::RANGE_VALUES`
  only, so quantity *parsing* doesn't change; the converter mainly gains
  lookup/conversion ability (`find_unit`, `convert`).

### Conversion algorithm (per ingredient quantity)

1. Bail (return authored text only) when: value is `Text`, unit is missing,
   unit is unknown to the converter, unit is not mass or volume, or the
   ingredient is a recipe reference (`Ingredient.reference.is_some()`).
2. Convert within-dimension to the canonical bridge unit with exact ratios:
   mass → `g`, volume → `ml`
   (`Converter::convert(value, from, ConvertTo::Unit("g"|"ml"))`).
   Ranges convert both ends.
3. Bridge dimensions with density: `ml = g / grams_per_ml` (or inverse).
4. Convert the result to the **best-fit unit in the authored unit's system**
   (`ConvertTo::Best(system)`), where system comes from the authored unit's
   `Unit.system` (e.g. authored `g` → equivalent in ml/l; authored `cup` →
   equivalent in oz/lb; authored `oz` → cup/tbsp/tsp best fit).
5. Apply culinary rounding + formatting (below); prefix `≈`.
6. Never mutate the parsed recipe: clone the `Quantity` if conversion APIs
   need `&mut`, or use `Converter::convert`'s value-level API which doesn't.

### Density table

Static table in `units.rs`, keyed by canonical ingredient key with alias
lists. Values are g/ml (grams per millilitre), starter set below — **verify
each against one named source during implementation** (King Arthur Baking
ingredient weight chart is the natural single source) and keep the table
small and honest rather than comprehensive:

| Ingredient | g/ml | ≈ g per US cup | Aliases to match |
| --- | --- | --- | --- |
| water | 1.00 | 237 | stock, broth (approx) |
| milk | 1.03 | 245 | whole milk |
| butter | 0.96 | 227 | melted butter |
| olive oil / vegetable oil | 0.91–0.92 | 216–218 | sunflower oil, neutral oil |
| all-purpose flour | 0.51 | 120 | plain flour, AP flour |
| bread flour | 0.51 | 120 | strong flour |
| cake flour | 0.48 | 114 | |
| whole wheat flour | 0.48 | 113 | wholemeal flour |
| granulated sugar | 0.84 | 198 | caster sugar, white sugar |
| brown sugar | 0.90 | 213 | packed brown sugar |
| powdered sugar | 0.48 | 114 | icing sugar, confectioners' sugar |
| cocoa powder | 0.36 | 84 | |
| cornstarch | 0.47 | 112 | cornflour |
| rolled oats | 0.36 | 85 | old-fashioned oats |
| honey | 1.42 | 340 | |
| maple syrup | 1.36 | 319 | |
| table salt | 1.15 | 272 | sea salt, fine salt |
| rice (uncooked) | 0.78 | 185 | long-grain rice |

Fallback for anything else: `1.0 g/ml`, `approximate = true`. Because the
`≈` marker is shown for *all* density-derived equivalents, table hits and
fallback look identical in v1; the flag exists for later UI distinction.

### Ingredient name matching

Try, in order, for both `display_name()` and the raw `name`:

1. Full normalised name (lowercase, punctuation → spaces, collapsed spaces,
   naive singularisation per token: `-ies`→`-y`, strip `-es`/`-s`).
2. Suffix match against every alias (longest alias wins) — so
   "plain flour" matches alias "flour", while "flour tortillas" does **not**
   match (alias is a prefix, not suffix).
3. Generic fallback 1.0 g/ml.

No fuzzy/edit-distance matching in v1.

### Culinary rounding & formatting

Applied to the converted value, per target unit:

| Target unit | Rounding |
| --- | --- |
| g | <20 → 1; 20–100 → 5; ≥100 → 10 (198→200, 237→240 style) |
| kg | nearest 0.05, trim trailing zeros |
| oz / lb | nearest 1/4, mixed-fraction display (`7 1/4 oz`) |
| ml | <100 → 5; ≥100 → 10 |
| l | nearest 0.05, trim zeros |
| cup / tbsp / tsp | nearest 1/4, mixed-fraction display (`1 1/3 cup`) |
| ranges | round both ends; if both round to the same value, show one value |

Notes: prefer `cooklang`'s fraction-fitting (`Quantity::convert` to
`Best(system)` already fraction-fits imperial units per the bundled config)
and only add rounding where the converter doesn't. Separator between the
authored amount and equivalent: `≈` directly before the equivalent
(`200 g (≈ 400 ml)`), rendered in a muted `.ingredient-equivalent` span.

### UI integration (only surface in v1)

- `src/ui.rs` ingredients list: replace the plain
  `ingredient.quantity...to_string()` with
  `units::display_quantity(quantity, &ingredient.display_name()...)`
  (and raw-name fallback inside), keeping authored text first.
- One CSS class `ingredient-equivalent` (muted) in `assets/main.css`.
- No new screens, settings, or toggles in this slice.

## Tests (host, in `src/units.rs`)

- Lookups: exact, alias, suffix ("plain flour"), plural ("rolled oats"
  singularised carefully — alias list must carry the plural form), and
  non-matches ("flour tortillas" → fallback, not flour density).
- Conversions (with the shipped table values as fixtures):
  - `120 g` flour → `≈ 240 ml` (within rounding tolerance)
  - `1 cup` all-purpose flour → `≈ 120 g`
  - `500 ml` milk → `≈ 520 g` after culinary rounding (515 g exact, table density 1.03) — asserts table, not fallback
  - unknown bulk ingredient, e.g. `200 g` quinoa → fallback 1.0 → `≈ 200 ml`
  - imperial authored: `8 oz` flour → volume equivalent in cups/tbsp best-fit
  - range: `100–200 g` sugar → both ends converted
- Non-conversions (authored text returned verbatim): unitless counts
  (`3` eggs), unknown units (`2 cloves`, `1 bunch`), text quantities
  (`a pinch`), time/length/temperature units, recipe references.
- Immutability: the parsed `Quantity` displays identically before/after.

## Manual verification

- Emulator: connect any public repo with cup-based and gram-based recipes
  (or a scratch local repo pushed to a test GitHub repo) and eyeball the
  ingredient list against hand conversions for flour, sugar, butter, oil.
- Large/tiny quantity sanity: `5 g` salt → ~5 ml (1 tsp) territory;
  `1 kg` flour → ~2 l.

## Acceptance criteria

- Mass/volume ingredients show a plausible `≈` equivalent; everything else
  renders exactly as today.
- No `.cook` file, parsed recipe, or persisted state is mutated by display.
- `cargo test --no-default-features` covers the module; Android debug build
  succeeds with `bundled_units` enabled.
- 5-real-meals trial is *not* required for this slice (display-only,
  reversible), but equivalents noticed as wrong during cooking are worth a
  note — they usually mean a missing/wrong table entry.

## Open decisions for the owner (defaults proposed)

1. **Always show vs setting**: proposal — always show in v1; a show/hide
   preference rides along with the later display-units settings slice.
2. **Equivalent unit system**: proposal — authored unit's system (g→ml/l,
   cup↔oz/lb). Alternative: always metric ml/g.
3. **Generic fallback scope**: proposal — any mass/volume quantity with an
   unknown ingredient (marker `≈` covers honesty); countable items are
   already excluded by their unit (cloves/bunch/whole don't convert).

## Risks / notes

- Bundled units are English names + universal SI symbols; agent-produced
  recipes in metric symbols (g/ml/kg/l) are covered. Odd spellings
  ("grammes", "gms") will miss `find_unit` and simply not convert — an
  alias-extension layer on the `ConverterBuilder` is a follow-up if real
  recipes need it.
- Density is preparation-dependent (packed vs spooned brown sugar, sifted
  vs scooped flour). The `≈` marker is the mitigation; do not over-engineer.
- Enabling `bundled_units` also makes `Converter::default()` non-empty
  everywhere it's used (parser, metadata times) — re-run the full smoke
  test from `README.md` after the Cargo change.
- This module is the future foundation for: metric/imperial primary
  display, prep-phase totals, and mixed-unit write-back normalisation in
  the editing feature ("convert to the total's unit" in `FEATURE_BRAINSTORM.md`).
