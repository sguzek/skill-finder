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

The installer records your choice when you pass `-SkillsRoot` on Windows or `--skills-root` on Linux and macOS. To set it yourself, edit the `skill-finder.toml` file beside `SKILL.md`. In the `[skills]` section, set `root` to the full path of the folder you chose.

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

If you use the environment variable, make it available to the agent that runs `skill-finder`. `SKILL_ROOT` takes precedence over the configuration beside `SKILL.md`. The default index is `skill-finder.index.sqlite` in the shared folder. See the [configuration reference](#configuration-and-project-scope) for custom index paths.

You can keep the skill files in a synced folder such as OneDrive or Google Drive. If you use the library on multiple computers, give each installation its own local index with the installer's `-IndexPath` or `--index-path` option. The index stores absolute file paths. See the [installation guide](https://github.com/sguzek/skill-finder/blob/main/INSTALL.md).

## Quick start

The Windows installer asks whether to install the EXE, Python or both. Linux and macOS default to Python. All examples using `skill-finder` also work with `python /path/to/skill-finder/scripts/skill-finder.py`. Use Python 3.12 or later with compatible wheels, native library loading and SQLite extension support. From the installed package, run `python -m pip install -r scripts/requirements.txt` in your chosen environment. Python works without the native CLI.

On upgrade the installer can move native TOML files beside `SKILL.md` and add missing options. Each change requires consent. See the [upgrade instructions](https://github.com/sguzek/skill-finder/blob/main/INSTALL.md#upgrades) for unattended switches.

1. Create or choose your shared skills folder and install `skill-finder` for your platform. See the [installation guide](https://github.com/sguzek/skill-finder/blob/main/INSTALL.md).
2. Set up discovery based on where your skills are today.
   - **Already in the shared folder.** Run `skill-finder build --summary` and register the installed [bootstrap skill](https://github.com/sguzek/skill-finder/blob/main/skills/skill-finder/SKILL.md) with your agent. The first build downloads the local search model. Once the model and index are in place, local search works offline.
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

To check the result, run `skill-finder list --agent codex --verbose`. For a different agent, replace `codex` with its name. Then ask your agent to find one of the moved skills. If the agent's copy of `skill-finder` reports a missing local model, run `build --summary` with that copy to download it. See the [migration command reference](https://github.com/sguzek/skill-finder/blob/main/skill-finder-specification/migrate-contract.md) for name filters, JSON previews, and saved plans.

## What is implemented

Each runtime provides six commands:

| Command   | Behavior                                                                                                                                      |
| --------- | --------------------------------------------------------------------------------------------------------------------------------------------- |
| `build`   | Create or incrementally refresh an index; reuse unchanged compatible records, process changed skills, and remove deleted or excluded records. |
| `rebuild` | Refresh the skills already in the index from their source files. A failed rebuild preserves the previous usable index. |
| `search`  | Return relevant indexed names, descriptions, file paths, and similarity scores as JSON.                                                       |
| `list`    | Print indexed skill names, optionally filtered by scope, wildcard, or regular expression.                                                     |
| `stats`   | Show the index description, skill count, build time, model, warnings, and diagnostic location.                                               |
| `migrate` | Move skills from agents, folders or another index. Only agent and folder migrations install a bootstrap. Preview the move with `--dry-run`.           |

Indexing discovers and validates `SKILL.md` files. Semantic matching uses the normalized frontmatter **description**; the name is stored separately for literal matching, and the full instruction body is read later by the agent. A complete skill name in a query gets priority over semantic matches. Other candidates are ranked by cosine similarity, with stable name/path ordering for ties.

Search reads the existing index and leaves it unchanged. It defaults to root-level skills; `--all` includes nested skills. Listing defaults to all indexed names; `--verbose` adds the frontmatter description, root/nested type, file path and agent scope. Both operations use stored records, so source changes become searchable only after indexing.

Skill Finder uses the built-in Jina v5 Text Nano (retrieval) multilingual encoder. The agent receives ordinary text and file paths, so it can use a different reasoning model.

Search spans all configured indexes by default. [Named indexes](#named-indexes) let you choose a subset. Automatic semantic routing remains a proposal. Automatic installation of returned skills, trust verification, and permission enforcement are outside the finder.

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

Quote multiword queries and patterns. A positional wildcard matches whole skill names; `--regex` supports lookahead, lookbehind, and backreferences. List output groups names under database headings. Wildcards and regular expressions filter skill names.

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

The installer places this guide beside `SKILL.md`. In an installed package, open `skill-finder.toml` to edit settings. Use `skill-finder.local.toml` for machine-specific overrides. The examples below assume the executable is on your PATH. From the package directory you can also invoke `./bin/skill-finder` or `.\bin\skill-finder.exe`.

### Shared settings

Start with the installer’s file and edit existing keys in place. Each table heading appears once. Use forward slashes or single-quoted literal strings for Windows paths.

```toml
[skills]
root = 'D:/Skills'
discovery_depth = 0
include_dirs = ['projects/*/review']

[index]
path = 'D:/Indexes/team.sqlite'

[model]
location = '../shared-models'

[output]
max_results_default = 5
language = "auto"
```

| TOML key | Type, default and effect |
| --- | --- |
| `skills.root` | Absolute directory string or ordered array of absolute paths. Without a configured root or `SKILL_ROOT`, discovery starts beside `SKILL.md`. Set an explicit destination before migrating skills. |
| `skills.discovery_depth` | Nonnegative integer. The application default `1` scans direct children. The installers write `0` for unlimited depth. An agent scope such as `.codex` adds no depth. `build --discovery-depth N` overrides it for one run. |
| `skills.exclude_paths` | Array of root-relative glob strings. The built-in exclusions cover `.archive`, `.system`, `.git`, `.obsidian` and `.index` at any depth. A nonempty list replaces those patterns. To keep them and exclude drafts for one build, use `--exclude-path 'drafts/**'`. Repeat the flag to add patterns. |
| `skills.include_dirs` | Array of root-relative folder globs, empty by default. Each match adds just that folder’s `SKILL.md` beyond the depth limit. Exclusions win. Parent traversal (`..`) is invalid. |
| `index.path` | Path string naming the SQLite file. Defaults to `skill-finder.index.sqlite` in the selected root. Use a writable location for a read-only library. The index’s `.state` directory holds its lock and default `index.log`. |
| `model.location` | Directory string for the shared encoder cache. Defaults to `models/` beside `SKILL.md`. Build and rebuild download missing files. Search requires the model locally. |
| `output.max_results_default` | Integer from 1 to 100, default `5`. Applies per query, including batch entries. Override with `search --top-n N` or JSON `top_n`. |
| `output.language` | Language code such as `"en"` or `"auto"`. Automatic selection uses the OS language with English fallback. See [Language](#language). |
| `agents.home.<name>` | Profile-relative folder string for a named agent. Use forward slashes and omit `..`. The corresponding library scope is `.<name>`. |
| `agents.redirect.<name>` | Optional environment variable name, optionally followed by a relative suffix. The variable must supply an absolute directory. Otherwise the agent uses its home entry. Each redirect needs a matching home key. |

For example, the following entries let `CODEX_HOME` redirect Codex’s profile folder. Without the redirect, its skills live under `.codex/skills` in the user profile. Edit these entries in the generated registry. Creating a partial `[agents.home]` table yourself limits the registry to the agents you list. A successful build or rebuild seeds the registry when absent.

```toml
[agents.home]
codex = ".codex"

[agents.redirect]
codex = "CODEX_HOME"
```

### Choosing configuration and index files

- `--config PATH` supplies explicit settings. For ordinary keys, omitted values can come from the local overlay, then the main file, then application defaults. Relative `index.path` and `model.location` use the directory of the file supplying each value. Relative CLI paths use the working directory.
- `--index-path PATH` selects the exact database. Otherwise check the explicit configuration, `SKILL_ROOT`, the adjacent files and finally the package directory, in that order. Within a tier, `index.path` takes priority over the root-derived filename. An explicit file with only a root can therefore override a lower-priority index path.
- `build --skills-root PATH` selects the source for one build. Use `--index-path` as well to create a separate database. `migrate --skills-root PATH` selects one destination. Preview moves with `--dry-run`.
- `build` and `rebuild` accept `--description TEXT` for the collection note. Omit the option to keep the existing note or use `--description=` to clear it.

### Python installation and shared settings

The Python package includes the project source and `scripts/requirements.txt`. From the installed folder containing `SKILL.md`, use a Python environment that permits dependency installation and native libraries.

```sh
python -m pip install -r scripts/requirements.txt
python scripts/skill-finder.py --help
```

In the installed package, `bin/` holds the native executable and its optional private TOML files. Shared settings, model cache, translations and notices live alongside `SKILL.md`. Python-only packages can omit `bin/`. Both runtimes look for `skill-finder.toml` beside `SKILL.md` first. When that file is absent, the native executable also checks `bin/skill-finder.toml`. If the shared file is missing and the package folder is writable, interactive Python `build` or `rebuild` can ask to move the bin configuration and its local overlay beside `SKILL.md`. Answer `yes` to share these settings with both runtimes. Press Enter to leave them in place and continue with Python defaults and other applicable sources. Python never uses the bin configuration directly. Only the chosen file’s sibling `skill-finder.local.toml` applies. Relative configuration paths resolve from their supplying file. The migration adjusts relative paths to keep their targets. Explicit command and environment overrides retain their priority.

### Named indexes

Use a separate database for each collection you want to build or search independently. Replace the installed `[index]` table and `[skills].root` setting with the following example in `skill-finder.toml`. Keep unrelated settings. Use absolute roots and create the folders before building.

```toml
[[index]]
name = "work"
description = "Development and testing"
roots = ["D:/Team", "D:/Shared"]
path = "indexes/work.sqlite"

[[index]]
name = "personal"
roots = ["D:/Personal"]
```

The first database path is relative to the settings file. The second defaults to `D:/Personal/skill-finder.index.sqlite`. An omitted name comes from the last folder of the first root. Names are case-sensitive and must be unique. In `skill-finder.local.toml`, repeating a name replaces its entire definition in place. Include its roots and any custom path again. New names follow the main file's entries.

```powershell
skill-finder build --summary
skill-finder list --index-name work --verbose
skill-finder stats --index-name=personal
skill-finder search --index-name work,personal --top-n 3 "review Rust code"
```

Without a selector, build, rebuild, list, stats and search use every index in configuration order. Use one comma-separated selector to narrow the set. Choose either `--index-name` or `--index-path` and spell out the option because `--index` is ambiguous. A build with `--skills-root` needs a single target. Successful builds stand if a different target fails. Search requires all selected databases to be readable. It ranks across them before applying the result limit, returns each absolute skill file once and adds `index_name` to each multi-index result. List and stats show the name, description and database path even for a single group.

#### Move skills between indexes

Start with a preview. Here only Codex versions of matching skills move. Global copies stay in place.

```powershell
skill-finder migrate --source work --index-name personal --agent codex 'rust-*' --dry-run
skill-finder migrate --source work --index-name personal --agent codex --regex '^rust-' --dry-run-json-report
skill-finder migrate --source work --index-name personal --agent codex 'rust-*'
```

Omit `--agent` to include all recorded scopes. Use `--exclude` with a wildcard or regular expression to invert the filter within those scopes. Choose two different indexes with disjoint roots. The destination defaults to its first root. A named destination accepts a root override only within its configured roots. Transfers preserve scope, skip bootstrap installation and refresh both databases after moves. A version 3 JSON preview includes projected removals under `source_index.remove`. If a refresh fails, check which files have moved and which database needs repair. Run `build --index-name NAME` for a stale, nonempty library. If the last move left a pending empty source snapshot, repeat the same transfer command to finish publication. Recovery checks that the old database is unchanged and the moved folders remain absent. Stop and inspect any conflict. Do not move completed copies again.

A destination built with a different encoder requires separate rebuild approval. For unattended use, review the JSON plan before adding `--force-rebuild`. The `--no-confirm` option alone does not grant that approval.


### Multiple repositories and migration

```toml
[skills]
root = ["D:/Skill Root 1", "D:/Skill Root 2"]
```

The array builds one index in root order. The first root supplies the default database location when no index path takes precedence. Repeated physical directories count once. A nested root owns its subtree. Depth limits and globs apply separately in each repository. An inaccessible root stops publication. For same-scope name collisions a plain skill wins over a nested skill, then the earlier root wins.

```powershell
$env:SKILL_ROOT = "D:/Team;D:/Personal"
skill-finder build --verbose --summary
skill-finder stats --agent codex
Remove-Item Env:SKILL_ROOT
skill-finder build --skills-root "D:/Team;D:/Personal" --skills-root "D:/Shared" --index-path "./combined.sqlite" --summary
skill-finder migrate --agent codex --skill-root "D:/Imported" --dry-run
```

- `SKILL_ROOT` takes a semicolon-separated list on every platform. Each distinct environment root selects its own default index. Unset the variable to use the adjacent configuration again. Quote lists in the shell. For `build --skills-root`, repetitions and semicolon lists combine left to right and replace the configured discovery list. Empty entries are errors. Use `--index-path` to change the output file.
- `migrate` writes to the first configured root by default. `--skill-root PATH` or `--skills-root PATH` overrides that destination. Extra override paths trigger one warning and are ignored. For a legacy configuration the closing build indexes the destination followed by the configured roots. Named destinations use only their own roots in declaration order. Both `build` and `migrate` explicitly warn when skipping a `skill-finder` folder, regardless of case or user exclusions.
- `build --verbose` and `rebuild --verbose` group relative skill folders under `Processing skills repository: <root>`. Each row shows the folder and seconds spent embedding its frontmatter. Reused vectors show `0.000000 s`. Batch time is divided equally among participants. Add `--summary` for totals. `list --verbose` folds whitespace in the indexed description onto one line.
- `stats` reports overall and per-root skill and scope counts in saved build order. `--agent NAME` includes global and selected-agent records. Older indexes need a fresh `build` for root ownership.

### Log destination and configuration defaults

```toml
[log]
path = "%TEMP%/skill-finder"
name = "index.txt"
```

| TOML key | Type, default and effect |
| --- | --- |
| `log.path` | Directory string. Defaults to the selected index’s state directory. A relative directory resolves from the file supplying the key. Set only this key to move `index.log` and its rotations. |
| `log.name` | Filename string, default `index.log`. Set only this key to change the extension in the current directory. Use a single filename without path separators. Extensionless names are allowed. |

Set both keys to redirect the entire log. A custom `index.txt` rotates to `index-1.txt` through `index-3.txt` after the active file exceeds 10 MiB. The default name keeps `index.log.1` through `index.log.3`. Use distinct destinations for separate indexes. Set either log key to `""` to disable file logging. Console output continues and `stats` shows `log: disabled` and `warnings: unavailable`.

`%NAME%` expands once in each root, `index.path`, `model.location` and `log.path`. Missing or empty variables cause an error. The filename is literal. Generated configuration shows all ten fixed options with comments and both agent tables.

| Entry | Meaning under the extended configuration syntax |
| --- | --- |
| Omitted key | Inherit the next available setting. |
| `name =` or `name =   # default` | Reset to the documented default, masking lower configuration values. Blank assignments are a Skill Finder extension that standard TOML parsers reject. |
| `name = ""` | Supply an empty string. For a log key this disables logging. Integer and array settings reject strings. |
| `exclude_paths = []` | Clear the configurable exclusion list. The bootstrap skip still applies. |

## Language

Two languages matter, and they are independent.

- **Utility language** is the language of messages, errors, warnings, prompts and help. English is the built-in language. The program chooses the language from `language` in the `[output]` section of the configuration, then from the language of the operating system, then English. An unavailable configured language gives one warning and English text. Only the configuration file and the operating system select it.
- **Description language** is the language of skill descriptions and search queries. The built-in model, `jinaai/jina-embeddings-v5-text-nano-retrieval`, is multilingual. It embeds descriptions and queries in their original languages (English, Polish, German, Spanish, Japanese, Simplified Chinese and Hindi), and a query in one language can find a description in another.

To add a utility language, copy `src/skill-finder/locales/skill-finder.en.ftl` to `skill-finder.<code>.ftl`, translate the values and keep the identifiers and `$variables`. Put the file in a `locales` folder beside `SKILL.md` (no rebuild) and set `language = "<code>"` under `[output]`. The repository keeps a Polish example in `src/skill-finder/translations`. Run `cargo test --test i18n_parity` in `src/skill-finder` to check a translation against English. The [localization contract](https://github.com/sguzek/skill-finder/blob/main/skill-finder-specification/localization-contract.md) has the details.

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

`stats` shows the description, count, build time, model, warnings, and diagnostic location. For a single index, `search --debug` shows its saved description. With several indexes, `index-description` is null and each result names its winning index. Search and list read the selected index and leave it unchanged. Search reads its model from the `models/` folder beside `SKILL.md`, or from the folder that `model.location` names.

Use `build` when the index is missing, corrupt, or has an unsupported schema. If search reports a different encoder, run `rebuild` on the selected index. Use `stats` and the diagnostic log under `<index-file>.state/` to investigate build failures. For flags and examples, run `skill-finder --help` or `skill-finder <command> --help`.

## Try it from a source checkout

See [INSTALL.md](https://github.com/sguzek/skill-finder/blob/main/INSTALL.md) for prerequisites, runtime libraries, placement scripts, and manual installation. Build the executable for the operating system and CPU where it will run.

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

The model files are too large for a GitHub repository (GitHub rejects files over 100 MB), so the repository does not contain them. Download the model package and extract it to `models/` beside `SKILL.md`, or let the first `build` download the model. A complete `models/` folder makes every later build and search work offline. The `[model]` section `location` setting in `skill-finder.toml` selects another folder. The Windows x64 executable contains its native runtime. Native Linux/macOS builds have not yet been verified in this project's Windows validation environment; the installation guide records the current platform limitations.

Register the [bootstrap skill](https://github.com/sguzek/skill-finder/blob/main/skills/skill-finder/SKILL.md) with the consuming agent and ensure it can run the selected launcher and read the returned file paths. Review the shortlist before loading instructions; loading every result would recreate the context problem.

## How semantic matching works

A request and a skill description have different jobs. A request expresses what needs to happen; a description explains when a procedure is useful. They can be relevant to each other even when their names and wording differ.

For example:

| Role              | Example text                                                                      |
| ----------------- | --------------------------------------------------------------------------------- |
| Request           | “Review this Rust change for concurrency bugs.”                                   |
| Skill description | “Review code for thread safety, synchronization errors, and unsafe shared state.” |

A name lookup can miss this relationship. The encoder reads the same normalized text for both inputs, with the prefix `Query: ` in front of a request and `Document: ` in front of a description. Search compares the request vector with the stored description vectors using cosine similarity.

This approach was chosen to support task-oriented discovery so users can describe the task in their own words, with no need to recall skill names or a description's exact vocabulary. Semantic input stays the short description of when to use a skill. The tradeoff is that a capability absent from the description may be invisible to search.

On the project's 77 development cases, Hit@1 was 63 of 71 labelled English queries for Jina and 62 of 71 for Granite English R2, and Jina found the right skill across English, Chinese and Hindi in 22 to 24 of 24 cases per language pair. The test used 204 skill records and provisional, assistant-authored relevance labels. [Benchmark and limitations](https://github.com/sguzek/skill-finder/blob/main/skill-finder-specification/encoder-benchmark-information.md#multilingual-encoder-evaluation-and-english-only-rerun)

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

- [Installation and platform support](https://github.com/sguzek/skill-finder/blob/main/INSTALL.md)
- [Agent bootstrap instructions](https://github.com/sguzek/skill-finder/blob/main/skills/skill-finder/SKILL.md)
- [Configuration contract](https://github.com/sguzek/skill-finder/blob/main/skill-finder-specification/config-contract.md)
- [Localization contract](https://github.com/sguzek/skill-finder/blob/main/skill-finder-specification/localization-contract.md)
- [Search behavior](https://github.com/sguzek/skill-finder/blob/main/skill-finder-specification/skill-finder-search.md)
- [Encoder benchmark and its limitations](https://github.com/sguzek/skill-finder/blob/main/skill-finder-specification/encoder-benchmark-information.md)
- [Benchmark tooling](https://github.com/sguzek/skill-finder/blob/main/benchmarks/README.md)

## License, warranty disclaimer, and liability waiver

Skill Finder uses a [custom MIT-NC licence](LICENSE). You may use it internally in a business. You may not sell Skill Finder or offer it as a paid service, including a modified version.

The [Jina AI encoder assets](https://huggingface.co/jinaai/jina-embeddings-v5-text-nano-retrieval/tree/ac5d898c8d382b17167c33e5c8af644a3519b47d) are distributed unmodified under [CC BY-NC 4.0](https://creativecommons.org/licenses/by-nc/4.0/). Permission for internal business use of Skill Finder does not grant permission to use the model commercially. Check the model terms separately. Third-party libraries retain their respective licences.

Keep the copyright and permission notices with copies or substantial portions. The software is provided as is, without warranties of any kind. The license also excludes author and copyright-holder liability for claims arising from the software or its use.
