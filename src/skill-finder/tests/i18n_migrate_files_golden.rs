//! Golden tests: the exact English text of the migrate execute, registry, persist and sources messages.

use skill_finder::i18n::{msg, t};

#[test]
fn execute_texts() {
    assert_eq!(
        t!(msg::MIGRATE_EXECUTE_COPY_FAILED, error = "e"),
        "copy failed: e"
    );
    assert_eq!(
        t!(msg::MIGRATE_EXECUTE_DIGEST_MISMATCH),
        "the digests do not match"
    );
    assert_eq!(
        t!(msg::MIGRATE_EXECUTE_RENAME_FAILED, error = "e"),
        "rename failed: e"
    );
    assert_eq!(
        t!(msg::MIGRATE_EXECUTE_REMOVE_FAILED, error = "e"),
        "the source could not be removed: e"
    );
    assert_eq!(
        t!(msg::MIGRATE_EXECUTE_REBUILD_FAILED),
        "The index rebuild failed. Fix the rebuild error above and run migrate again."
    );
    assert_eq!(
        t!(msg::MIGRATE_EXECUTE_BOOTSTRAP_MISSING, path = "P"),
        "The bootstrap source P is missing. Reinstall skill-finder and run migrate again. Nothing was changed."
    );
}

#[test]
fn persist_and_sources_texts() {
    assert_eq!(
        t!(msg::MIGRATE_PERSIST_MISSING_FOLDER, path = "P"),
        "Output folder P does not exist. Create it or choose another --persist-plan location."
    );
    assert_eq!(
        t!(msg::MIGRATE_PERSIST_NOT_WRITEABLE, path = "P"),
        "Output location P is not writeable. Choose another location with --persist-plan PATH."
    );
    assert_eq!(
        t!(msg::MIGRATE_SOURCES_BOOTSTRAP, path = "P"),
        "The --skill-source path P selects the skill-finder bootstrap. Select the containing skills directory."
    );
    assert_eq!(
        t!(msg::MIGRATE_SOURCES_ADMINISTRATOR, path = "P"),
        "The --skill-source path P selects an administrator skills folder. Supply an existing readable user skill directory."
    );
    assert_eq!(
        t!(msg::MIGRATE_SOURCES_INVALID, path = "P"),
        "Cannot use --skill-source P. Supply an existing readable skill directory."
    );
    assert_eq!(
        t!(msg::MIGRATE_SOURCES_OVERLAP, path = "P", other = "Q"),
        "The --skill-source folder P overlaps Q. Choose separate source and destination folders."
    );
}

#[test]
fn registry_texts() {
    assert_eq!(
        t!(msg::MIGRATE_REGISTRY_HOME_NOT_TABLE),
        "agents.home must be a table. Correct that section in the selected configuration file."
    );
    assert_eq!(
        t!(msg::MIGRATE_REGISTRY_HOME_FOLDER, name = "n"),
        "agents.home.n must be a relative folder without `..`. Correct that key in the selected configuration file."
    );
    assert_eq!(
        t!(msg::MIGRATE_REGISTRY_HOME_NAME, name = "n"),
        "agents.home.n is not a valid agent name. Use lowercase letters, digits and hyphens."
    );
    assert_eq!(
        t!(msg::MIGRATE_REGISTRY_REDIRECT_NO_HOME, name = "n"),
        "agents.redirect.n has no matching key in agents.home. Add the agent to [agents.home]."
    );
    assert_eq!(
        t!(msg::MIGRATE_REGISTRY_REDIRECT_NOT_TABLE),
        "agents.redirect must be a table. Correct that section in the selected configuration file."
    );
    assert_eq!(
        t!(msg::MIGRATE_REGISTRY_REDIRECT_EMPTY, name = "n"),
        "agents.redirect.n must be a nonempty text value. Correct that key."
    );
    assert_eq!(
        t!(msg::MIGRATE_REGISTRY_NO_PROFILE),
        "Cannot determine the user profile folder. Set USERPROFILE (or HOME) and run again."
    );
    assert_eq!(
        t!(
            msg::MIGRATE_REGISTRY_UNKNOWN_AGENT,
            first = "z",
            configured = "a, b",
            found = "none"
        ),
        "Unknown agent 'z'. Configured agents: a, b. Discovered in this run: none."
    );
    assert_eq!(
        t!(msg::MIGRATE_REGISTRY_UNKNOWN_AGENT_AMBIGUOUS, list = "x, y"),
        "Found in two places and not used: x, y."
    );
    assert_eq!(
        t!(msg::MIGRATE_REGISTRY_UNKNOWN_AGENT_HINT),
        "Add the agent to [agents.home] in the configuration to use it."
    );
    assert_eq!(t!(msg::MIGRATE_REGISTRY_NONE), "none");
    assert_eq!(
        t!(msg::MIGRATE_REGISTRY_READ_FAILED, path = "P", error = "e"),
        "Cannot read P: e"
    );
    assert_eq!(
        t!(msg::MIGRATE_REGISTRY_PARSE_FAILED, path = "P", error = "e"),
        "Cannot parse P: e"
    );
    assert_eq!(
        t!(msg::MIGRATE_REGISTRY_WRITE_FAILED, path = "P", error = "e"),
        "Cannot write P: e"
    );
}
