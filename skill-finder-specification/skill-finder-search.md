# Finder search module

## Responsibility

Match literal skill names and rank semantic relevance to a query, returning a bounded list from one compatible published snapshot.

## Production retrieval method

The production utility uses one semantic retrieval method: asymmetric dense embeddings ranked by cosine similarity. The default local encoder is BGE-small-en-v1.5 under the [embedding provider contract](embedding-provider-contract.md). Callers provide the intended task; they do not choose a retrieval algorithm or embedding model for a search. Query preparation and encoder identity come from the selected index. BM25 storage does not enable a keyword or hybrid ranking mode. Literal-name priority and result limits follow the rules below.

For semantic discovery, the calling agent formulates a task-focused request using useful action, domain, platform or outcome details present in the actual task. Wording and length remain flexible: concise requests and exact skill names are valid, with no required template, word count, padding or invented requirements. The caller checks returned descriptions and instructions for applicability before loading a skill. Similarity scores establish ranking rather than proof of applicability.

## Required behavior

- Before embedding, apply `normalize` from the [preprocessing module](skill-indexer-preprocess.md) to the raw query. If the normalised query is empty, return the "Query empty after normalisation" error from the [finder protocol module](skill-finder-protocol.md); this is an error, not a zero-result search.
- Prepare and obtain the query vector using the [embedding provider contract](embedding-provider-contract.md).
- Compute cosine similarity `dot(Q, S) / (|Q| × |S|)` between the query vector and every skill vector in the published index. If either vector has magnitude 0.0, the score is 0.0. Clamp every score to `[0.0, 1.0]`.
- Identify literal-name matches under the rules below. Rank literal-name matches before all other records, regardless of semantic score. Within each group, rank by descending score. Order equal-score records by skill `name` and then by `file`, both compared in byte order. This ordering applies in every tie group, including a group that the `top_n` cap splits: the first records in that order fill the remaining slots. `score` remains the cosine similarity; name matching does not overwrite it.
- Apply the `top_n` cap after ranking. If fewer skills exist in the index than `top_n`, return all of them.
- Apply the root/all visibility scope under the [command contract](combined-command-options-proposal.md#indexed-skill-listing-and-search-scope) before literal priority and the result cap. Duplicate-name records at distinct files remain eligible within the selected scope.
- An empty result set is not an error; return an empty results array in the response wrapper.
- Before using any skill record, check the index and the embedding identity as described below.

## Literal-name matching

Compare the original query with each published `name`, applying Unicode NFC normalization and Unicode lowercasing to both for comparison only. Preserve punctuation within the name; do not use embedding similarity, stemming, fuzzy matching, or description text to decide whether the name matches.

A literal match occurs when the complete name is the query or occurs within it with name boundaries on both sides. A boundary is the start or end of the query, or an adjacent character other than a Unicode letter, number, combining mark, hyphen, underscore, or colon. Thus `use rust-testing for this project` matches `rust-testing`; `rust-testing-extra` does not match `rust-testing`. Quotation marks, backticks, `/`, and `@` can delimit a name, but no invocation marker is required.

Literal matching applies to all valid records in the selected visibility scope, including nested records when all scope is selected and duplicate records, independently of whether the calling host exposes the skill as a slash command, an `@` mention, or a registered tool. Apply the same matching and ranking to automatic and session-supplied query embeddings. Semantic search remains available for descriptions and tasks that do not name a skill, using the existing skill vectors. Literal matching does not bypass request validation, index integrity, or embedding identity checks.

## Agent selection

A request can carry an agent selection (`--agent NAME`, or the JSON field `agent`) under the [agent selection rules](combined-command-options-proposal.md#agent-selection-for-search-list-and-stats). Without it, only global records are candidates. With it, the candidates are the global records plus the records of that agent. A global record is hidden when a record of the same name from that agent remains in the candidate set after the root/all scope filter.

Apply the selection after the root/all scope filter and before literal-name matching, scoring order and the `top_n` cap. Hidden and non-selected records are neither matched literally nor ranked, and do not consume result slots. A literal name that exists only in another agent's scope does not match. Combined batch results merge records by `file`, so a global record and an agent record with the same name are two files and remain separate only when both are in the selection; the hiding rule prevents that within one selection. The snapshot validation, supplied-vector identity checks and read-only access stay independent of the selection.

## Combined batch results

For a batch accepted by the [protocol](skill-finder-protocol.md#batch-search-input), run each entry through the single-query search rules against the same snapshot. Apply each entry's `top_n` before merging. Combine only those returned records; do not backfill slots lost to deduplication.

Deduplicate by exact published `file` value. Two records sharing a name but having different file paths remain separate results. For a file returned by multiple entries, keep one record with `score` equal to the highest cosine score among its returned occurrences. Classify the combined record as a literal-name match if any of those occurrences was a literal-name match. Its name and description come from the shared snapshot.

Order the combined list with literal-name matches first, then by descending retained score within each group, breaking ties by name and file in byte order. Input order and repeated identical requests must not change combined results when their effective settings agree. There is no additional global `top_n` cap: the combined count is at most the sum of the per-entry limits and may exceed 100. An entirely empty union returns `{"results":[]}`.

## Index integrity

Select and validate the index under the [index selection contract](index-selection-contract.md) and [data contract](data-contract.md#metadata-and-embedding-identity). Open a SQLite database with the [read-only connection and snapshot guarantees](sqlite-storage-contract.md#read-only-finder-access), including debug and supplied-vector requests. Missing, unreadable, structurally invalid, or unsupported files return the corresponding [protocol error](skill-finder-protocol.md). Validate a legacy pair only when the default-file fallback is eligible; a missing companion or differing `skills_md5` returns the legacy "incomplete index" error. Never use records from a different destination after a selection failure.

## Embedding identity comparison

Automatic query embedding obtains its identity from the selected index under the [finder encoder settings](index-selection-contract.md#finder-encoder-settings). For a session-supplied vector, the full supplied `embedding_parameters` object must equal the validated snapshot identity using the keys in the [data contract](data-contract.md). Strings, integers, and parameter objects must be equal; an absent key equals only another absent key. The first mismatch returns the "Embedding identity differs" error. The host may use a different transport to access the same embedding space. The consuming LLM's model is not compared.

## Acceptance conditions

The same query returns consistent ordering across repeated calls against the same index. A query matching no skills returns `{"results":[]}`. When no literal-name matches exist, with four skills sharing the highest score and three sharing the next, `top_n = 5` returns the four highest and the first of the next group in name-then-file order. With four skills sharing the highest score and `top_n = 3`, the three with the lowest name-then-file sort keys are returned. If fewer than `top_n` matches exist, return all matches. A mismatch in any supplied-vector identity key produces an error response rather than incorrect results. An empty or punctuation-only query returns the empty-query error.

Given an indexed root-level `rust-testing` skill with a lower cosine score than another skill and no host slash-command or `@` registration, both `rust-testing` and `please use rust-testing for this project` with `top_n = 1` return that skill. Mixed-case spelling and canonically equivalent Unicode produce the same name match. `rust-testing-extra` does not receive literal-match priority for `rust-testing`. With one literal-name match and `top_n = 3`, return it first and fill the remaining slots by semantic ranking. Multiple literal matches, including same-name records at distinct paths, follow the group ordering and cap above. A task-only query continues to return semantic results. Returned scores remain the computed cosine similarities even when literal-name priority places a lower-scoring name match ahead of a higher-scoring semantic result.

With a global `review` and a `.claude` `review`, `search --agent claude` and literal query `review` return only the Claude record; without `--agent`, or with `--agent codex`, only the global record. A skill present only in `.codex` is never returned for `--agent claude`. Hidden global records do not use up `top_n` slots.

If two batch searches return files `[A,B]` and `[B,C]`, the combined response contains exactly A, B, and C, with B's higher returned score retained. It does not fetch an extra result to replace B's duplicate occurrence. Same-name records with different file paths both survive. A literal match returned by one entry retains priority even when its maximum score comes from a semantic match in another entry. Reversing entries or repeating an identical entry leaves the combined result unchanged. Two disjoint searches with `top_n = 100` each return 200 combined records when the snapshot has enough skills.
