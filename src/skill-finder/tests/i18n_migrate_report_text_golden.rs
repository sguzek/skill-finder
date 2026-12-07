use skill_finder::i18n::{msg, t};

#[test]
fn plural_messages_follow_the_original_wording() {
    let cases = [
        (msg::MIGRATE_REPORT_TEXT_SKILL_COUNT, "skill", "skills"),
        (msg::MIGRATE_REPORT_TEXT_MOVE_COUNT, "move", "moves"),
        (
            msg::MIGRATE_REPORT_TEXT_REMOVAL_COUNT,
            "removal",
            "removals",
        ),
    ];
    for (id, one, many) in cases {
        for count in [0usize, 1, 2, 5, 1234] {
            let word = if count == 1 { one } else { many };
            assert_eq!(
                skill_finder::i18n::render(id, &[("count", count.into())]),
                format!("{count} {word}"),
                "{id} with {count}"
            );
        }
    }
}

#[test]
fn titles_embed_the_skill_count() {
    assert_eq!(
        t!(msg::MIGRATE_REPORT_TEXT_MOVE_GLOBAL_TITLE, count = 1usize),
        "Move to the global root (1 skill)"
    );
    assert_eq!(
        t!(msg::MIGRATE_REPORT_TEXT_NOT_MOVED_TITLE, count = 0usize),
        "Not moved (0 skills)"
    );
}

#[test]
fn the_summary_and_totals_lines_keep_their_wording() {
    assert_eq!(
        t!(
            msg::MIGRATE_REPORT_TEXT_SUMMARY,
            global = "1 move",
            scope = 2usize,
            removals = "5 removals",
            not_moved = 3usize
        ),
        "Summary: 1 move to global, 2 to agent scopes, 5 removals, 3 not moved."
    );
    assert_eq!(
        t!(
            msg::MIGRATE_REPORT_TEXT_TOTALS,
            global = 1usize,
            scope = 2usize,
            removed = 3usize,
            not_moved = 4usize
        ),
        "Totals: 1 moved to global, 2 to agent scopes, 3 duplicates removed, 4 not moved."
    );
}

#[test]
fn fixed_report_sentences_keep_their_wording() {
    assert_eq!(
        t!(msg::MIGRATE_REPORT_TEXT_INDEX_UNUSABLE, reason = "bad."),
        "Index file exists but cannot be used: bad. The build will create a new one from all skills."
    );
    assert_eq!(
        t!(msg::MIGRATE_REPORT_TEXT_INDEX_REBUILD_FIRST, encoder = "E."),
        "E. A real run will ask to rebuild it first, or rebuild it at once with --force-rebuild."
    );
    assert_eq!(
        t!(msg::MIGRATE_REPORT_TEXT_KEEP_ROOT, root = "/r"),
        "To keep this root for search and build, set in the configuration: skills.root = '/r'"
    );
    assert_eq!(
        t!(msg::MIGRATE_REPORT_TEXT_GROUP_CONFLICT_ROOT),
        "conflict (the root holds a different skill of this name; nothing is overwritten)"
    );
    assert_eq!(
        t!(msg::MIGRATE_REPORT_TEXT_GROUP_LINK),
        "link or junction (the agent keeps advertising it until its owner removes the link)"
    );
    assert_eq!(
        t!(msg::MIGRATE_REPORT_TEXT_REMOVE_INTRO_SOURCE),
        "Identical copy kept in the root; the source copy is removed after a verified match:"
    );
    assert_eq!(
        t!(
            msg::MIGRATE_REPORT_TEXT_STAGE_HEADING,
            number = 3usize,
            title = "T"
        ),
        "Stage 3 of 7 - T"
    );
}

#[test]
fn checklist_and_selector_texts_keep_their_wording() {
    assert_eq!(
        t!(msg::MIGRATE_CHECKLIST_DIFFERS_AGENTS, agent = "claude"),
        "claude's copy differs from the other agents"
    );
    assert_eq!(
        t!(msg::MIGRATE_CHECKLIST_DIFFERS_EXPLICIT, agent = "/p"),
        "the copy in /p differs from the other sources"
    );
    assert_eq!(
        t!(msg::MIGRATE_MOD_SELECTOR_REQUIRED),
        "Migrate needs either --agent NAME[,NAME...] or one or more --skill-source PATH options. Choose one source selection, for example: skill-finder migrate --agent claude --dry-run."
    );
}
