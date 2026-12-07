# skill-finder

`skill-finder` is a local search tool that sits between your AI agent and its skills. It lets the agent search one shared library for the task at hand, so you can keep useful skills available without managing a separate collection for every project.

## Why use skill-finder?

A **skill** is a set of reusable instructions stored in a folder with a `SKILL.md` file. Agents such as Codex and Claude Code start with a list of installed skill names and descriptions. That list uses only a small share of the agent's context window, the space it has for your request, instructions, and other information.

- **Codex** gives the initial list up to **2% of the context window** by default and falls back to **8,000 characters** when the window size is unknown. As the list grows, Codex shortens descriptions and can leave some installed skills out of the list entirely. An omitted skill stays installed and may be missed when the agent looks for a skill for your task. [Codex skills documentation](https://learn.chatgpt.com/docs/build-skills)
- **Claude Code** scales its list budget to **1% of the context window**. It keeps the names and can drop descriptions, which makes it harder to recognise when a skill applies. [Claude Code skills documentation](https://code.claude.com/docs/en/skills#skill-descriptions-are-cut-short)

There are thousands of publicly available skills for testing, reviewing code, writing documentation, and many other jobs. It's easy to collect them “just in case,” especially when your projects need very different skills. The [Agent Skills Directory](https://www.skills.sh/) is a good example of a skill collection available for many different occasions and tasks.

However, a single task or a project usually requires only a few skills at a time. A release task might only need a release-notes skill and a checklist, even if you've collected hundreds of skills across your projects. Install the whole collection directly in the agent and the descriptions most useful to that release can get shortened or dropped. Keep the list small by hand and you have to decide which skills to install, link, or enable in each project or folder, then revisit those choices as the work changes.

**skill-finder** handles this exact problem for you (and for the LLM). It indexes skills in the shared library and lets the LLM find and read only the most relevant ones for the task at hand.

## How it works

**skill-finder gives the agent one entry in its built-in skill list for your whole library.** That entry is the `skill-finder` **bootstrap skill**, which tells the agent how to search the library when a task calls for a skill. The finder can rank hundreds or even thousands of locally stored skills by how well their descriptions match the task. The agent sees a short list of likely matches and opens the `SKILL.md` for the skill it chooses.

```mermaid
flowchart LR
    A[AI agent] -->|Describes the task| B[skill-finder]
    B -->|Searches skill descriptions| I[Search index]
    B -->|Returns a shortlist of skill descriptions and their file paths| A
    A -->|Reads the chosen SKILL.md| L[Shared skills library]
```

For example, ask your agent to review code for thread safety. It can search for that task, find a skill called `concurrency-review`, and open its instructions without you having to know the skill's name. The agent decides which result fits and follows your project rules and permissions.

## Where to keep the shared skills folder

Choose a folder outside individual projects and outside each agent's own skills folder. For example, use `C:\Users\<you>\shared-skills` on Windows or `~/shared-skills` on Linux and macOS. You can also point the finder at an existing library. This folder is the **skills root**. Claude, Codex, and other agents can use the same library as long as each can run the finder and read the files it returns.

```text
shared-skills/
├── concurrency-review/
│   └── SKILL.md
├── writing-release-notes/
│   └── SKILL.md
└── .codex/
    └── concurrency-review/
        └── SKILL.md
```

Skills directly under the root are shared by default. A folder such as `.codex` holds a version for one agent. Searching with `--agent codex` uses that agent's version when it shares a name with a global skill.

### Set your preferred library location

The installer records your choice when you pass `-SkillsRoot` on Windows or `--skills-root` on Linux and macOS. To set it yourself, edit the `skill-finder.toml` file beside the executable. In the `[skills]` section, set `root` to the full path of the folder you chose.

```toml
[skills]
root = 'C:/Users/<you>/shared-skills'
```

You can also set the `SKILL_ROOT` environment variable. For the current PowerShell session, use:

```powershell
$env:SKILL_ROOT = Join-Path $HOME 'shared-skills'
```

On Linux or macOS, use:

```sh
export SKILL_ROOT="$HOME/shared-skills"
```

If you use the environment variable, make it available to the agent that runs `skill-finder`. `SKILL_ROOT` takes precedence over the configuration beside the executable. The default index is `skill-finder.index.sqlite` in the shared folder. See the [configuration reference](#configuration-and-project-scope) for custom index paths.

You can keep the skill files in a synced folder such as OneDrive or Google Drive. If you use the library on multiple computers, give each installation its own local index with the installer's `-IndexPath` or `--index-path` option. The index stores absolute file paths. See the [installation guide](INSTALL.md).

## Quick start

1. Create or choose your shared skills folder and install `skill-finder` for your platform. See the [installation guide](INSTALL.md).
2. Set up discovery based on where your skills are today.
   - **Already in the shared folder.** Run `skill-finder build --summary` and register the installed [bootstrap skill](skills/skill-finder/SKILL.md) with your agent. The first build downloads the local search model. Once the model and index are in place, local search works offline.
   - **In an agent's own skills folder.** Follow [Move skills out of the default CLI folders](#move-skills-out-of-the-default-cli-folders) to move them into the shared library and set up discovery.
3. Try a search in your terminal, then ask your agent to find a skill for the same task. The examples use `skill-finder` on your PATH. You can also use the executable path printed by the installer.

```sh
skill-finder search 'review code for thread safety' --top-n 8
```

Search returns skill names, descriptions, and paths to the files your agent can open.

## Move skills out of the default CLI folders

**`skill-finder migrate` moves selected skill folders out of the agent CLI's own skills directory and into a separate shared folder you choose.** For example, if you choose `~/shared-skills`, individual skills might move like this:

| Agent       | Before migration                      | After migration                       |
| ----------- | ------------------------------------- | ------------------------------------- |
| Codex       | `~/.codex/skills/concurrency-review/` | `~/shared-skills/concurrency-review/` |
| Claude Code | `~/.claude/skills/release-notes/`     | `~/shared-skills/release-notes/`      |
| Gemini CLI  | `~/.gemini/skills/test-planning/`     | `~/shared-skills/test-planning/`      |

Each selected skill moves as a folder, including its `SKILL.md` and supporting files. Taking it out of the CLI's skills directory removes that copy from the CLI's own skill list. Migration installs the bootstrap skill in the affected CLI directory and updates the shared index, so the agent can search for the moved skill when a task needs it.

Migration is useful when you want to reduce the catalog your agent starts with or maintain one copy of a skill used by several agents. If your skills already live in a shared library and you just want to search them, build the index and register the bootstrap directly. Linked and plugin-managed skills stay registered through the agent's own setup.

Once you've [set the destination folder](#set-your-preferred-library-location), preview the move. The report shows the source and destination before any files move.

```sh
skill-finder migrate --agent "claude,codex" --dry-run
```

If the plan looks right, run the same command without `--dry-run`. Choose the skills to move in the checklist, then confirm. Identical copies are stored once in the shared root. When you move different versions of the same skill, each version goes in its agent's folder in the shared library, such as `.claude` or `.codex`.

To check the result, run `skill-finder list --agent codex --verbose`. For a different agent, replace `codex` with its name. Then ask your agent to find one of the moved skills. If the agent's copy of `skill-finder` reports a missing local model, run `build --summary` with that copy to download it. See the [migration command reference](skill-finder-specification/migrate-contract.md) for name filters, JSON previews, and saved plans.

## What is implemented

One executable provides six commands:

| Command   | Behavior                                                                                                                                      |
| --------- | --------------------------------------------------------------------------------------------------------------------------------------------- |
| `build`   | Create or incrementally refresh an index; reuse unchanged compatible records, process changed skills, and remove deleted or excluded records. |
| `rebuild` | Refresh the skills already in the index from their source files. A failed rebuild preserves the previous usable index. |
| `search`  | Return relevant indexed names, descriptions, file paths, and similarity scores as JSON.                                                       |
| `list`    | Print indexed skill names, optionally filtered by scope, wildcard, or regular expression.                                                     |
| `stats`   | Show the index description, skill count, build time, model, warnings, and diagnostic location.                                               |
| `migrate` | Move selected agent skills into the shared library, install the bootstrap, and update the index. Preview the move with `--dry-run`.           |

Indexing discovers and validates `SKILL.md` files. Semantic matching uses the normalized frontmatter **description**; the name is stored separately for literal matching, and the full instruction body is read later by the agent. A complete skill name in a query gets priority over semantic matches. Other candidates are ranked by cosine similarity, with stable name/path ordering for ties.

Search reads the existing index and leaves it unchanged. It defaults to root-level skills; `--all` includes nested skills. Listing defaults to all indexed names; `--verbose` adds description, root/nested type, and file columns. Both operations use stored records, so source changes become searchable only after indexing.

Skill Finder uses the built-in Jina v5 Text Nano (retrieval) multilingual encoder. The agent receives ordinary text and file paths, so it can use a different reasoning model.

The current implementation searches **one selected index per invocation**. Multiple catalogues and automatic catalogue selection are described in a [separate proposal](skill-finder-specification/catalogue-search-proposal.md); they are proposals. Automatic installation of returned skills, trust verification, and permission enforcement are outside the finder.

## Everyday use

```sh
# Find a skill by task, including nested skills.
skill-finder search 'write branching interactive fiction' --all

# Inspect all indexed names and their locations.
skill-finder list --all --verbose

# Exclude names starting with the prefix al; matching ignores case.
skill-finder list --root-only --regex '^(?!al).*'

# Re-embed the skills already stored in the index with the current encoder.
skill-finder rebuild --summary

# Inspect command help, formatted for a 70-column terminal.
skill-finder search --help
```

Quote multiword queries and patterns. A positional wildcard matches whole skill names; `--regex` supports lookahead, lookbehind, and backreferences. List output contains names by default. Wildcards and regular expressions filter skill names.

Search accepts JSON input for agents:

```sh
printf '%s\n' '{"query":"review Rust code","top_n":3}' | skill-finder search
```

Successful responses contain `results`. Each entry starts with `skill_name` and includes `skill_description_and_activation`, `skill_file_location`, and `skill_relevance_score`. Use the description to decide when the skill fits, then read the file at `skill_file_location` for its instructions. Handled request failures contain `error`, so callers should check that field even when the process exits successfully.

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
$finder = Join-Path $HOME 'tools/skill-finder/skills/skill-finder/bin/skill-finder.exe'
& $finder search 'review Rust for thread safety' --top-n 3
'{"query":"rust-testing","top_n":1}' | & $finder search --all
'[{"query":"rust-testing","top_n":1},{"query":"review Rust code","top_n":3}]' | & $finder search
'{"query":"code review","top_n":3}' | & $finder search --index-path './team.sqlite'
```

For JSON requests, put `top_n` and `debug` in the request. A batch supplies one merged `results` list. A failed batch entry fails the whole batch and identifies its one-based position.

## Configuration and project scope

By default, the executable reads adjacent `skill-finder.toml` and optional `skill-finder.local.toml`; local values override matching main-file settings. `--config PATH` selects an explicit file loads only that file. Keep credentials in environment variables.

A project can point at a shared library and its own index:

```toml
[skills]
root = '/path/to/shared-skills'
discovery_depth = 0

[index]
path = './project-skills.sqlite'
```

An index stores skill names, paths to their `SKILL.md` files, and embeddings made from their descriptions. The built-in encoder is `jinaai/jina-embeddings-v5-text-nano-retrieval` (768 dimensions).

Use configured exclusions or the build-time `--exclude-path GLOB` option to narrow an index's source selection.

- `--index-path PATH` selects the exact index for any command. Reads fail if that explicit selection is missing or invalid.
- `--skills-root PATH` changes source discovery for `build` and selects the destination root for `migrate`; it does not move the selected index for `build`.
- `SKILL_ROOT` selects a library and its default `<skills root>/skill-finder.index.sqlite`. More precise configuration and CLI selections follow the [configuration contract](skill-finder-specification/config-contract.md).
- Relative command-line paths use the current working directory; relative `index.path` settings use the configuration file's directory.
- `--description TEXT` sets the index's scope note. Omission preserves an existing note; `--description=` clears it.

A read-only library can use a separate writable index. Search returns the absolute skill paths recorded at indexing time; moving a library requires refreshing those records.

## Language

Two languages matter, and they are independent.

- **Utility language** is the language of messages, errors, warnings, prompts and help. English is the built-in language. The program chooses the language from `language` in the `[output]` section of the configuration, then from the language of the operating system, then English. An unavailable configured language gives one warning and English text. Only the configuration file and the operating system select it.
- **Description language** is the language of skill descriptions and search queries. The built-in model, `jinaai/jina-embeddings-v5-text-nano-retrieval`, is multilingual. It embeds descriptions and queries in their original languages (English, Polish, German, Spanish, Japanese, Simplified Chinese and Hindi), and a query in one language can find a description in another.

To add a utility language, copy `src/skill-finder/locales/skill-finder.en.ftl` to `skill-finder.<code>.ftl`, translate the values and keep the identifiers and `$variables`. Put the file in a `locales` folder beside the executable (no rebuild) and set `language = "<code>"` under `[output]`. The repository keeps a Polish example in `src/skill-finder/translations`. Run `cargo test --test i18n_parity` in `src/skill-finder` to check a translation against English. The [localization contract](skill-finder-specification/localization-contract.md) has the details.

These stay in English: command and option names, configuration keys, JSON fields and values, log markers, and skill names and descriptions.

## Maintain an index

```sh
skill-finder build --summary --description 'Approved engineering skills'
skill-finder rebuild --summary
skill-finder build --skills-root './team-skills' --index-path './team.sqlite' --discovery-depth 0 --exclude-path 'drafts/**'
skill-finder stats --index-path './team.sqlite'
skill-finder list --all --verbose --index-path './team.sqlite'
```

Use `build` to create the index and refresh it after skills move or change. The default discovery depth is 1. Use 0 for unlimited depth and repeat `--exclude-path` for multiple globs. A new index defaults to `Global repository of all skills installed at <actual indexed source root>`. A description-only `build` reuses the saved vectors.

`rebuild` reads the source files of skills already in the index and warns when it removes missing or invalid skills. It reuses saved vectors for effectively unchanged descriptions when the encoder identity matches. Use `build` to discover new skills.

`stats` shows the description, count, build time, model, warnings, and diagnostic location. Search with `--debug` also shows the index description. Search and list read the selected index and leave it unchanged. Search uses one index per invocation and reads its model from the `models/` folder beside the executable, or from the folder that `model.location` names.

Use `build` when the index is missing, corrupt, or has an unsupported schema. If search reports a different encoder, run `rebuild` on the selected index. Use `stats` and the diagnostic log under `<index-file>.state/` to investigate build failures. For flags and examples, run `skill-finder --help` or `skill-finder <command> --help`.

## Try it from a source checkout

See [INSTALL.md](INSTALL.md) for prerequisites, runtime libraries, placement scripts, and manual installation. Build the executable for the operating system and CPU where it will run.

Windows PowerShell, using the bundled executable:

```powershell
$finder = './skills/skill-finder/bin/skill-finder.exe'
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

Run these examples from the repository root. If you move or change indexed skills, set `SKILL_ROOT` as needed and run `build` to discover the current files and refresh the stored paths and records.

The model files are too large for a GitHub repository (GitHub rejects files over 100 MB), so the repository does not contain them. Download the model package and extract it to `models/` beside the executable, or let the first `build` download the model. A complete `models/` folder makes every later build and search work offline. The `[model]` section `location` setting in `skill-finder.toml` selects another folder. The Windows x64 executable contains its native runtime. Native Linux/macOS builds have not yet been verified in this project's Windows validation environment; the installation guide records the current platform limitations.

Register the [bootstrap skill](skills/skill-finder/SKILL.md) with the consuming agent and ensure it can run the executable and read the returned file paths. Review the shortlist before loading instructions; loading every result would recreate the context problem.

## How semantic matching works

A request and a skill description have different jobs. A request expresses what needs to happen; a description explains when a procedure is useful. They can be relevant to each other even when their names and wording differ.

For example:

| Role              | Example text                                                                      |
| ----------------- | --------------------------------------------------------------------------------- |
| Request           | “Review this Rust change for concurrency bugs.”                                   |
| Skill description | “Review code for thread safety, synchronization errors, and unsafe shared state.” |

A name lookup can miss this relationship. The encoder reads the same normalized text for both inputs, with the prefix `Query: ` in front of a request and `Document: ` in front of a description. Search compares the request vector with the stored description vectors using cosine similarity.

This approach was chosen to support task-oriented discovery so users can describe the task in their own words, with no need to recall skill names or a description's exact vocabulary. Semantic input stays the short description of when to use a skill. The tradeoff is that a capability absent from the description may be invisible to search.

On the project's 77 development cases, Hit@1 was 63 of 71 labelled English queries for Jina and 62 of 71 for Granite English R2, and Jina found the right skill across English, Chinese and Hindi in 22 to 24 of 24 cases per language pair. The test used 204 skill records and provisional, assistant-authored relevance labels. [Benchmark and limitations](skill-finder-specification/encoder-benchmark-information.md#multilingual-encoder-evaluation-and-english-only-rerun)

### Optional handling of long descriptions

The built-in model reads up to 8,192 tokens of a description (a token is a word or a piece of a word, so this is several thousand words). The only length limit is the model limit. Many skill tools and the common skill format keep a description short, around a thousand characters, and a tool that loads skills directly may cut or reject more. A longer description is harmless to such a tool, and skill-finder embeds all of it, up to the model limit.

This is a side effect of how the model works. If you need more room to say when a skill applies, such as extra task wording, synonyms or typical requests, skill-finder can use it. Write the description so that it stays valid for the standard skill format, and keep the skill working with other tools when the description is short. Text beyond the model limit is ignored by search.

## Potential weaknesses

| Weakness                           | Consequence and practical response                                                                                                                                                                                                                            |
| ---------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Retrieval is not a trust check     | A relevant skill can contain malicious or inappropriate instructions. Review sources, preserve the host's instruction hierarchy, and enforce tool permissions outside the finder. Descriptions can also be manipulated to attract retrieval.                  |
| Description quality limits recall  | Missing, vague, outdated, or truncated descriptions can hide useful capabilities. Write clear descriptions and check known tasks against the index; use `list` or literal names when appropriate. Full skill bodies are not searched semantically.            |
| Similarity can mislead             | Related wording can surface the wrong domain, and the finder can return nearest candidates even when none is useful. A score measures how close the meaning of the request is to the meaning of a skill description, without requiring shared keywords. How close two texts are depends on what the model understands. Inspect descriptions and instructions and accept that no candidate may fit. |
| English and domain bias            | The encoder is English-focused. Other languages, specialist terminology, and ambiguous requests can rank poorly. Supply task context and evaluate representative requests from the actual library.                                                            |
| Small evaluation set               | Development results can overstate general quality. Maintain independently reviewed examples, including distractors and tasks for which no skill should be chosen. The benchmark measures retrieval ranking.                      |
| Fixed result and scope choices     | A low result limit can omit the useful skill; a large one can reintroduce context clutter. Root-only search hides nested skills unless `--all` is used. Load only the selected instructions.                                                   |
| Stale or inaccessible records      | Added skills need indexing; moved files can leave unusable paths. Refresh the index after library changes and ensure the host can read the returned paths.                                                                                                    |
| Host integration is still required | The finder cannot unload catalogs or instructions already injected by an agent host, nor force the agent to use discovery. Configure the host's routing deliberately.                                                                                         |
| Local runtime and packaging costs  | Model download, storage, startup, and native runtime libraries add installation work. Each target platform needs a working native distribution; an offline search depends on already available model files.                                                   |

Selective loading limits context exposure. Trust, project policy, and permission checks remain responsibilities of the surrounding agent workflow.

## Further reading

- [Installation and platform support](INSTALL.md)
- [Agent bootstrap instructions](skills/skill-finder/SKILL.md)
- [Configuration contract](skill-finder-specification/config-contract.md)
- [Localization contract](skill-finder-specification/localization-contract.md)
- [Search behavior](skill-finder-specification/skill-finder-search.md)
- [Encoder benchmark and its limitations](skill-finder-specification/encoder-benchmark-information.md)
- [Benchmark tooling](benchmarks/README.md)

## License, warranty disclaimer, and liability waiver

Skill Finder is available under the [MIT License](LICENSE). Keep the copyright and permission notices with copies or substantial portions. The software is provided as is, without warranties of any kind. The license also excludes author and copyright-holder liability for claims arising from the software or its use.
