# Feature Brainstorm — Personal Cooklang Android Client

Recorded: 2026-12-29

This is a brainstorming record, not a set of locked decisions. Ordering is
explicitly undecided ("just brainstorming"); candidate slices below are not a
roadmap sequence. Decisions in `../PLAN.md` remain authoritative where they
conflict with anything here.

## Who this is for and the main moment

- Personal/family use. The app's only user is the owner ("just me"); family
  members eat the results but do not use the app.
- Primary moment: **cooking live** — phone in the kitchen, following a recipe.
- Recipes mostly enter the repo another way: whole meals are uploaded by a
  desktop/agent pipeline that transcribes recipes (a separate service).
- The phone's editing job is tweaking things when issues are found while
  cooking — constant small improvement, mostly mid-cook or right after, quick
  and no fuss.
- Current pain, in the owner's words: it is still a proof of concept; the UI
  is awkward and unpolished everywhere ("general POC feel", no single screen);
  functionality needs adding and then testing in real use.
- Validation principle agreed in the session: **cook 5 real meals** with a
  feature before judging it. UI polish happens *after* that trial, based on
  what actually hurt, not guessed pain.
- Trial logging (owner-selected): **memory + polish by feel** — no logging
  apparatus (no dogfood notes, in-app log, or GitHub issues) was wanted for
  the trial itself.

## Current baseline (for reference)

- Connect one GitHub repo (public manual entry or OAuth for private), shallow
  clone to a local checkout, `.cook` discovery, title/tag search, structured
  read-only detail view (ingredients, method, notes, timers).
- Concurrent recipe timers already exist: tap a timer pill in a step, docked
  timer bar with pause/+1min/restart/dismiss, persisted wall-clock deadlines,
  completion beep in-app (see `../PLAN.md` D-28/D-29).
- Refresh on open/manual, throttled background check for a new head, stale
  offline state. No editing, no push, no serving scaler, no checklists yet.

## Logical feature split

The ideas below were initially tangled together. They separate cleanly into:

1. **Display units (read-only)** — a metric/imperial setting; °C↔°F flip and
   weight/volume conversion for display only. No file mutation. A completely
   different feature from editing, and simpler.
2. **Editable affordances** — quantities, timers, and temp numbers styled as
   pills (not plain text), always visible; long-press an item to edit it.
3. **Numeric edit → `.cook` rewrite** — change a number in the UI, rewrite that
   minor spot in the file, commit back.
4. **Git write path** — branch-per-recipe on edit start, save/X at the top to
   submit, fast-forward-only push, discard-stale handling, save-as-copy escape
   hatch.
5. **Notes for later/agent rework** — free-form note appended into the file's
   notes, visible in the UI as a normal NOTE.

Cross-cutting: general UI polish (after the 5-meal trial) and the trial itself.

## Feature area 1 — Edit and commit back (chosen as the one change-maker)

Owner's pick for "the ONE feature that would change how my family uses this".

### Desired shape

- Edits happen seamlessly as UI elements; the app converts them to `.cook`
  format and commits back. No raw-source editor envisioned.
- Trigger: **long-press** the item (quantity, timer, temp, note) — chosen over
  tap-anywhere and a post-cook prompt, for messy-hands use.
- Editable things must look like controls, not plain text: pills like the
  existing timer pills, **always visible** while reading.
- Edit scope for the phone (v1 brainstorm):
  - quantities (amounts/units),
  - timer durations,
  - temperatures (numbers in prose — see Feature area 2),
  - free-form note add-ons.
- Typical edits: taste/time/temp adjustments, fixing agent transcription
  mistakes, small numeric corrections. Large restructuring is **not** a phone
  job — that gets sent to the agent for rework.
- Ingredient renames (owner-selected): **yes — rename everywhere.** A name
  correction (typo, or "scallions" → "spring onions") edits the list line and
  every step mention as one user action, same summary flow.
- Step wording (owner-selected): **locked.** Mid-cook wording fixes ("pale"
  → "golden") are not phone edits; add a note for agent rework instead.
- Header metadata (owner-selected): metadata values are **pills by default**
  (consistent editable look) and editable in place, with derived fields
  behaving like ingredient totals:
  - **Missing total time** is estimated from step timers and shown labelled
    as an estimate ("~25m") — the same estimator planned for search.
  - **Authored total wins** for display when present (timers are a subset:
    authored 45m with timers summing to 25m still shows 45m).
  - **Timers never edit the total** (owner-scrapped proposal): an earlier
    idea — timer edits propagate their delta into the authored total, like
    ingredient totals — was dropped as too complicated (parallel timers in
    one step, etc.). Timers are used **only as an estimate when no total is
    authored**. Editing the authored total directly allocates its delta
    **nowhere**; the total is an independent fact and its constituent timers
    are unchanged.
  - **Servings** long-press edits the servings metadata in the file (a
    queued summary change), not local display scaling.
  - **Title** edits change the metadata title only; the filename (git path)
    is unchanged.
- Fidelity (owner-selected): **surgical line edit** — only the changed
  characters move; everything else in the file stays byte-identical. No
  whole-file regeneration from the parsed structure.
- Surgical targeting (owner's refined model): parsing converts every amount
  representation into **pure quantities**, and edits happen in pure quantities.
  For a **split** ingredient, edits happen on the step (the prep total is
  derived and updates automatically from the user's point of view; behind the
  scenes both file locations are edited) — "we should never take 1 action and
  turn it into 2 for the user." For an **unsplit** ingredient, the amount is
  one and the same value everywhere, so it is editable in both locations.
- No-inline-amount steps (owner's assumption): if a step mentions an
  ingredient by name only, **assume the total amount is the step's amount**;
  the pill is the same value in both locations and editable in either.
- Remainder rule (owner-selected): **preserve original counts.** Editing one
  step's allocation does not shrink other shares; e.g. total 3 onions with
  step 1 explicitly using 1 → editing step 1 to 2 makes the total 4 (the
  implicit later share keeps its original size).
- Allocation model (owner-selected): the **remainder is divided** — total
  minus explicit allocations, split **equally among ambiguous mentions** if
  there are several, with the user able to edit an individual share if that
  assumption is wrong.
- Write-back normalisation (owner-selected): on editing an ingredient, **all
  its shares become explicit quantities in the file** — every mention of that
  ingredient is rewritten as a number, not just the touched spot. (This
  widens the diff beyond the surgical ideal; see Open questions.)
- Mixed units (owner-selected): **convert to the total's unit** on write-back
  (e.g. a "1 cup" step share becomes grams if the list total is in g).
- Inline-only ingredients (owner-selected): a **write-back creates the
  missing ingredients-list entry** for an ingredient that appears only in
  steps.
- Unmentioned list ingredients (owner-selected): **flag as orphan** — shown
  as not used in any step, likely an agent transcription gap. Orphans remain
  **editable from prep, with a warning** that they appear in no step.
- Allocation edge cases (owner-selected): if explicit allocations exceed the
  total, **trust the explicit amounts** — the derived total grows to fit
  (the list line was wrong; editing it is the fix).
- Range editing (owner-selected): a two-end (low/high) editor is available
  for editing **any** quantity, but the UI only defaults to it when the
  Cooklang file actually has a range.
- Timer-duration editing vs a live timer (owner-selected): adjusting a
  running timer's time applies as a **delta to the live countdown** (authored
  20m → 25m while running adds 5m to what remains), using the timer's
  existing live controls. **Edits on the timer pill are disabled while that
  timer is active** — the pill is not a file-edit surface mid-countdown.
  A long-press on an active pill may simply highlight that timer in the dock
  (tentative "maybe"). File-duration edits happen when no timer is running.
  (An earlier statement also floated that a live adjustment could be a
  discardable edit; the disabled-while-active rule supersedes the ambiguity
  for the pill itself.)
- Density conversion (owner-selected): converting a mixed-unit share to the
  total's unit (e.g. cups → g) uses a **built-in ingredient density table**,
  accepting approximation. For ingredients missing from the table, fall back
  to a **generic cup weight** (e.g. 1 cup ≈ 240g, water-like) and mark the
  result approximate.
- Explicit-all diffs (owner-selected): **fine as designed** — diff noise on
  the owner's own repo is acceptable in exchange for a cleaner file.
- Textual splits: editing a step that says "half the @onion{}" **replaces the
  phrase with the number** in the file.
- Submit preview (owner-selected): a **changed-lines summary** before saving,
  showing **only the changes the user input**. Total adjustments behind a
  user action are automatic and silent bookkeeping, not separate summary
  entries. Each summary entry has an **× to delete that change** before
  submit — partial submission is allowed, per user action.
- Commit message (owner-selected): **auto-generated from the summary**
  (e.g. "phone edit: onion 1→2, timer 20→25m"). Never prompted mid-cook.
- Draft persistence (owner-selected): an unsubmitted edit session **survives
  process death** — queued actions are restored exactly as left, like timers
  persist today. Queued local commits are managed **independently per
  recipe**; each recipe retries its own push on next open.

### Git behaviour (brainstormed, not ordered/built)

- Branch timing (owner-selected, revised): the branch is created **at
  submit, from fresh main** — fetch latest, create the branch, apply the queued
  changes, push. (This supersedes an earlier sketch of branching at edit
  start.) A save / X icon at the top submits it. Once submitted, that branch
  is done. One branch per cook file (per submit). How queued changes replay
  when fresh main moved the same values is settled below: discard / rename,
  no conflict editor.
- Submit failure (owner-selected): if the push fails (offline, expired token,
  refresh failure), edits survive as a **local commit queued on the branch**;
  the app retries the push when back online/signed-in and tells the user it
  is pending. Queued commits are never silently discarded.
- Intended end state: phone edits land on `main` via automation (branch +
  auto-merge), because a private personal repo doesn't need manual review.
  Automation does **not** exist yet; until it does, branches are merged by
  hand from the desktop. Owner: "Don't worry about this — I can handle it."
- Branch naming (owner-selected): `phone/<recipe-slug>-<timestamp>` —
  human-readable, unique per submit, sorts by time. Deleting merged branches
  is the **automation's** job (the same future auto-merge system), not the
  app's.
- Push policy: **fast-forward only, no diff view, no merge-conflict editor.**
  Because submit fetches fresh `main` first, plain upstream news usually just
  becomes the branch base. **Any replay conflict triggers the discard /
  rename fallback**: if fresh `main` moved the same values a queued change
  targets, that change is thrown out with a UI explanation, or saved via the
  "save new copy" escape hatch (new `.cook` file, renamed by the user,
  requires a PR). Owner: conflicts "will not be common" and aren't worth a
  conflict-editor road. (Network/token failures are different — they queue a
  local commit, per above.) The escape hatch's naming/collision rules are
  open, but the PR itself is created by the **app via the GitHub API** after
  pushing the branch.
- Visibility before merge, two distinct states:
  - After a **successful** branch push but before merge: reopening shows the
    **old `main` version** (accepted knowingly in session).
  - After a **failed** push with a queued local commit: reopening shows the
    **queued version, essentially as if save was never pressed** — the local
    edits are still the working state, not a submitted branch.
- Ownership vs the agent pipeline: "last write wins" between phone and agent,
  mitigated by FF-only pushes and quick edits. The agent only adding *new*
  recipes (never touching existing ones) remains a hope, not a rule.
- A simple notes editor + a simple git branch push were judged possible as one
  first slice — i.e. the notes slice doubles as the proof that the write path
  (branch creation, FF push, token scope, shallow-clone push on Android)
  actually works end to end.
- Definition of done (owner-selected): the branch is visible on GitHub with
  the correct diff, and adding a note + submitting works mid-cook, fast.
  Zero git concepts shown to the user was offered but not selected.

### Notes specifically

- Free-form notes for later large-scale rework go **into the file** as a
  Cooklang note, grouped with the recipe's existing notes. If the recipe has
  **no notes block**, the note is appended at the **end of the file**,
  becoming the notes block.
- In the UI they look like a normal NOTE — visibly indistinguishable from
  authored notes. No `[phone]` tagging chosen.
- **All** notes are editable from the phone, including agent-authored
  originals ("Yes — all notes"), and notes stay always-editable (not
  append-only, not locked after merge).
- Delete safety (owner-selected): editing is instant, but **deleting any note
  asks for confirmation first**.
- The agent-facing convention (how the future agent recognises phone notes) is
  deliberately deferred: "Agent will be future work and can sort it out."
  Risk recorded: indistinguishable, always-editable notes blur authored
  content, taste tweaks, and agent task notes into one pool.

## Feature area 2 — Temperatures and units

- Temperatures are not structured Cooklang; they are numbers in step prose
  ("200°C", "gas mark 4", fan ovens). Plan: find those numbers in prose and
  make them UI elements like timers, with an F/C flip. Display-only: flipping
  never rewrites the file.
- Temp patterns that become pills (owner-selected): explicit units
  ("200°C"/"392°F"), **plus gas/fan wording** ("gas mark 4", "180°C fan"),
  **plus ranges** ("180–200°C" as one pill). Bare oven numbers with no unit
  ("at 200 for 20 minutes") were not selected.
- Detection belongs in the app's own post-processing of the parsed recipe,
  added to the structural representation — not in `cooklang-rs`.
  - Current code reality: `RecipeFile` wraps the `cooklang` parse directly
    (`src/repository.rs`), and steps render as `Item` fragments where temps
    sit inside `Item::Text` (`render_item_fragment` in `src/ui.rs`). Temp
    detection therefore means splitting text fragments, either at parse time
    (wrapping/extending the representation) or at render time.
- Conversion scope: a settings-level metric/imperial toggle covering
  temperatures **and** weights/volumes for display ("Settings + toggle between
  weight and volume"), explicitly separate from — and simpler than — editing.
- Rounding (owner-selected): **round everything culinarily** — temps and
  weights/volumes both snap to numbers a cook would actually use (200°C
  displays as 400°F, not 392°F).
- Open: exact conversion pairs (g↔oz, ml↔cups/spoons?), fraction handling,
  and whether the toggle is global or per-recipe.

## Feature area 3 — Cook mode: prep phase + step phase (research needed)

- Owner's concept: instead of one scrolling list, a **prep phase** (get
  everything ready) followed by a **step phase** where each step shows only the
  ingredients relevant to that step.
- Status: "seems advanced", needs more research; the current list view works
  "for now". Not a committed feature.
- Brainstormed helpers (keep-screen-awake, step-focus mode, ingredient
  checklist, hands-free advance) were **not** selected as definite features —
  "something like this may be useful. But I need more research."
- Prep phase (owner-selected): **full mise en place** — every ingredient with
  its total amount, tickable as you prep it.
- Step phase (owner-selected): each step shows ingredient **names + amounts**
  for that step, not names-only and not a jump-back-to-prep link.
- Split amounts across steps: start with **explicit** authored amounts (inline
  quantities in steps), and also handle textual fractions like "half" and
  "fourth". How inferred splits interact with the aggregate prep total is open.
- Remaining research: how ingredients map to steps (ingredient mentions inside
  steps are known to the parser — can the prep list be derived by collecting
  them?), what to do with ingredients never mentioned in any step, and how
  prep/step phases interact with timers and the existing always-visible pills.
- Cookware (owner-selected): prep has an **equipment section** listing the
  recipe's cookware alongside the tickable ingredients.
- Tick lifecycle (owner-selected, revised twice): ticks/progress are kept for
  a span of real-world time, then reset, so you can flip through multiple
  recipes mid-cook without losing progress. The clock is **per recipe** (each
  recipe expires on its own last-interaction time). The window is **1.5× the
  recipe's predicted cook time from the start**, with a fixed fallback of
  **2 hours idle** when the recipe has no time metadata. This supersedes both
  reset-on-every-open and earlier fixed-window ideas.
- Expiry effect (owner-selected): **ticks + step position reset** — a fresh
  start back at the prep phase top, **silently** (no announcement on reopen).
- Phase transition (owner-selected): "Start cooking" is available **anytime**;
  prep is a suggestion, not a gate. Starting with unticked ingredients does
  **nothing** — no block, no warning; the steps still show their ingredients.
- Step navigation (owner-selected): **scrollable list of all steps** (each
  with its ingredient chips) plus a slim sticky "step n of m" progress
  indicator — not one-step-at-a-time focus.

## Feature area 4 — Smarter search (only discovery idea wanted)

- Explicitly **not** wanted: favourites/recents, a "use up ingredients I have"
  mode, tag filter chips, random-recipe pick, cooked-it history log.
- Wanted instead: one search box that "does smart stuff like ingredients and
  time". I.e. extend today's title/tag search with ingredient names and time
  constraints (total/prep/cook times already parsed into metadata).
- Time expressions (owner-selected): **plain words** in the query (ranking
  weighs short-time metadata) **plus an optional filter UI** beside the search,
  in the form of **bucket chips** (e.g. Under 15m / 30m / 1h / any).
  Which metadata field the chips filter on (total vs prep vs cook) is still
  open. Recipes with no time metadata: **do whatever for now** — a future
  feature will **estimate cook time from the timers** found in the recipe.
- Ingredient expressions (owner-selected): **rank by match count** — recipes
  containing any typed ingredient, best matches first. Not all-must-match,
  and not exact "cookable-from-pantry" logic.
- Field priority (owner-selected): **title beats ingredients** — title/tag
  text is the primary intent signal; ingredient matches are a fallback boost.
  (Match-count ranking applies within the ingredient signal.)
- Synonyms (owner-selected): **built-in synonym groups** in the app
  (scallion = spring onion = green onion, cilantro = coriander, …), beyond
  stemming/plural handling. The list is **curated and shipped with the app**;
  renames made in the app do **not** teach it new synonyms.
- Name forms (owner-selected): ingredient search matches **raw + display**
  name forms.
- Range timers in estimates (owner-selected): use the **upper end**.
- Estimator mechanics (owner-selected): **sum all timers** (same-step timers
  assumed sequential) using upper ends for ranges.
- Bucket chips (owner-selected): filter on **total time — authored if
  present, otherwise the timer estimate**.
- Open: the filter UI's form (chips/slider/buckets), which time field it
  filters on (total vs prep vs cook), synonym/plural tolerance for ingredient
  names, ranking tie-breaks, and how results explain *why* they matched.

## Feature area 5 — Rejected / deferred for now

- **Meal organisation: none.** No shopping lists, no week planner/shopping
  aggregation, and no serving scaler in this brainstorm. ("No meal org stuff.")
- **Capture pipeline: not yet.** Feeding the agent from the phone (share URL,
  photo of a cookbook page, paste-a-recipe) is deferred until the desktop
  agent is more standalone. Ingestion stays on desktop for now.
- Multi-user/family accounts and sharing workflows: not raised as goals —
  single user by design.
- **Images: a different topic, deferred to UI polish.** No image display is
  scoped now; the user may upload photos later (capture/upload path undecided).

## Open questions to grill next

1. Density table scope: which ingredients/units it covers and how the
   generic fallback is labelled approximate (fallback itself is settled).
2. Save-as-copy escape hatch: filename prompt UX and collision rules.
   (App-created PRs and branch naming are settled; branch deletion is the
   automation's job.)
3. Write-path proof: the OAuth `repo` scope should already allow writes; can
   `gix` push a branch from a shallow clone on Android? (Spike candidate,
   bundled with the notes slice.)
4. Conversion pairs: exact g↔oz / ml↔cup-spoon pairs and fraction handling
   (culinary rounding itself is settled).
5. Smart search leftovers: ranking tie-breaks only (field priority, time
   field, synonyms, name forms, and estimate mechanics are settled).
6. Prep/step phase research: deriving per-step ingredients from step mentions
   (orphans and textual "half"/"fourth" splits are settled as *display*
   rules; derivation mechanics are not).

## Candidate first slices (unordered, per owner's "don't care about ordering")

- Display-units slice: metric/imperial setting + temp/weight/volume display
  conversion (read-only).
- Notes + push slice: long-press → append/edit a note in the notes group;
  branch-per-recipe; FF-only submit; discard-stale message. Doubles as the
  git-write-path proof.
- Numeric editing slice: always-visible pills for quantities/timers/temp
  numbers; long-press to change the number; surgical `.cook` rewrite.
- Smart search slice: ingredient- and time-aware queries in the existing
  search box.
- Cook-phase research track: prep-phase + per-step ingredient derivation,
  evaluated against the current list view over 5 real meals.
