# Indexer discovery module

## Responsibility

Find candidate `SKILL.md` files under the configured skills root, validate each skill's identifying information, and classify records as plain, nested, or duplicate.

Apply the source/storage rules in the [installation and storage contract](installation-and-storage.md#locations). When installation or output directories lie below the skills root, exclude their resolved executable, generated-data and publication-state directories from discovery. When the executable directory or publication parent is the skills root itself, do not exclude the entire root; exclude generated index/state artifacts and executable/runtime files while retaining source skill directories. Read-only source access is sufficient; discovery must not create files in source folders.

## Required behavior

- Select candidate directories according to the depth, inclusion, and exclusion parameters in the [shared configuration contract](config-contract.md). Matching excluded paths and descendants are not read or processed at all, even when another parameter would select them.
- A skill folder must directly contain `SKILL.md`. A valid file is UTF-8 with delimited YAML frontmatter, nonempty `name` and `description`, and a `name` matching the folder name. The comparison is exact after both values are Unicode NFC normalised; it is case-sensitive. The folder name is taken from the directory entry as the filesystem reports it. Unknown frontmatter fields do not affect validity.
- Mark each valid candidate as plain or nested by its directory depth. A direct child of `skills_root` is plain; anything deeper is nested. Mark a losing same-name candidate as duplicate. Every valid discovered skill remains eligible for indexing regardless of classification.
- A broken skill is omitted from index records, with every validation failure reported as a timestamped warning in the selected destination's diagnostic log under the [data contract](data-contract.md#publication-and-recovery). A valid nested or duplicate skill is also reported as a timestamped warning, even though it is indexed. Each indexing run reports every such discovery, including unchanged files.
- Never traverse a symlink cycle or follow a link outside the root. Depth is the number of directory components traversed from the skills root along the path as followed; a symlink to a directory inside the root counts as one level at the place where it is found, regardless of where its target lies.
- Among records with the same name **in the same scope** (global, or one agent scope), a plain record wins over a nested one. Among the remaining candidates, the winner is the record whose relative path (forward-slash separated) sorts first in Unicode code-point order. For example `aaa/SKILL.md` wins over `bbb/SKILL.md`. Log a warning naming the winner's path and the loser's path, and mark every losing record duplicate. Records in different scopes are never duplicates of each other.

## Agent scopes

A directory directly under the skills root named `.<agent name>` is an **agent scope** when the name is a key of `[agents.home]` in the [agent registry contract](agent-registry-contract.md#configuration-sections), or when the directory is not in the default `exclude_paths` list and holds at least one direct child folder with a valid `SKILL.md`. This second rule makes scopes of auto-discovered agents work on every machine, without profile access. The agent name is the folder name without its dot, so `.claude` gives agent `claude`. A name that does not match the agent-name pattern is not a scope. Skills inside it belong to that agent. All other skills belong to the **global** scope, which is everything outside the scope folders. `migrate` creates the scope folder of every agent it processes, even when the folder stays empty; discovery only reads them. Skills sit directly in the scope folder, with no intermediate `skills` folder.

- The scope folder is not a depth level. A skill folder directly inside `.claude` counts as a direct child, so it is plain and is found at the default `discovery_depth` of `1`; deeper folders are nested for that scope, using the same depth limit measured from the scope folder. The `include_dirs` and `exclude_paths` globs stay relative to the skills root, so a glob for a scoped skill starts with the scope folder, for example `.claude/review`.
- Discovery treats each scope independently. A name found in `.claude` and in the global scope produces two valid records, each with its own classification, and no duplicate warning between them.
- Other dotted directories keep their [exclusion rules](config-contract.md#indexer-only-discovery-options). A scope folder is excluded when a user `exclude_paths` pattern matches it, and then every record in it is omitted.
- A skill folder named `.claude` or similar below a global skill folder is an ordinary path, not a scope. Only a direct child of the root is a scope.
- Each valid record carries its scope as `agent`: the agent name, or no agent for the global scope. Warnings for scoped records name the scope after the path, for example `{path}: nested skill in scope claude`.
- Scope folders named after a supported agent that contain no valid skills publish nothing and cause no warning.

## Failure codes

A broken skill is reported with one or more of these codes. When several apply, report them in one warning joined by `; `.

| Code | Meaning |
| --- | --- |
| `not_a_file` | `SKILL.md` exists but is not a regular file. |
| `not_utf8` | The file is not valid UTF-8. |
| `no_frontmatter` | The file does not start with a `---` line. |
| `unclosed_frontmatter` | The opening `---` has no closing `---` or `...`. |
| `invalid_yaml` | The frontmatter is not valid YAML. |
| `missing_name` | `name` is absent or empty. |
| `missing_description` | `description` is absent or empty. |
| `name_mismatch` | `name` does not match the folder name. |

## Acceptance conditions

Fixtures covering valid, malformed, nested, duplicated, linked, and excluded skills produce the expected valid record set and a timestamped warning for every broken, nested, or duplicate discovery. An excluded path is never opened, validated, embedded, logged as a skill, or published, even if an include glob selects it. A similarly named path that does not match the exclusion glob remains eligible.

Two valid records may have the same name but retain distinct relative file paths. The first plain record in path order wins canonical-name selection within its scope; if no plain record exists in that scope, the first nested record in path order wins.

Fixtures with `review` at `<root>/review/` and at `<root>/.claude/review/` publish two records, one with no agent and one with agent `claude`, neither marked duplicate. With `discovery_depth` of `2` or more, a skill at `<root>/.claude/a/b/SKILL.md` is nested within scope `claude`; with the default depth of `1` it is not discovered.
