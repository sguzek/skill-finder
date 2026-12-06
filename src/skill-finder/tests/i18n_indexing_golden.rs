use skill_finder::i18n::{msg, t};

#[test]
fn summary_texts_keep_their_english_text() {
    assert_eq!(
        t!(
            msg::INDEXING_SUMMARY_BLOCK,
            model = "m",
            dimension = "384",
            attempted = 3_usize,
            reused = 0_usize,
            timing = "n/a (no skills embedded)"
        ),
        "Summary:\n  Model: m\n  Vector length: 384\n  Attempted skills: 3\n  Reused skills: 0\n  Indexing time per skill (batch-amortized, ms): n/a (no skills embedded)\n"
    );
    assert_eq!(t!(msg::INDEXING_SUMMARY_NOT_AVAILABLE), "n/a");
    assert_eq!(
        t!(
            msg::INDEXING_SUMMARY_TIMING,
            minimum = "1.000",
            maximum = "2.000",
            average = "1.667"
        ),
        "min=1.000, max=2.000, average=1.667"
    );
}

#[test]
fn publication_and_embed_texts_keep_their_english_text() {
    assert_eq!(
        t!(
            msg::INDEXING_PUBLICATION_PATH_ERROR,
            path = "/p",
            error = "e"
        ),
        "/p: e. Check that the path is accessible and writable and that disk space is available, then retry the command."
    );
    assert_eq!(
        t!(msg::INDEXING_PUBLICATION_FILE_IN_USE, file = "f"),
        "Cannot replace f because another program has it open, probably skill-finder. Close that program, then run: skill-finder build. The previous index was kept."
    );
    assert_eq!(
        t!(
            msg::INDEXING_PUBLICATION_REPLACE_FAILED,
            file = "f",
            error = "e"
        ),
        "Cannot replace f: e. The previous index was kept."
    );
    assert_eq!(
        t!(
            msg::INDEXING_EMBED_DOWNLOAD_STARTING,
            model = "m",
            repository = "r"
        ),
        "Download starting: m (r)"
    );
    assert_eq!(
        t!(
            msg::INDEXING_EMBED_DOWNLOAD_COMPLETED,
            model = "m",
            path = "/c"
        ),
        "Download completed: m; cache: /c"
    );
    assert_eq!(
        t!(
            msg::INDEXING_EMBED_PARTIAL_CACHE_FAILED,
            path = "/p",
            error = "e"
        ),
        "The incomplete local model cache at /p could not be removed: e. Check access to the models directory beside the selected index."
    );
    assert_eq!(
        t!(
            msg::INDEXING_EMBED_DOWNLOAD_DIR_FAILED,
            path = "/p",
            error = "e"
        ),
        "The model download directory at /p could not be created: e. Check access to the models directory beside the selected index."
    );
    assert_eq!(
        t!(
            msg::INDEXING_EMBED_DOWNLOAD_MOVE_FAILED,
            path = "/p",
            error = "e"
        ),
        "The model download could not be moved to /p: e. Check access to the models directory beside the selected index."
    );
    assert_eq!(
        t!(msg::INDEXING_EMBED_FAILURE),
        "The local model could not embed the skill descriptions. Check the cached model files in the models directory beside the selected index."
    );
}

#[test]
fn index_texts_keep_their_english_text() {
    assert_eq!(
        t!(msg::INDEXING_INDEX_FAILED, error = "boom"),
        "Failed: boom"
    );
    assert_eq!(
        t!(msg::INDEXING_INDEX_SCOPES, scopes = "global 1, a 2"),
        "Scopes: global 1, a 2"
    );
    assert_eq!(
        t!(
            msg::INDEXING_INDEX_SCOPE_ENTRY,
            scope = "a",
            count = 2_usize
        ),
        "a 2"
    );
    assert_eq!(t!(msg::INDEXING_INDEX_SCOPE_GLOBAL), "global");
    assert_eq!(
        t!(
            msg::INDEXING_INDEX_EMBEDDING_PROGRESS,
            done = 1_usize,
            total = 1_usize
        ),
        "Embedding: 1/1 skills"
    );
    assert_eq!(
        t!(
            msg::INDEXING_INDEX_DONE,
            indexed = 5_usize,
            broken = 1_usize,
            nested = 0_usize,
            duplicate = 2_usize
        ),
        "Done: 5 indexed, 1 broken, 0 nested, 2 duplicate"
    );
    assert_eq!(
        t!(
            msg::INDEXING_INDEX_COMPLETION_WARNING,
            path = "/l",
            error = "e"
        ),
        "Warning: the index was published, but completion diagnostics could not be written to /l: e. Close programs using the log, then check it again."
    );
    assert_eq!(
        t!(msg::INDEXING_INDEX_DISCOVERY_FOUND, count = 0_usize),
        "Discovery: 0 skills found"
    );
    assert_eq!(
        t!(msg::INDEXING_INDEX_NO_VALID_SKILLS, root = "/r", log = "/l"),
        "No valid skills were found under /r. Possible causes: the folder is empty, every SKILL.md is invalid, or exclude_paths hides them. Inspect the validation details in /l. The previous index was kept."
    );
    assert_eq!(
        t!(
            msg::INDEXING_INDEX_EMBEDDING_FAILURES,
            failed = 1_usize,
            total = 3_usize,
            path = "/p",
            reason = "why",
            log = "/l"
        ),
        "1 of 3 skills could not be embedded, so nothing was published and the previous index was kept. The first failure was /p: why. Read /l for every failure, then run: skill-finder build"
    );
    assert_eq!(
        t!(msg::INDEXING_INDEX_WRONG_VECTOR_COUNT),
        "The embedding batch returned the wrong number of vectors. Check the local model files and run skill-finder build."
    );
    assert_eq!(
        t!(msg::INDEXING_INDEX_BAD_VECTOR, dimensions = 384_usize),
        "The encoder must return 384 finite values for each skill. Check the local model files."
    );
    assert_eq!(
        t!(msg::INDEXING_INDEX_INVALID_SNAPSHOT, reason = "bad."),
        "bad. Building the index from source skills."
    );
}
