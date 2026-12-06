//! Golden tests: the exact English text of every protocol error message.

use serde_json::json;
use skill_finder::errors;
use std::path::Path;

fn db() -> &'static Path {
    Path::new(r"C:\x\a.sqlite")
}

#[test]
fn request_shape_messages() {
    assert_eq!(
        errors::missing_query(),
        r#"The request has no "query" field. Add one, for example {"query": "code review"}."#
    );
    assert_eq!(
        errors::empty_query(),
        r#"The search query is empty. After formatting characters, punctuation, and extra spaces are removed, nothing is left to search for. Send a query with at least one word, for example {"query": "code review"}."#
    );
    assert_eq!(
        errors::no_command_query(),
        r#"No search query was given. Run: skill-finder search "code review", or send a JSON request on standard input."#
    );
    assert_eq!(
        errors::invalid_json("bad"),
        r#"The request is not valid JSON (bad). Send one JSON request object or a nonempty array of search requests, for example [{"query":"code review"},{"query":"write tests"}]."#
    );
    assert_eq!(
        errors::invalid_top_level(),
        r#"The request must be a JSON object or a nonempty array of search requests. Send {"query":"code review"} or ["code review","write tests"]."#
    );
    assert_eq!(
        errors::empty_batch(),
        "The search batch is empty. Add at least one query string or search request object to the array."
    );
    assert_eq!(
        errors::invalid_batch_entry(3),
        "Batch entry 3: expected a query string or search request object. Replace this entry with a string or an object containing query."
    );
    assert_eq!(
        errors::top_n(&json!(500), 5),
        "top_n is 500, but it must be a whole number from 1 to 100. Send a value in that range, or leave top_n out to use the default of 5."
    );
    assert_eq!(
        errors::unknown_tool("x"),
        r#"The tool "x" is not supported. This finder supports "skill_search". Use that value, or leave the "tool" field out."#
    );
}

#[test]
fn unknown_agent_lists_names() {
    let names = ["a".to_owned(), "b".to_owned()];
    assert_eq!(
        errors::unknown_agent("z", &names),
        r#"The agent "z" is not supported. Use one of: a, b, or leave the "agent" field out to search global skills only."#
    );
    assert_eq!(
        errors::unknown_agent("z", &[]),
        r#"The agent "z" is not supported. Use one of: (none indexed), or leave the "agent" field out to search global skills only."#
    );
}

#[test]
fn index_file_messages() {
    assert_eq!(
        errors::no_index(db()),
        r"No skill index was found at C:\x\a.sqlite. Build one first by running: skill-finder build"
    );
    assert_eq!(
        errors::selected_missing(db()),
        r#"The selected index file at C:\x\a.sqlite cannot be read. Check the file path and permissions, or build it by running: skill-finder build --index-path "C:\x\a.sqlite""#
    );
    assert_eq!(
        errors::index_file(db()),
        r#"The selected index file at C:\x\a.sqlite cannot be read or contains invalid metadata. Check the file and permissions, or rebuild it by running: skill-finder build --index-path "C:\x\a.sqlite""#
    );
    assert_eq!(
        errors::selected_database_schema(db(), 4),
        r#"The selected database at C:\x\a.sqlite uses application schema version 4, but this finder requires version 5. Rebuild it by running: skill-finder build --index-path "C:\x\a.sqlite". If the database schema is newer, update skill-finder instead."#
    );
    assert_eq!(
        errors::selected_records(db()),
        r#"The selected index file at C:\x\a.sqlite contains invalid skill records. Rebuild it by running: skill-finder build --index-path "C:\x\a.sqlite""#
    );
    assert_eq!(
        errors::identity_mismatch(db()),
        r#"The index at C:\x\a.sqlite was built by a different skill-finder version or encoder, so it cannot be searched. Rebuild it by running: skill-finder rebuild --index-path "C:\x\a.sqlite""#
    );
    assert_eq!(
        errors::stats_identity_warning(db()),
        r#"warning: this index was made by a different encoder, so search cannot use it. To re-embed it, run: skill-finder rebuild --index-path "C:\x\a.sqlite""#
    );
}

#[test]
fn database_capability_messages() {
    assert_eq!(
        errors::capability(db(), "FTS5"),
        r"The finder cannot read C:\x\a.sqlite because the required FTS5 capability is unavailable. Install a compatible skill-finder build with FTS5 and sqlite-vec 0.1.9, then retry. The database was not modified."
    );
    assert_eq!(
        errors::vector_version(db(), "0.1.8", "0.1.9"),
        r"The database at C:\x\a.sqlite requires sqlite-vec 0.1.8, but this finder provides 0.1.9. Use a skill-finder build with the stored extension version, or rebuild the database with a compatible skill-finder release."
    );
    assert_eq!(
        errors::recovery(db()),
        r#"The database at C:\x\a.sqlite is not a complete standalone snapshot and cannot be opened safely read-only. Rebuild it by running: skill-finder build --index-path "C:\x\a.sqlite". The finder will not recover journals or modify the database."#
    );
    assert_eq!(
        errors::missing_model("m", db()),
        r#"The local embedding model "m" is not available at C:\x\a.sqlite. Download it by running: skill-finder build"#
    );
}

#[test]
fn rebuild_messages() {
    assert_eq!(
        errors::rebuild_missing_source("n", "p"),
        r#"Skill "n" was removed from the index because its file is gone: p"#
    );
    assert_eq!(
        errors::rebuild_invalid_source("n", "p", "why"),
        r#"Skill "n" was removed from the index because p is no longer a valid skill: why"#
    );
    assert_eq!(
        errors::no_valid_rebuild_skills(),
        "No recorded skill is valid any more, so nothing was changed and the previous index was kept. Run: skill-finder build"
    );
}
