use skill_finder::i18n::{Arg, msg, render, t};

fn age(id: &str, amount: i64) -> String {
    render(id, &[("amount", Arg::from(amount))])
}

#[test]
fn stats_and_build_lines_keep_their_english_text() {
    assert_eq!(t!(msg::MAINTENANCE_USING_MODEL, model = "m"), "using: m");
    assert_eq!(
        t!(msg::MAINTENANCE_INFERRED_ROOT, path = "/r"),
        "Using inferred skills root: /r"
    );
    assert_eq!(t!(msg::MAINTENANCE_FAILED, error = "boom"), "Failed: boom");
    assert_eq!(
        t!(msg::MAINTENANCE_SKILLS_TOTAL, total = 1234567_usize),
        "skills: 1234567"
    );
    assert_eq!(
        t!(
            msg::MAINTENANCE_SCOPE_COUNT,
            scope = "global",
            count = 3_usize
        ),
        "scope global: 3"
    );
    assert_eq!(
        t!(msg::MAINTENANCE_NO_INDEX, path = "/i"),
        "status: no index found at /i. Build one by running: skill-finder build"
    );
    assert_eq!(t!(msg::MAINTENANCE_WARNINGS, count = 0_i64), "warnings: 0");
    assert_eq!(t!(msg::MAINTENANCE_LOG, path = "/l"), "log: /l");
    assert_eq!(
        t!(msg::MAINTENANCE_DESCRIPTION, text = "d"),
        "description: d"
    );
    assert_eq!(t!(msg::MAINTENANCE_DESCRIPTION_UNSET), "(not set)");
    assert_eq!(t!(msg::MAINTENANCE_BUILT, built = "t"), "built: t");
    assert_eq!(
        t!(msg::MAINTENANCE_AGE, age = "1 day ago"),
        "age: 1 day ago"
    );
    assert_eq!(t!(msg::MAINTENANCE_MODEL, model = "m"), "model: m");
    assert_eq!(
        t!(msg::MAINTENANCE_INDEX_FILE, name = "a.sqlite"),
        "index file: a.sqlite"
    );
    assert_eq!(
        t!(msg::MAINTENANCE_INDEX_LOCATION, path = "/p"),
        "index location: /p"
    );
}

#[test]
fn path_errors_keep_their_english_text() {
    assert_eq!(
        t!(msg::MAINTENANCE_NO_FILENAME, path = "/"),
        "The selected index path / has no filename. Supply an index file path with --index-path or index.path in skill-finder.toml."
    );
    assert_eq!(
        t!(
            msg::MAINTENANCE_CANNOT_RESOLVE_LOCATION,
            path = "/p",
            error = "bad"
        ),
        "Cannot resolve the selected index location /p: bad. Check that directory and supply a usable path with --index-path or index.path."
    );
}

#[test]
fn ages_pluralize() {
    for (id, unit) in [
        (msg::MAINTENANCE_AGE_SECONDS, "second"),
        (msg::MAINTENANCE_AGE_MINUTES, "minute"),
        (msg::MAINTENANCE_AGE_HOURS, "hour"),
        (msg::MAINTENANCE_AGE_DAYS, "day"),
    ] {
        assert_eq!(age(id, 0), format!("0 {unit}s ago"));
        assert_eq!(age(id, 1), format!("1 {unit} ago"));
        assert_eq!(age(id, 2), format!("2 {unit}s ago"));
        assert_eq!(age(id, 5), format!("5 {unit}s ago"));
    }
}

#[test]
fn listing_and_search_errors_keep_their_english_text() {
    assert_eq!(
        t!(msg::LISTING_TWO_FILTERS),
        "List accepts one wildcard pattern or --regex. Remove one filter and retry."
    );
    assert_eq!(
        t!(msg::LISTING_WILDCARD_INVALID),
        "The list wildcard pattern is invalid. Supply a valid name pattern such as '[AB]*'."
    );
    assert_eq!(
        t!(msg::LISTING_REGEX_INVALID),
        "The --regex pattern is invalid. Supply a supported expression such as '^[AB]'."
    );
    assert_eq!(
        t!(msg::LISTING_REGEX_LIMIT),
        "The --regex pattern exceeded the supported matching limit. Simplify the expression and retry."
    );
    assert_eq!(
        t!(msg::SEARCH_QUERY_EMBEDDING_NONFINITE),
        "The query embedding contains a nonfinite value. Retry the search with a valid embedding."
    );
    assert_eq!(
        t!(msg::SEARCH_SKILL_EMBEDDING_DIMENSION),
        "A skill embedding has a different dimension from the query. Rebuild the index with the configured embedding model."
    );
    assert_eq!(
        t!(msg::SEARCH_SKILL_EMBEDDING_NONFINITE),
        "A skill embedding contains a nonfinite value. Rebuild the index with the configured embedding model."
    );
}

#[test]
fn protocol_texts_keep_their_english_text() {
    assert_eq!(
        t!(msg::PROTOCOL_QUERY_NOT_STRING),
        "The \"query\" field must be a string. Send a text query, for example {\"query\": \"code review\"}."
    );
    assert_eq!(
        t!(msg::PROTOCOL_AGENT_NOT_STRING),
        "The \"agent\" field must be a string. Send one agent name, for example {\"query\": \"code review\", \"agent\": \"claude\"}, or leave the field out."
    );
    assert_eq!(
        t!(msg::PROTOCOL_MULTIPLE_QUERIES),
        "The command contains multiple query arguments. Use parse_command_batch to parse independent searches, or quote a multiword query as one argument."
    );
    assert_eq!(
        t!(
            msg::PROTOCOL_BATCH_ENTRY_ERROR,
            position = 2_usize,
            error = "e"
        ),
        "Batch entry 2: e"
    );
    assert_eq!(
        t!(msg::PROTOCOL_DEBUG_NOT_BOOLEAN),
        "The \"debug\" field must be a boolean. Set it to true or false, or leave it out."
    );
    assert_eq!(
        t!(msg::PROTOCOL_UNKNOWN_ARGUMENT, argument = "-x"),
        "The command argument -x is not supported. Run: skill-finder search \"code review\" [--top-n N], or send a JSON request on standard input."
    );
    assert_eq!(
        t!(msg::PROTOCOL_DUPLICATE_DEBUG),
        "The --debug flag was provided more than once. Use it only once to enable debug output, or omit it to disable debug output."
    );
}
