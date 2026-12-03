---
status: proposed
---

# Multiple skill catalogues

## Outcome and scope

An advanced configuration can describe several skill catalogues. A catalogue is a named, described collection backed by one published SQLite index database under the [storage contract](sqlite-storage-contract.md). Catalogues can cover different topic areas, or contain overlapping skills indexed with different embedding methods. A finder invocation can search all configured catalogues, explicitly named catalogues, or catalogues selected by semantic similarity to a caller-supplied area description.

The configuration-file-free installation and `SKILL_ROOT` retain their existing single-catalogue behavior. A root alone does not discover or activate additional catalogues. Multi-catalogue behavior requires catalogue definitions in `skill-finder.toml` or `skill-finder.local.toml`. The current single-index contracts remain authoritative until this proposed extension is accepted.

## Configuration contract

Each configured catalogue has:

| Field | Required behavior |
| --- | --- |
| `name` | A nonempty, unique identifier used for exact selection and result attribution. |
| `description` | Nonempty text describing its topic coverage and purpose, available for semantic catalogue selection. |
| `index` | A nonempty path to its published index. Relative paths resolve from the configuration file supplying the value, under the shared configuration path rules. |

Catalogue names are compared exactly and case-sensitively. Duplicate names are configuration errors. Several catalogues may describe the same area, use different encoders, or contain the same skill files. Their published index schemas do not change merely because they are registered as catalogues.

Illustrative proposed TOML syntax:

```toml
[[catalogues]]
name = "software"
description = "Software engineering, code review, debugging, and testing"
index = "../index/software.sqlite"

[[catalogues]]
name = "software-alternative"
description = "Software engineering indexed with an alternative embedding model"
index = "../index/software-alternative.sqlite"

[[catalogues]]
name = "business"
description = "Business analysis, requirements, finance, and operations"
index = "../index/business.sqlite"
```

Each index supplies its own encoder identity under the [index selection contract](index-selection-contract.md#finder-encoder-settings). The finder must obtain a compatible query vector separately for every distinct embedding identity. Equal vector dimensions do not imply compatibility. A vector may be reused across selected catalogues only when their full embedding identities agree.

Catalogue-specific credentials and model-cache overrides, when necessary, must reference environment-variable names and accessible local paths. API-key values must never appear in catalogue definitions or responses. The exact override syntax and routing-encoder configuration remain decisions below.

## Selecting catalogues

The proposed request fields extend an individual JSON search object. Existing query, per-search limits, literal-name matching, debug, and batch behavior continue to apply.

| Request form | Required selection |
| --- | --- |
| No catalogue or area selector | Search all configured catalogues. With no configured catalogues, use the existing single-index selection. |
| `catalogues: ["software", "business"]` | Search exactly the named catalogues. Reject unknown names and an empty list; repeated names select a catalogue once. |
| `area: "building reliable software and automated tests"` | Semantically compare this text with configured catalogue descriptions and search the selected catalogues. The search query itself does not implicitly filter catalogues. |

`catalogues` and `area` are mutually exclusive. Reject non-string catalogue names, an empty or non-text area, and selectors supplied without configured catalogue definitions. Do not silently substitute all catalogues when explicit selection fails. Semantic selection must use meanings expressed in the descriptions, rather than only literal substring matching against catalogue names.

Plain command-line queries such as `skill-finder "request one" "request two"` search all configured catalogues. JSON on stdin supplies exact catalogue names or a loosely described area, with independent selectors permitted on each batch entry. A string batch entry has no selector and therefore uses the default selection.

Illustrative requests:

```json
[
  {"query":"review a Rust implementation","catalogues":["software"],"top_n":3},
  {"query":"write acceptance criteria","area":"business analysis and requirements","top_n":3}
]
```

An explicit startup `--index-path PATH` continues to select that one index and bypasses catalogue default fan-out. Combining `--index-path` with a JSON catalogue or area selector is an error because those selections conflict. A configured legacy `[index].path` continues to control single-index mode when no catalogue definitions exist; its interaction with catalogue definitions is identified below for review.

## Searching and combining results

Select the catalogue set for every request before running its skill searches. Load one validated snapshot of each selected catalogue and retain it throughout the invocation. A catalogue selected by several batch entries is not reloaded between entries. Do not open an unselected skill index or initialize its skill encoder merely to search another catalogue.

Apply literal skill-name priority and semantic skill search separately within each selected catalogue, using that catalogue's encoder. The same named skill can be returned even when the calling host exposes no slash command or `@` registration for it.

Combine results into one response and deduplicate by the exact published absolute `file` path. Same-name skills at different paths remain distinct. Preserve attribution to every catalogue that contributed a returned occurrence. A repeated catalogue selector or repeated identical batch request must not multiply that contribution or change combined ordering.

Raw cosine scores from different embedding identities must not be treated as one directly comparable score scale. Retain each catalogue's cosine score and local rank with its attribution. Define a deterministic combined ordering with literal-name matches first; the fusion rule and output fields require the review decisions below. The existing maximum-score merge continues to apply within a single embedding identity.

A selected missing, unreadable, incompatible, or unavailable catalogue causes an explicit error identifying that catalogue, with no partial combined results or fallback to another index. Failures in unselected indexes do not block the selected search. Shared configuration and semantic-routing failures remain distinguishable from skill-index failures. Catalogue descriptions may be needed for routing even when their skill indexes are not opened.

Semantic routing is a separate comparison from searching skill descriptions. It needs one compatible representation for the caller's area text and all candidate catalogue descriptions, irrespective of the skill encoders used inside those catalogues. It must not compare area vectors from one encoder with description vectors from another. No routing dependency may silently trigger model downloads during a finder query.

## Decisions requiring review

| Decision | Proposed direction and unresolved detail |
| --- | --- |
| Semantic selection breadth | Configure a routing encoder and a maximum catalogue count; optionally use a configured similarity threshold. The settings, defaults, and behavior when no catalogue clears the threshold need agreement. Expose selected names and routing scores so area selection is inspectable. |
| Description embeddings | Use the dedicated routing encoder for catalogue descriptions and area text. Decide whether description vectors are prepared in advance or computed during a search, including cache ownership and refresh after description or encoder changes. Skill encoders remain independent. |
| Cross-model result ordering | Use rank-based fusion rather than comparing raw cosine values. Decide the exact formula, whether alternative indexes for the same topic each contribute independently, and whether a combined result limit is needed. |
| Response attribution | Add catalogue-specific scores and ranks to each deduplicated result. Decide the combined ranking field and how display metadata is chosen when indexes disagree about the same file. Keep ordinary single-index response fields compatible. |
| Limit semantics | Apply `top_n` within each selected catalogue before combination, with no duplicate backfill. Confirm whether it instead needs to cap the whole per-request catalogue search. |
| Configuration and selector precedence | Catalogue definitions activate advanced mode. Confirm the proposed case-sensitive name comparison and `--index-path` override/conflict rules. Define whether local-file catalogues replace the main list or merge by name, how `[index].path` coexists with the list, and the per-catalogue model-cache and credential override syntax. |
| Host-managed embeddings | Preparation and supplied-vector searches need catalogue-specific identity/vector pairs. Define their JSON envelopes before enabling multi-catalogue host-managed search; one vector cannot stand in for incompatible catalogue encoders. |

## Acceptance conditions

- A root-only installation retains existing single-index behavior and response shape.
- A configured software catalogue and business catalogue both participate in an unfiltered query; exact selection of software excludes business's skill index from search.
- A caller-supplied area description selects semantically relevant catalogues even without words matching their names. Queries without a selector search all configured catalogues.
- Two catalogues of the same skills, built with different dimensions or embedding models, each receive compatible query vectors and retain separate result scores and attribution.
- One skill file returned by multiple catalogues appears once in the combined response. Two files with the same skill name both remain eligible.
- Literal skill-name priority remains effective after cross-catalogue combination and batch deduplication.
- Different catalogue or request ordering, repeated selectors, and repeated identical requests produce the same combined results and ordering.
- A selected missing index produces a catalogue-specific error without partial results. The same missing index does not prevent a request explicitly selecting other catalogues.
- Unknown exact names, empty selectors, conflicting selectors, unavailable routing dependencies, and incompatible supplied embedding identities produce actionable errors without silently widening the search.
- The finder does not modify source skills, published skill indexes, or model artifacts during catalogue selection and search.

Acceptance for semantic selection thresholds, fusion ordering, host-managed batch shapes, and limit boundaries depends on the decisions above.
