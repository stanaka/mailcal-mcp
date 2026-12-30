use super::*;
use availability::AvailabilitySource;
use mcp::contracts::{CalendarFindSlotsArguments, CalendarFreeBusyArguments};
use mcp::ids::UntrustedKey;
use std::collections::{BTreeSet, HashMap};

#[derive(Default)]
struct AvailabilityFixture {
    resolved: HashMap<Vec<u8>, Option<String>>,
    discovered: Option<Vec<String>>,
    covered: BTreeSet<(String, i64, i64)>,
    resolves: usize,
    discoveries: usize,
    coverage_calls: Vec<(String, i64, i64)>,
}

impl AvailabilityFixture {
    fn new() -> Self {
        Self::default()
    }

    fn resolve(mut self, key: &str, name: Option<&str>) -> Self {
        self.resolved
            .insert(key.as_bytes().to_vec(), name.map(str::to_owned));
        self
    }

    fn discover(mut self, names: Option<&[&str]>) -> Self {
        self.discovered = names.map(|names| names.iter().map(|n| (*n).to_owned()).collect());
        self
    }

    fn cover(mut self, name: &str, start: i64, end: i64) -> Self {
        self.covered.insert((name.to_owned(), start, end));
        self
    }

    fn lookups(&self) -> usize {
        self.resolves + self.discoveries
    }
}

impl AvailabilitySource for AvailabilityFixture {
    fn resolve_calendar(&mut self, key: &UntrustedKey) -> Option<String> {
        self.resolves += 1;
        self.resolved.get(key.as_bytes()).cloned().flatten()
    }

    fn discover_calendars(&mut self) -> Option<Vec<String>> {
        self.discoveries += 1;
        self.discovered.clone()
    }

    fn covers(&mut self, collection: &str, start: i64, end: i64) -> bool {
        let call = (collection.to_owned(), start, end);
        self.coverage_calls.push(call.clone());
        self.covered.contains(&call)
    }
}

fn calendar_key(name: &str) -> UntrustedKey {
    ResourceKind::Calendar
        .decode(&ResourceKind::Calendar.encode(name.as_bytes()).unwrap())
        .unwrap()
}

fn free_busy(
    start: i64,
    end: i64,
    calendars: Option<Vec<UntrustedKey>>,
) -> CalendarFreeBusyArguments {
    CalendarFreeBusyArguments {
        start,
        end,
        calendars,
        timezone: None,
    }
}

fn find_slots(
    range: CalendarFreeBusyArguments,
    before: i64,
    after: i64,
) -> CalendarFindSlotsArguments {
    CalendarFindSlotsArguments {
        range,
        duration_minutes: 30,
        interval_minutes: 15,
        buffer_before_minutes: before,
        buffer_after_minutes: after,
        working_hours: Vec::new(),
    }
}

#[test]
fn availability_authorizes_omitted_and_explicit_selections() {
    let env = Environment::new().unwrap();
    let ready = prepared(
        &env,
        "calendar = { username = 'u', credential = 'shared', allowed_calendars = ['work', 'home'] }",
    );
    let args = free_busy(0, 100, None);
    let mut source = AvailabilityFixture::new()
        .discover(Some(&["work", "denied", "home"]))
        .cover("work", 0, 100)
        .cover("home", 0, 100);
    assert_eq!(
        ready.authorize_free_busy(&args, 0, &mut source),
        Ok(vec!["work".to_owned(), "home".to_owned()])
    );
    assert_eq!(source.discoveries, 1);
    assert_eq!(source.resolves, 0);
    assert_eq!(
        source.coverage_calls,
        vec![("work".to_owned(), 0, 100), ("home".to_owned(), 0, 100)]
    );

    let explicit = free_busy(
        0,
        100,
        Some(vec![calendar_key("home"), calendar_key("work")]),
    );
    let mut source = AvailabilityFixture::new()
        .resolve("home", Some("home"))
        .resolve("work", Some("work"))
        .cover("home", 0, 100)
        .cover("work", 0, 100);
    assert_eq!(
        ready.authorize_free_busy(&explicit, 0, &mut source),
        Ok(vec!["home".to_owned(), "work".to_owned()])
    );
    assert_eq!(source.resolves, 2);
    assert_eq!(source.discoveries, 0);
    assert_eq!(source.coverage_calls.len(), 2);

    let many: Vec<String> = (0..17).map(|i| format!("c{i}")).collect();
    let allowed = many
        .iter()
        .map(|name| format!("'{name}'"))
        .collect::<Vec<_>>()
        .join(", ");
    let many_ready = prepared(
        &env,
        &format!(
            "calendar = {{ username = 'u', credential = 'shared', allowed_calendars = [{allowed}] }}"
        ),
    );
    let names = many.iter().map(String::as_str).collect::<Vec<_>>();
    let mut source = AvailabilityFixture::new().discover(Some(&names));
    for name in &many {
        source = source.cover(name, 0, 100);
    }
    assert_eq!(
        many_ready.authorize_free_busy(&free_busy(0, 100, None), 0, &mut source),
        Ok(many)
    );
    assert_eq!(source.coverage_calls.len(), 17);
}

#[test]
fn availability_denials_are_closed_and_skip_coverage() {
    let env = Environment::new().unwrap();
    let ready = prepared(
        &env,
        "calendar = { username = 'u', credential = 'shared', allowed_calendars = ['work'] }",
    );

    let disabled = prepared(&env, "mail = { username = 'u', credential = 'shared' }");
    let mut source = AvailabilityFixture::new()
        .discover(Some(&["work"]))
        .cover("work", 0, 100);
    assert_eq!(
        disabled.authorize_free_busy(&free_busy(0, 100, None), 0, &mut source),
        Err(ResourceUnavailable)
    );
    assert_eq!(source.lookups(), 0);

    let mut source = AvailabilityFixture::new().discover(Some(&["work"]));
    assert_eq!(
        ready.authorize_free_busy(&free_busy(0, 100, Some(vec![])), 0, &mut source),
        Err(ResourceUnavailable)
    );
    assert_eq!(source.lookups(), 0);

    let too_many = (0..17).map(|i| calendar_key(&format!("k{i}"))).collect();
    let mut source = AvailabilityFixture::new();
    assert_eq!(
        ready.authorize_free_busy(&free_busy(0, 100, Some(too_many)), 0, &mut source),
        Err(ResourceUnavailable)
    );
    assert_eq!(source.lookups(), 0);

    let explicit = free_busy(
        0,
        100,
        Some(vec![calendar_key("work"), calendar_key("home")]),
    );
    let mut source = AvailabilityFixture::new()
        .resolve("work", Some("work"))
        .resolve("home", Some("home"));
    assert_eq!(
        ready.authorize_free_busy(&explicit, 0, &mut source),
        Err(ResourceUnavailable)
    );
    assert_eq!(source.resolves, 2);
    assert!(source.coverage_calls.is_empty());

    let missing = free_busy(
        0,
        100,
        Some(vec![calendar_key("work"), calendar_key("missing")]),
    );
    let mut source = AvailabilityFixture::new().resolve("work", Some("work"));
    assert_eq!(
        ready.authorize_free_busy(&missing, 0, &mut source),
        Err(ResourceUnavailable)
    );
    assert_eq!(source.resolves, 2);
    assert!(source.coverage_calls.is_empty());

    let duplicate = free_busy(
        0,
        100,
        Some(vec![calendar_key("work"), calendar_key("alias")]),
    );
    let mut source = AvailabilityFixture::new()
        .resolve("work", Some("work"))
        .resolve("alias", Some("work"));
    assert_eq!(
        ready.authorize_free_busy(&duplicate, 0, &mut source),
        Err(ResourceUnavailable)
    );
    assert_eq!(source.resolves, 2);
    assert!(source.coverage_calls.is_empty());

    for source in [
        AvailabilityFixture::new(),
        AvailabilityFixture::new().discover(Some(&[])),
        AvailabilityFixture::new().discover(Some(&["home"])),
        AvailabilityFixture::new()
            .discover(Some(&["work", ""]))
            .cover("work", 0, 100),
        AvailabilityFixture::new()
            .discover(Some(&["work", "work"]))
            .cover("work", 0, 100),
    ] {
        let mut source = source;
        assert_eq!(
            ready.authorize_free_busy(&free_busy(0, 100, None), 0, &mut source),
            Err(ResourceUnavailable)
        );
        assert_eq!(source.lookups(), 1);
        assert!(source.coverage_calls.is_empty());
    }

    for (start, end) in [(10, 10), (0, 366 * 86_400 + 1)] {
        let mut source = AvailabilityFixture::new()
            .discover(Some(&["work"]))
            .cover("work", start, end);
        assert_eq!(
            ready.authorize_free_busy(&free_busy(start, end, None), 0, &mut source),
            Err(ResourceUnavailable)
        );
        assert_eq!(source.lookups(), 0);
    }
}

#[test]
fn availability_requires_complete_coverage_for_every_name() {
    let env = Environment::new().unwrap();
    let ready = prepared(
        &env,
        "calendar = { username = 'u', credential = 'shared', allowed_calendars = ['work', 'home'] }",
    );
    let args = free_busy(
        0,
        100,
        Some(vec![calendar_key("work"), calendar_key("home")]),
    );
    let mut source = AvailabilityFixture::new()
        .resolve("work", Some("work"))
        .resolve("home", Some("home"))
        .cover("work", 0, 100);
    assert_eq!(
        ready.authorize_free_busy(&args, 0, &mut source),
        Err(ResourceUnavailable)
    );
    assert_eq!(source.coverage_calls.len(), 2);

    let mut source = AvailabilityFixture::new()
        .resolve("work", Some("work"))
        .resolve("home", Some("home"))
        .cover("work", 0, 100)
        .cover("home", 0, 100);
    assert_eq!(
        ready.authorize_free_busy(&args, 0, &mut source),
        Ok(vec!["work".to_owned(), "home".to_owned()])
    );

    let truncated = free_busy(
        0,
        101,
        Some(vec![calendar_key("work"), calendar_key("home")]),
    );
    let mut source = AvailabilityFixture::new()
        .resolve("work", Some("work"))
        .resolve("home", Some("home"))
        .cover("work", 0, 101)
        .cover("home", 0, 100);
    assert_eq!(
        ready.authorize_free_busy(&truncated, 0, &mut source),
        Err(ResourceUnavailable)
    );
    assert_eq!(
        source.coverage_calls,
        vec![("work".to_owned(), 0, 101), ("home".to_owned(), 0, 101)]
    );
}

#[test]
fn availability_slots_expand_buffers_and_reject_invalid_bounds() {
    let env = Environment::new().unwrap();
    let ready = prepared(
        &env,
        "calendar = { username = 'u', credential = 'shared', allowed_calendars = ['work'] }",
    );
    let explicit = || Some(vec![calendar_key("work")]);
    let max_buffers = find_slots(free_busy(0, 60, explicit()), 1440, 1440);
    let mut source = AvailabilityFixture::new()
        .resolve("work", Some("work"))
        .cover("work", -86_400, 86_460);
    assert_eq!(
        ready.authorize_slots(&max_buffers, 0, &mut source),
        Ok(vec!["work".to_owned()])
    );
    assert_eq!(
        source.coverage_calls,
        vec![("work".to_owned(), -86_400, 86_460)]
    );

    let no_buffers = find_slots(free_busy(100, 200, explicit()), 0, 0);
    let mut source = AvailabilityFixture::new()
        .resolve("work", Some("work"))
        .cover("work", 100, 200);
    assert_eq!(
        ready.authorize_slots(&no_buffers, 0, &mut source),
        Ok(vec!["work".to_owned()])
    );

    for (before, after) in [(-1, 0), (0, 1441)] {
        let args = find_slots(free_busy(0, 100, explicit()), before, after);
        let mut source = AvailabilityFixture::new();
        assert_eq!(
            ready.authorize_slots(&args, 0, &mut source),
            Err(ResourceUnavailable)
        );
        assert_eq!(source.lookups(), 0);
    }

    for (start, end, before, after) in [
        (i64::MIN + 30, i64::MIN + 40, 1, 0),
        (i64::MAX - 40, i64::MAX - 30, 0, 1),
    ] {
        let args = find_slots(free_busy(start, end, explicit()), before, after);
        let mut source = AvailabilityFixture::new();
        assert_eq!(
            ready.authorize_slots(&args, 0, &mut source),
            Err(ResourceUnavailable)
        );
        assert_eq!(source.lookups(), 0);
    }

    let bounded = prepared(
        &env,
        "calendar = { username = 'u', credential = 'shared', allowed_calendars = ['work'], start_at = 0, end_at = 1000 }",
    );
    let args = find_slots(free_busy(10, 100, explicit()), 1, 0);
    let mut source = AvailabilityFixture::new();
    assert_eq!(
        bounded.authorize_slots(&args, 0, &mut source),
        Err(ResourceUnavailable)
    );
    assert_eq!(source.lookups(), 0);
}

#[test]
fn availability_rechecks_current_time_policy_and_buffers() {
    let env = Environment::new().unwrap();
    let ready = prepared(
        &env,
        "calendar = { username = 'u', credential = 'shared', allowed_calendars = ['work'], past_seconds = 60, future_seconds = 60 }",
    );
    let mut clock = ControlledClock::new(UNIX_EPOCH + Duration::from_secs(1_000));
    let now = epoch(&clock);
    let explicit = || Some(vec![calendar_key("work")]);
    let in_policy = free_busy(940, 1_000, explicit());
    let mut source = AvailabilityFixture::new()
        .resolve("work", Some("work"))
        .cover("work", 940, 1_000);
    assert_eq!(
        ready.authorize_free_busy(&in_policy, now, &mut source),
        Ok(vec!["work".to_owned()])
    );

    for (start, end) in [(939, 1_000), (940, 1_061)] {
        let args = free_busy(start, end, explicit());
        let mut source = AvailabilityFixture::new().resolve("work", Some("work"));
        assert_eq!(
            ready.authorize_free_busy(&args, now, &mut source),
            Err(ResourceUnavailable)
        );
        assert_eq!(source.lookups(), 0);
    }

    let within = find_slots(free_busy(940, 1_000, explicit()), 0, 1);
    let mut source = AvailabilityFixture::new()
        .resolve("work", Some("work"))
        .cover("work", 940, 1_060);
    assert_eq!(
        ready.authorize_slots(&within, now, &mut source),
        Ok(vec!["work".to_owned()])
    );
    let beyond = find_slots(free_busy(940, 1_000, explicit()), 0, 2);
    let mut source = AvailabilityFixture::new();
    assert_eq!(
        ready.authorize_slots(&beyond, now, &mut source),
        Err(ResourceUnavailable)
    );
    assert_eq!(source.lookups(), 0);

    clock.checked_advance(Duration::from_secs(1)).unwrap();
    let later = epoch(&clock);
    let mut source = AvailabilityFixture::new()
        .resolve("work", Some("work"))
        .cover("work", 940, 1_000);
    assert_eq!(
        ready.authorize_free_busy(&in_policy, later, &mut source),
        Err(ResourceUnavailable)
    );
    assert_eq!(source.lookups(), 0);
    let shifted = free_busy(941, 1_000, explicit());
    let mut source = AvailabilityFixture::new()
        .resolve("work", Some("work"))
        .cover("work", 941, 1_000);
    assert_eq!(
        ready.authorize_free_busy(&shifted, later, &mut source),
        Ok(vec!["work".to_owned()])
    );
}
