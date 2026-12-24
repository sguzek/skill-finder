# Agent registry contract

## Purpose

This contract defines which agents `skill-finder` knows, where each agent keeps its user-level skills, how an agent's home folder can be redirected, and how unknown agents are found automatically. [`migrate`](migrate-contract.md), and the `--agent` option of `search`, `list` and `stats`, use it.

The program contains no list of agent names or folders that it uses at run time. The agent list lives in the configuration file, in the section `[agents.home]`. A user adds an agent that appears after the release by adding one line to that section, with no change to the program. The program contains only the **default seed**: the list of known agents (below) that it writes into the configuration when the section is missing.

Two sources give the set of agents that a command can use:

1. The configured agents in `[agents.home]` (and their redirects in `[agents.redirect]`).
2. [Auto-discovery](#auto-discovery) of other agents in the user profile, for `migrate` only.

## Terms

- **Profile**: the current user's profile directory (`~`; `%USERPROFILE%` on Windows).
- **Home folder**: the folder where an agent keeps its own data, given relative to the profile, such as `.claude`.
- **Agent skill folder**: `<effective home>/skills`: the folder that holds the agent's user-level skills, one folder per skill, each with a `SKILL.md`.
- **Agent name**: lowercase, matching `[a-z0-9][a-z0-9-]*`. It is the key in `[agents.home]`.
- **Scope folder**: `<skills root>/.<agent name>`. It holds the agent's own skills directly, as the [discovery module](skill-indexer-discovery.md#agent-scopes) defines.

## Configuration sections

```toml
[agents.home]
claude = ".claude"
codex = ".codex"
opencode = ".config/opencode"

[agents.redirect]
claude = "CLAUDE_CONFIG_DIR"
codex = "CODEX_HOME"
opencode = "XDG_CONFIG_HOME/opencode"
```

| Section | Key | Value |
| --- | --- | --- |
| `[agents.home]` | Agent name. | The home folder, relative to the profile, with forward slashes. Not absolute, no `..`, not empty. |
| `[agents.redirect]` | Agent name, which must also be in `[agents.home]`. | An environment variable name, or `VARIABLE/relative/path`. Optional; an agent without a key has no redirect. |

For a blank assignment, use the corresponding value from the default seed. A redirect without a seeded value defaults to no redirect. A custom home without a seeded value requires a nonempty folder. Apply the table constraints to the resulting values.

An invalid name or value is a configuration error that names the key. A `[agents.redirect]` key with no matching `[agents.home]` key is an error. User-chosen keys are kept as they are; the program never removes or rewrites a user's entries.

The user may add, change or delete entries. An agent deleted from `[agents.home]` is not known by name; its scope folder in a skills root is still discovered by the [discovery module](skill-indexer-discovery.md#agent-scopes).

### Initialisation

`build` and `rebuild` write the seed after a successful index publication. Named-agent `migrate` writes it according to the [migration contract](migrate-contract.md#supported-agents). `search`, `list` and `stats` use the section when present and the seed in memory otherwise. They never write configuration.

| Situation | Action |
| --- | --- |
| No configuration file exists | Create `skill-finder.toml` in the [selected configuration directory](config-contract.md#configuration-and-location-precedence) with the [complete configuration template](config-contract.md#generated-configuration-and-defaults) and the whole agent seed. |
| A configuration file exists and has no `[agents.home]` | Append `[agents.home]` and `[agents.redirect]` with the whole seed. Existing text, comments and settings stay unchanged. |
| `[agents.home]` exists | Change nothing, even when the seed has agents the section lacks. New seed agents are not merged into an existing section; the user adds them. |

Only the native executable may seed a selected configuration in `bin/`. The file written is the selected one: the explicit `--config` file, otherwise the automatically selected `skill-finder.toml`. The local overlay `skill-finder.local.toml` is never written. The write is atomic (temporary file in the same folder, then rename). When the write fails, the command continues with the seed in memory and prints a warning that names the file; a failed write is not an error by itself. A run in which no configuration exists and the command is a dry run of `migrate` writes nothing.

### Default seed

Paths are relative to the profile and are the same on Windows, macOS and Linux.

| Name | Home folder | Redirect |
| --- | --- | --- |
| `claude` | `.claude` | `CLAUDE_CONFIG_DIR` |
| `codex` | `.codex` | `CODEX_HOME` |
| `gemini` | `.gemini` | `GEMINI_CLI_HOME/.gemini` |
| `cursor` | `.cursor` | none |
| `copilot` | `.copilot` | `COPILOT_HOME` |
| `windsurf` | `.codeium/windsurf` | none |
| `kiro` | `.kiro` | none |
| `cline` | `.cline` | none |
| `roo` | `.roo` | none |
| `kilo` | `.kilo` | none |
| `junie` | `.junie` | none |
| `factory` | `.factory` | none |
| `qwen` | `.qwen` | none |
| `augment` | `.augment` | none |
| `vibe` | `.vibe` | `VIBE_HOME` |
| `trae` | `.trae` | none |
| `trae-cn` | `.trae-cn` | none |
| `openhands` | `.openhands` | none |
| `aider-desk` | `.aider-desk` | none |
| `opencode` | `.config/opencode` | `XDG_CONFIG_HOME/opencode` |
| `crush` | `.config/crush` | `XDG_CONFIG_HOME/crush` |
| `devin` | `.config/devin` | `XDG_CONFIG_HOME/devin` |
| `amp` | `.config/amp` | none |
| `goose` | `.config/goose` | none |
| `agents` | `.agents` | none |

Vendors' sources and confidence are in [Sources and confidence](#sources-and-confidence). An entry the research could not confirm is still seeded: `migrate` uses its folder only if it exists and holds valid skills.

#### The shared `agents` entry

Many agents (Codex, Gemini, Cursor, Copilot, Warp, Zed, Goose, OpenHands and others) also read `~/.agents/skills`. This folder belongs to no single agent, so the seed treats it as an agent named `agents` with scope folder `.agents`. Skills that are the same in `agents` and another agent are classified as identical, under the [duplicate rules](migrate-contract.md#duplicate-detection).

#### Scope folders

The scope folder is always `.<agent name>` directly under the skills root, never a path with several parts. For `windsurf` (home `.codeium/windsurf`) it is `.windsurf`; for `opencode` (home `.config/opencode`) it is `.opencode`. For an agent whose home folder is `.name`, it is the same as the home folder.

#### Agents with no user skill folder

Original Aider and tools that read only project folders have no seed entry. `--agent` for such a name is an unknown-name error until the user adds an entry.

## Redirection

An agent's home folder can be moved by an environment variable named in `[agents.redirect]`. The **effective home folder** is resolved in this order:

1. The redirect, when the variable is set to a nonempty **absolute** path: the effective home is that path, plus the `/relative/path` of the entry when it has one. A relative value is ignored.
2. The home folder from `[agents.home]`, under the profile.

The agent skill folder is `<effective home>/skills`. The scope folder in the skills root does not change when the home folder moves.

| Variable (seed) | Meaning |
| --- | --- |
| `CLAUDE_CONFIG_DIR` | Replaces `~/.claude` as a whole. |
| `CODEX_HOME` | Replaces `~/.codex`. Codex also reads `~/.agents/skills`, which this variable does not move; that folder is the `agents` entry. |
| `GEMINI_CLI_HOME` | Parent of `.gemini`, so the entry is `GEMINI_CLI_HOME/.gemini`. |
| `COPILOT_HOME` | Replaces `~/.copilot`. |
| `VIBE_HOME` | Replaces `~/.vibe`. |
| `XDG_CONFIG_HOME` | Replaces `~/.config`; the entry adds the agent's folder name. |

Rules:

- When the redirected folder does not exist, the default folder is not used silently. `migrate` reports `home folder redirected by VARIABLE and missing` and skips that agent.
- When two agents resolve to the same physical folder, `migrate` processes it once, under the first name given.
- `skill-finder` never parses an agent's own configuration. Settings such as `skills.paths`, `skillDirectories`, `skill_paths` and `amp.skills.path`, and command-line flags of agents, are not read.
- Variables that only a third party documents (`GROK_HOME`, `HERMES_HOME`, `AUTOHAND_HOME`, `SARVAM_HOME`, `REASONIX_HOME`, `OPENCODE_CONFIG_DIR`, `GOOSE_PATH_ROOT`) and `CRUSH_SKILLS_DIR` are not in the seed. A user can add them to `[agents.redirect]` when the form `VARIABLE/relative/path` fits.

### Windows paths

- The profile is `%USERPROFILE%`. `~` in an entry means the profile.
- All comparisons (same physical folder, overlap with the skills root, a link target inside the root) use canonical paths: absolute, `\\?\` prefix removed, drive letter and folder case compared case-insensitively, `.` and `..` resolved, and links resolved to their final target. Both `/` and `\` are accepted in configuration and on the command line.
- A redirect variable that points to a junction or symbolic link is followed. The effective home is its target. The report prints both the given path and the target.
- A redirect value must be absolute: a drive path (`D:\x`) or a UNC path (`\\server\share\x`). A value such as `\x` or `D:x` is relative and is ignored.
- A path longer than the legacy limit is handled with the extended-length form internally; reports show the normal form.
- Reading a folder that the process may not read makes that agent `skipped` with the system's reason; other agents continue.

## Auto-discovery

`migrate` finds agents that `[agents.home]` does not list. Discovery runs only for `migrate` (never for `search`, `list`, `stats`, `build` or `rebuild`) and only reads. It has no options and does not write the configuration.

A folder is a **discovered agent** when all of these hold:

1. It is a direct child of the profile whose name starts with a dot and is a real directory (not a symbolic link or junction). For one more level, it is `~/.config/<name>` with the same conditions.
2. It is not on the [ignore list](#ignore-list) and its agent name is not already in `[agents.home]`.
3. It has a direct child folder `skills` that is a real directory.
4. At least one direct child folder of `skills` holds a valid `SKILL.md` under the [discovery rules](skill-indexer-discovery.md#required-behavior).

The agent name is the folder name without its dot (`.myagent` gives `myagent`; `~/.config/foo` gives `foo`). A name that does not match the agent-name pattern is not discovered. The agent skill folder is `<folder>/skills`; the scope folder is `<root>/.<name>`. A discovered agent has no redirect. After migrating one, `migrate` prints the line to add to `[agents.home]` to make the agent permanent; it does not add it.

Discovery reads the profile listing and at most one `skills` folder per candidate. It never descends into other folders.

If two discovered folders give the same name (`~/.foo` and `~/.config/foo`), both are reported and neither is used.

### Ignore list

These folders belong to tools that are not agents and are never examined. Steps 3 and 4 already exclude them in practice; the list is a second guard that also avoids reading large folders.

`.git`, `.ssh`, `.gnupg`, `.config` (examined only one level down, as above), `.cache`, `.local`, `.npm`, `.pnpm-store`, `.yarn`, `.bun`, `.deno`, `.nvm`, `.volta`, `.vscode`, `.vscode-insiders`, `.vscode-server`, `.idea`, `.vs`, `.cargo`, `.rustup`, `.docker`, `.gradle`, `.m2`, `.nuget`, `.dotnet`, `.azure`, `.aws`, `.kube`, `.minikube`, `.terraform.d`, `.pyenv`, `.conda`, `.virtualenvs`, `.pki`, `.android`, `.jupyter`, `.ipython`, `.matplotlib`, `.streamlit`, `.ollama`, `.oh-my-zsh`, `.vim`, `.omnisharp`, `.templateengine`, `.openjfx`, `.gitkraken`, and names starting with `.IntelliJIdea`, `.PyCharm`, `.zsh` or `.bash`.

This is a fixed guard list of non-agent tools. It does not limit which agents can be configured.

### Never candidates

Inside any agent skill folder, configured or discovered:

- A child whose name starts with a dot (`.system`, `.trash`, `.git`): bundled, removed or managed skills.
- A symbolic link, a junction, or a folder that contains one.
- Folders named `plugins`, `commands` or `prompts`: plugin-managed items or single-file commands.
- The `skill-finder` bootstrap folder, comparing its name without regard to ASCII case.

## `--agent` name validation

| Command | Valid name |
| --- | --- |
| `migrate` | A key of `[agents.home]`, or the name of an agent discovered in this run. |
| `search`, `list`, `stats` | A name matching the agent-name pattern that is a key of `[agents.home]` or has at least one record in the selected index. These commands read no profile folder. An unknown name gives the unknown-agent response and lists the agent names the index holds. |

An unknown name in `migrate` is an argument error (exit code 2) that lists the configured and discovered names.

## Windows notes

- The profile is `%USERPROFILE%`; home folders are used as written. `%APPDATA%` and `%LOCALAPPDATA%` locations (Goose configuration, extra Crush folders, Reasonix) are not in the seed, because their skill paths are not vendor-confirmed. A user may add them to `[agents.home]` only if they lie under the profile.
- Windsurf's machine-wide folder `%ProgramData%\Windsurf\skills` and Codex's `/etc/codex/skills` are administrator folders and are never migrated.
- A junction counts as a link wherever a symbolic link is mentioned.

## Sources and confidence

Research date: 2026-11-16. CONFIRMED means the vendor's official documentation states the path. LIKELY means a third-party source or the agent's source code states it.

| Agent | Confidence | Source |
| --- | --- | --- |
| claude | CONFIRMED | code.claude.com/docs/en/skills, `claude-directory` |
| codex | CONFIRMED for `~/.agents/skills`; LIKELY for `CODEX_HOME` and `~/.codex/skills` | learn.chatgpt.com/docs/build-skills; vercel-labs/skills `agents.ts` |
| gemini | CONFIRMED for paths; LIKELY for `GEMINI_CLI_HOME` | github.com/google-gemini/gemini-cli `docs/cli/skills.md` |
| cursor | CONFIRMED | cursor.com/docs/skills |
| copilot | CONFIRMED incl. `COPILOT_HOME` | docs.github.com Copilot CLI skills and config-dir reference |
| windsurf, devin | CONFIRMED | docs.devin.ai/desktop/cascade/skills |
| kiro, cline, roo, kilo, junie, factory, qwen, augment, vibe, trae | CONFIRMED | each vendor's skills page |
| opencode | CONFIRMED for the folder; LIKELY for `XDG_CONFIG_HOME` on Windows | opencode.ai/docs/skills |
| crush, amp, goose | LIKELY | repository README and vendor pages summarised by search |
| openhands | CONFIRMED but docs disagree (`~/.agents/skills` newer, `~/.openhands/skills` older) | docs.openhands.dev |
| aider-desk | LIKELY | aiderdesk.hotovo.com |
| agents | CONFIRMED as a convention | agentskills.io client implementation guide |

Open items: the Antigravity folders (`~/.gemini/config/skills`, `~/.gemini/antigravity/skills`) vary by version and are not seeded. Continue, Replit, Sourcegraph Cody and original Aider have no vendor-documented skills folder; auto-discovery covers any of them that appear in the profile with the standard layout.

## Acceptance

- With no configuration file, `build` creates `skill-finder.toml` with `[agents.home]` and `[agents.redirect]` holding the seed. `search` in the same situation writes nothing.
- With a configuration file that has other settings and no `[agents.home]`, the sections are appended and the earlier text is byte-identical.
- With an existing `[agents.home]` that lacks `cursor`, nothing is added; `migrate --agent cursor` is an unknown-name error unless discovery finds `~/.cursor/skills`.
- Adding `newagent = ".newagent"` to `[agents.home]` makes `migrate --agent newagent` read `~/.newagent/skills` with no program change.
- `[agents.home]` with an absolute path, a `..` path or an invalid name is a configuration error naming the key.
- With `CODEX_HOME` set to a folder holding `skills/x`, `migrate --agent codex` reads that folder; the scope folder is `<root>/.codex`. With `CODEX_HOME` set to a missing folder, `codex` is skipped and `~/.codex/skills` is not read. A relative `CLAUDE_CONFIG_DIR` is ignored.
- `GEMINI_CLI_HOME=/x` makes the Gemini skill folder `/x/.gemini/skills`.
- A profile folder `.myagent/skills/s/SKILL.md` with a valid skill is discovered; `migrate --agent myagent` works and the scope folder is `<root>/.myagent`. `.git`, `.cache`, `.npm`, and a dotted folder without a valid `skills/<name>/SKILL.md`, are never agents.
- `~/.config/foo/skills/s/SKILL.md` is discovered as `foo`; if `~/.foo/skills` also qualifies, both are reported and neither is used.
- `.system` and link children of an agent skill folder are never candidates.
- `search --agent unknownagent` reads no profile folder and reports the agent names held by the index.
- A failed write of the seed prints a warning and the command still runs.
