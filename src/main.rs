//! Binary crate: the Android entry point of the app.
//!
//! Deliberately thin — it initializes platform services and launches the
//! Dioxus UI ([`ui::App`]). All logic that can be tested on the host lives
//! in the library crate (`cooklang_client`), so the unit tests there run
//! without the GUI dependency tree (see Cargo.toml features).
mod ui;

/// Entry point: launch the Dioxus app ([`ui::App`]).
fn main() {
    dioxus::launch(ui::App);
}
