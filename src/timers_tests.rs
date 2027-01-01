use super::*;
use cooklang::quantity::Number;

/// Build a quantity from `value`/`unit` and resolve it through
/// [`timer_duration_secs`], as a recipe timer would be resolved.
fn seconds(value: Value, unit: Option<&str>) -> Option<u64> {
    let quantity = Quantity::new(value, unit.map(str::to_owned));
    timer_duration_secs(Some(&quantity))
}

/// Wrap a plain `f64` as a regular numeric cooklang [`Value`].
fn number(value: f64) -> Value {
    Value::Number(Number::Regular(value))
}

#[test]
fn parses_authored_time_units() {
    assert_eq!(seconds(number(10.0), Some("min")), Some(600));
    assert_eq!(seconds(number(1.0), Some("hour")), Some(3600));
    assert_eq!(seconds(number(90.0), Some("sec")), Some(90));
    assert_eq!(seconds(number(1.5), Some("h")), Some(5400));
    assert_eq!(seconds(number(2.0), Some("days")), Some(172_800));
}

#[test]
fn parses_additional_time_unit_spellings() {
    // Plural, abbreviated, and differently-cased time units convert
    // the same way as the canonical spellings.
    assert_eq!(seconds(number(30.0), Some("MINS")), Some(1800));
    assert_eq!(seconds(number(2.0), Some("hrs")), Some(7200));
    assert_eq!(seconds(number(1.0), Some("Hr")), Some(3600));
    assert_eq!(seconds(number(90.0), Some("Seconds")), Some(90));
    assert_eq!(seconds(number(3.0), Some("minutes")), Some(180));
}

#[test]
fn range_early_chime_uses_the_shorter_bound() {
    let range = |start: f64, end: f64, unit: &str| {
        Quantity::new(
            Value::Range {
                start: Number::Regular(start),
                end: Number::Regular(end),
            },
            Some(unit.to_owned()),
        )
    };
    // The early chime fires at the lower bound of a genuine range.
    assert_eq!(
        timer_range_early_secs(Some(&range(5.0, 8.0, "min"))),
        Some(300)
    );
    // Equal or reversed bounds have no earlier moment to chime at.
    assert_eq!(timer_range_early_secs(Some(&range(8.0, 8.0, "min"))), None);
    assert_eq!(timer_range_early_secs(Some(&range(8.0, 5.0, "min"))), None);
    // Non-time units never convert.
    assert_eq!(timer_range_early_secs(Some(&range(5.0, 8.0, "g"))), None);
    // A single value is not a range.
    let single = Quantity::new(number(10.0), Some("min".to_owned()));
    assert_eq!(timer_range_early_secs(Some(&single)), None);
}

#[test]
fn reads_unitless_numbers_as_minutes() {
    assert_eq!(seconds(number(10.0), None), Some(600));
}

#[test]
fn uses_the_longer_bound_of_a_range() {
    assert_eq!(
        seconds(
            Value::Range {
                start: Number::Regular(5.0),
                end: Number::Regular(8.0),
            },
            Some("min"),
        ),
        Some(480),
    );
}

#[test]
fn asks_the_user_for_ambiguous_timers() {
    // No quantity at all.
    assert_eq!(timer_duration_secs(None), None);
    // Text value.
    assert_eq!(seconds(Value::Text("a while".into()), None), None);
    // Non-time unit.
    assert_eq!(seconds(number(5.0), Some("g")), None);
    // Zero and negative durations are not useful.
    assert_eq!(seconds(number(0.0), Some("min")), None);
    assert_eq!(seconds(number(-2.0), Some("min")), None);
}

#[test]
fn formats_countdowns() {
    assert_eq!(format_countdown(0), "0:00");
    assert_eq!(format_countdown(59), "0:59");
    assert_eq!(format_countdown(60), "1:00");
    assert_eq!(format_countdown(615), "10:15");
    assert_eq!(format_countdown(3661), "1:01:01");
}

#[test]
fn tracks_state_from_the_deadline() {
    let entry = TimerEntry::start_at("p#0", "Bread", "Proof", 600, 1_000);
    assert_eq!(entry.remaining_secs(1_000), 600);
    assert!(entry.is_counting(1_000));
    assert!(!entry.is_finished(1_000));

    // Backgrounded past the deadline: still correct, just finished.
    assert_eq!(entry.remaining_secs(2_000_000), 0);
    assert!(entry.is_finished(2_000_000));

    let paused = TimerEntry {
        deadline_ms: None,
        paused_remaining_secs: 120,
        ..entry
    };
    assert!(paused.is_paused());
    assert_eq!(paused.remaining_secs(99_000), 0);
}

#[test]
fn persists_and_restores_timers() {
    let path = std::env::temp_dir().join(format!(
        "cooklang-timers-test-{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let entries = vec![
        TimerEntry::start_at("bread.cook#0", "Bread", "Bake", 2700, 5_000),
        TimerEntry {
            deadline_ms: None,
            paused_remaining_secs: 45,
            ..TimerEntry::start_at("rice.cook#2", "Rice", "Steam", 300, 5_000)
        },
    ];
    write_timers(&path, &entries).expect("write");
    assert_eq!(read_timers(&path), entries);
    let _ = std::fs::remove_file(path);
}

#[test]
fn treats_a_corrupt_file_as_no_timers() {
    let path = std::env::temp_dir().join("cooklang-timers-corrupt-test");
    std::fs::write(&path, "not json at all").unwrap();
    assert!(read_timers(&path).is_empty());
    let _ = std::fs::remove_file(path);
}
