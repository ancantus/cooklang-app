//! Library crate holding the platform-independent application logic.
//!
//! Kept separate from the Dioxus binary so unit tests can run on the host
//! without the GUI/webview dependency tree (`cargo test --no-default-features`).

pub mod recipe_view;

#[cfg(feature = "app")]
pub mod auth;

pub mod repository;
pub mod timers;
pub mod units;
#[cfg(test)]
pub mod units_tests;
pub mod version;

/// Display mode for ingredient quantities.
///
/// - **Auto** (default): Show recipes as written, with conversions only when
///   the ingredient was originally in a different unit than the display mode.
/// - **Volume**: Show volume equivalents for ingredients with known densities.
/// - **Weight**: Show weight equivalents for ingredients with known densities.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum QuantityDisplayMode {
    #[default]
    Auto,
    Volume,
    Weight,
}

impl QuantityDisplayMode {
    /// All modes in display order, for rendering the mode switch.
    pub const ALL: [QuantityDisplayMode; 3] = [Self::Auto, Self::Volume, Self::Weight];

    /// Short label shown on the mode switch segment.
    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::Volume => "Volume",
            Self::Weight => "Weight",
        }
    }
}
