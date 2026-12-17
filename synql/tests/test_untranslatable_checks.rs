//! Check constraints with SQL that has no Rust translation fail the
//! generation with an error naming the construct.

use sql_traits::prelude::*;
use sqlparser::dialect::{GenericDialect, PostgreSqlDialect};
use synql::prelude::*;

const FUNCTIONS: &str = "
CREATE FUNCTION not_mapped(TEXT) RETURNS BOOLEAN AS 'SELECT length($1) > 0' LANGUAGE SQL;
CREATE FUNCTION is_lowercase_relation(REGCLASS) RETURNS BOOLEAN AS 'SELECT $1::text = lower($1::text)' LANGUAGE SQL;
CREATE FUNCTION is_shorter(shorter TEXT, longer TEXT) RETURNS BOOLEAN AS 'SELECT length(shorter) < length(longer)' LANGUAGE SQL;
CREATE FUNCTION has_prefix(TEXT, TEXT DEFAULT '') RETURNS BOOLEAN AS 'SELECT starts_with($1, $2)' LANGUAGE SQL;
";

/// Generates a workspace for the table and returns the generation error.
fn generation_error(table: &str) -> Error {
    generation_error_in(&PostgreSqlDialect {}, table)
}

/// Returns the generation error for the table parsed in the given dialect.
fn generation_error_in(dialect: &'static dyn ParserDialect<ParserDB>, table: &str) -> Error {
    let db = ParserDB::parse(dialect, &format!("{FUNCTIONS}{table}"))
        .expect("Unable to parse the schema");
    let temp_dir = tempfile::tempdir().expect("Unable to create temporary directory");
    let checks = ExternalCrate::new("checks")
        .expect("A valid crate name")
        .functions([
            ExternalFunction::new(
                "is_lowercase_relation",
                syn::parse_quote!(::checks::is_lowercase_relation),
            ),
            ExternalFunction::new("is_shorter", syn::parse_quote!(::checks::is_shorter)),
            ExternalFunction::new("has_prefix", syn::parse_quote!(::checks::has_prefix)),
        ])
        .into();
    let synql: SynQL<ParserDB> =
        SynQL::new(&db, temp_dir.path()).name("untranslatable").external_crate(checks).into();
    synql.generate().expect_err("The check constraint cannot be translated")
}

/// Returns the construct the check constraint of the table cannot translate.
fn unsupported_reason(table: &str) -> UnsupportedCheck {
    match generation_error(table) {
        Error::UnsupportedCheckConstraint { reason, .. } => reason,
        other => panic!("Expected an unsupported check constraint, got {other:?}"),
    }
}

#[test]
fn columns_without_a_rust_type_are_unsupported() {
    let db = ParserDB::parse(
        &PostgreSqlDialect {},
        "CREATE TABLE t (id INT PRIMARY KEY, a INT, b INT, CHECK (a > 0 OR b > 0));",
    )
    .expect("Unable to parse the schema");
    let table = db
        .table_by_target(TargetName::new("t", false), IdentifierCase::AsWritten)
        .expect("Unable to look up the table")
        .expect("The table exists");
    let check = table
        .check_constraints(&db)
        .expect("Unable to list the check constraints")
        .next()
        .expect("The table has a check constraint");
    let workspace_without_types: Workspace =
        Workspace::new().name("bare").expect("A valid workspace name").into();

    let error = check
        .to_syn(&db, &workspace_without_types, &[])
        .expect_err("No column has a Rust type in the workspace");
    assert!(
        matches!(
            &error,
            Error::UnsupportedCheckConstraint { reason: UnsupportedCheck::ColumnType(column), .. }
                if column == "t.a"
        ),
        "Unexpected error: {error:?}"
    );
}

#[test]
fn a_check_that_is_not_a_predicate_is_unsupported() {
    assert!(matches!(
        unsupported_reason(
            "CREATE TABLE t (id INT PRIMARY KEY, a INT, CHECK (a <> NULL AND a > 0));"
        ),
        UnsupportedCheck::Expression(_)
    ));
}

#[test]
fn numbers_need_a_typed_operand() {
    assert!(matches!(
        unsupported_reason(
            "CREATE TABLE t (id INT PRIMARY KEY, a INT, CHECK (1 < 2 AND a > 0));"
        ),
        UnsupportedCheck::UntypedNumber(number) if number == "1"
    ));
    assert!(matches!(
        unsupported_reason("CREATE TABLE t (id INT PRIMARY KEY, a INT, CHECK (a > 1.5));"),
        UnsupportedCheck::MixedTypes { right, .. } if right == "1.5"
    ));
    assert!(matches!(
        unsupported_reason(
            "CREATE TABLE t (id INT PRIMARY KEY, a INT, b BIGINT, CHECK (a + b < 1));"
        ),
        UnsupportedCheck::MixedTypes { left, right } if left == "i32" && right == "i64"
    ));
}

#[test]
fn only_integers_compare_across_types() {
    assert!(matches!(
        unsupported_reason(
            "CREATE TABLE t (id INT PRIMARY KEY, name TEXT, ratio DOUBLE PRECISION, CHECK (length(name) <= ratio));"
        ),
        UnsupportedCheck::MixedTypes { left, right } if left == "usize" && right == "f64"
    ));
    assert!(matches!(
        unsupported_reason(
            "CREATE TABLE t (id INT PRIMARY KEY, a INT NOT NULL, ratio DOUBLE PRECISION NOT NULL, CHECK (a <= ratio));"
        ),
        UnsupportedCheck::MixedTypes { left, right } if left == "i32" && right == "f64"
    ));
    assert!(matches!(
        unsupported_reason(
            "CREATE TABLE t (id INT PRIMARY KEY, o OID NOT NULL, a INT NOT NULL, CHECK (o < a));"
        ),
        UnsupportedCheck::MixedTypes { left, right } if left == "u32" && right == "i32"
    ));
}

#[test]
fn enum_columns_compare_only_with_their_labels() {
    assert!(matches!(
        unsupported_reason(
            "CREATE TYPE mood AS ENUM ('sad'); CREATE TABLE t (id INT PRIMARY KEY, a mood, CHECK (a = 'glad'));"
        ),
        UnsupportedCheck::MixedTypes { left, right } if left.ends_with("Mood") && right == "'glad'"
    ));
}

#[test]
fn uuid_columns_compare_only_with_postgresql_uuid_spellings() {
    for literal in [
        "'bc3cf2e2'",
        "'bc3cf2e2-768c-4af9-bf86-65f23378a21'",
        "'bc3cf2e2-768c-4af9-bf86-65f23378a2120'",
        "'bc3cf2e-2768c-4af9-bf86-65f23378a212'",
        "'bc3cf2e2--768c-4af9-bf86-65f23378a212'",
        "'bc3cf2e2-768c-4af9-bf86-65f23378a212-'",
        "'-bc3cf2e2-768c-4af9-bf86-65f23378a212'",
        "'{bc3cf2e2-768c-4af9-bf86-65f23378a212'",
        "'bc3cf2e2-768c-4af9-bf86-65f23378a212}'",
        "' bc3cf2e2-768c-4af9-bf86-65f23378a212'",
        "'urn:uuid:bc3cf2e2-768c-4af9-bf86-65f23378a212'",
        "'+c3cf2e2-768c-4af9-bf86-65f23378a212'",
        "'gc3cf2e2-768c-4af9-bf86-65f23378a212'",
    ] {
        assert!(
            matches!(
                unsupported_reason(&format!(
                    "CREATE TABLE t (id UUID PRIMARY KEY, CHECK (id <> {literal}));"
                )),
                UnsupportedCheck::MixedTypes { right, .. } if right == literal
            ),
            "{literal}"
        );
    }
}

#[test]
fn operators_need_operands_of_their_kind() {
    assert!(matches!(
        unsupported_reason(
            "CREATE TABLE t (id INT PRIMARY KEY, name TEXT, CHECK (name || 'x' = 'y'));"
        ),
        UnsupportedCheck::Operator(_)
    ));
    assert!(matches!(
        unsupported_reason(
            "CREATE TABLE t (id INT PRIMARY KEY, start_date DATE, end_date DATE, CHECK (end_date - start_date > 0));"
        ),
        UnsupportedCheck::Operator(operator) if operator == "-"
    ));
    assert!(matches!(
        unsupported_reason(
            "CREATE TABLE t (id INT PRIMARY KEY, a INT, CHECK (CAST(a AS TEXT) = 'x'));"
        ),
        UnsupportedCheck::Cast(_)
    ));
    assert!(matches!(
        unsupported_reason(
            "CREATE TABLE t (id INT PRIMARY KEY, x DOUBLE PRECISION, CHECK (x::numeric < 1));"
        ),
        UnsupportedCheck::Cast(cast) if cast == "x::NUMERIC"
    ));
    assert!(matches!(
        unsupported_reason("CREATE TABLE t (id INT PRIMARY KEY, b BIGINT, CHECK (b::int > 0));"),
        UnsupportedCheck::Cast(cast) if cast == "b::INT"
    ));
    assert!(matches!(
        unsupported_reason("CREATE TABLE t (id INT PRIMARY KEY, a INT, CHECK (NOT a));"),
        UnsupportedCheck::Operator(operator) if operator == "NOT"
    ));
    assert!(matches!(
        unsupported_reason(
            "CREATE TABLE t (id INT PRIMARY KEY, a INT, b INT, CHECK ((a, b) < (b, a)));"
        ),
        UnsupportedCheck::Operator(operator) if operator == "<"
    ));
    assert!(matches!(
        unsupported_reason(
            "CREATE TABLE t (id INT PRIMARY KEY, a INT, b INT, CHECK ((a, b) = (b, a, id)));"
        ),
        UnsupportedCheck::Expression(expression) if expression == "(a, b) = (b, a, id)"
    ));
}

#[test]
fn builtin_functions_need_their_operand_types() {
    assert!(matches!(
        unsupported_reason(
            "CREATE TABLE t (id INT PRIMARY KEY, data BYTEA, CHECK (length(data) > 1));"
        ),
        UnsupportedCheck::FunctionCall(_)
    ));
    assert!(matches!(
        unsupported_reason(
            "CREATE TABLE t (id INT PRIMARY KEY, data BYTEA, CHECK (length(data, 'UTF8') > 1));"
        ),
        UnsupportedCheck::FunctionCall(_)
    ));
    assert!(matches!(
        unsupported_reason(
            "CREATE TABLE t (id INT PRIMARY KEY, created DATE, CHECK (now() > created));"
        ),
        UnsupportedCheck::FunctionCall(_)
    ));
}

#[test]
fn like_needs_text_and_a_literal_pattern_with_the_default_escape() {
    assert!(matches!(
        unsupported_reason(
            "CREATE TABLE t (id INT PRIMARY KEY, name TEXT, other TEXT, CHECK (name LIKE other));"
        ),
        UnsupportedCheck::Expression(pattern) if pattern == "other"
    ));
    assert!(matches!(
        unsupported_reason(
            "CREATE TABLE t (id INT PRIMARY KEY, name TEXT, CHECK (name ILIKE 'x\\'));"
        ),
        UnsupportedCheck::Expression(pattern) if pattern == "'x\\'"
    ));
    assert!(matches!(
        unsupported_reason(
            "CREATE TABLE t (id INT PRIMARY KEY, name TEXT, CHECK (name LIKE 'x!%' ESCAPE '!'));"
        ),
        UnsupportedCheck::Expression(_)
    ));
    assert!(matches!(
        unsupported_reason("CREATE TABLE t (id INT PRIMARY KEY, data BYTEA, CHECK (data LIKE 'a%'));"),
        UnsupportedCheck::Operator(operator) if operator == "LIKE"
    ));
}

#[test]
fn regex_needs_a_literal_pattern() {
    assert!(matches!(
        unsupported_reason(
            "CREATE TABLE t (id INT PRIMARY KEY, name TEXT, other TEXT, CHECK (name ~ other));"
        ),
        UnsupportedCheck::Expression(pattern) if pattern == "other"
    ));
}

#[test]
fn is_json_needs_text_and_its_plain_form() {
    assert!(matches!(
        unsupported_reason("CREATE TABLE t (id INT PRIMARY KEY, a INT, CHECK (a IS NOT JSON));"),
        UnsupportedCheck::Operator(operator) if operator == "IS NOT JSON"
    ));
    for check in [
        "body IS JSON VALUE",
        "body IS NOT JSON OBJECT",
        "body IS JSON WITH UNIQUE KEYS",
        "body IS JSON WITHOUT UNIQUE KEYS",
    ] {
        let reason = unsupported_reason(&format!(
            "CREATE TABLE t (id INT PRIMARY KEY, body TEXT, CHECK ({check}));"
        ));
        assert!(
            matches!(&reason, UnsupportedCheck::Expression(expression) if expression == check),
            "Unexpected reason for `{check}`: {reason:?}"
        );
    }
}

#[test]
fn pattern_matches_need_text_of_a_rust_string() {
    for (check, operator) in [("name ~ 'a'", "~"), ("name SIMILAR TO 'a'", "SIMILAR TO")] {
        let db = ParserDB::parse(
            &PostgreSqlDialect {},
            &format!("CREATE TABLE t (id INT PRIMARY KEY, name TEXT, CHECK ({check}));"),
        )
        .expect("Unable to parse the schema");
        let temp_dir = tempfile::tempdir().expect("Unable to create temporary directory");
        let texts = ExternalCrate::new("texts")
            .expect("A valid crate name")
            .types([ExternalType::new(
                syn::parse_quote!(::diesel::sql_types::Text),
                syn::parse_quote!(::texts::Text),
            )
            .postgres_types(["text"])
            .expect("A valid PostgreSQL type")
            .into()])
            .expect("Valid types")
            .into();
        let synql: SynQL<ParserDB> =
            SynQL::new(&db, temp_dir.path()).name("untranslatable").external_crate(texts).into();
        let error = synql.generate().expect_err("The text is not a Rust string");
        assert!(
            matches!(
                &error,
                Error::UnsupportedCheckConstraint { reason: UnsupportedCheck::Operator(found), .. }
                    if found == operator
            ),
            "Unexpected error for `{check}`: {error:?}"
        );
    }
}

#[test]
fn regex_patterns_rust_cannot_match_as_postgresql_does_are_unsupported() {
    for pattern in [
        // Back references, lookaround and word constraints.
        r"(a)\1",
        r"\1a",
        r"(a)(b)(c)(d)(e)(f)(g)(h)(i)(j)(k)(l)\12",
        r"[\1]",
        r"a(?=b)",
        r"a(?<!b)",
        r"\ya",
        r"[[:<:]]a",
        // Collating elements and equivalence classes.
        r"[[.a.]]",
        r"[[=a=]]",
        // Embedded options changing newline handling or syntax.
        r"(?n)^a",
        r"(?x)a b",
        // Patterns PostgreSQL itself refuses.
        r"a**",
        r"*a",
        r"a|*b",
        r"^*",
        r"(a",
        r"a)",
        r"[a",
        r"[b-a]",
        r"[a-c-e]",
        r"[a-\d]",
        r"[a-[:alpha:]]",
        r"[\d-z]",
        r"{2}a",
        r"\u12",
        r"[[:nope:]]",
        r"a{2,1}",
        r"a{256}",
        r"a{2",
        r"a\",
        r"\q",
        r"\81",
        r"\x110000",
        // A pattern whose compiled program exceeds the size the regex crate
        // allows.
        r"(\w{255}){255}",
    ] {
        let reason = unsupported_reason(&format!(
            "CREATE TABLE t (id INT PRIMARY KEY, name TEXT, CHECK (name ~ '{pattern}'));"
        ));
        assert!(
            matches!(&reason, UnsupportedCheck::Expression(expression) if *expression == format!("'{pattern}'")),
            "Unexpected reason for `{pattern}`: {reason:?}"
        );
    }
}

#[test]
fn similar_to_needs_a_literal_pattern_and_escape() {
    for (check, expression) in [
        ("name SIMILAR TO other", "other"),
        ("name SIMILAR TO 'a' ESCAPE other", "other"),
        ("name SIMILAR TO 'a' ESCAPE 'ab'", "'ab'"),
    ] {
        let reason = unsupported_reason(&format!(
            "CREATE TABLE t (id INT PRIMARY KEY, name TEXT, other TEXT, CHECK ({check}));"
        ));
        assert!(
            matches!(&reason, UnsupportedCheck::Expression(found) if found == expression),
            "Unexpected reason for `{check}`: {reason:?}"
        );
    }
}

#[test]
fn similar_to_patterns_postgresql_refuses_are_unsupported() {
    for pattern in [
        // More than two escape-double-quote separators.
        r#"a\"b\"c\"d"#,
        // Regular expressions PostgreSQL refuses after the conversion.
        r"a**",
        r"(a",
        r"[a",
        r"a{2",
    ] {
        let reason = unsupported_reason(&format!(
            "CREATE TABLE t (id INT PRIMARY KEY, name TEXT, CHECK (name SIMILAR TO '{pattern}'));"
        ));
        assert!(
            matches!(&reason, UnsupportedCheck::Expression(expression) if *expression == format!("'{pattern}'")),
            "Unexpected reason for `{pattern}`: {reason:?}"
        );
    }
}

#[test]
fn validation_functions_need_plain_mapped_calls() {
    assert!(matches!(
        unsupported_reason(
            "CREATE TABLE t (id INT PRIMARY KEY, name TEXT, CHECK (has_prefix(name)));"
        ),
        UnsupportedCheck::FunctionCall(_)
    ));
    assert!(matches!(
        unsupported_reason(
            "CREATE TABLE t (id INT PRIMARY KEY, name TEXT, CHECK (is_shorter(name, longer => name)));"
        ),
        UnsupportedCheck::FunctionCall(_)
    ));
    assert!(matches!(
        unsupported_reason(
            "CREATE TABLE t (id INT PRIMARY KEY, name TEXT, CHECK (not_mapped(name)));"
        ),
        UnsupportedCheck::UnmappedFunction(function) if function == "not_mapped"
    ));
    assert!(matches!(
        unsupported_reason(
            "CREATE TABLE t (id INT PRIMARY KEY, created TIMESTAMPTZ, CHECK (created < CURRENT_TIMESTAMP));"
        ),
        UnsupportedCheck::UnmappedFunction(function) if function == "CURRENT_TIMESTAMP"
    ));
    assert!(matches!(
        unsupported_reason(
            "CREATE TABLE t (id INT PRIMARY KEY, name TEXT, CHECK (is_lowercase_relation(name)));"
        ),
        UnsupportedCheck::FunctionArgumentType { function, index: 0 } if function == "is_lowercase_relation"
    ));
    assert!(matches!(
        generation_error_in(
            &GenericDialect {},
            "CREATE TABLE t (id INT PRIMARY KEY, name TEXT, CHECK (is_shorter(name, name) KEEP (DENSE_RANK FIRST ORDER BY name)));"
        ),
        Error::UnsupportedCheckConstraint { reason: UnsupportedCheck::FunctionCall(_), .. }
    ));
}

#[test]
fn now_shifts_need_intervals_of_fixed_length() {
    let reason = |interval: &str| {
        unsupported_reason(&format!(
            "CREATE TABLE t (id INT PRIMARY KEY, at TIMESTAMPTZ, CHECK (at <= now() + {interval}));"
        ))
    };
    assert!(matches!(
        reason("INTERVAL '1 day'"),
        UnsupportedCheck::Interval(interval) if interval == "INTERVAL '1 day'"
    ));
    for interval in [
        "INTERVAL '1 week'",
        "INTERVAL '1 mon'",
        "INTERVAL '1 year 5 minutes'",
        "'1 day 00:05:00'::interval",
        "INTERVAL '5' MINUTE",
        "INTERVAL '1 minute 5 minutes'",
        "INTERVAL '2 hours 00:30'",
        "INTERVAL '5 minutes ago ago'",
        "INTERVAL 'ago'",
        "INTERVAL '00:60'",
        "INTERVAL '00:05:00.1234567'",
        "INTERVAL '1000000000 hours'",
        "INTERVAL '43800001 hours'",
        "INTERVAL '-1 hour 30 minutes'",
        "INTERVAL '-5min 3 s'",
    ] {
        assert!(matches!(reason(interval), UnsupportedCheck::Interval(_)), "{interval}");
    }
}

#[test]
fn casts_to_and_from_enums_are_unsupported() {
    for (column_type, cast_type) in [("TEXT", "mood"), ("mood", "TEXT")] {
        let reason = unsupported_reason(&format!(
            "CREATE TYPE mood AS ENUM ('sad', 'glad'); CREATE TABLE t (id INT PRIMARY KEY, a {column_type}, CHECK (a::{cast_type} = 'sad'));"
        ));
        assert!(
            matches!(&reason, UnsupportedCheck::Cast(expression) if expression == &format!("a::{cast_type}")),
            "{reason:?}"
        );
    }
}

#[test]
fn casts_propagate_function_lookup_errors() {
    let schema = "CREATE TABLE t (id INT PRIMARY KEY, a TEXT, CHECK (postgres.pg_catalog.length(a)::bigint > 0));";
    let database =
        ParserDB::parse(&PostgreSqlDialect {}, schema).expect("Unable to parse the schema");
    let table = database
        .table_by_target(TargetName::new("t", false), IdentifierCase::AsWritten)
        .expect("Unable to look up the table")
        .expect("The table exists");
    let check = table
        .check_constraints(&database)
        .expect("Unable to list the check constraints")
        .next()
        .expect("The table has a check constraint");
    assert!(matches!(
        check.validation_crates(&database),
        Err(sql_traits::errors::LookupError::InvalidObjectName { .. })
    ));
    assert!(matches!(
        generation_error(schema),
        Error::Lookup(sql_traits::errors::LookupError::InvalidObjectName { .. })
    ));
}

#[test]
fn float_casts_need_a_float_their_type_can_read() {
    let reason = |column_type: &str, literal: &str| {
        unsupported_reason(&format!(
            "CREATE TABLE t (id INT PRIMARY KEY, a {column_type}, CHECK (a < {literal}));"
        ))
    };
    for (column_type, literal) in [
        ("DOUBLE PRECISION", "'abc'::double precision"),
        ("DOUBLE PRECISION", "'1e400'::double precision"),
        ("DOUBLE PRECISION", "'-1e400'::float8"),
        ("REAL", "'1e39'::real"),
    ] {
        let quoted = literal.split("::").next().expect("A quoted literal");
        assert!(
            matches!(
                reason(column_type, literal),
                UnsupportedCheck::MixedTypes { right, .. } if right == quoted
            ),
            "{literal}"
        );
    }
    assert!(matches!(
        reason("DOUBLE PRECISION", "'Infinity'::real"),
        UnsupportedCheck::MixedTypes { left, right } if left == "f64" && right == "f32"
    ));
    for literal in ["'NaN'::double precision", "' -nan '::float8", "'nan'::real"] {
        let quoted = literal.split("::").next().expect("A quoted literal");
        assert!(
            matches!(
                reason("DOUBLE PRECISION", literal),
                UnsupportedCheck::NotANumber(nan) if nan == quoted
            ),
            "{literal}"
        );
    }
}

#[test]
fn compared_operands_with_names_the_schema_cannot_resolve_fail_the_lookup() {
    let error = generation_error(
        "CREATE TABLE t (id INT PRIMARY KEY, r DOUBLE PRECISION NOT NULL, CHECK (a.b.c.d(r) < 1.0));",
    );
    assert!(matches!(
        &error,
        Error::Lookup(sql_traits::errors::LookupError::InvalidObjectName { object_name, .. }) if object_name == "a.b.c.d"
    ));
    assert_eq!(
        error.to_string(),
        "Schema lookup failed: Invalid object name `a.b.c.d`: only one-part or two-part object names are supported"
    );
}
