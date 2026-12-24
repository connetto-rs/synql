//! Generated validation accepts `TRUE` and `NULL` and rejects `FALSE` for
//! schemas read through `ParserDB` and `pg_diesel`.

#[macro_use]
mod catalog;

use std::{path::PathBuf, process::Command};

use synql::prelude::*;

const SCHEMA: &str = "
CREATE FUNCTION is_lowercase(TEXT) RETURNS BOOLEAN AS 'SELECT $1 = lower($1)' LANGUAGE SQL;
CREATE FUNCTION is_shorter(TEXT, TEXT) RETURNS BOOLEAN AS 'SELECT length($1) < length($2)' LANGUAGE SQL;
CREATE FUNCTION is_positive(INT) RETURNS BOOLEAN AS 'SELECT $1 > 0' LANGUAGE SQL;
CREATE FUNCTION is_ordered(INT, INT) RETURNS BOOLEAN AS 'SELECT $1 <= $2' LANGUAGE SQL;
CREATE FUNCTION is_unit(TEXT) RETURNS BOOLEAN AS $$SELECT $1 IN ('m', 'km', 's')$$ LANGUAGE SQL;
CREATE FUNCTION is_commensurable(TEXT, TEXT) RETURNS BOOLEAN AS $$SELECT ($1 = 's') = ($2 = 's')$$ LANGUAGE SQL;
CREATE TABLE ranges (
    id INT PRIMARY KEY,
    low INT NOT NULL,
    high INT,
    CHECK (low + 1 < high),
    CHECK (high > 0 AND low >= 0)
);
CREATE TABLE labels (
    id INT PRIMARY KEY,
    label TEXT
        CHECK (label IS NULL OR length(label) > 2)
        CHECK (label <> 'none' OR label IS NULL)
        CHECK (label IS NOT NULL OR label = 'x')
);
CREATE TABLE scores (
    id INT PRIMARY KEY,
    score INT NOT NULL CHECK ((score * 2)::INT >= 0),
    bonus INT NOT NULL CHECK (100 > bonus)
);
CREATE TABLE overrides (
    id INT PRIMARY KEY,
    low INT NOT NULL,
    high INT,
    note TEXT,
    CHECK (high IS NULL OR high > low OR note = 'override')
);
CREATE TABLE windows (
    id INT PRIMARY KEY,
    opens INT,
    closes INT,
    CHECK (opens IS NULL OR (closes IS NOT NULL AND opens < closes))
);
CREATE TABLE codes (
    id INT PRIMARY KEY,
    code TEXT CHECK (is_lowercase(code)),
    alias TEXT,
    CHECK (is_lowercase(alias) OR code IS NOT NULL),
    CHECK (is_shorter(code, alias))
);
CREATE TABLE budgets (
    id INT PRIMARY KEY,
    spent INT NOT NULL,
    cap INT NOT NULL,
    CHECK ((10) + spent <= cap),
    CHECK ((cap - spent) * 2 / 2 % 1000 >= 0),
    CHECK (cap > spent),
    CHECK (cap >= spent)
);
CREATE TABLE flags (
    id INT PRIMARY KEY,
    enabled BOOLEAN NOT NULL,
    label TEXT,
    CHECK (enabled = true OR label IS NOT NULL)
);
CREATE TABLE switches (
    id INT PRIMARY KEY,
    on_off BOOLEAN NOT NULL
        CHECK (false OR on_off)
        CHECK (on_off OR (on_off = false AND on_off = false))
);
CREATE TABLE memos (
    id INT PRIMARY KEY,
    memo TEXT,
    priority INT NOT NULL CHECK (is_positive(priority)),
    CHECK (length(memo) > 2 OR priority > 0),
    CHECK (length(memo) <= 50 AND priority < 100)
);
CREATE TABLE deadlines (
    id INT PRIMARY KEY,
    due TIMESTAMPTZ,
    opened TIMESTAMPTZ NOT NULL CHECK (opened <= NOW()) CHECK (opened < NOW()),
    closed TIMESTAMPTZ NOT NULL CHECK (closed > NOW()),
    CHECK (NOW() < due OR opened < due),
    CHECK (due < NOW() AND opened < due)
);
CREATE TABLE docs (
    id INT PRIMARY KEY,
    body JSONB CHECK (jsonb_typeof(body) = 'object'),
    meta JSONB NOT NULL CHECK (jsonb_typeof(meta) IN ('array', 'number', 'boolean', 'null')),
    raw JSON,
    CHECK (body IS NOT NULL OR meta = meta),
    CHECK (json_typeof(raw) <> 'string' OR jsonb_typeof(meta) = 'array')
);
CREATE SCHEMA rules;
CREATE FUNCTION rules.is_even(INT) RETURNS BOOLEAN AS 'SELECT $1 % 2 = 0' LANGUAGE SQL;
CREATE TABLE tallies (
    id INT PRIMARY KEY,
    tally INT NOT NULL CHECK (rules.is_even(tally))
);
CREATE TABLE contacts (
    id INT PRIMARY KEY,
    email TEXT NOT NULL CHECK (email LIKE '%_@_%' AND email = lower(email)),
    handle TEXT,
    nickname TEXT,
    trusted BOOLEAN NOT NULL,
    CHECK (handle NOT LIKE 'admin%' OR trusted),
    CHECK (nickname = lower(nickname) OR trusted),
    CHECK (upper(nickname) ILIKE 'X%' OR nickname IS NULL OR trusted)
);
CREATE TABLE patterns (
    id INT PRIMARY KEY,
    path TEXT NOT NULL CHECK (path LIKE '/%/%.rs'),
    code TEXT NOT NULL CHECK (code LIKE 'a\\_b%c'),
    tag TEXT NOT NULL CHECK (tag ILIKE 'x%Y_z'),
    shout TEXT NOT NULL CHECK (shout = upper(shout)),
    anything TEXT NOT NULL CHECK (anything LIKE '%%'),
    exact TEXT NOT NULL CHECK (exact LIKE 'a_c'),
    spread TEXT NOT NULL CHECK (spread LIKE '%a%b%')
);
CREATE TABLE digests (
    id INT PRIMARY KEY,
    token_hash BYTEA NOT NULL CHECK (octet_length(token_hash) = 32),
    digest BYTEA,
    note TEXT,
    trusted BOOLEAN NOT NULL,
    CHECK (octet_length(digest) = 4 OR trusted),
    CHECK (octet_length(note) <= 4 OR trusted)
);
CREATE TABLE enrolments (
    id INT PRIMARY KEY,
    public_key BYTEA NOT NULL CHECK (octet_length(public_key) BETWEEN 1 AND 4096),
    name TEXT NOT NULL CHECK (length(name) > 0),
    alias TEXT CHECK (0 < length(alias)),
    blank TEXT NOT NULL CHECK (octet_length(blank) <= 0),
    void TEXT CHECK (length(void) < 1),
    quoted TEXT NOT NULL CHECK (octet_length(quoted) > '0'),
    casted BYTEA NOT NULL CHECK (octet_length(casted) >= 1::int),
    capped TEXT CHECK (length(capped) < '1'),
    hollow BYTEA CHECK (1 > octet_length(hollow)) CHECK (0 = octet_length(hollow)),
    bare TEXT CHECK (0 >= length(bare)),
    stamp BYTEA CHECK (0 <> octet_length(stamp)),
    seal BYTEA,
    note TEXT,
    trusted BOOLEAN NOT NULL,
    CHECK (octet_length(seal) = 0 OR trusted),
    CHECK (octet_length(note) NOT BETWEEN 1 AND 3 OR trusted)
);
CREATE TABLE tiers (
    id INT PRIMARY KEY,
    tier INT CHECK (tier IN (1, 2)),
    range_present BOOLEAN CHECK (range_present = ('[1,2)'::int4range IS NOT NULL)),
    kind TEXT NOT NULL CHECK (kind NOT IN ('x', 'y')),
    cap INT,
    CHECK (tier IN (1, cap)),
    CHECK (upper(kind) IN ('Z', 'W', kind))
);
CREATE TABLE stamps (
    id INT PRIMARY KEY,
    spelled TIMESTAMPTZ NOT NULL CHECK (spelled <= now() + INTERVAL '5 minutes'),
    glued TIMESTAMPTZ NOT NULL CHECK (glued <= now() + interval '5min'),
    shouted TIMESTAMPTZ NOT NULL CHECK (shouted <= NOW() + INTERVAL '+5 MINUTES'),
    seconds TIMESTAMPTZ NOT NULL CHECK (seconds <= now() + INTERVAL '@ 300 secs'),
    clock TIMESTAMPTZ NOT NULL CHECK (clock <= now() + '00:05:00'::interval),
    short_clock TIMESTAMPTZ NOT NULL CHECK (short_clock <= (now() + '0:05'::INTERVAL)),
    mixed TIMESTAMPTZ NOT NULL CHECK (mixed <= now() + INTERVAL '1 hour -55 m'),
    ago TIMESTAMPTZ NOT NULL CHECK (ago <= now() + INTERVAL '-5 minutes ago'),
    millis TIMESTAMPTZ NOT NULL CHECK (millis <= now() + INTERVAL '300000 ms'),
    micros TIMESTAMPTZ NOT NULL CHECK (micros <= now() + INTERVAL '300000000 usec'),
    fraction TIMESTAMPTZ NOT NULL CHECK (fraction <= now() + '00:04:59.999999'::interval),
    iso TIMESTAMPTZ NOT NULL CHECK (iso <= now() + INTERVAL 'PT5M'),
    halves TIMESTAMPTZ NOT NULL CHECK (halves <= now() + INTERVAL '0.5 hours -25 minutes')
);
CREATE TABLE leases (
    id INT PRIMARY KEY,
    ended TIMESTAMPTZ CHECK (ended > now() - '01:30:00'::interval),
    renewed TIMESTAMPTZ CHECK (INTERVAL '@ 2 hours 30 secs ago' + now() < renewed),
    reminded TIMESTAMPTZ CHECK (now() + INTERVAL '-1 hour +90 minutes 250 milliseconds' >= reminded),
    rewound TIMESTAMPTZ CHECK (rewound >= now() - INTERVAL '-00:10:00'),
    started TIMESTAMPTZ NOT NULL,
    CHECK (started <= now() + INTERVAL '5 minutes' OR ended IS NOT NULL)
);
CREATE TABLE blinks (
    id INT PRIMARY KEY,
    clock TIMESTAMPTZ NOT NULL CHECK (clock <= now() + '00:00:01.75'::interval),
    millis TIMESTAMPTZ NOT NULL CHECK (millis <= now() + INTERVAL '1750 ms'),
    micros TIMESTAMPTZ NOT NULL CHECK (micros <= now() + INTERVAL '1 s 750000 us')
);
CREATE TABLE readings (
    id INT PRIMARY KEY,
    volume DOUBLE PRECISION CHECK (volume >= 0.0 AND volume < 'Infinity'::double precision),
    depth DOUBLE PRECISION NOT NULL CHECK ('-inf'::FLOAT8 < depth) CHECK (depth <= ' 1.5e3 '::float8),
    ratio REAL NOT NULL CHECK (ratio < '+INFINITY'::real)
);
CREATE TABLE orderings (
    id INT PRIMARY KEY,
    same DOUBLE PRECISION NOT NULL CHECK (same = same),
    zero DOUBLE PRECISION CHECK (zero = 0.0),
    bounded DOUBLE PRECISION NOT NULL CHECK (bounded < 1.0),
    floor REAL NOT NULL CHECK (0 < floor),
    lower DOUBLE PRECISION NOT NULL,
    upper DOUBLE PRECISION NOT NULL,
    CHECK (lower < upper)
);
CREATE TABLE namespaces (
    id INT PRIMARY KEY,
    owner INT,
    reserved BOOLEAN NOT NULL,
    retired BOOLEAN,
    hidden BOOLEAN,
    archived BOOLEAN NOT NULL CHECK (NOT archived),
    slug TEXT NOT NULL CHECK (NOT (slug LIKE 'x%')) CHECK (NOT (slug ILIKE '%z')),
    CHECK (NOT reserved OR owner IS NULL),
    CHECK (NOT retired OR owner IS NOT NULL),
    CHECK (NOT (retired AND hidden))
);
CREATE TABLE principals (
    id INT PRIMARY KEY,
    kind TEXT NOT NULL,
    namespace_id UUID NOT NULL,
    parent_id UUID CHECK (parent_id <> '{A0EEBC99-9C0B4EF8-BB6D6BB9-BD380A11}'::uuid),
    rank INT NOT NULL CHECK (rank < '100'),
    CHECK (kind NOT IN ('user', 'everyone', 'signed_in') OR namespace_id = 'bc3cf2e2-768c-4af9-bf86-65f23378a212')
);
CREATE TABLE teams (
    namespace_id INT NOT NULL,
    id INT NOT NULL,
    parent_namespace_id INT,
    parent_id INT,
    PRIMARY KEY (namespace_id, id),
    CHECK ((parent_namespace_id, parent_id) <> (namespace_id, id))
);
CREATE TABLE mirrors (
    id INT PRIMARY KEY,
    low INT NOT NULL,
    high INT NOT NULL,
    copy_low INT NOT NULL,
    copy_high INT,
    label TEXT NOT NULL,
    CHECK ((low, high) <> (high, low)),
    CHECK ((low, high) = (copy_low, copy_high)),
    CHECK (((copy_low, low)) = (low, copy_low)),
    CHECK ((label, low) <> ('none', 0))
);
CREATE TABLE equalities (
    id INT PRIMARY KEY,
    pinned INT NOT NULL CHECK (pinned = 5) CHECK (5 = pinned),
    first_count INT NOT NULL,
    second_count INT NOT NULL,
    CHECK (first_count = second_count)
);
CREATE TABLE consents (
    id INT PRIMARY KEY,
    allowance_percent INT CHECK (allowance_percent BETWEEN 0 AND 100),
    ratio DOUBLE PRECISION NOT NULL CHECK (ratio NOT BETWEEN 0.25 AND 0.75),
    rating INT NOT NULL CHECK ((rating BETWEEN 1 AND 5) = true),
    amount INT NOT NULL,
    low INT,
    high INT,
    CHECK (amount BETWEEN low AND high)
);
CREATE TABLE spans (
    id INT PRIMARY KEY,
    amount INT NOT NULL,
    low INT,
    high INT,
    gap_low INT,
    gap_high INT,
    CHECK (amount = 0 OR amount BETWEEN low AND high),
    CHECK (amount = 0 OR amount NOT BETWEEN gap_low AND gap_high)
);
CREATE TABLE expressions (
    id INT PRIMARY KEY,
    table_name TEXT NOT NULL CHECK ((table_name ~ '^[a-z_][a-z0-9_]*$') AND length(table_name) <= 63),
    wake_url TEXT CHECK ((wake_url ~ '^https://[^[:space:]/?#]+') AND length(wake_url) <= 2048),
    shout TEXT NOT NULL CHECK (shout ~* '^x[a-c]+\\d{2,3}$'),
    tame TEXT NOT NULL CHECK (tame !~ 'a.b') CHECK (tame !~* '^QU'),
    code TEXT NOT NULL CHECK (code ~ '^(ab|c)?\\.\\u00e9{2}$|\\A\\(\\x41*?\\)\\Z'),
    bracket TEXT NOT NULL CHECK (bracket ~ '^[]a\\-]\\s\\w+$'),
    lowered TEXT CHECK (lower(lowered) ~ '^[a-z]*$'),
    digitless TEXT NOT NULL CHECK (NOT (digitless ~ '\\d'))
);
CREATE TABLE syntaxes (
    id INT PRIMARY KEY,
    quoted TEXT NOT NULL CHECK (quoted ~ '***=a.b') CHECK (quoted ~ '(?q)a.b'),
    opted TEXT NOT NULL CHECK (opted ~ '***:(?it)^ab$') CHECK (opted ~* '(?cs)B'),
    escapes TEXT NOT NULL CHECK (escapes ~ '^\\a\\b\\B\\e\\f\\n\\r\\t\\v\\cA\\u0041\\U00000042\\x43\\0\\012\\x7b$'),
    shorthands TEXT NOT NULL CHECK (shorthands ~ '^\\D\\S\\W[\\D][\\d\\s]$'),
    classes TEXT NOT NULL CHECK (classes ~ '^[[:alnum:]][[:alpha:]][[:ascii:]][[:blank:]][[:cntrl:]][[:digit:]][[:graph:]][[:lower:]][[:print:]][[:punct:]][[:space:]][[:upper:]][[:word:]][[:xdigit:]]$'),
    cased TEXT NOT NULL CHECK (cased ~* '^[[:lower:]]+$'),
    folded TEXT NOT NULL CHECK (folded ~* '^(İ|ß|ᾳ|[ῳ]|ᾀ)$'),
    ranged TEXT NOT NULL CHECK (ranged ~ '^[\\x01-\\t]{2,}$'),
    lettered TEXT NOT NULL CHECK (lettered ~ '^\\é\\%[--/]+[\\é]$'),
    numbered TEXT NOT NULL CHECK (numbered ~ '^(a)\\101\\12\\0101\\400[\\101-\\103]$')
);
CREATE TABLE similars (
    id INT PRIMARY KEY,
    sku TEXT NOT NULL CHECK (sku SIMILAR TO '[A-Z]{3}-[0-9]+'),
    domain TEXT CHECK (domain SIMILAR TO '%.(com|org)'),
    literal TEXT NOT NULL CHECK (literal SIMILAR TO '^a$|\\%_'),
    hashed TEXT NOT NULL CHECK (hashed SIMILAR TO '#%#_%' ESCAPE '#'),
    unescaped TEXT NOT NULL CHECK (unescaped NOT SIMILAR TO 'a\\%' ESCAPE ''),
    quoted TEXT NOT NULL CHECK (quoted SIMILAR TO 'a\\\"b\\\"c'),
    bracketed TEXT NOT NULL CHECK (bracketed SIMILAR TO '[^]%]\\[x'),
    dangling TEXT NOT NULL CHECK (dangling SIMILAR TO 'ab\\'),
    accented TEXT NOT NULL CHECK (accented SIMILAR TO 'é_x' ESCAPE 'é'),
    classed TEXT NOT NULL CHECK (classed SIMILAR TO '[[:digit:]\\]+' ESCAPE '#')
);
CREATE TABLE annotations (
    id INT PRIMARY KEY,
    note TEXT,
    trusted BOOLEAN NOT NULL,
    CHECK (note ~ '^@' OR trusted)
);
CREATE TABLE limits (
    id INT PRIMARY KEY,
    label TEXT NOT NULL,
    label_cap INTEGER NOT NULL,
    cast_label TEXT NOT NULL,
    cast_label_cap INTEGER NOT NULL,
    floor_label TEXT NOT NULL,
    floor_cap INTEGER NOT NULL,
    payload BYTEA NOT NULL,
    payload_cap BIGINT NOT NULL,
    cast_payload BYTEA NOT NULL,
    cast_payload_cap BIGINT NOT NULL,
    note TEXT,
    note_cap SMALLINT,
    used INTEGER NOT NULL,
    budget BIGINT NOT NULL,
    CHECK (length(label) <= label_cap),
    CHECK (length(cast_label)::INTEGER <= cast_label_cap),
    CHECK (floor_cap >= length(floor_label)),
    CHECK (octet_length(payload) <= payload_cap),
    CHECK (octet_length(cast_payload)::BIGINT <= cast_payload_cap),
    CHECK (length(note) <= note_cap),
    CHECK (used <= budget)
);
CREATE TABLE conversions (
    id INT PRIMARY KEY,
    rounded DOUBLE PRECISION NOT NULL CHECK (rounded::integer = 2),
    small REAL CHECK (small::smallint <> 0),
    tally DOUBLE PRECISION,
    cap INT NOT NULL,
    CHECK (tally::bigint <= cap)
);
CREATE TABLE bounds (
    id INT PRIMARY KEY,
    capped DOUBLE PRECISION NOT NULL,
    ceiling INT,
    CHECK (is_ordered(capped::integer, ceiling))
);
CREATE TABLE flagged_bounds (
    id INT PRIMARY KEY,
    capped DOUBLE PRECISION NOT NULL,
    ceiling INT,
    CHECK (is_ordered(capped::integer, ceiling) = true)
);
CREATE TABLE payloads (
    id INT PRIMARY KEY,
    body TEXT NOT NULL CHECK (body IS JSON),
    draft TEXT CHECK (draft IS NOT JSON),
    kind TEXT NOT NULL,
    content TEXT,
    CHECK (kind <> 'json' OR content IS JSON),
    CHECK (kind <> 'raw' OR (NOT (content IS JSON) AND length(content) > 2))
);
CREATE TABLE handles (
    id INT PRIMARY KEY,
    kind VARCHAR NOT NULL CHECK (kind IN ('a', 'b')),
    other VARCHAR(10) CHECK (other NOT IN ('x', 'y')),
    handle VARCHAR(20) NOT NULL
        CHECK (handle <> '')
        CHECK (length(handle) <= 5)
        CHECK (handle NOT LIKE 'x%')
        CHECK (handle NOT ILIKE '%Z'),
    prefixed VARCHAR CHECK (prefixed LIKE 'p%'),
    slug VARCHAR CHECK (slug ~ '^[a-z]+$'),
    code VARCHAR NOT NULL CHECK (code SIMILAR TO '[A-Z]+'),
    label VARCHAR CHECK (label = lower(label)),
    mixed VARCHAR CHECK (mixed IN ('a', label)),
    weight DOUBLE PRECISION NOT NULL CHECK (weight > 0.5),
    stamped TIMESTAMPTZ NOT NULL CHECK (stamped <= NOW())
);
CREATE TABLE spellings (
    id INT PRIMARY KEY,
    enabled BOOLEAN NOT NULL CHECK (enabled = 'yes'),
    amount INT NOT NULL CHECK (amount < 1e0),
    grouped SMALLINT NOT NULL CHECK (grouped <> ' 1_000 '),
    ceiling INT NOT NULL CHECK (ceiling <= 2.5),
    floor BIGINT NOT NULL CHECK (-1.5 < floor),
    scaled SMALLINT NOT NULL CHECK (scaled < 2.5),
    negated INT NOT NULL CHECK (NOT (negated > 2.5)),
    outside INT NOT NULL CHECK (outside NOT BETWEEN 2.5 AND 10.5),
    big BIGINT NOT NULL CHECK (big < 3000000000)
);
CREATE TABLE declarations (
    id INT PRIMARY KEY,
    unit TEXT,
    unit_code TEXT,
    CONSTRAINT value_declarations_unit_kind
        CHECK (CASE WHEN is_unit(unit) THEN is_commensurable(unit, unit_code) ELSE TRUE END)
);
CREATE TABLE measures (
    id INT PRIMARY KEY,
    unit TEXT NOT NULL,
    unit_code TEXT NOT NULL,
    CHECK (CASE WHEN is_unit(unit) THEN is_commensurable(unit, unit_code) ELSE TRUE END)
);
CREATE TABLE gauges (
    id INT PRIMARY KEY,
    kind TEXT NOT NULL CHECK (CASE WHEN kind ~ '^x' THEN length(kind) > 3 ELSE kind <> 'y' END),
    level INT CHECK (CASE WHEN level IS NULL THEN FALSE WHEN level IS NOT NULL THEN level >= 0 END),
    trusted BOOLEAN NOT NULL,
    CHECK (CASE WHEN kind = 'percent' THEN level <= 100 WHEN level > 10 THEN kind = 'high' END),
    CHECK (trusted OR NOT CASE WHEN level = 7 THEN TRUE ELSE FALSE END),
    CHECK (CASE WHEN trusted THEN NULL WHEN kind = 'none' THEN FALSE ELSE TRUE END)
);
CREATE TABLE choices (
    id INT PRIMARY KEY,
    kind TEXT NOT NULL,
    level INT NOT NULL,
    trusted BOOLEAN NOT NULL,
    CHECK (CASE WHEN trusted THEN TRUE WHEN level > 10 THEN TRUE ELSE kind = 'a' END),
    CHECK (CASE WHEN trusted THEN level > 0 WHEN kind = 'b' THEN FALSE ELSE TRUE END),
    CHECK (CASE WHEN level = 99 THEN FALSE ELSE TRUE END)
);
";

const CHECKS_MANIFEST: &str = r#"[package]
name = "checks"
version = "0.1.0"
edition = "2024"
"#;

const CHECKS_LIB: &str = r#"//! Validation functions the schema's check constraints call.

/// A text that breaks a validation function.
#[derive(Debug)]
pub struct Rejected(&'static str);

impl core::fmt::Display for Rejected {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(self.0)
    }
}

impl core::error::Error for Rejected {}

/// Accepts a text without uppercase letters.
///
/// # Errors
///
/// Rejects a text with an uppercase letter.
pub fn is_lowercase(value: &str) -> Result<(), Rejected> {
    if value.chars().any(char::is_uppercase) { Err(Rejected("not lowercase")) } else { Ok(()) }
}

/// Accepts a first text shorter than the second.
///
/// # Errors
///
/// Rejects a first text at least as long as the second.
pub fn is_shorter(first: &str, second: &str) -> Result<(), Rejected> {
    if first.chars().count() < second.chars().count() { Ok(()) } else { Err(Rejected("not shorter")) }
}

/// Accepts a positive number.
///
/// # Errors
///
/// Rejects zero and negative numbers.
pub fn is_positive(value: &i32) -> Result<(), Rejected> {
    if *value > 0 { Ok(()) } else { Err(Rejected("not positive")) }
}

/// Accepts an even number.
///
/// # Errors
///
/// Rejects an odd number.
pub fn is_even(value: &i32) -> Result<(), Rejected> {
    if *value % 2 == 0 { Ok(()) } else { Err(Rejected("not even")) }
}

/// Rejects a first integer above the second.
///
/// # Errors
///
/// Returns [`Rejected`] when `first` is above `second`.
pub fn is_ordered(first: &i32, second: &i32) -> Result<(), Rejected> {
    if first <= second { Ok(()) } else { Err(Rejected("not ordered")) }
}

/// Accepts a known unit.
///
/// # Errors
///
/// Rejects any other text.
pub fn is_unit(unit: &str) -> Result<(), Rejected> {
    if matches!(unit, "m" | "km" | "s") { Ok(()) } else { Err(Rejected("not a unit")) }
}

/// Accepts two units of one dimension.
///
/// # Errors
///
/// Rejects units of different dimensions.
///
/// # Panics
///
/// Panics when `unit` is no unit.
pub fn is_commensurable(unit: &str, other: &str) -> Result<(), Rejected> {
    assert!(is_unit(unit).is_ok(), "`{unit}` is no unit");
    if (unit == "s") == (other == "s") { Ok(()) } else { Err(Rejected("not commensurable")) }
}
"#;

const ASSERTIONS_MANIFEST: &str = r#"[package]
name = "assertions"
version = "0.1.0"
edition = "2024"

[dependencies]
diesel-builders.workspace = true
validation-errors.workspace = true
synql-check-translation-ranges.workspace = true
synql-check-translation-labels.workspace = true
synql-check-translation-scores.workspace = true
synql-check-translation-overrides.workspace = true
synql-check-translation-windows.workspace = true
synql-check-translation-codes.workspace = true
synql-check-translation-budgets.workspace = true
synql-check-translation-flags.workspace = true
synql-check-translation-switches.workspace = true
synql-check-translation-memos.workspace = true
synql-check-translation-deadlines.workspace = true
synql-check-translation-docs.workspace = true
synql-check-translation-tallies.workspace = true
synql-check-translation-contacts.workspace = true
synql-check-translation-patterns.workspace = true
synql-check-translation-digests.workspace = true
synql-check-translation-enrolments.workspace = true
synql-check-translation-tiers.workspace = true
synql-check-translation-stamps.workspace = true
synql-check-translation-leases.workspace = true
synql-check-translation-blinks.workspace = true
synql-check-translation-readings.workspace = true
synql-check-translation-orderings.workspace = true
synql-check-translation-namespaces.workspace = true
synql-check-translation-principals.workspace = true
synql-check-translation-teams.workspace = true
synql-check-translation-mirrors.workspace = true
synql-check-translation-equalities.workspace = true
synql-check-translation-consents.workspace = true
synql-check-translation-spans.workspace = true
synql-check-translation-expressions.workspace = true
synql-check-translation-annotations.workspace = true
synql-check-translation-syntaxes.workspace = true
synql-check-translation-similars.workspace = true
synql-check-translation-limits.workspace = true
synql-check-translation-payloads.workspace = true
synql-check-translation-conversions.workspace = true
synql-check-translation-bounds.workspace = true
synql-check-translation-flagged_bounds.workspace = true
synql-check-translation-handles.workspace = true
synql-check-translation-spellings.workspace = true
synql-check-translation-declarations.workspace = true
synql-check-translation-measures.workspace = true
synql-check-translation-gauges.workspace = true
synql-check-translation-choices.workspace = true
rosetta-utc.workspace = true
rosetta-uuid.workspace = true
serde_json.workspace = true
"#;

const ASSERTIONS_TEST: &str = r##"//! Assertions over the generated validation code.

use diesel_builders::{SetColumn, TableExt, ValidateColumn, ValidateRecord};
use validation_errors::{ValidationError, ValidationErrorKind};

fn is_check_violation(result: Result<(), ValidationError>) -> bool {
    matches!(result, Err(error) if matches!(error.kind(), ValidationErrorKind::CheckViolated { .. }))
}

fn is_function_rejection(result: Result<(), ValidationError>) -> bool {
    matches!(result, Err(error) if matches!(error.kind(), ValidationErrorKind::Generic { .. }))
}

#[test]
fn arithmetic_comparisons_pass_on_null_and_fail_on_false() {
    use synql_check_translation_ranges::ranges;
    let validate = |low: i32, high: Option<i32>| {
        let mut values = ranges::table::empty_new_values();
        SetColumn::<ranges::low>::set_column(&mut values, low);
        SetColumn::<ranges::high>::set_column(&mut values, high);
        ValidateRecord::<ranges::table>::validate_record(&values)
    };
    assert!(validate(1, Some(5)).is_ok());
    assert!(validate(1, None).is_ok());
    assert!(is_check_violation(validate(4, Some(5))));
}

#[test]
fn single_column_checks_validate_the_value() {
    use synql_check_translation_labels::labels;
    use synql_check_translation_scores::scores;
    type Labels = <labels::table as TableExt>::NewValues;
    type Scores = <scores::table as TableExt>::NewValues;

    assert!(<Labels as ValidateColumn<labels::label>>::validate_column(&"abc".to_owned()).is_ok());
    assert!(is_check_violation(<Labels as ValidateColumn<labels::label>>::validate_column(
        &"ab".to_owned()
    )));
    assert!(is_check_violation(<Labels as ValidateColumn<labels::label>>::validate_column(
        &"none".to_owned()
    )));
    assert!(<Scores as ValidateColumn<scores::score>>::validate_column(&3).is_ok());
    assert!(is_check_violation(<Scores as ValidateColumn<scores::score>>::validate_column(&-1)));
    assert!(<Scores as ValidateColumn<scores::bonus>>::validate_column(&99).is_ok());
    assert!(matches!(
        <Scores as ValidateColumn<scores::bonus>>::validate_column(&100),
        Err(error) if matches!(error.kind(), ValidationErrorKind::MustBeStrictlySmallerThanScalar(..))
    ));
}

#[test]
fn or_follows_three_valued_logic() {
    use synql_check_translation_overrides::overrides;
    let validate = |low: i32, high: Option<i32>, note: Option<&str>| {
        let mut values = overrides::table::empty_new_values();
        SetColumn::<overrides::low>::set_column(&mut values, low);
        SetColumn::<overrides::high>::set_column(&mut values, high);
        SetColumn::<overrides::note>::set_column(&mut values, note.map(str::to_owned));
        ValidateRecord::<overrides::table>::validate_record(&values)
    };
    assert!(validate(5, None, None).is_ok());
    assert!(validate(5, Some(9), None).is_ok());
    assert!(validate(5, Some(1), None).is_ok());
    assert!(validate(5, Some(1), Some("override")).is_ok());
    assert!(is_check_violation(validate(5, Some(1), Some("locked"))));
}

#[test]
fn unmapped_literal_casts_preserve_non_nullness() {
    use synql_check_translation_tiers::tiers;
    type Tiers = <tiers::table as TableExt>::NewValues;
    assert!(<Tiers as ValidateColumn<tiers::range_present>>::validate_column(&true).is_ok());
    assert!(is_check_violation(
        <Tiers as ValidateColumn<tiers::range_present>>::validate_column(&false)
    ));
}

#[test]
fn in_lists_match_any_item_and_not_in_lists_none() {
    use synql_check_translation_tiers::tiers;
    type Tiers = <tiers::table as TableExt>::NewValues;
    assert!(<Tiers as ValidateColumn<tiers::tier>>::validate_column(&2).is_ok());
    assert!(is_check_violation(<Tiers as ValidateColumn<tiers::tier>>::validate_column(&3)));
    assert!(<Tiers as ValidateColumn<tiers::kind>>::validate_column(&"z".to_owned()).is_ok());
    assert!(is_check_violation(<Tiers as ValidateColumn<tiers::kind>>::validate_column(
        &"y".to_owned()
    )));
    assert!(<Tiers as ValidateColumn<tiers::kind>>::validate_column(&"w".to_owned()).is_ok());
    assert!(<Tiers as ValidateColumn<tiers::kind>>::validate_column(&"Q".to_owned()).is_ok());
    assert!(is_check_violation(<Tiers as ValidateColumn<tiers::kind>>::validate_column(
        &"q".to_owned()
    )));

    let validate = |tier: Option<i32>, cap: Option<i32>| {
        let mut values = tiers::table::empty_new_values();
        SetColumn::<tiers::tier>::set_column(&mut values, tier);
        SetColumn::<tiers::kind>::set_column(&mut values, "z".to_owned());
        SetColumn::<tiers::cap>::set_column(&mut values, cap);
        ValidateRecord::<tiers::table>::validate_record(&values)
    };
    assert!(validate(None, Some(2)).is_ok());
    assert!(validate(Some(1), Some(2)).is_ok());
    assert!(validate(Some(2), Some(2)).is_ok());
    assert!(validate(Some(2), None).is_ok());
    assert!(is_check_violation(validate(Some(2), Some(3))));
}

#[test]
fn and_follows_three_valued_logic() {
    use synql_check_translation_windows::windows;
    let validate = |opens: Option<i32>, closes: Option<i32>| {
        let mut values = windows::table::empty_new_values();
        SetColumn::<windows::opens>::set_column(&mut values, opens);
        SetColumn::<windows::closes>::set_column(&mut values, closes);
        ValidateRecord::<windows::table>::validate_record(&values)
    };
    assert!(validate(None, None).is_ok());
    assert!(validate(Some(1), Some(2)).is_ok());
    assert!(is_check_violation(validate(Some(1), None)));
    assert!(is_check_violation(validate(Some(3), Some(2))));
}

#[test]
fn validation_functions_reject_through_their_own_error_or_the_check() {
    use synql_check_translation_codes::codes;
    type Codes = <codes::table as TableExt>::NewValues;
    let validate = |code: Option<&str>, alias: Option<&str>| {
        let mut values = codes::table::empty_new_values();
        SetColumn::<codes::code>::set_column(&mut values, code.map(str::to_owned));
        SetColumn::<codes::alias>::set_column(&mut values, alias.map(str::to_owned));
        ValidateRecord::<codes::table>::validate_record(&values)
    };

    assert!(<Codes as ValidateColumn<codes::code>>::validate_column(&"abc".to_owned()).is_ok());
    assert!(is_function_rejection(<Codes as ValidateColumn<codes::code>>::validate_column(
        &"Abc".to_owned()
    )));
    assert!(validate(Some("ab"), Some("abc")).is_ok());
    assert!(validate(None, Some("abc")).is_ok());
    assert!(validate(None, None).is_ok());
    assert!(is_check_violation(validate(None, Some("Abc"))));
    assert!(is_function_rejection(validate(Some("abcd"), Some("abc"))));
}

#[test]
fn arithmetic_with_leading_literals_and_every_operator() {
    use synql_check_translation_budgets::budgets;
    let validate = |spent: i32, cap: i32| {
        let mut values = budgets::table::empty_new_values();
        SetColumn::<budgets::spent>::set_column(&mut values, spent);
        SetColumn::<budgets::cap>::set_column(&mut values, cap);
        ValidateRecord::<budgets::table>::validate_record(&values)
    };
    assert!(validate(5, 20).is_ok());
    assert!(is_check_violation(validate(15, 20)));
}

#[test]
fn boolean_columns_and_literals() {
    use synql_check_translation_flags::flags;
    use synql_check_translation_switches::switches;
    type Switches = <switches::table as TableExt>::NewValues;
    let validate = |enabled: bool, label: Option<&str>| {
        let mut values = flags::table::empty_new_values();
        SetColumn::<flags::enabled>::set_column(&mut values, enabled);
        SetColumn::<flags::label>::set_column(&mut values, label.map(str::to_owned));
        ValidateRecord::<flags::table>::validate_record(&values)
    };
    assert!(validate(true, None).is_ok());
    assert!(validate(false, Some("x")).is_ok());
    assert!(is_check_violation(validate(false, None)));
    assert!(<Switches as ValidateColumn<switches::on_off>>::validate_column(&true).is_ok());
    assert!(is_check_violation(<Switches as ValidateColumn<switches::on_off>>::validate_column(
        &false
    )));
}

#[test]
fn not_negates_booleans_and_leaves_null_null() {
    use synql_check_translation_namespaces::namespaces;
    type Namespaces = <namespaces::table as TableExt>::NewValues;
    let validate =
        |reserved: bool, retired: Option<bool>, hidden: Option<bool>, owner: Option<i32>| {
            let mut values = namespaces::table::empty_new_values();
            SetColumn::<namespaces::owner>::set_column(&mut values, owner);
            SetColumn::<namespaces::reserved>::set_column(&mut values, reserved);
            SetColumn::<namespaces::retired>::set_column(&mut values, retired);
            SetColumn::<namespaces::hidden>::set_column(&mut values, hidden);
            SetColumn::<namespaces::archived>::set_column(&mut values, false);
            SetColumn::<namespaces::slug>::set_column(&mut values, "a".to_owned());
            ValidateRecord::<namespaces::table>::validate_record(&values)
        };
    assert!(validate(false, None, None, Some(1)).is_ok());
    assert!(validate(true, None, None, None).is_ok());
    assert!(is_check_violation(validate(true, None, None, Some(1))));
    assert!(validate(false, Some(false), None, None).is_ok());
    assert!(is_check_violation(validate(false, Some(true), None, None)));
    assert!(validate(false, Some(true), None, Some(1)).is_ok());
    assert!(is_check_violation(validate(false, Some(true), Some(true), Some(1))));
    assert!(validate(false, Some(true), Some(false), Some(1)).is_ok());
    assert!(<Namespaces as ValidateColumn<namespaces::archived>>::validate_column(&false).is_ok());
    assert!(is_check_violation(
        <Namespaces as ValidateColumn<namespaces::archived>>::validate_column(&true)
    ));
    assert!(<Namespaces as ValidateColumn<namespaces::slug>>::validate_column(&"ax".to_owned()).is_ok());
    assert!(is_check_violation(<Namespaces as ValidateColumn<namespaces::slug>>::validate_column(
        &"xa".to_owned()
    )));
    assert!(is_check_violation(<Namespaces as ValidateColumn<namespaces::slug>>::validate_column(
        &"aZ".to_owned()
    )));
}

#[test]
fn lengths_of_null_text_and_functions_of_numbers() {
    use synql_check_translation_memos::memos;
    type Memos = <memos::table as TableExt>::NewValues;
    let validate = |memo: Option<&str>, priority: i32| {
        let mut values = memos::table::empty_new_values();
        SetColumn::<memos::memo>::set_column(&mut values, memo.map(str::to_owned));
        SetColumn::<memos::priority>::set_column(&mut values, priority);
        ValidateRecord::<memos::table>::validate_record(&values)
    };
    assert!(validate(None, 0).is_ok());
    assert!(validate(Some("abc"), 0).is_ok());
    assert!(is_check_violation(validate(Some("ab"), 0)));
    assert!(<Memos as ValidateColumn<memos::priority>>::validate_column(&1).is_ok());
    assert!(is_function_rejection(<Memos as ValidateColumn<memos::priority>>::validate_column(&0)));
}

#[test]
fn schema_qualified_calls_reach_their_function() {
    use synql_check_translation_tallies::tallies;
    type Tallies = <tallies::table as TableExt>::NewValues;
    assert!(<Tallies as ValidateColumn<tallies::tally>>::validate_column(&2).is_ok());
    assert!(is_function_rejection(<Tallies as ValidateColumn<tallies::tally>>::validate_column(&3)));
}

#[test]
fn like_matches_postgresql_wildcards_and_casing() {
    use synql_check_translation_contacts::contacts;
    use synql_check_translation_patterns::patterns;
    type Contacts = <contacts::table as TableExt>::NewValues;
    type Patterns = <patterns::table as TableExt>::NewValues;
    let email =
        |value: &str| <Contacts as ValidateColumn<contacts::email>>::validate_column(&value.to_owned());
    let path =
        |value: &str| <Patterns as ValidateColumn<patterns::path>>::validate_column(&value.to_owned());
    let code =
        |value: &str| <Patterns as ValidateColumn<patterns::code>>::validate_column(&value.to_owned());
    let tag =
        |value: &str| <Patterns as ValidateColumn<patterns::tag>>::validate_column(&value.to_owned());
    let shout =
        |value: &str| <Patterns as ValidateColumn<patterns::shout>>::validate_column(&value.to_owned());
    let anything = |value: &str| {
        <Patterns as ValidateColumn<patterns::anything>>::validate_column(&value.to_owned())
    };
    let exact =
        |value: &str| <Patterns as ValidateColumn<patterns::exact>>::validate_column(&value.to_owned());
    let spread = |value: &str| {
        <Patterns as ValidateColumn<patterns::spread>>::validate_column(&value.to_owned())
    };

    assert!(email("a@b").is_ok());
    assert!(email("first.last@example.org").is_ok());
    assert!(is_check_violation(email("@b")));
    assert!(is_check_violation(email("a@")));
    assert!(is_check_violation(email("ab")));
    assert!(is_check_violation(email("A@b")));

    assert!(path("/src/main.rs").is_ok());
    assert!(path("/a/.rs").is_ok());
    assert!(path("/a/b/c.rs").is_ok());
    assert!(is_check_violation(path("/main.rs")));
    assert!(is_check_violation(path("/a/b.rsx")));
    assert!(is_check_violation(path("src/a.rs")));

    assert!(code("a_bc").is_ok());
    assert!(code("a_bxyzc").is_ok());
    assert!(is_check_violation(code("axbc")));
    assert!(is_check_violation(code("a_bcd")));
    assert!(is_check_violation(code("a\\_bc")));

    assert!(tag("XaaYbZ").is_ok());
    assert!(tag("xAyBz").is_ok());
    assert!(tag("xybz").is_ok());
    assert!(is_check_violation(tag("xyz")));
    assert!(is_check_violation(tag("ayBz")));

    assert!(shout("ÀBC").is_ok());
    assert!(is_check_violation(shout("AbC")));

    assert!(anything("").is_ok());

    assert!(exact("abc").is_ok());
    assert!(exact("aÀc").is_ok());
    assert!(is_check_violation(exact("ac")));
    assert!(is_check_violation(exact("abcd")));
    assert!(is_check_violation(exact("xbc")));

    assert!(spread("ab").is_ok());
    assert!(spread("xaxxbx").is_ok());
    assert!(spread("bab").is_ok());
    assert!(is_check_violation(spread("ba")));
    assert!(is_check_violation(spread("")));
}

#[test]
fn regexes_match_as_postgresql_matches_them() {
    use synql_check_translation_expressions::expressions;
    type Expressions = <expressions::table as TableExt>::NewValues;
    let table_name = |value: &str| {
        <Expressions as ValidateColumn<expressions::table_name>>::validate_column(&value.to_owned())
    };
    let wake_url = |value: &str| {
        <Expressions as ValidateColumn<expressions::wake_url>>::validate_column(&value.to_owned())
    };
    let shout = |value: &str| {
        <Expressions as ValidateColumn<expressions::shout>>::validate_column(&value.to_owned())
    };
    let tame = |value: &str| {
        <Expressions as ValidateColumn<expressions::tame>>::validate_column(&value.to_owned())
    };
    let code = |value: &str| {
        <Expressions as ValidateColumn<expressions::code>>::validate_column(&value.to_owned())
    };
    let bracket = |value: &str| {
        <Expressions as ValidateColumn<expressions::bracket>>::validate_column(&value.to_owned())
    };
    let lowered = |value: &str| {
        <Expressions as ValidateColumn<expressions::lowered>>::validate_column(&value.to_owned())
    };
    let digitless = |value: &str| {
        <Expressions as ValidateColumn<expressions::digitless>>::validate_column(&value.to_owned())
    };

    assert!(table_name("app_list_entries").is_ok());
    assert!(table_name("_x9").is_ok());
    assert!(table_name(&"a".repeat(63)).is_ok());
    assert!(table_name(&"a".repeat(64)).is_err());
    assert!(is_check_violation(table_name("9lives")));
    assert!(is_check_violation(table_name("Apps")));
    assert!(is_check_violation(table_name("apps-list")));
    assert!(is_check_violation(table_name("")));
    assert!(is_check_violation(table_name("apps\n")));

    assert!(wake_url("https://example.org/wake?now").is_ok());
    assert!(wake_url("https://é").is_ok());
    assert!(is_check_violation(wake_url("http://example.org")));
    assert!(is_check_violation(wake_url("https://")));
    assert!(is_check_violation(wake_url("https:///path")));
    assert!(is_check_violation(wake_url("https:// example.org")));
    assert!(is_check_violation(wake_url("https://\u{2003}example.org")));
    assert!(is_check_violation(wake_url(" https://example.org")));

    assert!(shout("xab12").is_ok());
    assert!(shout("XaBC123").is_ok());
    assert!(is_check_violation(shout("xd12")));
    assert!(is_check_violation(shout("xa1")));
    assert!(is_check_violation(shout("xa1234")));

    assert!(tame("ab").is_ok());
    assert!(tame("aqu").is_ok());
    assert!(is_check_violation(tame("xa\nb")));
    assert!(is_check_violation(tame("aéb")));
    assert!(is_check_violation(tame("qUiet")));

    assert!(code("ab.éé").is_ok());
    assert!(code(".éé").is_ok());
    assert!(code("()").is_ok());
    assert!(code("(AA)").is_ok());
    assert!(is_check_violation(code("abc.éé")));
    assert!(is_check_violation(code("ab.é")));
    assert!(is_check_violation(code("abxéé")));
    assert!(is_check_violation(code("(a)")));
    assert!(is_check_violation(code("x(A)")));

    assert!(bracket("] x").is_ok());
    assert!(bracket("-\tü_1").is_ok());
    assert!(bracket("a\u{3000}x").is_ok());
    assert!(is_check_violation(bracket("\\ x")));
    assert!(is_check_violation(bracket("b x")));
    assert!(is_check_violation(bracket("a x-")));

    assert!(lowered("ABC").is_ok());
    assert!(is_check_violation(lowered("À")));

    assert!(digitless("abc").is_ok());
    assert!(is_check_violation(digitless("a1")));
    assert!(digitless("a\u{663}").is_ok());
}

#[test]
fn regexes_follow_three_valued_logic() {
    use synql_check_translation_annotations::annotations;
    let validate = |note: Option<&str>, trusted: bool| {
        let mut values = annotations::table::empty_new_values();
        SetColumn::<annotations::note>::set_column(&mut values, note.map(str::to_owned));
        SetColumn::<annotations::trusted>::set_column(&mut values, trusted);
        ValidateRecord::<annotations::table>::validate_record(&values)
    };
    assert!(validate(None, false).is_ok());
    assert!(validate(Some("@tag"), false).is_ok());
    assert!(validate(Some("tag"), true).is_ok());
    assert!(is_check_violation(validate(Some("tag"), false)));
}

#[test]
fn regex_syntax_reads_as_postgresql_reads_it() {
    use synql_check_translation_syntaxes::syntaxes;
    type Syntaxes = <syntaxes::table as TableExt>::NewValues;
    let quoted = |value: &str| {
        <Syntaxes as ValidateColumn<syntaxes::quoted>>::validate_column(&value.to_owned())
    };
    let opted = |value: &str| {
        <Syntaxes as ValidateColumn<syntaxes::opted>>::validate_column(&value.to_owned())
    };
    let escapes = |value: &str| {
        <Syntaxes as ValidateColumn<syntaxes::escapes>>::validate_column(&value.to_owned())
    };
    let shorthands = |value: &str| {
        <Syntaxes as ValidateColumn<syntaxes::shorthands>>::validate_column(&value.to_owned())
    };
    let classes = |value: &str| {
        <Syntaxes as ValidateColumn<syntaxes::classes>>::validate_column(&value.to_owned())
    };
    let cased = |value: &str| {
        <Syntaxes as ValidateColumn<syntaxes::cased>>::validate_column(&value.to_owned())
    };
    let folded = |value: &str| {
        <Syntaxes as ValidateColumn<syntaxes::folded>>::validate_column(&value.to_owned())
    };
    let ranged = |value: &str| {
        <Syntaxes as ValidateColumn<syntaxes::ranged>>::validate_column(&value.to_owned())
    };
    let lettered = |value: &str| {
        <Syntaxes as ValidateColumn<syntaxes::lettered>>::validate_column(&value.to_owned())
    };
    let numbered = |value: &str| {
        <Syntaxes as ValidateColumn<syntaxes::numbered>>::validate_column(&value.to_owned())
    };

    assert!(quoted("xa.by").is_ok());
    assert!(is_check_violation(quoted("axb")));

    assert!(opted("aB").is_ok());
    assert!(is_check_violation(opted("ab")));
    assert!(is_check_violation(opted("AX")));

    assert!(escapes("\u{7}\u{8}\\\u{1b}\u{c}\n\r\t\u{b}\u{1}ABC\0\n{").is_ok());
    assert!(is_check_violation(escapes("\u{7}\u{8}\\\u{1b}\u{c}\n\r\t\u{b}\u{1}ABC0\n{")));

    assert!(shorthands("a!-x5").is_ok());
    assert!(shorthands("a!-x\u{3000}").is_ok());
    assert!(is_check_violation(shorthands("1!-x5")));
    assert!(is_check_violation(shorthands("a !x5")));
    assert!(is_check_violation(shorthands("a!_x5")));
    assert!(is_check_violation(shorthands("a!-55")));

    assert!(classes("1aZ \u{1}9!b ;\nQ_f").is_ok());
    assert!(classes("éÀ\u{7f}\t\u{85}0€ß\u{3000}€\u{2003}ΩжF").is_ok());
    assert!(is_check_violation(classes("1aZ\u{a0}\u{1}9!b ;\nQ_f")));
    assert!(is_check_violation(classes("1aZ \u{1}9 b ;\nQ_f")));
    assert!(is_check_violation(classes("1aZ \u{1}9!b ;\nQ_g")));

    assert!(cased("ABc").is_ok());
    assert!(is_check_violation(cased("a1")));

    for accepted in ["i", "İ", "ß", "ᾳ", "ᾼ", "ῳ", "ῼ", "ᾀ", "ᾈ"] {
        assert!(folded(accepted).is_ok(), "{accepted} is rejected");
    }
    for rejected in ["I", "SS", "ss", "ᾉ"] {
        assert!(is_check_violation(folded(rejected)), "{rejected} is accepted");
    }

    assert!(ranged("\t\t").is_ok());
    assert!(ranged("\u{5}\t\u{1}").is_ok());
    assert!(is_check_violation(ranged("\t")));
    assert!(is_check_violation(ranged("\t\n")));

    assert!(lettered("é%-./é").is_ok());
    assert!(is_check_violation(lettered("e%-é")));
    assert!(is_check_violation(lettered("é%aé")));
    assert!(is_check_violation(lettered("é%,é")));

    assert!(numbered("aA\n\u{8}1 0B").is_ok());
    assert!(is_check_violation(numbered("aA\n\u{8}1 0D")));
    assert!(is_check_violation(numbered("aA\n\u{8}1\u{100}B")));
}

#[test]
fn similar_to_matches_as_postgresql_matches_its_regular_expression() {
    use synql_check_translation_similars::similars;
    type Similars = <similars::table as TableExt>::NewValues;
    let sku = |value: &str| {
        <Similars as ValidateColumn<similars::sku>>::validate_column(&value.to_owned())
    };
    let domain = |value: &str| {
        <Similars as ValidateColumn<similars::domain>>::validate_column(&value.to_owned())
    };
    let literal = |value: &str| {
        <Similars as ValidateColumn<similars::literal>>::validate_column(&value.to_owned())
    };
    let hashed = |value: &str| {
        <Similars as ValidateColumn<similars::hashed>>::validate_column(&value.to_owned())
    };
    let unescaped = |value: &str| {
        <Similars as ValidateColumn<similars::unescaped>>::validate_column(&value.to_owned())
    };
    let quoted = |value: &str| {
        <Similars as ValidateColumn<similars::quoted>>::validate_column(&value.to_owned())
    };
    let bracketed = |value: &str| {
        <Similars as ValidateColumn<similars::bracketed>>::validate_column(&value.to_owned())
    };
    let dangling = |value: &str| {
        <Similars as ValidateColumn<similars::dangling>>::validate_column(&value.to_owned())
    };
    let accented = |value: &str| {
        <Similars as ValidateColumn<similars::accented>>::validate_column(&value.to_owned())
    };
    let classed = |value: &str| {
        <Similars as ValidateColumn<similars::classed>>::validate_column(&value.to_owned())
    };

    assert!(sku("ABC-12").is_ok());
    assert!(is_check_violation(sku("ABC-12x")));
    assert!(is_check_violation(sku("xABC-12")));
    assert!(is_check_violation(sku("AB-12")));

    assert!(domain("a.com").is_ok());
    assert!(domain("line\nbreak.org").is_ok());
    assert!(is_check_violation(domain("acom")));
    assert!(is_check_violation(domain("a.net")));

    assert!(literal("^a$").is_ok());
    assert!(literal("%x").is_ok());
    assert!(is_check_violation(literal("a")));
    assert!(is_check_violation(literal("yx")));
    assert!(is_check_violation(literal("%xy")));

    assert!(hashed("%_").is_ok());
    assert!(hashed("%_\nz").is_ok());
    assert!(is_check_violation(hashed("a_x")));
    assert!(is_check_violation(hashed("%a")));

    assert!(unescaped("a%").is_ok());
    assert!(unescaped("ab").is_ok());
    assert!(is_check_violation(unescaped("a\\")));
    assert!(is_check_violation(unescaped("a\\b")));

    assert!(quoted("abc").is_ok());
    assert!(is_check_violation(quoted("a\"b\"c")));

    assert!(bracketed("a[x").is_ok());
    assert!(is_check_violation(bracketed("%[x")));
    assert!(is_check_violation(bracketed("][x")));
    assert!(is_check_violation(bracketed("a\\[x")));

    assert!(dangling("ab").is_ok());
    assert!(is_check_violation(dangling("ab\\")));

    assert!(accented("_x").is_ok());
    assert!(is_check_violation(accented("ax")));

    assert!(classed("1\\2").is_ok());
    assert!(is_check_violation(classed("1a")));
    assert!(is_check_violation(classed("[1]")));
}

#[test]
fn text_functions_follow_three_valued_logic() {
    use synql_check_translation_contacts::contacts;
    let validate = |handle: Option<&str>, nickname: Option<&str>, trusted: bool| {
        let mut values = contacts::table::empty_new_values();
        SetColumn::<contacts::handle>::set_column(&mut values, handle.map(str::to_owned));
        SetColumn::<contacts::nickname>::set_column(&mut values, nickname.map(str::to_owned));
        SetColumn::<contacts::trusted>::set_column(&mut values, trusted);
        ValidateRecord::<contacts::table>::validate_record(&values)
    };
    assert!(validate(None, None, false).is_ok());
    assert!(validate(Some("root"), None, false).is_ok());
    assert!(validate(Some("admin1"), None, true).is_ok());
    assert!(is_check_violation(validate(Some("admin1"), None, false)));
    assert!(validate(None, Some("xavier"), false).is_ok());
    assert!(is_check_violation(validate(None, Some("Xavier"), false)));
    assert!(is_check_violation(validate(None, Some("yves"), false)));
    assert!(validate(None, Some("Yves"), true).is_ok());
}

#[test]
fn json_typeof_names_the_kind_of_value_as_postgresql_does() {
    use serde_json::{Value, json};
    use synql_check_translation_docs::docs;
    type Docs = <docs::table as TableExt>::NewValues;
    let body = |value: Value| <Docs as ValidateColumn<docs::body>>::validate_column(&value);
    let meta = |value: Value| <Docs as ValidateColumn<docs::meta>>::validate_column(&value);
    assert!(body(json!({ "a": 1 })).is_ok());
    assert!(is_check_violation(body(json!([{}]))));
    assert!(is_check_violation(body(json!("object"))));
    assert!(is_check_violation(body(Value::Null)));
    assert!(meta(json!([])).is_ok());
    assert!(meta(json!(1.5)).is_ok());
    assert!(meta(json!(false)).is_ok());
    assert!(meta(Value::Null).is_ok());
    assert!(is_check_violation(meta(json!({}))));
    assert!(is_check_violation(meta(json!("array"))));

    let validate = |body: Option<Value>, meta: Value, raw: Option<Value>| {
        let mut values = docs::table::empty_new_values();
        SetColumn::<docs::body>::set_column(&mut values, body);
        SetColumn::<docs::meta>::set_column(&mut values, meta);
        SetColumn::<docs::raw>::set_column(&mut values, raw);
        ValidateRecord::<docs::table>::validate_record(&values)
    };
    assert!(validate(None, json!(1), None).is_ok());
    assert!(validate(Some(json!({})), json!(1), Some(json!(2))).is_ok());
    assert!(validate(None, json!([]), Some(json!("text"))).is_ok());
    assert!(is_check_violation(validate(None, json!(1), Some(json!("text")))));
}

#[test]
fn is_json_takes_the_texts_postgresql_takes() {
    use synql_check_translation_payloads::payloads;
    type Payloads = <payloads::table as TableExt>::NewValues;
    let body =
        |text: &str| <Payloads as ValidateColumn<payloads::body>>::validate_column(&text.to_owned());
    let draft =
        |text: &str| <Payloads as ValidateColumn<payloads::draft>>::validate_column(&text.to_owned());
    let nested = format!("{}{}", "[".repeat(8000), "]".repeat(8000));
    for text in [
        r#"{"minutes":[0,2,10,12],"fraction_b":[0.05,0.05,0.95,0.95]}"#,
        r#"[[0,0.05],[2,0.05],[10,0.95],[12,0.95]]"#,
        r#"{ "a" : 1 , "b" : 2 }"#,
        r#"{"b":2,"a":1}"#,
        r#"{"a":1,"a":2}"#,
        "1",
        "-1.5e3",
        "1E+5",
        "-0",
        "1e400",
        r#""text""#,
        r#""é""#,
        r#""\/""#,
        r#""\u0000""#,
        r#""\ud83d\ude00""#,
        "null",
        "true",
        "[]",
        "{}",
        "  [1]  ",
        r#""\ud800""#,
        &nested,
    ] {
        assert!(body(text).is_ok(), "`{text}` is JSON");
        assert!(is_check_violation(draft(text)), "`{text}` is JSON");
    }
    for text in [
        r#""\x41""#,
        "{'a':1}",
        "{a:1}",
        "[1,]",
        r#"{"a":1,}"#,
        "NaN",
        "Infinity",
        "01",
        "1.",
        "+1",
        "- 1",
        "0x10",
        ".5",
        "[1] x",
        r#"{"a":1}{"b":2}"#,
        "/* c */ 1",
        r#""unterminated"#,
        "TRUE",
        "nul",
        "no JSON at all",
    ] {
        assert!(is_check_violation(body(text)), "`{text}` is not JSON");
        assert!(draft(text).is_ok(), "`{text}` is not JSON");
    }
}

#[test]
fn is_json_follows_three_valued_logic() {
    use synql_check_translation_payloads::payloads;
    let validate = |kind: &str, content: Option<&str>| {
        let mut values = payloads::table::empty_new_values();
        SetColumn::<payloads::body>::set_column(&mut values, "{}".to_owned());
        SetColumn::<payloads::draft>::set_column(&mut values, None);
        SetColumn::<payloads::kind>::set_column(&mut values, kind.to_owned());
        SetColumn::<payloads::content>::set_column(&mut values, content.map(str::to_owned));
        ValidateRecord::<payloads::table>::validate_record(&values)
    };
    assert!(validate("json", None).is_ok());
    assert!(validate("json", Some(r#"{"a": 1}"#)).is_ok());
    assert!(is_check_violation(validate("json", Some("no JSON at all"))));
    assert!(validate("text", Some("no JSON at all")).is_ok());
    assert!(validate("raw", None).is_ok());
    assert!(validate("raw", Some("no JSON at all")).is_ok());
    assert!(is_check_violation(validate("raw", Some(r#"{"a": 1}"#))));
    assert!(is_check_violation(validate("raw", Some("no"))));
}

#[test]
fn octet_length_counts_bytes() {
    use synql_check_translation_digests::digests;
    type Digests = <digests::table as TableExt>::NewValues;
    let validate = |digest: Option<Vec<u8>>, note: Option<&str>, trusted: bool| {
        let mut values = digests::table::empty_new_values();
        SetColumn::<digests::digest>::set_column(&mut values, digest);
        SetColumn::<digests::note>::set_column(&mut values, note.map(str::to_owned));
        SetColumn::<digests::trusted>::set_column(&mut values, trusted);
        ValidateRecord::<digests::table>::validate_record(&values)
    };
    assert!(<Digests as ValidateColumn<digests::token_hash>>::validate_column(&vec![0; 32]).is_ok());
    assert!(is_check_violation(
        <Digests as ValidateColumn<digests::token_hash>>::validate_column(&vec![0; 31])
    ));
    assert!(validate(None, None, false).is_ok());
    assert!(validate(Some(vec![1, 2, 3, 4]), None, false).is_ok());
    assert!(is_check_violation(validate(Some(vec![1]), None, false)));
    assert!(validate(None, Some("éé"), false).is_ok());
    assert!(is_check_violation(validate(None, Some("ééé"), false)));
    assert!(validate(None, Some("abcde"), true).is_ok());
}

#[test]
fn lengths_bounded_by_zero_or_one_test_emptiness() {
    use synql_check_translation_enrolments::enrolments;
    type Enrolments = <enrolments::table as TableExt>::NewValues;
    let exceeds_max_length = |result: Result<(), ValidationError>| {
        matches!(result, Err(error) if matches!(error.kind(), ValidationErrorKind::MustNotExceedMaxLength(..)))
    };
    let public_key =
        |key: Vec<u8>| <Enrolments as ValidateColumn<enrolments::public_key>>::validate_column(&key);
    assert!(public_key(vec![7]).is_ok());
    assert!(public_key(vec![7; 4096]).is_ok());
    assert!(is_check_violation(public_key(Vec::new())));
    assert!(is_check_violation(public_key(vec![7; 4097])));
    let text = |validate: fn(&String) -> Result<(), ValidationError>, text: &str| validate(&text.to_owned());
    let name = <Enrolments as ValidateColumn<enrolments::name>>::validate_column;
    assert!(text(name, "é").is_ok());
    assert!(is_check_violation(text(name, "")));
    let alias = <Enrolments as ValidateColumn<enrolments::alias>>::validate_column;
    assert!(text(alias, "é").is_ok());
    assert!(is_check_violation(text(alias, "")));
    let blank = <Enrolments as ValidateColumn<enrolments::blank>>::validate_column;
    assert!(text(blank, "").is_ok());
    assert!(is_check_violation(text(blank, "é")));
    let void = <Enrolments as ValidateColumn<enrolments::void>>::validate_column;
    assert!(text(void, "").is_ok());
    assert!(exceeds_max_length(text(void, "é")));
    let quoted = <Enrolments as ValidateColumn<enrolments::quoted>>::validate_column;
    assert!(text(quoted, "é").is_ok());
    assert!(is_check_violation(text(quoted, "")));
    let capped = <Enrolments as ValidateColumn<enrolments::capped>>::validate_column;
    assert!(text(capped, "").is_ok());
    assert!(exceeds_max_length(text(capped, "é")));
    let bare = <Enrolments as ValidateColumn<enrolments::bare>>::validate_column;
    assert!(text(bare, "").is_ok());
    assert!(is_check_violation(text(bare, "é")));
    let bytes = |validate: fn(&Vec<u8>) -> Result<(), ValidationError>, bytes: &[u8]| validate(&bytes.to_vec());
    let casted = <Enrolments as ValidateColumn<enrolments::casted>>::validate_column;
    assert!(bytes(casted, &[7]).is_ok());
    assert!(is_check_violation(bytes(casted, &[])));
    let hollow = <Enrolments as ValidateColumn<enrolments::hollow>>::validate_column;
    assert!(bytes(hollow, &[]).is_ok());
    assert!(is_check_violation(bytes(hollow, &[7])));
    let stamp = <Enrolments as ValidateColumn<enrolments::stamp>>::validate_column;
    assert!(bytes(stamp, &[7]).is_ok());
    assert!(is_check_violation(bytes(stamp, &[])));

    let validate = |seal: Option<Vec<u8>>, note: Option<&str>, trusted: bool| {
        let mut values = enrolments::table::empty_new_values();
        SetColumn::<enrolments::seal>::set_column(&mut values, seal);
        SetColumn::<enrolments::note>::set_column(&mut values, note.map(str::to_owned));
        SetColumn::<enrolments::trusted>::set_column(&mut values, trusted);
        ValidateRecord::<enrolments::table>::validate_record(&values)
    };
    assert!(validate(None, None, false).is_ok());
    assert!(validate(Some(Vec::new()), None, false).is_ok());
    assert!(is_check_violation(validate(Some(vec![1]), None, false)));
    assert!(validate(Some(vec![1]), None, true).is_ok());
    assert!(validate(None, Some(""), false).is_ok());
    assert!(is_check_violation(validate(None, Some("é"), false)));
    assert!(validate(None, Some("éé"), false).is_ok());
    assert!(validate(None, Some("ab"), true).is_ok());
}

/// Returns the current time shifted by the milliseconds.
fn shifted_millis(milliseconds: i64) -> rosetta_utc::TimestampUTC {
    let now = *rosetta_utc::TimestampUTC::now();
    let offset = core::time::Duration::from_millis(milliseconds.unsigned_abs());
    rosetta_utc::TimestampUTC::from(if milliseconds < 0 { now - offset } else { now + offset })
}

/// Returns the current time shifted by the seconds.
fn shifted(seconds: i64) -> rosetta_utc::TimestampUTC {
    shifted_millis(seconds * 1_000)
}

#[test]
fn now_shifts_by_every_spelling_of_five_minutes() {
    use synql_check_translation_stamps::stamps;
    type Stamps = <stamps::table as TableExt>::NewValues;
    macro_rules! assert_five_minutes {
        ($($column:ident),*) => {$(
            assert!(<Stamps as ValidateColumn<stamps::$column>>::validate_column(&shifted(-86_400)).is_ok());
            assert!(<Stamps as ValidateColumn<stamps::$column>>::validate_column(&shifted(240)).is_ok());
            assert!(
                is_check_violation(<Stamps as ValidateColumn<stamps::$column>>::validate_column(&shifted(360))),
                stringify!($column)
            );
        )*};
    }
    assert_five_minutes!(
        spelled, glued, shouted, seconds, clock, short_clock, mixed, ago, millis, micros, fraction,
        iso, halves
    );
}

#[test]
fn now_shifts_keep_fractions_of_a_second() {
    use synql_check_translation_blinks::blinks;
    type Blinks = <blinks::table as TableExt>::NewValues;
    macro_rules! assert_one_and_three_quarter_seconds {
        ($($column:ident),*) => {$(
            assert!(
                <Blinks as ValidateColumn<blinks::$column>>::validate_column(&shifted_millis(1_500)).is_ok(),
                stringify!($column)
            );
            assert!(
                is_check_violation(<Blinks as ValidateColumn<blinks::$column>>::validate_column(&shifted_millis(2_000))),
                stringify!($column)
            );
        )*};
    }
    assert_one_and_three_quarter_seconds!(clock, millis, micros);
}

#[test]
fn now_shifts_subtract_commute_and_follow_three_valued_logic() {
    use synql_check_translation_leases::leases;
    type Leases = <leases::table as TableExt>::NewValues;
    assert!(<Leases as ValidateColumn<leases::ended>>::validate_column(&shifted(-5_340)).is_ok());
    assert!(is_check_violation(<Leases as ValidateColumn<leases::ended>>::validate_column(&shifted(-5_460))));
    assert!(<Leases as ValidateColumn<leases::renewed>>::validate_column(&shifted(-7_200)).is_ok());
    assert!(is_check_violation(<Leases as ValidateColumn<leases::renewed>>::validate_column(&shifted(-7_290))));
    assert!(<Leases as ValidateColumn<leases::reminded>>::validate_column(&shifted(1_740)).is_ok());
    assert!(is_check_violation(<Leases as ValidateColumn<leases::reminded>>::validate_column(&shifted(1_860))));
    assert!(<Leases as ValidateColumn<leases::rewound>>::validate_column(&shifted(660)).is_ok());
    assert!(is_check_violation(<Leases as ValidateColumn<leases::rewound>>::validate_column(&shifted(540))));

    let validate = |started: i64, ended: Option<i64>| {
        let mut values = leases::table::empty_new_values();
        SetColumn::<leases::started>::set_column(&mut values, shifted(started));
        SetColumn::<leases::ended>::set_column(&mut values, ended.map(shifted));
        ValidateRecord::<leases::table>::validate_record(&values)
    };
    assert!(validate(240, None).is_ok());
    assert!(validate(360, Some(0)).is_ok());
    assert!(is_check_violation(validate(360, None)));
}

#[test]
fn float_casts_read_infinities_and_numeric_strings() {
    use synql_check_translation_readings::readings;
    type Readings = <readings::table as TableExt>::NewValues;
    let volume =
        |volume: f64| <Readings as ValidateColumn<readings::volume>>::validate_column(&volume);
    assert!(volume(0.0).is_ok());
    assert!(volume(f64::MAX).is_ok());
    assert!(volume(-1.0).is_err());
    assert!(is_check_violation(volume(f64::INFINITY)));
    assert!(is_check_violation(volume(f64::NAN)));

    let depth = |depth: f64| <Readings as ValidateColumn<readings::depth>>::validate_column(&depth);
    assert!(depth(f64::MIN).is_ok());
    assert!(depth(1_500.0).is_ok());
    assert!(is_check_violation(depth(f64::NEG_INFINITY)));
    assert!(is_check_violation(depth(1_500.5)));

    let ratio = |ratio: f32| <Readings as ValidateColumn<readings::ratio>>::validate_column(&ratio);
    assert!(ratio(f32::MAX).is_ok());
    assert!(is_check_violation(ratio(f32::INFINITY)));
    assert!(is_check_violation(ratio(f32::NAN)));
}

#[test]
fn floats_order_nan_above_every_number_and_equal_to_itself() {
    use synql_check_translation_orderings::orderings;
    type Orderings = <orderings::table as TableExt>::NewValues;
    let same = |same: f64| <Orderings as ValidateColumn<orderings::same>>::validate_column(&same);
    assert!(same(1.0).is_ok());
    assert!(same(f64::NAN).is_ok());

    let zero = |zero: f64| <Orderings as ValidateColumn<orderings::zero>>::validate_column(&zero);
    assert!(zero(-0.0).is_ok());
    assert!(is_check_violation(zero(f64::NAN)));

    let bounded =
        |bounded: f64| <Orderings as ValidateColumn<orderings::bounded>>::validate_column(&bounded);
    assert!(bounded(0.0).is_ok());
    assert!(bounded(f64::NAN).is_err());

    let floor = |floor: f32| <Orderings as ValidateColumn<orderings::floor>>::validate_column(&floor);
    assert!(floor(f32::NAN).is_ok());
    assert!(floor(-0.0).is_err());

    let pair = |lower: f64, upper: f64| {
        let mut values = orderings::table::empty_new_values();
        SetColumn::<orderings::same>::set_column(&mut values, 1.0);
        SetColumn::<orderings::zero>::set_column(&mut values, None);
        SetColumn::<orderings::bounded>::set_column(&mut values, 0.0);
        SetColumn::<orderings::floor>::set_column(&mut values, 1.0_f32);
        SetColumn::<orderings::lower>::set_column(&mut values, lower);
        SetColumn::<orderings::upper>::set_column(&mut values, upper);
        ValidateRecord::<orderings::table>::validate_record(&values)
    };
    assert!(pair(0.0, f64::NAN).is_ok());
    assert!(pair(f64::NEG_INFINITY, f64::NAN).is_ok());
    assert!(pair(f64::NAN, 0.0).is_err());
    assert!(pair(f64::NAN, f64::NAN).is_err());
}

#[test]
fn quoted_literals_take_the_type_of_the_other_operand() {
    use synql_check_translation_principals::principals;
    type Principals = <principals::table as TableExt>::NewValues;
    let uuid = |text: &str| text.parse::<rosetta_uuid::Uuid>().expect("A valid UUID");
    let reserved = uuid("bc3cf2e2-768c-4af9-bf86-65f23378a212");
    let other = uuid("00000000-0000-0000-0000-000000000001");
    let validate = |kind: &str, namespace_id: rosetta_uuid::Uuid| {
        let mut values = principals::table::empty_new_values();
        SetColumn::<principals::kind>::set_column(&mut values, kind.to_owned());
        SetColumn::<principals::namespace_id>::set_column(&mut values, namespace_id);
        SetColumn::<principals::parent_id>::set_column(&mut values, None);
        SetColumn::<principals::rank>::set_column(&mut values, 1);
        ValidateRecord::<principals::table>::validate_record(&values)
    };
    assert!(validate("user", reserved).is_ok());
    assert!(validate("team", other).is_ok());
    assert!(is_check_violation(validate("everyone", other)));

    let parent_id =
        |id: rosetta_uuid::Uuid| <Principals as ValidateColumn<principals::parent_id>>::validate_column(&id);
    assert!(parent_id(other).is_ok());
    assert!(is_check_violation(parent_id(uuid("a0eebc99-9c0b-4ef8-bb6d-6bb9bd380a11"))));

    let rank = |rank: i32| <Principals as ValidateColumn<principals::rank>>::validate_column(&rank);
    assert!(rank(99).is_ok());
    assert!(matches!(
        rank(100),
        Err(error) if matches!(error.kind(), ValidationErrorKind::MustBeStrictlySmallerThanScalar(..))
    ));
}

#[test]
fn equalities_with_a_column_or_a_number_reject_other_values() {
    use synql_check_translation_equalities::equalities;
    type Equalities = <equalities::table as TableExt>::NewValues;
    let pinned =
        |pinned: i32| <Equalities as ValidateColumn<equalities::pinned>>::validate_column(&pinned);
    assert!(pinned(5).is_ok());
    assert!(is_check_violation(pinned(4)));
    let validate = |first_count: i32, second_count: i32| {
        let mut values = equalities::table::empty_new_values();
        SetColumn::<equalities::pinned>::set_column(&mut values, 5);
        SetColumn::<equalities::first_count>::set_column(&mut values, first_count);
        SetColumn::<equalities::second_count>::set_column(&mut values, second_count);
        ValidateRecord::<equalities::table>::validate_record(&values)
    };
    assert!(validate(3, 3).is_ok());
    assert!(is_check_violation(validate(3, 4)));
}

#[test]
fn row_comparisons_follow_postgresql_row_semantics() {
    use synql_check_translation_mirrors::mirrors;
    use synql_check_translation_teams::teams;
    let team = |parent_namespace_id: Option<i32>, parent_id: Option<i32>| {
        let mut values = teams::table::empty_new_values();
        SetColumn::<teams::namespace_id>::set_column(&mut values, 1);
        SetColumn::<teams::id>::set_column(&mut values, 2);
        SetColumn::<teams::parent_namespace_id>::set_column(&mut values, parent_namespace_id);
        SetColumn::<teams::parent_id>::set_column(&mut values, parent_id);
        ValidateRecord::<teams::table>::validate_record(&values)
    };
    assert!(team(None, None).is_ok());
    assert!(team(Some(1), None).is_ok());
    assert!(team(Some(3), None).is_ok());
    assert!(team(Some(1), Some(3)).is_ok());
    assert!(team(Some(3), Some(2)).is_ok());
    assert!(matches!(
        team(Some(1), Some(2)),
        Err(error) if matches!(
            error.kind(),
            ValidationErrorKind::CheckViolated {
                fields: ["parent_namespace_id", "namespace_id", "parent_id", "id"],
                ..
            }
        )
    ));

    let mirror = |low: i32, high: i32, copy_low: i32, copy_high: Option<i32>, label: &str| {
        let mut values = mirrors::table::empty_new_values();
        SetColumn::<mirrors::low>::set_column(&mut values, low);
        SetColumn::<mirrors::high>::set_column(&mut values, high);
        SetColumn::<mirrors::copy_low>::set_column(&mut values, copy_low);
        SetColumn::<mirrors::copy_high>::set_column(&mut values, copy_high);
        SetColumn::<mirrors::label>::set_column(&mut values, label.to_owned());
        ValidateRecord::<mirrors::table>::validate_record(&values)
    };
    assert!(mirror(1, 2, 1, Some(2), "a").is_ok());
    assert!(mirror(1, 2, 1, None, "a").is_ok());
    assert!(is_check_violation(mirror(1, 2, 1, Some(3), "a")));
    assert!(is_check_violation(mirror(1, 2, 0, None, "a")));
    assert!(is_check_violation(mirror(2, 2, 2, Some(2), "a")));
    assert!(mirror(1, 2, 1, Some(2), "none").is_ok());
    assert!(mirror(0, 2, 0, Some(2), "nones").is_ok());
    assert!(is_check_violation(mirror(0, 2, 0, Some(2), "none")));
}

#[test]
fn between_includes_both_bounds_and_not_between_excludes_them() {
    use synql_check_translation_consents::consents;
    type Consents = <consents::table as TableExt>::NewValues;
    let allowance = |percent: i32| {
        <Consents as ValidateColumn<consents::allowance_percent>>::validate_column(&percent)
    };
    assert!(allowance(0).is_ok());
    assert!(allowance(100).is_ok());
    assert!(matches!(
        allowance(-1),
        Err(error) if matches!(error.kind(), ValidationErrorKind::MustBeGreaterThanScalar(..))
    ));
    assert!(matches!(
        allowance(101),
        Err(error) if matches!(error.kind(), ValidationErrorKind::MustBeSmallerThanScalar(..))
    ));

    let ratio = |ratio: f64| <Consents as ValidateColumn<consents::ratio>>::validate_column(&ratio);
    assert!(ratio(0.2).is_ok());
    assert!(ratio(0.8).is_ok());
    assert!(is_check_violation(ratio(0.25)));
    assert!(is_check_violation(ratio(0.5)));
    assert!(is_check_violation(ratio(0.75)));
    assert!(ratio(f64::NAN).is_ok());

    let rating = |rating: i32| <Consents as ValidateColumn<consents::rating>>::validate_column(&rating);
    assert!(rating(1).is_ok());
    assert!(rating(5).is_ok());
    assert!(is_check_violation(rating(0)));
    assert!(is_check_violation(rating(6)));

    let validate = |allowance_percent: Option<i32>, amount: i32, low: Option<i32>, high: Option<i32>| {
        let mut values = consents::table::empty_new_values();
        SetColumn::<consents::allowance_percent>::set_column(&mut values, allowance_percent);
        SetColumn::<consents::ratio>::set_column(&mut values, 0.0);
        SetColumn::<consents::rating>::set_column(&mut values, 1);
        SetColumn::<consents::amount>::set_column(&mut values, amount);
        SetColumn::<consents::low>::set_column(&mut values, low);
        SetColumn::<consents::high>::set_column(&mut values, high);
        ValidateRecord::<consents::table>::validate_record(&values)
    };
    assert!(validate(None, 5, Some(5), Some(5)).is_ok());
    assert!(validate(Some(50), 5, None, None).is_ok());
    assert!(validate(None, 5, None, Some(10)).is_ok());
    assert!(matches!(
        validate(None, 5, Some(6), None),
        Err(error) if matches!(error.kind(), ValidationErrorKind::MustBeGreaterThan(..))
    ));
    assert!(matches!(
        validate(None, 5, None, Some(4)),
        Err(error) if matches!(error.kind(), ValidationErrorKind::MustBeSmallerThan(..))
    ));
}

#[test]
fn nested_between_follows_three_valued_logic() {
    use synql_check_translation_spans::spans;
    let validate = |amount: i32,
                    low: Option<i32>,
                    high: Option<i32>,
                    gap_low: Option<i32>,
                    gap_high: Option<i32>| {
        let mut values = spans::table::empty_new_values();
        SetColumn::<spans::amount>::set_column(&mut values, amount);
        SetColumn::<spans::low>::set_column(&mut values, low);
        SetColumn::<spans::high>::set_column(&mut values, high);
        SetColumn::<spans::gap_low>::set_column(&mut values, gap_low);
        SetColumn::<spans::gap_high>::set_column(&mut values, gap_high);
        ValidateRecord::<spans::table>::validate_record(&values)
    };
    assert!(validate(0, Some(6), Some(10), Some(-1), Some(1)).is_ok());
    assert!(validate(5, Some(1), Some(10), None, None).is_ok());
    assert!(validate(5, None, Some(10), None, None).is_ok());
    assert!(is_check_violation(validate(5, None, Some(3), None, None)));
    assert!(is_check_violation(validate(5, Some(6), Some(10), None, None)));
    assert!(validate(5, None, None, Some(6), Some(10)).is_ok());
    assert!(validate(5, None, None, None, Some(4)).is_ok());
    assert!(validate(5, None, None, None, Some(10)).is_ok());
    assert!(is_check_violation(validate(5, None, None, Some(5), Some(5))));
}

#[test]
fn lengths_compare_with_integer_columns_by_value() {
    use synql_check_translation_limits::limits;
    type Limits = <limits::table as TableExt>::NewValues;
    let validate = |change: &dyn Fn(&mut Limits)| {
        let mut values = limits::table::empty_new_values();
        SetColumn::<limits::label>::set_column(&mut values, String::new());
        SetColumn::<limits::label_cap>::set_column(&mut values, 0_i32);
        SetColumn::<limits::cast_label>::set_column(&mut values, String::new());
        SetColumn::<limits::cast_label_cap>::set_column(&mut values, 0_i32);
        SetColumn::<limits::floor_label>::set_column(&mut values, String::new());
        SetColumn::<limits::floor_cap>::set_column(&mut values, 0_i32);
        SetColumn::<limits::payload>::set_column(&mut values, Vec::new());
        SetColumn::<limits::payload_cap>::set_column(&mut values, 0_i64);
        SetColumn::<limits::cast_payload>::set_column(&mut values, Vec::new());
        SetColumn::<limits::cast_payload_cap>::set_column(&mut values, 0_i64);
        SetColumn::<limits::note>::set_column(&mut values, None::<String>);
        SetColumn::<limits::note_cap>::set_column(&mut values, None::<i16>);
        SetColumn::<limits::used>::set_column(&mut values, 0_i32);
        SetColumn::<limits::budget>::set_column(&mut values, 0_i64);
        change(&mut values);
        ValidateRecord::<limits::table>::validate_record(&values)
    };
    assert!(validate(&|_| {}).is_ok());

    let label = |text: &str, cap: i32| validate(&|values| {
        SetColumn::<limits::label>::set_column(values, text.to_owned());
        SetColumn::<limits::label_cap>::set_column(values, cap);
    });
    assert!(label("abcd", 4).is_ok());
    assert!(is_check_violation(label("abcd", 3)));
    assert!(label("éé", 2).is_ok());
    assert!(is_check_violation(label("", -1)));

    let cast_label = |text: &str, cap: i32| validate(&|values| {
        SetColumn::<limits::cast_label>::set_column(values, text.to_owned());
        SetColumn::<limits::cast_label_cap>::set_column(values, cap);
    });
    assert!(cast_label("abcd", 4).is_ok());
    assert!(is_check_violation(cast_label("abcd", 3)));
    assert!(is_check_violation(cast_label("", -1)));

    let floor = |text: &str, cap: i32| validate(&|values| {
        SetColumn::<limits::floor_label>::set_column(values, text.to_owned());
        SetColumn::<limits::floor_cap>::set_column(values, cap);
    });
    assert!(floor("abcd", 4).is_ok());
    assert!(is_check_violation(floor("abcd", 3)));
    assert!(is_check_violation(floor("", -1)));

    let payload = |bytes: &[u8], cap: i64| validate(&|values| {
        SetColumn::<limits::payload>::set_column(values, bytes.to_vec());
        SetColumn::<limits::payload_cap>::set_column(values, cap);
    });
    assert!(payload(&[1, 2, 3, 4], 4).is_ok());
    assert!(is_check_violation(payload(&[1, 2, 3, 4], 3)));
    assert!(payload(&[1], 5_000_000_000).is_ok());
    assert!(is_check_violation(payload(&[], -1)));
    assert!(is_check_violation(payload(&[], i64::MIN)));

    let cast_payload = |bytes: &[u8], cap: i64| validate(&|values| {
        SetColumn::<limits::cast_payload>::set_column(values, bytes.to_vec());
        SetColumn::<limits::cast_payload_cap>::set_column(values, cap);
    });
    assert!(cast_payload(&[1, 2, 3, 4], 4).is_ok());
    assert!(is_check_violation(cast_payload(&[1, 2, 3, 4], 3)));
    assert!(is_check_violation(cast_payload(&[], -1)));

    let note = |text: Option<&str>, cap: Option<i16>| validate(&|values| {
        SetColumn::<limits::note>::set_column(values, text.map(str::to_owned));
        SetColumn::<limits::note_cap>::set_column(values, cap);
    });
    assert!(note(Some("abcd"), None).is_ok());
    assert!(note(None, Some(-1)).is_ok());
    assert!(note(Some("abcd"), Some(4)).is_ok());
    assert!(is_check_violation(note(Some("abcd"), Some(3))));
    assert!(is_check_violation(note(Some(""), Some(-1))));

    let spend = |used: i32, budget: i64| validate(&|values| {
        SetColumn::<limits::used>::set_column(values, used);
        SetColumn::<limits::budget>::set_column(values, budget);
    });
    assert!(spend(2, 2).is_ok());
    assert!(spend(i32::MAX, 5_000_000_000).is_ok());
    assert!(matches!(
        spend(3, 2),
        Err(error) if matches!(error.kind(), ValidationErrorKind::MustBeSmallerThan(..))
    ));
    assert!(matches!(
        spend(0, -5_000_000_000),
        Err(error) if matches!(error.kind(), ValidationErrorKind::MustBeSmallerThan(..))
    ));
}

#[test]
fn float_casts_to_integers_round_half_to_even_and_refuse_values_beyond_the_type() {
    use synql_check_translation_conversions::conversions;
    type Conversions = <conversions::table as TableExt>::NewValues;
    let rounded =
        |value: f64| <Conversions as ValidateColumn<conversions::rounded>>::validate_column(&value);
    assert!(rounded(1.6).is_ok());
    assert!(rounded(2.5).is_ok());
    assert!(rounded(2.4).is_ok());
    assert!(is_check_violation(rounded(-2.5)));
    assert!(is_check_violation(rounded(2.6)));
    assert!(is_function_rejection(rounded(1e10)));
    assert!(is_function_rejection(rounded(f64::NAN)));

    let small =
        |value: f32| <Conversions as ValidateColumn<conversions::small>>::validate_column(&value);
    assert!(small(0.6).is_ok());
    assert!(is_check_violation(small(0.5)));
    assert!(is_check_violation(small(-0.5)));
    assert!(is_function_rejection(small(40_000.0)));

    let validate = |tally: Option<f64>, cap: i32| {
        let mut values = conversions::table::empty_new_values();
        SetColumn::<conversions::rounded>::set_column(&mut values, 2.0);
        SetColumn::<conversions::small>::set_column(&mut values, None);
        SetColumn::<conversions::tally>::set_column(&mut values, tally);
        SetColumn::<conversions::cap>::set_column(&mut values, cap);
        ValidateRecord::<conversions::table>::validate_record(&values)
    };
    assert!(validate(None, 0).is_ok());
    assert!(validate(Some(2.5), 2).is_ok());
    assert!(is_check_violation(validate(Some(2.6), 2)));
    assert!(is_function_rejection(validate(Some(1e19), 0)));
}

#[test]
fn float_casts_to_integers_in_calls_with_a_null_argument_still_refuse_values_beyond_the_type() {
    use synql_check_translation_bounds::bounds;
    let validate = |capped: f64, ceiling: Option<i32>| {
        let mut values = bounds::table::empty_new_values();
        SetColumn::<bounds::capped>::set_column(&mut values, capped);
        SetColumn::<bounds::ceiling>::set_column(&mut values, ceiling);
        ValidateRecord::<bounds::table>::validate_record(&values)
    };
    assert!(validate(1.6, Some(2)).is_ok());
    assert!(validate(2.5, Some(2)).is_ok());
    assert!(validate(2.6, None).is_ok());
    assert!(is_function_rejection(validate(2.6, Some(2))));
    assert!(is_function_rejection(validate(1e10, Some(5))));
    assert!(is_function_rejection(validate(1e10, None)));
}

#[test]
fn float_casts_to_integers_in_tested_calls_with_a_null_argument_still_refuse_values_beyond_the_type() {
    use synql_check_translation_flagged_bounds::flagged_bounds;
    let validate = |capped: f64, ceiling: Option<i32>| {
        let mut values = flagged_bounds::table::empty_new_values();
        SetColumn::<flagged_bounds::capped>::set_column(&mut values, capped);
        SetColumn::<flagged_bounds::ceiling>::set_column(&mut values, ceiling);
        ValidateRecord::<flagged_bounds::table>::validate_record(&values)
    };
    assert!(validate(1.6, Some(2)).is_ok());
    assert!(validate(2.6, None).is_ok());
    assert!(is_check_violation(validate(2.6, Some(2))));
    assert!(is_function_rejection(validate(1e10, None)));
}

#[test]
fn varchar_checks_validate_as_text_checks() {
    use synql_check_translation_handles::handles;
    type Handles = <handles::table as TableExt>::NewValues;
    let kind = |kind: &str| <Handles as ValidateColumn<handles::kind>>::validate_column(&kind.to_owned());
    assert!(kind("a").is_ok());
    assert!(is_check_violation(kind("c")));
    let other = |other: &str| <Handles as ValidateColumn<handles::other>>::validate_column(&other.to_owned());
    assert!(other("z").is_ok());
    assert!(is_check_violation(other("y")));
    let handle = |handle: &str| <Handles as ValidateColumn<handles::handle>>::validate_column(&handle.to_owned());
    assert!(handle("hey").is_ok());
    assert!(matches!(
        handle(""),
        Err(error) if matches!(error.kind(), ValidationErrorKind::MustNotBeEmpty(..))
    ));
    assert!(matches!(
        handle("hello!"),
        Err(error) if matches!(error.kind(), ValidationErrorKind::MustNotExceedMaxLength(..))
    ));
    assert!(is_check_violation(handle("xyz")));
    assert!(is_check_violation(handle("haz")));
    let prefixed =
        |prefixed: &str| <Handles as ValidateColumn<handles::prefixed>>::validate_column(&prefixed.to_owned());
    assert!(prefixed("pa").is_ok());
    assert!(is_check_violation(prefixed("ap")));
    let slug = |slug: &str| <Handles as ValidateColumn<handles::slug>>::validate_column(&slug.to_owned());
    assert!(slug("abc").is_ok());
    assert!(is_check_violation(slug("ab1")));
    let code = |code: &str| <Handles as ValidateColumn<handles::code>>::validate_column(&code.to_owned());
    assert!(code("AB").is_ok());
    assert!(is_check_violation(code("Ab")));
    let label = |label: &str| <Handles as ValidateColumn<handles::label>>::validate_column(&label.to_owned());
    assert!(label("ab").is_ok());
    assert!(is_check_violation(label("Ab")));
    let weight = |weight: f64| <Handles as ValidateColumn<handles::weight>>::validate_column(&weight);
    assert!(weight(0.75).is_ok());
    assert!(matches!(
        weight(0.5),
        Err(error) if matches!(error.kind(), ValidationErrorKind::MustBeStrictlyGreaterThanScalar(..))
    ));
    let stamped = |stamped: rosetta_utc::TimestampUTC| {
        <Handles as ValidateColumn<handles::stamped>>::validate_column(&stamped)
    };
    assert!(stamped(shifted(-60)).is_ok());
    assert!(matches!(
        stamped(shifted(3_600)),
        Err(error) if matches!(error.kind(), ValidationErrorKind::MustBeInThePast(..))
    ));

    let validate = |mixed: Option<&str>, label: Option<&str>| {
        let mut values = handles::table::empty_new_values();
        SetColumn::<handles::kind>::set_column(&mut values, "a".to_owned());
        SetColumn::<handles::other>::set_column(&mut values, None::<String>);
        SetColumn::<handles::handle>::set_column(&mut values, "h".to_owned());
        SetColumn::<handles::prefixed>::set_column(&mut values, None::<String>);
        SetColumn::<handles::slug>::set_column(&mut values, None::<String>);
        SetColumn::<handles::code>::set_column(&mut values, "A".to_owned());
        SetColumn::<handles::label>::set_column(&mut values, label.map(str::to_owned));
        SetColumn::<handles::mixed>::set_column(&mut values, mixed.map(str::to_owned));
        SetColumn::<handles::weight>::set_column(&mut values, 1.0);
        SetColumn::<handles::stamped>::set_column(&mut values, shifted(-60));
        ValidateRecord::<handles::table>::validate_record(&values)
    };
    assert!(validate(Some("a"), None).is_ok());
    assert!(validate(Some("b"), Some("b")).is_ok());
    assert!(validate(Some("b"), None).is_ok());
    assert!(is_check_violation(validate(Some("b"), Some("c"))));
}

#[test]
fn literals_read_as_postgresql_spells_them() {
    use synql_check_translation_spellings::spellings;
    type Spellings = <spellings::table as TableExt>::NewValues;
    let enabled =
        |enabled: bool| <Spellings as ValidateColumn<spellings::enabled>>::validate_column(&enabled);
    assert!(enabled(true).is_ok());
    assert!(is_check_violation(enabled(false)));
    let amount = |amount: i32| <Spellings as ValidateColumn<spellings::amount>>::validate_column(&amount);
    assert!(amount(0).is_ok());
    assert!(amount(i32::MIN).is_ok());
    assert!(amount(1).is_err());
    let grouped =
        |grouped: i16| <Spellings as ValidateColumn<spellings::grouped>>::validate_column(&grouped);
    assert!(grouped(999).is_ok());
    assert!(is_check_violation(grouped(1_000)));
    let ceiling =
        |ceiling: i32| <Spellings as ValidateColumn<spellings::ceiling>>::validate_column(&ceiling);
    assert!(ceiling(2).is_ok());
    assert!(ceiling(3).is_err());
    let floor = |floor: i64| <Spellings as ValidateColumn<spellings::floor>>::validate_column(&floor);
    assert!(floor(-1).is_ok());
    assert!(floor(-2).is_err());
    let scaled = |scaled: i16| <Spellings as ValidateColumn<spellings::scaled>>::validate_column(&scaled);
    assert!(scaled(2).is_ok());
    assert!(scaled(3).is_err());
    let negated =
        |negated: i32| <Spellings as ValidateColumn<spellings::negated>>::validate_column(&negated);
    assert!(negated(2).is_ok());
    assert!(negated(3).is_err());
    let outside =
        |outside: i32| <Spellings as ValidateColumn<spellings::outside>>::validate_column(&outside);
    assert!(outside(2).is_ok());
    assert!(outside(11).is_ok());
    assert!(outside(3).is_err());
    assert!(outside(10).is_err());
    let big = |big: i64| <Spellings as ValidateColumn<spellings::big>>::validate_column(&big);
    assert!(big(2_999_999_999).is_ok());
    assert!(big(3_000_000_000).is_err());
}

#[test]
fn case_evaluates_only_the_chosen_branch() {
    use synql_check_translation_declarations::declarations;
    use synql_check_translation_measures::measures;
    let declare = |unit: Option<&str>, unit_code: Option<&str>| {
        let mut values = declarations::table::empty_new_values();
        SetColumn::<declarations::unit>::set_column(&mut values, unit.map(str::to_owned));
        SetColumn::<declarations::unit_code>::set_column(&mut values, unit_code.map(str::to_owned));
        ValidateRecord::<declarations::table>::validate_record(&values)
    };
    assert!(declare(Some("km"), Some("m")).is_ok());
    assert!(is_check_violation(declare(Some("km"), Some("s"))));
    assert!(declare(Some("furlong"), Some("s")).is_ok());
    assert!(declare(Some("km"), None).is_ok());
    assert!(declare(None, Some("s")).is_ok());

    let measure = |unit: &str, unit_code: &str| {
        let mut values = measures::table::empty_new_values();
        SetColumn::<measures::unit>::set_column(&mut values, unit.to_owned());
        SetColumn::<measures::unit_code>::set_column(&mut values, unit_code.to_owned());
        ValidateRecord::<measures::table>::validate_record(&values)
    };
    assert!(measure("km", "m").is_ok());
    assert!(is_check_violation(measure("km", "s")));
    assert!(measure("furlong", "s").is_ok());
}

#[test]
fn case_with_literal_or_repeated_results() {
    use synql_check_translation_choices::choices;
    let validate = |kind: &str, level: i32, trusted: bool| {
        let mut values = choices::table::empty_new_values();
        SetColumn::<choices::kind>::set_column(&mut values, kind.to_owned());
        SetColumn::<choices::level>::set_column(&mut values, level);
        SetColumn::<choices::trusted>::set_column(&mut values, trusted);
        ValidateRecord::<choices::table>::validate_record(&values)
    };
    assert!(validate("b", 5, true).is_ok());
    assert!(is_check_violation(validate("b", 0, true)));
    assert!(validate("c", 11, false).is_ok());
    assert!(is_check_violation(validate("b", 11, false)));
    assert!(validate("a", 5, false).is_ok());
    assert!(is_check_violation(validate("c", 5, false)));
    let level = <<choices::table as TableExt>::NewValues as ValidateColumn<choices::level>>::validate_column;
    assert!(level(&98).is_ok());
    assert!(is_check_violation(level(&99)));
}

#[test]
fn case_takes_the_first_true_condition_and_is_null_without_else() {
    use synql_check_translation_gauges::gauges;
    type Gauges = <gauges::table as TableExt>::NewValues;
    let validate = |kind: &str, level: Option<i32>, trusted: bool| {
        let mut values = gauges::table::empty_new_values();
        SetColumn::<gauges::kind>::set_column(&mut values, kind.to_owned());
        SetColumn::<gauges::level>::set_column(&mut values, level);
        SetColumn::<gauges::trusted>::set_column(&mut values, trusted);
        ValidateRecord::<gauges::table>::validate_record(&values)
    };
    assert!(validate("percent", Some(50), true).is_ok());
    assert!(is_check_violation(validate("percent", Some(101), true)));
    assert!(validate("high", Some(11), true).is_ok());
    assert!(is_check_violation(validate("low", Some(11), true)));
    assert!(validate("low", Some(5), true).is_ok());
    assert!(validate("low", None, true).is_ok());

    assert!(validate("low", Some(7), true).is_ok());
    assert!(is_check_violation(validate("low", Some(7), false)));
    assert!(validate("low", Some(8), false).is_ok());
    assert!(validate("low", None, false).is_ok());

    assert!(validate("none", Some(5), true).is_ok());
    assert!(is_check_violation(validate("none", Some(5), false)));

    let kind = |kind: &str| <Gauges as ValidateColumn<gauges::kind>>::validate_column(&kind.to_owned());
    assert!(kind("xray").is_ok());
    assert!(is_check_violation(kind("xr")));
    assert!(kind("z").is_ok());
    assert!(is_check_violation(kind("y")));
    let level = |level: i32| <Gauges as ValidateColumn<gauges::level>>::validate_column(&level);
    assert!(level(0).is_ok());
    assert!(is_check_violation(level(-1)));
}
"##;

/// Returns the build directory for the generated workspace.
fn generated_target_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("check_translation")
}

/// Generates the workspace and runs its validation assertions.
fn assert_generated_validation<Database: SynQLDatabaseLike>(database: &Database) {
    let temp_dir = tempfile::tempdir().expect("Unable to create temporary directory");
    let workspace_path = temp_dir.path().join("synql_check_translation");

    let checks = ExternalCrate::new("checks")
        .expect("A valid crate name")
        .functions([
            ExternalFunction::new("is_lowercase", syn::parse_quote!(::checks::is_lowercase)),
            ExternalFunction::new("is_shorter", syn::parse_quote!(::checks::is_shorter)),
            ExternalFunction::new("is_positive", syn::parse_quote!(::checks::is_positive)),
            ExternalFunction::new("is_even", syn::parse_quote!(::checks::is_even)),
            ExternalFunction::new("is_ordered", syn::parse_quote!(::checks::is_ordered)),
            ExternalFunction::new("is_unit", syn::parse_quote!(::checks::is_unit)),
            ExternalFunction::new(
                "is_commensurable",
                syn::parse_quote!(::checks::is_commensurable),
            ),
        ])
        .into();
    let synql: SynQL<_> = SynQL::new(database, &workspace_path)
        .name("synql-check-translation")
        .external_crate(checks)
        .member(TomlDependency::new("checks").path("checks").expect("A valid path"))
        .member(TomlDependency::new("assertions").path("assertions").expect("A valid path"))
        .generate_workspace_toml()
        .into();
    synql.generate().expect("Unable to generate workspace");

    for (path, contents) in [
        ("checks/Cargo.toml", CHECKS_MANIFEST),
        ("checks/src/lib.rs", CHECKS_LIB),
        ("assertions/Cargo.toml", ASSERTIONS_MANIFEST),
        ("assertions/tests/checks.rs", ASSERTIONS_TEST),
        ("assertions/src/lib.rs", "//! Assertions over the generated validation code.\n"),
    ] {
        let path = workspace_path.join(path);
        std::fs::create_dir_all(path.parent().expect("A parent directory"))
            .expect("Unable to create the directory");
        std::fs::write(&path, contents).expect("Unable to write the file");
    }

    let output = Command::new("cargo")
        .args(["test", "-p", "assertions"])
        .env("RUSTFLAGS", "-D warnings")
        .env("CARGO_TARGET_DIR", generated_target_dir())
        .current_dir(&workspace_path)
        .output()
        .expect("Unable to run cargo test");
    assert!(
        output.status.success(),
        "The generated validation code failed:\n{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

over_both_catalogs! {
fn checks_printed_by_postgresql_validate_as_written(db = SCHEMA, &["public", "rules"]) {
    assert_generated_validation(&db);
}
}
