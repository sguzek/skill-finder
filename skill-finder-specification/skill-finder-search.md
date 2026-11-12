# Finder search module

## Responsibility

Rank skills by semantic similarity to a query and return a bounded list from one compatible published snapshot.

## Required behavior

- Before embedding, apply `normalize` from the [preprocessing module](skill-indexer-preprocess.md) to the raw query. If the normalised query is empty, return the "Query empty after normalisation" error from the [finder protocol module](skill-finder-protocol.md); this is an error, not a zero-result search.
- Prepare and obtain the query vector using the [embedding provider contract](embedding-provider-contract.md).
- Compute cosine similarity `dot(Q, S) / (|Q| × |S|)` between the query vector and every skill vector in the published index. If either vector has magnitude 0.0, the score is 0.0. Clamp every score to `[0.0, 1.0]`.
- Rank by descending score. Order equal-score records by skill `name` and then by `file`, both compared in byte order. This ordering applies in every tie group, including a group that the `top_n` cap splits: the first records in that order fill the remaining slots.
- Apply the `top_n` cap after ranking. If fewer skills exist in the index than `top_n`, return all of them.
- Return every valid indexed skill regardless of nested or duplicate classification.
- An empty result set is not an error; return an empty results array in the response wrapper.
- Before using any skill record, check the index and the embedding identity as described below.

## Index integrity

Select and validate the index under the [index selection contract](index-selection-contract.md) and [data contract](data-contract.md#metadata-and-embedding-identity). Missing, unreadable, structurally invalid, or unsupported files return the corresponding [protocol error](skill-finder-protocol.md). Validate a legacy pair only when the default-file fallback is eligible; a missing companion or differing `skills_md5` returns the legacy "incomplete index" error. Never use records from a different destination after a selection failure.

## Embedding identity comparison

Automatic query embedding obtains its identity from the selected index under the [finder encoder settings](index-selection-contract.md#finder-encoder-settings). For a session-supplied vector, the full supplied `embedding_parameters` object must equal the validated snapshot identity using the keys in the [data contract](data-contract.md). Strings, integers, and parameter objects must be equal; an absent key equals only another absent key. The first mismatch returns the "Embedding identity differs" error. The host may use a different transport to access the same embedding space. The consuming LLM's model is not compared.

## Acceptance conditions

The same query returns consistent ordering across repeated calls against the same index. A query matching no skills returns `{"results":[]}`. With four skills sharing the highest score and three sharing the next, `top_n = 5` returns the four highest and the first of the next group in name-then-file order. With four skills sharing the highest score and `top_n = 3`, the three with the lowest name-then-file sort keys are returned. If fewer than `top_n` matches exist, return all matches. A mismatch in any supplied-vector identity key produces an error response rather than incorrect results. An empty or punctuation-only query returns the empty-query error.
