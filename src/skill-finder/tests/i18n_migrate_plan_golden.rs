//! The English texts of the migration plan builder match the original literals.

use skill_finder::i18n::{self, Localizer, msg, t};

#[test]
fn plan_texts_keep_their_english_wording() {
    i18n::init_with(Localizer::new("en", None));
    let cases: Vec<(String, &str)> = vec![
        (
            t!(msg::MIGRATE_PLAN_BUILD_NO_ROOT),
            "No skills root is set. Run again with --skills-root PATH, for example: skill-finder migrate --agent claude --skills-root ./skills",
        ),
        (
            t!(msg::MIGRATE_PLAN_BUILD_EXCLUDE_NEEDS_REGEX),
            "--exclude is valid only with --regex. Add --regex PATTERN or remove --exclude.",
        ),
        (
            t!(msg::MIGRATE_PLAN_BUILD_REGEX_INVALID),
            "The --regex pattern is invalid. Supply a supported expression such as '^(rust|python)-'.",
        ),
        (
            t!(msg::MIGRATE_PLAN_BUILD_REGEX_LIMIT),
            "The --regex pattern exceeded the supported matching limit. Simplify the expression and retry.",
        ),
        (
            t!(
                msg::MIGRATE_PLAN_BUILD_AGENT_OVERLAP,
                agent = "claude",
                folder = "/a",
                root = "/r"
            ),
            "The folder of agent claude (/a) overlaps the skills root /r. Source and destination must be separate folders. Choose another skills root.",
        ),
        (
            t!(msg::MIGRATE_PLAN_BUILD_BOOTSTRAP_NAME),
            "the skill-finder bootstrap",
        ),
        (
            t!(
                msg::MIGRATE_PLAN_BUILD_BOOTSTRAP_CASE,
                name = "Skill-Finder"
            ),
            "Skill-Finder was not moved. Its name matches the skill-finder bootstrap folder, ignoring upper and lower case. To move it, rename the folder and run migrate again.",
        ),
        (
            t!(msg::MIGRATE_PLAN_BUILD_NOT_SELECTED),
            "name not selected by --regex",
        ),
        (t!(msg::MIGRATE_PLAN_BUILD_NOT_TICKED), "not ticked"),
        (
            t!(msg::MIGRATE_PLAN_BUILD_COPIES_DIFFER),
            "Selected source folders hold different copies of this skill. Select only one copy to move it.",
        ),
        (
            t!(msg::MIGRATE_PLAN_BUILD_ROOT_DIFFERS),
            "the root holds a different skill of this name",
        ),
        (
            t!(msg::MIGRATE_PLAN_BUILD_IN_SCOPE),
            "already in the agent scope",
        ),
        (t!(msg::MIGRATE_PLAN_BUILD_IN_ROOT), "already in the root"),
        (
            t!(msg::MIGRATE_PLAN_BUILD_IDENTICAL_KEPT, keeper = "claude"),
            "identical copy kept from claude",
        ),
        (t!(msg::MIGRATE_PLAN_BUILD_PLUGIN_MANAGED), "plugin-managed"),
        (
            t!(msg::MIGRATE_PLAN_BUILD_PREVIEW_FAILED, message = "boom"),
            "The index preview is not available: boom",
        ),
        (
            t!(
                msg::MIGRATE_PLAN_BUILD_AGENT_MISSING,
                agent = "a",
                folder = "/f"
            ),
            "Agent a: the skill folder /f does not exist. Skipped.",
        ),
        (
            t!(
                msg::MIGRATE_PLAN_BUILD_AGENT_REDIRECT,
                agent = "a",
                variable = "V",
                home = "/h"
            ),
            "Agent a: home folder redirected by V and missing (/h). Skipped; the default folder is not used.",
        ),
        (
            t!(
                msg::MIGRATE_PLAN_BUILD_AGENT_UNREADABLE,
                agent = "a",
                folder = "/f",
                why = "denied"
            ),
            "Agent a: cannot read /f: denied. Skipped.",
        ),
        (
            t!(
                msg::MIGRATE_PLAN_BUILD_AGENT_SAME_FOLDER,
                agent = "b",
                first = "a"
            ),
            "Agent b uses the same folder as a. The folder is processed once, under a.",
        ),
        (
            t!(
                msg::MIGRATE_PLAN_BUILD_AGENT_DISCOVERED,
                agent = "a",
                relative = ".a/skills"
            ),
            "Agent a was found automatically. To keep it, add this line to [agents.home]: a = \".a/skills\"",
        ),
        (
            t!(msg::MIGRATE_PLAN_BUILD_LEFTOVER_TEMP, path = "/t"),
            "A leftover temporary folder from an interrupted run will be removed: /t",
        ),
        (
            t!(
                msg::MIGRATE_PLAN_BUILD_CONFLICT_STAYS,
                name = "n",
                holder = "h",
                reason = "why"
            ),
            "n in h stays in place: why.",
        ),
        (
            t!(
                msg::MIGRATE_PLAN_BUILD_BOOTSTRAP_SOURCE_MISSING,
                path = "/b"
            ),
            "The bootstrap source /b is missing. A real run stops with exit code 1 before any change.",
        ),
        (
            t!(msg::MIGRATE_CLASSIFY_LINK_IN_ROOT),
            "already in the root",
        ),
        (t!(msg::MIGRATE_CLASSIFY_LINK_ELSEWHERE), "owned elsewhere"),
        (t!(msg::MIGRATE_CLASSIFY_LINK_INSIDE), "contains a link"),
    ];
    for (actual, expected) in cases {
        assert_eq!(actual, expected);
    }
}
