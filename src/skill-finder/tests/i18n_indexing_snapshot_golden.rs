//! English text of the database, configuration and discovery messages.

use skill_finder::i18n::{Arg, render};

type Case = (&'static str, Vec<(&'static str, Arg)>, &'static str);

fn text(value: &str) -> Arg {
    Arg::from(value)
}

fn cases() -> Vec<Case> {
    let error = || vec![("error", text("E"))];
    vec![
        (
            "indexing-database-failure",
            vec![
                ("path", text("/p")),
                ("reason", text("is bad")),
                ("remedy", text("Fix it.")),
            ],
            "SQLite index /p is bad. Fix it.",
        ),
        (
            "indexing-database-build-remedy",
            vec![],
            "Run skill-finder build to create a usable index.",
        ),
        (
            "indexing-database-index-path-remedy",
            vec![("reason", text("R.")), ("path", text("/p"))],
            "R. Run skill-finder build --index-path \"/p\" to create a usable index.",
        ),
        (
            "indexing-database-reason-bad-vectors",
            vec![],
            "contains empty, non-finite, or inconsistent vectors",
        ),
        (
            "indexing-database-reason-create-failed",
            error(),
            "could not be created: E",
        ),
        (
            "indexing-database-reason-journal-mode-failed",
            error(),
            "could not set rollback journal mode: E",
        ),
        (
            "indexing-database-reason-schema-failed",
            error(),
            "schema creation failed: E",
        ),
        (
            "indexing-database-reason-transaction-failed",
            error(),
            "transaction failed: E",
        ),
        (
            "indexing-database-reason-skill-insert-failed",
            error(),
            "skill insertion failed: E",
        ),
        (
            "indexing-database-reason-vector-insert-failed",
            error(),
            "vector insertion failed: E",
        ),
        (
            "indexing-database-reason-lexical-insert-failed",
            error(),
            "lexical insertion failed: E",
        ),
        (
            "indexing-database-reason-commit-failed",
            error(),
            "commit failed: E",
        ),
        (
            "indexing-database-reason-close-failed",
            error(),
            "writer connection could not be closed: E",
        ),
        (
            "indexing-database-reason-open-failed",
            error(),
            "could not be opened read-only: E",
        ),
        (
            "indexing-database-reason-read-start-failed",
            error(),
            "could not start a consistent read: E",
        ),
        (
            "indexing-database-reason-vec-unavailable",
            error(),
            "sqlite-vec is unavailable: E",
        ),
        (
            "indexing-database-reason-invalid-json-metadata",
            error(),
            "has invalid JSON metadata: E",
        ),
        (
            "indexing-database-reason-schema-version",
            vec![
                ("version", Arg::from(4_i64)),
                ("schema_version", Arg::from(5_i64)),
            ],
            "uses schema version 4, but this writer needs version 5 (agent scopes)",
        ),
        (
            "indexing-database-reason-missing-table",
            vec![("name", text("skills")), ("error", text("E"))],
            "is missing table skills: E",
        ),
        (
            "indexing-config-invalid-setting",
            vec![],
            "The configuration contains an invalid setting or value. Check the skills settings in the selected configuration files.",
        ),
        (
            "indexing-config-root-unresolvable",
            vec![],
            "Cannot resolve --skills-root from the invocation directory. Supply an accessible skills folder path.",
        ),
        (
            "indexing-config-root-relative",
            vec![("path", text("rel"))],
            "skills.root must be an absolute path, but rel is relative. Set skills.root or SKILL_ROOT to an absolute folder path.",
        ),
        (
            "indexing-config-root-missing",
            vec![("path", text("/r"))],
            "Cannot find the skills folder: /r does not exist or cannot be read. Set skills.root in the selected configuration file, or set the SKILL_ROOT environment variable.",
        ),
        (
            "indexing-config-unsafe-glob",
            vec![
                ("setting", text("skills.exclude_paths")),
                ("pattern", text("\"/x\"")),
            ],
            "skills.exclude_paths contains an unsafe path glob \"/x\". Remove absolute paths and parent-directory components.",
        ),
        (
            "indexing-config-invalid-glob",
            vec![("setting", text("--exclude-path"))],
            "--exclude-path contains an invalid glob pattern. Correct the pattern syntax in the configuration.",
        ),
        (
            "indexing-config-root-not-table",
            vec![],
            "The configuration root must be a TOML table. Correct skill-finder.toml or skill-finder.local.toml.",
        ),
        (
            "indexing-config-section-not-table",
            vec![("section", text("index"))],
            "index must be a table. Correct that section in skill-finder.toml or skill-finder.local.toml.",
        ),
        (
            "indexing-config-field-not-string",
            vec![("section", text("index")), ("name", text("path"))],
            "index.path must be a string. Correct that setting in skill-finder.toml or skill-finder.local.toml.",
        ),
        (
            "indexing-config-field-not-list",
            vec![("section", text("skills")), ("name", text("include_dirs"))],
            "skills.include_dirs must be an array of strings. Correct that setting in skill-finder.toml or skill-finder.local.toml.",
        ),
        (
            "indexing-config-depth-invalid",
            vec![],
            "skills.discovery_depth must be a nonnegative integer. Set it to 0 for unlimited depth or a positive level.",
        ),
        (
            "indexing-discovery-root-unreadable",
            vec![("path", text("/r"))],
            "Cannot read skills root /r. Check that it exists and is accessible.",
        ),
        (
            "indexing-discovery-invalid-glob",
            vec![("pattern", text("[a"))],
            "Invalid discovery glob [a. Correct the configured path pattern.",
        ),
        (
            "indexing-discovery-globs-uncompilable",
            vec![],
            "Cannot compile discovery path patterns. Check exclude_paths and include_dirs.",
        ),
        (
            "indexing-discovery-dir-unreadable",
            vec![("path", text("/d"))],
            "Cannot read discovery directory /d. Check its permissions and filesystem availability.",
        ),
        (
            "indexing-discovery-entry-unreadable",
            vec![("path", text("/d"))],
            "Cannot read an entry in discovery directory /d. Check its permissions and filesystem availability.",
        ),
        (
            "indexing-discovery-skill-uninspectable",
            vec![("path", text("/f"))],
            "Cannot inspect skill file /f. Check its permissions and filesystem availability.",
        ),
        (
            "indexing-discovery-skill-unreadable",
            vec![("path", text("/f"))],
            "Cannot read skill file /f. Check its permissions and encoding.",
        ),
        ("indexing-discovery-nested-skill", vec![], "nested skill"),
        (
            "indexing-discovery-duplicate-skill",
            vec![
                ("winner", text("x/SKILL.md")),
                ("loser", text("a/x/SKILL.md")),
            ],
            "duplicate of x/SKILL.md; losing path a/x/SKILL.md",
        ),
        (
            "indexing-discovery-in-scope",
            vec![("message", text("nested skill")), ("agent", text("claude"))],
            "nested skill in scope claude",
        ),
    ]
}

#[test]
fn snapshot_config_and_discovery_texts_keep_their_english_text() {
    for (id, args, expected) in cases() {
        assert_eq!(render(id, &args), expected, "{id}");
    }
}

#[test]
fn validation_descriptions_keep_their_english_text() {
    let expected = [
        ("not-a-file", "the path is not a regular file"),
        ("not-utf8", "the file is not valid UTF-8"),
        ("no-frontmatter", "missing frontmatter"),
        ("unclosed-frontmatter", "the frontmatter is not closed"),
        ("invalid-yaml", "the frontmatter is not valid YAML"),
        ("missing-name", "the frontmatter has no skill name"),
        (
            "missing-description",
            "the frontmatter has no skill description",
        ),
        (
            "name-mismatch",
            "the skill name does not match its folder name",
        ),
        ("failed", "the skill file failed validation"),
    ];
    for (suffix, text) in expected {
        let id = format!("indexing-discovery-validation-{suffix}");
        assert_eq!(render(&id, &[]), text, "{id}");
    }
}
