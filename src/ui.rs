use std::path::PathBuf;
use std::time::Duration;

use cooklang::{
    Content, Converter, CooklangParser, Extensions, Item, Quantity, Recipe, metadata::StdKey,
};
use dioxus::prelude::*;

use cooklang_client::repository::{Collection, RecipeFile};
use cooklang_client::timers::TimerEntry;
use cooklang_client::{repository, timers};

#[derive(Default)]
struct BrowserState {
    collection: Option<Collection>,
    repository_input: String,
    search: String,
    selected_recipe: Option<PathBuf>,
    loading: bool,
    stale: bool,
    error: Option<String>,
    update_available: bool,
    update_checking: bool,
    list_check_started: bool,
    refresh_generation: u64,
}

impl BrowserState {
    fn load() -> Self {
        match repository::load_saved_collection() {
            Ok(Some(collection)) => Self {
                repository_input: collection.url.clone(),
                collection: Some(collection),
                stale: true,
                ..Self::default()
            },
            Ok(None) => Self::default(),
            Err(error) => Self {
                error: Some(error),
                ..Self::default()
            },
        }
    }
}

// --- Recipe timers -----------------------------------------------------------
//
// Timers are global so they keep counting across screens and outlive the
// recipe they were started from. The tick signal is bumped while any timer is
// counting down; components read it to keep their countdowns live. All state
// is wall-clock based, so backgrounding the app and coming back later leaves
// every countdown correct.

/// Timers started from any recipe, persisted so an app kill loses nothing.
static ACTIVE_TIMERS: GlobalSignal<Vec<TimerEntry>> = Signal::global(load_active_timers);
/// Bumped while timers are counting down to re-render live countdowns.
static TIMER_TICK: GlobalSignal<u64> = Signal::global(|| 0u64);
/// A timer tapped in a step that has no authored (or usable) duration.
static TIMER_PROMPT: GlobalSignal<Option<TimerPrompt>> = Signal::global(|| None);

#[derive(Clone, PartialEq)]
struct TimerPrompt {
    id: String,
    recipe_title: String,
    label: String,
}

fn load_active_timers() -> Vec<TimerEntry> {
    let mut entries = timers::load_timers();
    let saved_count = entries.len();
    entries.retain(|entry| !entry.notified);
    if entries.len() != saved_count {
        if let Err(error) = timers::save_timers(&entries) {
            eprintln!("Removing announced timers from storage failed: {error}");
        }
    }
    entries
}

fn persist_timers() {
    let snapshot = ACTIVE_TIMERS.read().clone();
    if let Err(error) = timers::save_timers(&snapshot) {
        eprintln!("Saving timers failed: {error}");
    }
}

fn set_timer_prompt(prompt: Option<TimerPrompt>) {
    TIMER_PROMPT.with_mut(|current| *current = prompt);
}

/// Start (or restart) a timer with a fresh countdown of `total_secs`.
fn timer_start(
    id: String,
    recipe_title: String,
    label: String,
    total_secs: u64,
    range_early_at_secs: Option<u64>,
) {
    let now = timers::now_ms();
    ACTIVE_TIMERS.with_mut(|list| {
        if let Some(entry) = list.iter_mut().find(|entry| entry.id == id) {
            *entry = TimerEntry::start_with_range_at(
                &id,
                &recipe_title,
                &label,
                total_secs,
                range_early_at_secs,
                now,
            );
        } else {
            list.push(TimerEntry::start_with_range_at(
                &id,
                &recipe_title,
                &label,
                total_secs,
                range_early_at_secs,
                now,
            ));
        }
    });
    persist_timers();
}

/// Pause a counting timer or resume a paused one.
fn timer_toggle_pause(id: String) {
    let now = timers::now_ms();
    ACTIVE_TIMERS.with_mut(|list| {
        if let Some(entry) = list.iter_mut().find(|entry| entry.id == id) {
            match entry.deadline_ms {
                Some(deadline) if deadline > now => {
                    entry.paused_remaining_secs = entry.remaining_secs(now);
                    entry.deadline_ms = None;
                    entry.paused_range_remaining_secs = if entry.range_early_notified {
                        None
                    } else {
                        entry.range_early_deadline_ms.map(|deadline| {
                            u64::try_from(deadline.saturating_sub(now).div_ceil(1000)).unwrap_or(0)
                        })
                    };
                    entry.range_early_deadline_ms = None;
                }
                // Finished timers stay finished; pausing would hide that.
                Some(_) => {}
                None => {
                    if entry.paused_remaining_secs > 0 {
                        entry.deadline_ms =
                            Some(now + u128::from(entry.paused_remaining_secs) * 1000);
                        entry.paused_remaining_secs = 0;
                        if !entry.range_early_notified {
                            entry.range_early_deadline_ms = entry
                                .paused_range_remaining_secs
                                .take()
                                .map(|secs| now + u128::from(secs) * 1000);
                        }
                    }
                }
            }
        }
    });
    persist_timers();
}

/// Give a timer one more minute: extends a counting countdown, wakes a paused
/// one by a minute, or restarts a finished one for sixty seconds.
fn timer_add_minute(id: String) {
    let now = timers::now_ms();
    ACTIVE_TIMERS.with_mut(|list| {
        if let Some(entry) = list.iter_mut().find(|entry| entry.id == id) {
            match entry.deadline_ms {
                Some(deadline) if deadline > now => {
                    entry.deadline_ms = Some(deadline + 60_000);
                    entry.total_secs += 60;
                }
                Some(_) => {
                    entry.deadline_ms = Some(now + 60_000);
                    entry.total_secs = 60;
                    entry.range_early_at_secs = None;
                    entry.range_early_deadline_ms = None;
                    entry.paused_range_remaining_secs = None;
                    entry.range_early_notified = false;
                    entry.notified = false;
                }
                None => {
                    entry.paused_remaining_secs += 60;
                    entry.total_secs += 60;
                }
            }
        }
    });
    persist_timers();
}

/// Reset a timer to its full authored duration and start it again.
fn timer_restart(id: String) {
    let now = timers::now_ms();
    ACTIVE_TIMERS.with_mut(|list| {
        if let Some(entry) = list.iter_mut().find(|entry| entry.id == id) {
            entry.deadline_ms = Some(now + u128::from(entry.total_secs) * 1000);
            entry.paused_remaining_secs = 0;
            entry.range_early_deadline_ms = entry
                .range_early_at_secs
                .map(|secs| now + u128::from(secs) * 1000);
            entry.paused_range_remaining_secs = None;
            entry.range_early_notified = false;
            entry.notified = false;
        }
    });
    persist_timers();
}

/// Remove a timer entirely.
fn timer_cancel(id: String) {
    ACTIVE_TIMERS.with_mut(|list| list.retain(|entry| entry.id != id));
    persist_timers();
}

/// Keep countdowns ticking and announce timers that finish while open.
///
/// The app is suspended between ticks, so polling at 500 ms only matters while
/// a countdown is live; otherwise the loop idles at 2 s and still catches a
/// timer finishing (for the completion beep) without draining the battery.
fn start_timer_ticker() {
    use_effect(move || {
        dioxus::core::spawn_forever(async move {
            loop {
                let now = timers::now_ms();
                let (early_chimes, final_chimes) =
                    ACTIVE_TIMERS
                        .read()
                        .iter()
                        .fold((0, 0), |(early, final_count), entry| {
                            (
                                early + if entry.is_range_early_due(now) { 1 } else { 0 },
                                final_count
                                    + if entry.is_finished(now) && !entry.notified {
                                        1
                                    } else {
                                        0
                                    },
                            )
                        });
                let chimes = early_chimes + final_chimes;
                if chimes > 0 {
                    announce_finished_timer(chimes);
                    ACTIVE_TIMERS.with_mut(|entries| {
                        for entry in entries.iter_mut() {
                            if entry.is_range_early_due(now) {
                                entry.range_early_notified = true;
                                entry.range_early_deadline_ms = None;
                                entry.paused_range_remaining_secs = None;
                            }
                            if entry.is_finished(now) {
                                entry.notified = true;
                            }
                        }
                    });
                    persist_timers();
                }
                let counting = ACTIVE_TIMERS
                    .read()
                    .iter()
                    .any(|entry| entry.is_counting(now));
                if counting {
                    *TIMER_TICK.write() += 1;
                }
                tokio::time::sleep(if counting {
                    Duration::from_millis(500)
                } else {
                    Duration::from_secs(2)
                })
                .await;
            }
        });
    });
}

/// Best-effort completion beep through the WebView; silent when blocked.
fn announce_finished_timer(chimes: usize) {
    let script = r#"(function () {
            try {
                var Context = window.AudioContext || window.webkitAudioContext;
                if (!Context) { return; }
                var context = new Context();
                var oscillator = context.createOscillator();
                var gain = context.createGain();
                oscillator.type = "sine";
                oscillator.frequency.value = 880;
                oscillator.connect(gain);
                gain.connect(context.destination);
                var chimes = __CHIMES__;
                for (var i = 0; i < chimes; i++) {
                    var start = context.currentTime + i * 0.9;
                    gain.gain.setValueAtTime(0, start);
                    gain.gain.linearRampToValueAtTime(0.25, start + 0.03);
                    gain.gain.setValueAtTime(0.25, start + 0.35);
                    gain.gain.linearRampToValueAtTime(0, start + 0.48);
                }
                oscillator.start();
                setTimeout(function () {
                    try { oscillator.stop(); context.close(); } catch (error) {}
                }, chimes * 900);
            } catch (error) {}
        })();"#
        .replace("__CHIMES__", &chimes.to_string());
    dioxus::document::eval(&script);
}

#[component]
pub fn App() -> Element {
    let mut state = use_signal(BrowserState::load);
    let snapshot = state.read();
    start_timer_ticker();
    let prompt = TIMER_PROMPT.read().clone();

    rsx! {
        style { {include_str!("../assets/main.css")} }
        main { class: "app-shell",
            header { class: "app-header",
                div { class: "brand-mark", "C" }
                div {
                    p { class: "eyebrow", "COOKLANG COLLECTION" }
                    h1 { "Cooklang" }
                }
            }

            if let Some(error) = snapshot.error.as_ref() {
                section { class: "notice notice-error", role: "alert",
                    strong { "Something went wrong" }
                    p { "{error}" }
                }
            }

            if let Some(collection) = snapshot.collection.as_ref() {
                if let Some(selected_path) = snapshot.selected_recipe.as_ref() {
                    RecipeDetail {
                        recipe: collection.recipes.iter().find(|recipe| &recipe.path == selected_path).cloned(),
                        on_back: move |_| state.write().selected_recipe = None,
                    }
                } else {
                    CollectionBrowser {
                        collection: collection.clone(),
                        search: snapshot.search.clone(),
                        loading: snapshot.loading,
                        stale: snapshot.stale,
                        update_available: snapshot.update_available,
                        update_checking: snapshot.update_checking,
                        on_search: move |value| state.write().search = value,
                        on_refresh: move |_| refresh_collection(state),
                        on_disconnect: move |_| disconnect_collection(state),
                        on_select: move |path| state.with_mut(|state| {
                            state.selected_recipe = Some(path);
                            state.list_check_started = false;
                        }),
                        on_check_updates: move |_| check_collection_updates(state),
                    }
                }
            } else {
                RepositorySetup {
                    input: snapshot.repository_input.clone(),
                    loading: snapshot.loading,
                    on_input: move |value| state.write().repository_input = value,
                    on_connect: move |_| connect_collection(state),
                }
            }
        }

        if let Some(prompt) = prompt {
            TimerPromptModal { key: "{prompt.id}", prompt }
        }
    }
}

#[component]
fn RepositorySetup(
    input: String,
    loading: bool,
    on_input: EventHandler<String>,
    on_connect: EventHandler<()>,
) -> Element {
    rsx! {
        section { class: "welcome-card",
            span { class: "section-label", "YOUR COOKBOOK" }
            h2 { "Bring your recipes together." }
            p { class: "muted-copy", "Connect a public GitHub repository to browse your Cooklang recipes." }
            form { class: "connect-form", onsubmit: move |event| { event.prevent_default(); on_connect.call(()); },
                label { r#for: "repository-url", "GitHub repository" }
                input {
                    id: "repository-url",
                    r#type: "text",
                    inputmode: "url",
                    autocapitalize: "off",
                    spellcheck: false,
                    placeholder: "https://github.com/owner/recipes",
                    value: input.clone(),
                    oninput: move |event| on_input.call(event.value()),
                    disabled: loading,
                }
                button { class: "primary-button", r#type: "submit", disabled: loading || input.trim().is_empty(),
                    if loading { "Connecting…" } else { "Connect repository" }
                }
                p { class: "helper-copy", "Your checkout stays on this device. Public repositories are supported in this prototype." }
            }
        }
    }
}

#[component]
fn CollectionBrowser(
    collection: Collection,
    search: String,
    loading: bool,
    stale: bool,
    update_available: bool,
    update_checking: bool,
    on_search: EventHandler<String>,
    on_refresh: EventHandler<MouseEvent>,
    on_disconnect: EventHandler<MouseEvent>,
    on_select: EventHandler<PathBuf>,
    on_check_updates: EventHandler<()>,
) -> Element {
    use_effect(move || on_check_updates.call(()));

    let query = search.trim().to_lowercase();
    let recipes = collection
        .recipes
        .iter()
        .filter(|recipe| {
            query.is_empty()
                || recipe.title.to_lowercase().contains(&query)
                || recipe_tags(recipe)
                    .as_ref()
                    .is_some_and(|tags| tags.iter().any(|tag| tag.to_lowercase().contains(&query)))
        })
        .map(|recipe| {
            let duplicate_title = collection
                .recipes
                .iter()
                .filter(|candidate| candidate.title.eq_ignore_ascii_case(&recipe.title))
                .count()
                > 1;
            (recipe.clone(), duplicate_title, recipe.path.clone())
        })
        .collect::<Vec<_>>();

    rsx! {
        section { class: "collection-heading",
            div {
                span { class: "section-label", "YOUR COOKBOOK" }
                h2 { "Recipes" }
                p { class: "repository-path", "{collection.url}" }
            }
            div { class: "collection-actions",
                button { class: "secondary-button", onclick: move |event| on_refresh.call(event), disabled: loading,
                    if loading { "Refreshing…" } else { "Refresh" }
                }
                button { class: "quiet-button", onclick: move |event| on_disconnect.call(event), disabled: loading, "Disconnect" }
            }
        }

        if stale {
            section { class: "notice notice-stale",
                span { class: "status-dot" }
                p {
                    if loading && update_available { "New changes found. Downloading recipes…" }
                    else if update_available { "New changes are available. Tap Refresh to update your recipes." }
                    else if update_checking { "Checking GitHub for updates…" }
                    else { "Showing the last saved collection. Refresh to check for updates." }
                }
            }
        }

        section { class: "recipe-browser",
            div { class: "search-box",
                span { class: "search-icon", "⌕" }
                input {
                    r#type: "search",
                    placeholder: "Search recipes or tags",
                    value: search,
                    oninput: move |event| on_search.call(event.value()),
                }
            }

            if collection.recipes.is_empty() {
                EmptyState {
                    title: "No recipes found yet",
                    detail: "This repository has no .cook files. Add recipes anywhere in the repository, then refresh.",
                }
            } else if recipes.is_empty() {
                EmptyState {
                    title: "No matching recipes",
                    detail: "Try another title or tag.",
                }
            } else {
                div { class: "recipe-list",
                    for (recipe, duplicate_title, path) in recipes {
                        RecipeRow {
                            recipe,
                            duplicate_title,
                            onclick: move |_| on_select.call(path.clone()),
                        }
                    }
                }
            }
            if !loading && collection.recipes.is_empty() {
                p { class: "empty-footnote", "The repository is connected and ready for your recipes." }
            }
        }
    }
}

#[component]
fn RecipeRow(
    recipe: RecipeFile,
    duplicate_title: bool,
    onclick: EventHandler<MouseEvent>,
) -> Element {
    let tags = recipe_tags(&recipe);
    let time = recipe_time(&recipe);
    rsx! {
        button { class: "recipe-row", onclick: move |event| onclick.call(event),
            div { class: "recipe-row-main",
                h3 { "{recipe.title}" }
                if duplicate_title {
                    p { class: "recipe-file-path", "{recipe.path.display()}" }
                }
                if let Some(tags) = tags {
                    div { class: "tag-list",
                        for tag in tags { span { class: "tag", "{tag}" } }
                    }
                }
            }
            if let Some(time) = time {
                span { class: "recipe-time", "◷ {time} min" }
            }
            span { class: "row-chevron", "›" }
        }
    }
}

#[component]
fn EmptyState(title: &'static str, detail: &'static str) -> Element {
    rsx! {
        div { class: "empty-state",
            span { class: "empty-icon", "✳" }
            h3 { "{title}" }
            p { "{detail}" }
        }
    }
}

#[component]
fn RecipeDetail(recipe: Option<RecipeFile>, on_back: EventHandler<MouseEvent>) -> Element {
    let Some(recipe_file) = recipe else {
        return rsx! {
            button { id: "recipe-back-button", class: "quiet-button back-button", onclick: move |event| on_back.call(event), "‹ Back to recipes" }
            EmptyState { title: "Recipe unavailable", detail: "Go back to the collection and open another recipe." }
        };
    };

    let parsed = recipe_file.recipe.as_ref().ok();
    // Reading both signals subscribes the detail view to timer mutations and
    // to the half-second tick, keeping inline countdowns and chips live.
    let _tick = TIMER_TICK.read();
    let timers_snapshot = ACTIVE_TIMERS.read().clone();
    let finished_timers = timers_snapshot
        .iter()
        .filter(|entry| entry.is_finished(timers::now_ms()))
        .cloned()
        .collect::<Vec<_>>();
    let recipe_path = recipe_file.path.display().to_string();
    let recipe_title = recipe_file.title.clone();

    let (tags, description, servings, prep_time, cook_time, total_time) = parsed
        .map(|recipe| {
            let converter = Converter::default();
            (
                recipe.metadata.tags().map(|tags| {
                    tags.into_iter()
                        .map(|tag| tag.into_owned())
                        .collect::<Vec<_>>()
                }),
                recipe.metadata.description().map(str::to_owned),
                recipe.metadata.servings().map(|value| value.to_string()),
                recipe.metadata.get(StdKey::PrepTime).and_then(|value| {
                    cooklang::metadata::CooklangValueExt::as_minutes(value, &converter)
                }),
                recipe.metadata.get(StdKey::CookTime).and_then(|value| {
                    cooklang::metadata::CooklangValueExt::as_minutes(value, &converter)
                }),
                recipe.metadata.time(&converter).map(|value| value.total()),
            )
        })
        .unwrap_or_default();

    rsx! {
        button { id: "recipe-back-button", class: "quiet-button back-button", onclick: move |event| on_back.call(event), "‹ Back to recipes" }
        section { class: "detail-page",
            header { class: "detail-heading",
                p { class: "section-label", "RECIPE" }
                h2 { "{recipe_file.title}" }
                p { class: "recipe-file-path", "{recipe_file.path.display()}" }
                if let Some(tags) = tags {
                    div { class: "tag-list detail-tags",
                        for tag in tags { span { class: "tag", "{tag}" } }
                    }
                }
                if let Some(description) = description {
                    p { class: "recipe-description", "{description}" }
                }
                div { class: "metadata-strip",
                    if let Some(servings) = servings { span { "Serves {servings}" } }
                    if let Some(time) = prep_time { span { "Prep {time} min" } }
                    if let Some(time) = cook_time { span { "Cook {time} min" } }
                    if let Some(time) = total_time { span { class: "metadata-total", "Total {time} min" } }
                }
            }

            // Finished timers announce themselves until they are dismissed.
            for entry in finished_timers {
                div { class: "notice notice-done",
                    span { class: "done-bell", "⏰" }
                    div {
                        p { "“{entry.label}” ({entry.recipe_title}) finished." }
                        button { class: "quiet-button notice-done-dismiss", onclick: move |_| timer_cancel(entry.id.clone()), "Dismiss" }
                    }
                }
            }

            if let Some(parsed) = parsed {
                if !parsed.ingredients.is_empty() {
                    section { class: "detail-section ingredients-section",
                        h3 { "Ingredients" }
                        ul { class: "ingredient-list",
                            for ingredient in parsed.ingredients.iter().filter(|ingredient| ingredient.modifiers().should_be_listed()) {
                                li {
                                    span { class: "ingredient-amount", "{ingredient.quantity.as_ref().map(ToString::to_string).unwrap_or_default()}" }
                                    span { class: "ingredient-name", "{ingredient.display_name()}" }
                                    if let Some(note) = ingredient.note.as_ref() { span { class: "ingredient-note", "{note}" } }
                                    if ingredient.modifiers().is_optional() { span { class: "optional-label", "optional" } }
                                }
                            }
                        }
                    }
                }

                section { class: "detail-section method-section",
                    h3 { "Method" }
                    for section in parsed.sections.iter() {
                        if let Some(name) = section.name.as_ref() { h4 { class: "method-subheading", "{name}" } }
                        ol { class: "method-steps",
                            for content in section.content.iter() {
                                if let Content::Step(step) = content {
                                    li { class: "method-step",
                                        for item in step.items.iter() {
                                            {render_step_item(parsed, &recipe_path, &recipe_title, item, &timers_snapshot)}
                                        }
                                    }
                                }
                            }
                        }
                    }
                }

                for section in parsed.sections.iter() {
                    for content in section.content.iter() {
                        if let Content::Text(text) = content {
                            if !text.trim().is_empty() {
                                aside { class: "recipe-note",
                                    span { class: "note-label", "NOTE" }
                                    p {
                                        for segment in note_segments(text) {
                                            if let NoteSegment::Link { href, label } = &segment {
                                                a { href: href.clone(), "{label}" }
                                            } else if let NoteSegment::Text(value) = &segment {
                                                "{value}"
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            } else {
                if let Err(error) = &recipe_file.recipe {
                    div { class: "notice notice-error", role: "alert",
                        strong { "This recipe could not be fully parsed." }
                        p { "{error}" }
                        p { "The original source is shown below so no authored text is lost." }
                    }
                }
                pre { class: "source-fallback", "{recipe_file.source}" }
            }
        }

        TimerBar {}
    }
}

/// Render one step item as text or, for timers, as a tappable pill.
///
/// Tapping starts the timer with its authored duration; a timer without a
/// usable duration opens the duration prompt instead. While a timer is
/// counting or paused, tapping does nothing — its controls live on the chip in
/// the timer bar. Tapping a finished timer restarts it.
fn render_step_item(
    recipe: &Recipe,
    recipe_path: &str,
    recipe_title: &str,
    item: &Item,
    timers_snapshot: &[TimerEntry],
) -> Element {
    match item {
        Item::Timer { index } => {
            let Some(timer) = recipe.timers.get(*index) else {
                return rsx! {};
            };
            let id = format!("{recipe_path}#{index}");
            let label = timer.name.clone().unwrap_or_else(|| "Timer".to_owned());
            let recipe_title = recipe_title.to_owned();
            let authored_secs = timers::timer_duration_secs(timer.quantity.as_ref());
            let range_early_secs = timers::timer_range_early_secs(timer.quantity.as_ref());
            let entry = timers_snapshot.iter().find(|entry| entry.id == id).cloned();
            let now = timers::now_ms();
            let (display, state_class) = match &entry {
                Some(entry) if entry.is_finished(now) => ("done".to_owned(), "inline-timer-done"),
                Some(entry) if entry.is_paused() => (
                    timers::format_countdown(entry.paused_remaining_secs),
                    "inline-timer-paused",
                ),
                Some(entry) => (
                    timers::format_countdown(entry.remaining_secs(now)),
                    "inline-timer-running",
                ),
                None => (
                    authored_secs
                        .map(timers::format_countdown)
                        .unwrap_or_else(|| "set time".to_owned()),
                    "inline-timer-idle",
                ),
            };
            rsx! {
                button {
                    class: "inline-timer {state_class}",
                    onclick: move |_| match &entry {
                        Some(entry) if entry.is_finished(timers::now_ms()) => timer_restart(id.clone()),
                        Some(_) => {}
                        None => match authored_secs {
                            Some(secs) => timer_start(
                                id.clone(),
                                recipe_title.clone(),
                                label.clone(),
                                secs,
                                range_early_secs,
                            ),
                            None => set_timer_prompt(Some(TimerPrompt {
                                id: id.clone(),
                                recipe_title: recipe_title.clone(),
                                label: label.clone(),
                            })),
                        },
                    },
                    "⏱ {label} · {display}"
                }
            }
        }
        other => rsx! { "{render_item_fragment(recipe, other)}" },
    }
}

/// Plain-text fragment for every non-timer step item.
fn render_item_fragment(recipe: &Recipe, item: &Item) -> String {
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
fn render_note_text(text: &str) -> String {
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
const NOTE_PARSE_ERROR: &str = "⚠ This note could not be parsed.";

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
enum NoteSegment {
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
fn note_segments(text: &str) -> Vec<NoteSegment> {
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

/// Docked strip of every active timer, shown while a recipe is open.
#[component]
fn TimerBar() -> Element {
    // Components do not automatically rerender when their parent reads this
    // global signal, so subscribe the dock directly to the countdown ticker.
    let _tick = TIMER_TICK.read();
    let timers_snapshot = ACTIVE_TIMERS.read().clone();
    if timers_snapshot.is_empty() {
        return rsx! {};
    }
    let now = timers::now_ms();
    rsx! {
        div { class: "timer-bar", id: "timer-bar",
            for entry in timers_snapshot {
                TimerChip { key: "{entry.id}", entry, now }
            }
        }
    }
}

/// One timer chip with its countdown and full controls.
#[component]
fn TimerChip(entry: TimerEntry, now: u128) -> Element {
    let id = entry.id.clone();
    let pause_id = id.clone();
    let add_minute_id = id.clone();
    let restart_id = id.clone();
    let cancel_id = id;
    let finished = entry.is_finished(now);
    let paused = entry.is_paused();
    let time_text = if finished {
        "✓ done".to_owned()
    } else if paused {
        timers::format_countdown(entry.paused_remaining_secs)
    } else {
        timers::format_countdown(entry.remaining_secs(now))
    };
    let state_class = if finished {
        "chip-done"
    } else if paused {
        "chip-paused"
    } else {
        "chip-running"
    };
    let range_color_class = if entry.range_early_at_secs.is_some()
        && (entry.range_early_notified || entry.is_range_early_due(now))
    {
        "timer-range-orange"
    } else {
        "timer-range-green"
    };
    let remaining_secs = if finished {
        0
    } else if paused {
        entry.paused_remaining_secs
    } else {
        entry.remaining_secs(now)
    };
    let progress = if entry.total_secs == 0 {
        100.0
    } else {
        (1.0 - remaining_secs as f64 / entry.total_secs as f64).clamp(0.0, 1.0) * 100.0
    };
    rsx! {
        div {
            class: "timer-chip {state_class} {range_color_class}",
            style: "--timer-progress: {progress}%",
            div { class: "timer-chip-main",
                span { class: "timer-chip-time", "{time_text}" }
                span { class: "timer-chip-label", "{entry.label}" }
                span { class: "timer-chip-sub", "{entry.recipe_title}" }
            }
            div { class: "timer-chip-actions",
                if !finished {
                    button {
                        class: "chip-button",
                        title: if paused { "Resume" } else { "Pause" },
                        onclick: move |_| timer_toggle_pause(pause_id.clone()),
                        if paused { "▶" } else { "⏸" }
                    }
                }
                button { class: "chip-button", title: "Add one minute", onclick: move |_| timer_add_minute(add_minute_id.clone()), "+1′" }
                button { class: "chip-button", title: "Restart", onclick: move |_| timer_restart(restart_id.clone()), "↺" }
                button { class: "chip-button", title: "Remove timer", onclick: move |_| timer_cancel(cancel_id.clone()), "✕" }
            }
        }
    }
}

/// Ask for a duration when a tapped timer has none the app can use.
#[component]
fn TimerPromptModal(prompt: TimerPrompt) -> Element {
    let mut minutes_input = use_signal(String::new);
    let entered = minutes_input
        .read()
        .trim()
        .parse::<f64>()
        .ok()
        .map(|minutes| (minutes * 60.0).round() as u64)
        .filter(|secs| *secs > 0);
    rsx! {
        div { class: "timer-modal",
            onclick: move |_| set_timer_prompt(None),
            div { class: "timer-modal-card",
                onclick: move |event| event.stop_propagation(),
                h3 { "Set “{prompt.label}”" }
                p { class: "timer-modal-hint",
                    "This timer has no duration in the recipe. How long should it run?"
                }
                input {
                    r#type: "number",
                    inputmode: "decimal",
                    min: "0",
                    step: "any",
                    placeholder: "Minutes, e.g. 10",
                    value: minutes_input.read().clone(),
                    oninput: move |event| minutes_input.set(event.value()),
                    autofocus: true,
                }
                div { class: "timer-modal-actions",
                    button { class: "quiet-button", onclick: move |_| set_timer_prompt(None), "Cancel" }
                    button {
                        class: "primary-button",
                        disabled: entered.is_none(),
                        onclick: move |_| {
                            if let Some(secs) = entered {
                                timer_start(
                                    prompt.id.clone(),
                                    prompt.recipe_title.clone(),
                                    prompt.label.clone(),
                                    secs,
                                    None,
                                );
                                set_timer_prompt(None);
                            }
                        },
                        "Start timer"
                    }
                }
            }
        }
    }
}

fn connect_collection(state: Signal<BrowserState>) {
    let url = state.read().repository_input.clone();
    run_collection_operation(state, move || repository::connect_or_refresh(&url));
}

fn refresh_collection(state: Signal<BrowserState>) {
    if state.read().loading {
        return;
    }
    let Some(url) = state
        .read()
        .collection
        .as_ref()
        .map(|collection| collection.url.clone())
    else {
        return;
    };
    run_collection_operation(state, move || repository::connect_or_refresh(&url));
}

fn check_collection_updates(mut state: Signal<BrowserState>) {
    if state.read().list_check_started {
        return;
    }
    state.with_mut(|state| state.list_check_started = true);
    let Some(url) = state
        .read()
        .collection
        .as_ref()
        .map(|collection| collection.url.clone())
    else {
        return;
    };
    if state.read().update_checking {
        return;
    }
    state.with_mut(|state| state.update_checking = true);
    let refresh_generation = state.read().refresh_generation;
    let (sender, receiver) = futures_channel::oneshot::channel();
    let check_url = url.clone();
    std::thread::spawn(move || {
        let _ = sender.send(repository::check_for_updates(
            &check_url,
            repository::UpdatePollPolicy::default(),
        ));
    });
    spawn(async move {
        let result = receiver.await;
        match result {
            Ok(Ok(repository::UpdateCheckResult::Updated)) => {
                if state.read().refresh_generation != refresh_generation || state.read().loading {
                    state.with_mut(|state| state.update_checking = false);
                    return;
                }
                state.with_mut(|state| {
                    state.update_checking = false;
                    state.stale = true;
                    state.update_available = true;
                    state.error = None;
                });
                let fetch_url = url.clone();
                run_collection_operation(state, move || {
                    let result = repository::connect_or_refresh(&fetch_url);
                    if result.is_err() {
                        repository::defer_update_fetch(
                            &fetch_url,
                            repository::UpdatePollPolicy::default(),
                        );
                    }
                    result
                });
            }
            Ok(Ok(repository::UpdateCheckResult::FetchDeferred)) => state.with_mut(|state| {
                state.update_checking = false;
                state.stale = true;
                state.update_available = true;
            }),
            Ok(Ok(repository::UpdateCheckResult::Unchanged)) => state.with_mut(|state| {
                state.update_checking = false;
                state.stale = false;
                state.update_available = false;
            }),
            Ok(Ok(repository::UpdateCheckResult::Deferred))
            | Ok(Ok(repository::UpdateCheckResult::Unavailable))
            | Ok(Err(_))
            | Err(_) => state.with_mut(|state| {
                state.update_checking = false;
            }),
        }
    });
}

fn run_collection_operation(
    mut state: Signal<BrowserState>,
    operation: impl FnOnce() -> Result<Collection, String> + Send + 'static,
) {
    let started = state.with_mut(|state| {
        if state.loading {
            return false;
        }
        state.loading = true;
        state.refresh_generation = state.refresh_generation.wrapping_add(1);
        state.error = None;
        true
    });
    if !started {
        return;
    }
    let (sender, receiver) = futures_channel::oneshot::channel();
    std::thread::spawn(move || {
        let result = operation();
        if let Ok(collection) = &result {
            repository::mark_update_seen(&collection.url);
        }
        let _ = sender.send(result);
    });
    spawn(async move {
        match receiver.await {
            Ok(Ok(collection)) => state.with_mut(|state| {
                state.collection = Some(collection);
                state.repository_input = state.collection.as_ref().unwrap().url.clone();
                state.selected_recipe = None;
                state.loading = false;
                state.stale = false;
                state.update_available = false;
                state.error = None;
            }),
            Ok(Err(error)) => state.with_mut(|state| {
                state.loading = false;
                state.stale = state.collection.is_some();
                state.error = Some(error);
            }),
            Err(_) => state.with_mut(|state| {
                state.loading = false;
                state.stale = state.collection.is_some();
                state.error = Some("The repository operation could not be completed.".to_owned());
            }),
        }
    });
}

fn disconnect_collection(mut state: Signal<BrowserState>) {
    let Some(url) = state
        .read()
        .collection
        .as_ref()
        .map(|collection| collection.url.clone())
    else {
        return;
    };
    state.with_mut(|state| {
        state.loading = true;
        state.error = None;
    });
    let (sender, receiver) = futures_channel::oneshot::channel();
    std::thread::spawn(move || {
        let _ = sender.send(repository::disconnect(&url));
    });
    spawn(async move {
        match receiver.await {
            Ok(Ok(())) => state.set(BrowserState::default()),
            Ok(Err(error)) => state.with_mut(|state| {
                state.loading = false;
                state.error = Some(error);
            }),
            Err(_) => state.with_mut(|state| {
                state.loading = false;
                state.error = Some("The repository could not be disconnected.".to_owned());
            }),
        }
    });
}

fn recipe_tags(recipe: &RecipeFile) -> Option<Vec<String>> {
    recipe
        .recipe
        .as_ref()
        .ok()?
        .metadata
        .tags()
        .map(|tags| tags.into_iter().map(|tag| tag.into_owned()).collect())
}

fn recipe_time(recipe: &RecipeFile) -> Option<u32> {
    recipe
        .recipe
        .as_ref()
        .ok()?
        .metadata
        .time(&cooklang::Converter::default())
        .map(|time| time.total())
}
