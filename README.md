# skill-finder

Find the skills an AI agent needs for its current task without loading the whole skills library into its context.

`skill-finder` is a local command-line utility written in Rust. It indexes skill descriptions, searches them by task or name, and returns the paths to the relevant `SKILL.md` files. The consuming agent reads the selected instructions when needed.

## TL;DR

- **Problem:** a growing skills library creates a choice between loading too much guidance into the agent's context and manually maintaining a different skill selection for every project.
- **Approach:** keep a shared library, search a compact index for the current task, inspect a small shortlist, and load only the instructions that fit. Keep mandatory project rules in the project's own router.
- **Implemented:** incremental indexing, full rebuilds, semantic search, literal-name priority, filtered skill listing, and index statistics through one executable. Local search works offline after the initial model download and index build.
- **Asymmetric encoding:** the request asks for a capability; the skill description explains a capability. The same embedding model processes these two roles differently: a retrieval instruction is added to the query, while the description is encoded without that instruction. This helps bridge wording such as “check this Rust change for thread safety” and a skill describing “concurrency and code review.” It is retrieval preparation, not encryption or two separate reasoning models.
- **Why this choice:** finding a useful procedure is a request-to-description retrieval problem, rather than finding two sentences that say the same thing. Descriptions can be encoded once; each task needs only a query encoding and comparison against the index. The small local encoder offers a practical quality/resource tradeoff.
- **Limit:** relevance is neither trust nor permission. Retrieval can miss a skill, return a distractor, or surface malicious instructions. It reduces unnecessary context exposure; it does not make loaded content safe or guarantee better agent decisions.

## The problem: context poisoning and manual skill management

A skill is reusable guidance: a workflow, a procedure, or instructions for using tools. As a library grows, making all of that guidance visible at once can work against the current task. Unrelated procedures compete with project rules, overlapping skills offer conflicting approaches, and repeated instructions consume context that could hold the actual requirements or evidence.

Here, **context poisoning** includes accidental contamination by irrelevant, stale, or conflicting guidance. Deliberately malicious instructions are a separate, more serious case. A larger context window does not remove the need to choose useful context. Anthropic's [context engineering discussion](https://www.anthropic.com/research/effective-context-engineering-for-ai-agents) describes the same pressure to retrieve relevant information when needed and keep the working context focused.

Manually selecting skills per project limits this exposure, but creates ongoing work:

- Copy, link, register, or remove skills when starting or changing a project.
- Remember which capabilities exist and which names expose them.
- Keep selections current as skills are added, renamed, or improved.
- Avoid divergent copies and selections that outlive the task that justified them.
- Anticipate every skill a project may need, even when its next task changes subject.

A project can move from implementation to debugging, documentation, or release work in one session. A fixed selection either omits useful capabilities or accumulates skills “just in case.”

## Proposed solution: retrieve guidance when it is needed

Keep reusable skills in a shared library. Give the agent a small discovery workflow and let it search for the current task before reading a suitable skill's full instructions.

```mermaid
flowchart LR
    A[Current task] --> B[Search skill descriptions]
    B --> C[Inspect a small shortlist]
    C --> D[Read selected SKILL.md]
    D --> E[Apply within project rules and permissions]
```

This moves optional skill selection from project setup to the point of use. Project instructions still define mandatory workflows, constraints, and permissions. A known, explicitly requested skill can be loaded directly; search fills the discovery gap when the right workflow is unclear.

The executable supplies candidates. The agent remains responsible for judging fit, reading the selected file, resolving applicable instructions, and carrying out the task. The supplied [bootstrap skill](skills/skill-finder/SKILL.md) explains that workflow.

Installing the finder does not remove skill catalogs that a host already injects into its prompts. To reduce that initial context, the host's registration or routing setup must also use selective discovery. A project-specific allowlist remains useful where policy requires a restricted skill set.

## What is implemented

One executable provides six commands:

| Command | Behavior |
| --- | --- |
| `build` | Create or incrementally refresh an index; reuse unchanged compatible records, process changed skills, and remove deleted or excluded records. |
| `rebuild` | Recompute the complete index. A failed rebuild preserves the previous usable index. |
| `search` | Return relevant indexed names, descriptions, file paths, and similarity scores as JSON. |
| `list` | Print indexed skill names, optionally filtered by scope, wildcard, or regular expression. |
| `stats` | Show index description, skill count, build time, warnings, and diagnostic location. |
| `migrate` | Move an agent's own skills (for example from `~/.claude/skills`) into the skills root and install the bootstrap skill in their place. Identical copies in several agents are stored once; copies that differ are kept per agent in `.claude`, `.codex` and similar folders of the root. Shown as a checklist, or selected with `--regex`; `--dry-run` previews every file movement and index action as staged text, and `--dry-run-json-report` gives the same plan as JSON for tools. Defined in the [migrate contract](skill-finder-specification/migrate-contract.md). |

Indexing discovers and validates `SKILL.md` files. Only the normalized frontmatter **description** is used for semantic encoding; the name is stored separately for literal matching, and the full instruction body is read later by the agent. A complete skill name in a query gets priority over semantic matches. Other candidates are ranked by cosine similarity, with stable name/path ordering for ties.

Search reads an existing index without rebuilding it or changing its contents. It defaults to root-level skills; `--all` includes nested skills. Listing defaults to all indexed names; `--verbose` adds description, root/nested type, and file columns. Both operations use stored records, so source changes become searchable only after indexing.

The default local workflow uses a fixed BGE-small English embedding model. The agent's reasoning model can be different: it receives ordinary text and paths, not vectors it must interpret.

The current implementation searches **one selected index per invocation**. Multiple catalogues and automatic catalogue selection are described in a [separate proposal](skill-finder-specification/catalogue-search-proposal.md); they are not implemented capabilities. Automatic installation of returned skills, trust verification, and permission enforcement are outside the finder.

## Why asymmetric encoding?

A request and a skill description have different jobs. A request expresses what needs to happen; a description explains when a procedure is useful. They can be relevant to each other without sharing a name or wording.

For example:

| Role | Example text |
| --- | --- |
| Request | “Review this Rust change for concurrency bugs.” |
| Skill description | “Review code for thread safety, synchronization errors, and unsafe shared state.” |

A name lookup can miss this relationship. Semantic retrieval compares representations of meaning, while asymmetric preparation tells the encoder which text is the search request and which text is the candidate passage.

For the implemented local model, the preparation is:

```text
Query input:
Represent this sentence for searching relevant passages: <task text>

Document input:
<normalized skill description>
```

Both inputs go through the **same model** into a compatible vector space. The asymmetry is in their roles and input preparation. The query instruction follows the model authors' [guidance for query-to-passage retrieval](https://huggingface.co/BAAI/bge-small-en-v1.5). Skill descriptions are encoded during indexing; a new task is encoded at search time and compared with those saved vectors.

This approach was chosen to support task-oriented discovery without requiring users to remember skill names or reproduce a description's exact vocabulary. Keeping semantic input to descriptions also avoids embedding entire procedural documents full of examples and incidental text. The tradeoff is that a capability absent from the description may be invisible to search.

The [project benchmark](skill-finder-specification/encoder-benchmark-information.md) provides a limited basis for the small model choice. BGE-small placed a labelled useful skill first for 22 of 24 development requests, compared with 21 for the MiniLM baseline. Larger models sometimes ranked better but took more processing time in that experiment. These results came from 153 frozen skill records and assistant-authored relevance labels; they are not an independent evaluation, an end-to-end CLI latency claim, or evidence that the query instruction itself caused the improvement. No controlled comparison here establishes that asymmetric encoding prevents context poisoning.

## Quick start

See [INSTALL.md](INSTALL.md) for prerequisites, runtime libraries, placement scripts, and manual installation. Build the executable for the operating system and CPU where it will run.

Windows PowerShell:

```powershell
./src/skill-finder/build.ps1 build --release --locked

$finder = '.\src\skill-finder\target\release\skill-finder.exe'
$env:SKILL_ROOT = (Resolve-Path -LiteralPath './skills').Path
& $finder build --discovery-depth 0 --summary
& $finder search 'review Rust code for concurrency bugs' --top-n 3
& $finder list '[AB]*' --root-only
& $finder stats
```

Linux or macOS:

```sh
sh src/skill-finder/build.sh build --release --locked

finder='./src/skill-finder/target/release/skill-finder'
export SKILL_ROOT="$(pwd)/skills"
"$finder" build --discovery-depth 0 --summary
"$finder" search 'review Rust code for concurrency bugs' --top-n 3
"$finder" list '[AB]*' --root-only
"$finder" stats
```

Run these examples from the repository root. If you move the indexed skills, set `SKILL_ROOT` to the new location and run `rebuild` to refresh the absolute paths stored in the index.

The first local build downloads the model files. Keep the installation's `models` folder beside the executable. The Windows GNU build needs the runtime DLLs described in the installation guide. Native Linux/macOS builds have not yet been verified in this project's Windows validation environment; the installation guide records the current platform limitations.

Register the [bootstrap skill](skills/skill-finder/SKILL.md) with the consuming agent and ensure it can run the executable and read the returned file paths. Review the shortlist before loading instructions; loading every result would recreate the context problem.

## Everyday use

```sh
# Find a skill by task, including nested skills.
skill-finder search 'write branching interactive fiction' --all

# Inspect all indexed names and their locations.
skill-finder list --all --verbose

# Exclude names starting with the prefix al; matching ignores case.
skill-finder list --root-only --regex '^(?!al).*'

# Recompute the index after a change that requires a full refresh.
skill-finder rebuild --summary

# Inspect command help, formatted for a 70-column terminal.
skill-finder search --help
```

Quote multiword queries and patterns. A positional wildcard matches whole skill names; `--regex` supports lookahead, lookbehind, and backreferences. Without `--verbose`, list output contains names only. Wildcards and regular expressions filter names, not descriptions or file contents.

Search accepts JSON input for agents:

```sh
printf '%s\n' '{"query":"review Rust code","top_n":3}' | skill-finder search
```

Successful responses contain `results`, whose entries include `name`, `description`, `file`, and `score`. Handled request failures contain `error`; callers should check that field even when the process exits successfully. Read the returned `file` to obtain the actual skill instructions.

`--top-n` accepts 1–100 results per query; the default is 5 unless configured otherwise. `--debug` adds query and match diagnostics. Each quoted positional query is searched separately; a JSON array can supply per-query settings. Batch results are merged by file, so the combined result count can exceed one query's limit.

Without a command or options, query text selects search. With options, use an explicit command. Commands and long options accept unique prefixes: `b`, `r`, `se`, `l`, `st`, and `m` select the six commands; `s` is ambiguous. Use full names in scripts.

For an exact name lookup, send the full registered name. Case and canonically equivalent Unicode spellings match. A literal match can rank ahead of a higher semantic score.

```sh
printf '%s\n' '{"query":"rust-testing","top_n":1}' | skill-finder search --all
skill-finder list --regex '^[AB]'
skill-finder list --root-only --regex '^(rust|python)-'
```

Search defaults to root skills while list defaults to both root and nested skills. Pass `--all` on the command line when sending JSON. Verbose list output includes the skill name, description, type, absolute file path, and agent. Listing is exhaustive for the selected scope and filters, including duplicate names at distinct files. An empty list is successful. A regex that exceeds the evaluation limit fails before printing rows.

For PowerShell, replace the executable path with the installed location or use `skill-finder` on PATH:

```powershell
$finder = Join-Path $HOME 'tools/skill-finder/skills/skill-finder/scripts/skill-finder.exe'
& $finder search 'review Rust for thread safety' --top-n 3
'{"query":"rust-testing","top_n":1}' | & $finder search --all
'[{"query":"rust-testing","top_n":1},{"query":"review Rust code","top_n":3}]' | & $finder search
'{"query":"code review","top_n":3}' | & $finder search --index-path './team.sqlite'
```

For JSON requests, put `top_n` and `debug` in the request. A batch supplies one merged `results` list. A failed batch entry fails the whole batch and identifies its one-based position.

## Configuration and project scope

By default, the executable reads adjacent `skill-finder.toml` and optional `skill-finder.local.toml`; local values override matching main-file settings. `--config PATH` selects an explicit file without loading a local overlay beside that path. Keep credentials in environment variables.

A project can point at a shared library and its own index:

```toml
[skills]
root = '/path/to/shared-skills'
discovery_depth = 0

[index]
path = './project-skills.sqlite'
```

Use configured exclusions or build-time `--exclude-path GLOB` to narrow an index's source selection. An index is a retrieval collection, not an authorization boundary.

- `--index-path PATH` selects the exact index for any command. Reads fail if that explicit selection is missing or invalid.
- `--skills-root PATH` changes source discovery for `build` and `rebuild` only; it does not move the selected index.
- `SKILL_ROOT` selects a library and its default `<skills root>/skill-finder.index.sqlite`. More precise configuration and CLI selections follow the [configuration contract](skill-finder-specification/config-contract.md).
- Relative command-line paths use the current working directory; relative `index.path` settings use the configuration file's directory.
- `--description TEXT` sets the index's scope note. Omission preserves an existing note; `--description=` clears it.

A read-only library can use a separate writable index. Search returns the absolute skill paths recorded at indexing time; moving a library requires refreshing those records.

## Maintain an index

```sh
skill-finder build --summary
skill-finder rebuild --summary --description 'Approved engineering skills'
skill-finder build --skills-root './team-skills' --index-path './team.sqlite' --discovery-depth 0 --exclude-path 'drafts/**'
skill-finder stats --index-path './team.sqlite'
skill-finder list --all --verbose --index-path './team.sqlite'
```

`build` incrementally updates an index. `rebuild` processes every discovered skill and preserves a usable prior database if publication fails. The default discovery depth is 1. Use 0 for unlimited depth and repeat `--exclude-path` for multiple globs. A new index defaults to `Global repository of all skills installed at <actual indexed source root>`. Changing only its description does not re-embed skills.

`stats` shows the description, count, build time, warnings, and diagnostic location. Search with `--debug` also shows the index description. Search and list read the selected index without rewriting it. Search uses one index per invocation and does not acquire a missing model. Keep the model cache beside the executable. An implicit read can fall back to the previous `skill-index.sqlite` name when the new default is absent.

If an index is missing or stale, use `stats` and the diagnostic log under `<index-file>.state/` to identify the issue. Correct any rejected configuration setting before retrying. For a full list of flags and examples, run `skill-finder --help` or `skill-finder <command> --help`.

## Migrate agent skills

Preview migration before applying it. Migration moves original agent folders into the shared library and installs the bootstrap in their place.

```sh
skill-finder migrate --agent claude,codex --skills-root './skills' --dry-run
skill-finder migrate --agent codex --skills-root './skills' --dry-run-json-report
```

Omitting `--regex` gives an interactive checklist. The regex instead selects matching names, and `--exclude` inverts that selection. `--no-confirm` skips the final prompt. `--persist-plan [PATH]` saves the report and can be combined with a dry run. See the [migration contract](skill-finder-specification/migrate-contract.md) for report formats and examples.

A skill shared identically across agents, or found in only one agent, becomes global. Different copies stay scoped to their respective agents. Use `--agent NAME` with `search`, `list`, or `stats` to include that agent's scope. In search and list, an agent's skill takes precedence over a global skill of the same name. Scoped search results carry an `agent` field.

## Potential weaknesses

| Weakness | Consequence and practical response |
| --- | --- |
| Retrieval is not a trust check | A relevant skill can contain malicious or inappropriate instructions. Review sources, preserve the host's instruction hierarchy, and enforce tool permissions outside the finder. Descriptions can also be manipulated to attract retrieval. |
| Description quality limits recall | Missing, vague, outdated, or truncated descriptions can hide useful capabilities. Write clear descriptions and check known tasks against the index; use `list` or literal names when appropriate. Full skill bodies are not searched semantically. |
| Similarity is not suitability | Related wording can surface the wrong domain, and the finder can return nearest candidates even when none is useful. Scores are not confidence probabilities or approval signals. Inspect descriptions and instructions and accept that no candidate may fit. |
| English and domain bias | The default encoder is English-focused. Other languages, specialist terminology, and ambiguous requests can rank poorly. Supply task context and evaluate representative requests from the actual library. |
| Small evaluation set | Development results can overstate general quality. Maintain independently reviewed examples, including distractors and tasks for which no skill should be chosen. The benchmark does not measure agent outcomes or poisoning resistance. |
| Fixed result and scope choices | A low result limit can omit the useful skill; a large one can reintroduce context clutter. Root-only search hides nested skills unless `--all` is used. Load selected instructions rather than every match. |
| Stale or inaccessible records | Added skills need indexing; moved files can leave unusable paths. Refresh the index after library changes and ensure the host can read the returned paths. |
| Host integration is still required | The finder cannot unload catalogs or instructions already injected by an agent host, nor force the agent to use discovery. Configure the host's routing deliberately. |
| Local runtime and packaging costs | Model download, storage, startup, and native runtime libraries add installation work. Each target platform needs a working native distribution; an offline search depends on already available model files. |

Asymmetric encoding addresses the relevance gap between a task and a capability description. Selective loading addresses unnecessary context exposure. Trust, project policy, and permission checks remain responsibilities of the surrounding agent workflow.

## Further reading

- [Installation and platform support](INSTALL.md)
- [Agent bootstrap instructions](skills/skill-finder/SKILL.md)
- [Configuration contract](skill-finder-specification/config-contract.md)
- [Search behavior](skill-finder-specification/skill-finder-search.md)
- [Encoder benchmark and its limitations](skill-finder-specification/encoder-benchmark-information.md)
- [Benchmark tooling](benchmarks/README.md)
- [Advanced provider integrations](skill-finder-specification/embedding-provider-contract.md)

## License, warranty disclaimer, and liability waiver

Skill Finder is available under the [MIT License](LICENSE). Keep the copyright and permission notices with copies or substantial portions. The software is provided as is, without warranties of any kind. The license also excludes author and copyright-holder liability for claims arising from the software or its use.
