# Migrate command contract

## Purpose

`skill-finder migrate` moves skills from selected source folders into the skills root that `skill-finder` indexes. Sources come from the agent registry, explicit paths or a [source index](#index-sources-and-destinations). For agent and explicit folder sources, the command installs the `skill-finder` bootstrap in each affected source folder.

The skills root is the home of the global skills: a global skill lives at `<root>/<name>/SKILL.md`. Inside the root, each agent has a dotted scope folder (`.claude`, `.codex`, ...) that holds that agent's own skills directly, at `<root>/.claude/<name>/SKILL.md`. There is no intermediate folder such as `.claude/skills`.

A skill that is the same in every agent, or that only one agent holds, is stored once in the global part of the root. A skill that differs between agents is stored once for each agent, in that agent's scope folder. The [discovery module](skill-indexer-discovery.md#agent-scopes) defines scope folders. The [search module](skill-finder-search.md#agent-selection) defines how `--agent` selects them.

## Command

```text
skill-finder migrate SOURCE_OPTIONS [WILDCARD | --regex PATTERN] [--exclude]
                     [--dry-run | --dry-run-json-report] [--no-confirm]
                     [--force-rebuild] [--persist-plan [PATH]]
                     [--skill-root PATH] [--index-name NAME | --index-path PATH]
                     [--config PATH]

SOURCE_OPTIONS = --source NAME [--agent NAME[,NAME...]]
               | --agent NAME[,NAME...]
               | --skill-source PATH [--skill-source PATH ...]
```

| Option | Effect |
| --- | --- |
| `--source NAME` | Move skills from one [source index](#index-sources-and-destinations). |
| `--index-name NAME` | Select one destination index. |
| `WILDCARD` | Match whole skill names using [list wildcard syntax](combined-command-options-proposal.md#indexed-skill-listing-and-search-scope). |
| `--agent NAME[,NAME...]` | With `--source`, filter recorded agent scopes. Otherwise select agent home folders. Supply one or more names, separated by commas without spaces. Repeating a name is an argument error. |
| `--skill-source PATH` | Select a skill folder directly. Repeat the option to select multiple folders in one migration. See [Explicit source folders](#explicit-source-folders). |
| `--regex PATTERN` | Select skills by name. Same engine, case-insensitive matching and backtracking limit as [`list --regex`](combined-command-options-proposal.md#indexed-skill-listing-and-search-scope). Use at most one pattern of either kind. |
| `--exclude` | Invert the supplied wildcard or regex. Requires a pattern. |
| `--dry-run` | Print the complete plan as readable text and change nothing. No prompt appears and every skill is considered, or every filtered selection. See [Dry-run report](#dry-run-report). |
| `--dry-run-json-report` | A dry run that prints the same plan as one JSON document instead of text, for external tools. It implies `--dry-run` and needs no other flag. Giving both is accepted and means the same. Never the default. |
| `--persist-plan [PATH]` | Save the plan to a file instead of printing it, and carry on. With `--dry-run` the command then stops, as a dry run does. Without `--dry-run` the run continues as usual after the plan is saved. PATH is optional; see [Saving the plan](#saving-the-plan). |
| `--no-confirm` | Skip the final confirmation question. Does not skip the checklist or the rebuild question. |
| `--force-rebuild` | Rebuild the existing index first without asking, when it was made by a different encoder. It has no effect when the index is missing, unreadable, unsupported, or made by the current encoder. See [Plan and confirmation](#plan-and-confirmation). |
| `--skill-root PATH` | Override the single migration destination. The existing spelling `--skills-root PATH` is also accepted. See [destination selection](#skills-root-requirement). |
| `--index-path PATH`, `--config PATH` | Common selectors, with the usual meaning. |

Duplicate detection has no option. Every run performs it.

Supply one of the three source forms above. Missing sources, repeated `--source` or `--agent`, and combining `--skill-source` with either option are argument errors (exit 2) before configuration access or mutation.

## Index sources and destinations

`--index-name NAME` selects exactly one [configured destination](named-indexes.md#selection-and-results) for any source kind. An agent or explicit folder can omit it when there is only one target. With multiple targets require an unambiguous choice before planning. Use the destination's first root by default. A named destination accepts a root override only for one of its configured roots. Discovery for its closing build uses only its own roots in configured order.

Use `--source NAME` or `--source=NAME` for one exact source index name. Require an explicit destination name. Reject empty or unknown names, the same source and destination, multiple source or destination indexes, a direct file selector, overlapping physical root trees or aliased database files with exit 2 before mutation. Index transfers never read agent home folders, seed the registry or install a bootstrap.

Without `--agent`, consider global and all agent versions in the source index. With `--agent`, consider only records whose stored agent matches one of the requested scopes. Use the recorded lowercase agent names, independent of local agent installations. Never include a global fallback, even when the requested version is absent. Apply wildcard, regex, inversion and checklist selection only within the eligible scopes. An empty selection succeeds without moving files or refreshing indexes. Preserve scope even when only one version is selected.

```text
skill-finder migrate --source=software --index-name=archive 'rust-*' --dry-run
skill-finder migrate --source=software --agent=codex --index-name=archive --regex '^(rust|go)-' --dry-run-json-report
```

Read the source snapshot without modification. Require a readable source database and accessible configured roots. Only recorded skills are candidates. Validate each selected physical folder against its recorded name, scope and source root before moving it. Reject stale, missing or out-of-root paths with a source build remedy. Apply the existing link, bootstrap, plugin and invalid-folder exclusions. Never move an ancestor containing another skill as a side effect of selecting one skill. Report such folders as conflicts.

Preserve each global or agent scope and its folder name at the destination. Group conflicts by scope and skill name across all destination roots. Skip a collision without deleting either copy, including identical copies. Never overwrite a destination. Apply the [verified folder move](#moving-a-skill) to the entire skill directory and its supporting files. Check that destination discovery will include the moved skill before removing the original.

Show both database names and absolute paths, each source and destination folder, preserved scope, skipped conflicts and both projected index changes in previews and confirmation. Use the source index name in the confirmation prompt. The text and JSON plans, including saved plans, preserve selectors and filters in the replay command. Dry runs have the same no-write guarantees as other sources. Index transfers use JSON report version 3. Retain the destination `index` and `index_path`, add `index_name`, `source_index_name`, `source_index_path` and `source_index` (same change fields as `index`), record the requested scopes in `source_agents` (empty array for all scopes), set `agents` to an empty array and use the recorded scope or null for each skill's agent. Report destination changes in the existing index totals and source removals in `source_index.remove`.

Before real moves obtain both writer locks in absolute path order and revalidate the plan. A lock failure or changed plan aborts without moves. After any successful move, including partial success, refresh both affected indexes under their locks. Publish destination additions and remove moved records and vectors from the source, preserving unrelated source records and root ownership. A transfer of the last record publishes a valid zero-count source snapshot with its name, description, profile and roots intact. This exception applies only to the transfer, leaving ordinary empty build and rebuild failures unchanged. No moves means no publication.

Each publication is atomic independently. A failed move or refresh returns exit 1. Report completed moves, remaining source copies, and each stale database with its recovery action. Never repeat a completed move to repair an index. If publication of an empty source fails, retain the verified pending snapshot for retry under the source lock. Retry publication only if the prior database is unchanged and the moved folders remain absent from the source. Otherwise report the conflicting state without replacing the database.

## Supported agents

This section applies to agent home folder sources only. For `--source`, use the [recorded scope filter](#index-sources-and-destinations).

The [agent registry contract](agent-registry-contract.md) defines the agents `migrate` accepts. The agents are the keys of the `[agents.home]` configuration section (home folder per agent, with optional redirect variables such as `CLAUDE_CONFIG_DIR` and `CODEX_HOME` in `[agents.redirect]`), plus other agents found by automatic discovery in the user profile. A first named-agent run writes the default seed (Claude, Codex, Gemini, Cursor, Copilot, Windsurf, Kiro and many more) into the configuration when the section is missing. Add an entry to `[agents.home]` to register another agent. The scope folder is always `.<agent name>` in the root.

The scope folder in the root repeats the agent's own dotted home folder name: a skill from `~/.claude/skills/review` migrates to `<root>/.claude/review`, directly inside the scope folder, without the agent's `skills` subfolder. When the agent's home folder is redirected by a variable, `migrate` reads the redirected folder and the scope folder stays the same. An unknown name is an argument error (exit code 2) that lists the configured names and the agents discovered in this run. `migrate` writes the default seed to the configuration when `[agents.home]` is missing, as the registry contract defines; this is the only configuration it writes, and a dry run writes nothing. A listed agent whose skill folder does not exist is an argument error (exit code 2), before any change and also in a dry run. The message names the exact folder that was looked for, for every such agent, and says: `Nothing was changed. If the skills are in another folder, run: skill-finder migrate --skill-source PATH. Migrate then moves the skills from that folder and installs the skill-finder skill there.` An agent whose home folder is redirected by a variable and missing is still reported and skipped, as the [agent registry contract](agent-registry-contract.md) defines.

If the agent folder is the skills root, lies inside it, or contains it, the command fails with an argument error before any change, because source and destination overlap.

Global help and `migrate --help` list the built-in names and default user skill folders from the registry seed. The list includes `codex` (`~/.codex/skills`) and `agents` (`~/.agents/skills`), with guidance to use `--agent agents` for Codex's shared user skill folder. Configuration and environment redirects can change the resolved folders.

## Explicit source folders

Each `--skill-source` or `--skill-source=PATH` value identifies the directory that directly holds the skill folders. The command uses that directory as supplied and does not append `skills` or infer an agent from the path. It uses the usual configuration and index selectors for the destination. Explicit source selection requires no agent registry lookup or configuration seed.

The command expands a leading `~/` or literal `$HOME/` to the current user's home directory. Windows also accepts the corresponding backslash forms. The application performs this expansion when the shell passes the prefix literally. Other relative paths resolve from the invocation directory. Other variable expressions and glob characters are literal. An unavailable home directory, empty value, missing or unreadable source, or source that is a file is an argument error. The error names the affected option or path and asks the caller to supply an existing readable skill directory.

Resolve every selected source to an absolute physical directory before planning. Reject duplicate or nested source directories and any overlap with any selected skills root with exit code 2 before any change. Validate all sources together. The registry's [administrator-folder exclusions](agent-registry-contract.md#windows-notes) and the candidate exclusions apply to explicit sources. If an explicit path resolves directly to a `skill-finder` bootstrap folder, using an ASCII case-insensitive comparison, exit with code 2 and tell the caller to select the containing skills directory.

Example preview for two user-wide skill folders:

```powershell
skill-finder migrate --skill-source '$HOME/.agents/skills' `
  --skill-source '~/.claude/skills' --dry-run
```

## Skills root requirement

For a named target use [its own roots](#index-sources-and-destinations). For a single legacy target without an override, migrate into the first [configured or environment root](config-contract.md#ordered-skills-roots). Multiple roots from those sources are valid and produce no warning. `--skill-root PATH` overrides the destination for this invocation. Accept `--skill-root=PATH` and the existing plural spelling under the same rule.

Read override values in argument order, splitting semicolon lists from left to right. Use only the first path. Reject a missing or blank first path with exit code 2. If more than one path is supplied, even across repeated or mixed spellings, warn once before confirmation or any changes and continue with the first. Use `Warning: migrate accepts one destination. Using {absolute path}. Ignored {count} additional paths.` In JSON plans record this in `warnings[]` with code `extra_skill_roots` and null skill and agent. Replay only the effective override. Ignored arguments contribute no validation, writes or index sources.

Use the destination for migrated skills, scope folders and conflict checks. For a legacy combined target, preview and run the closing build with the destination first, followed by that target’s configured roots in their original order, removing physical duplicates. Validate additional roots for readability before moves. Reject a planned write outside the chosen destination root for a migrated skill before changing files. Install the bootstrap only for agent and explicit folder sources.

`migrate` needs an established skills root. A root is established when at least one of these supplies it: `--skill-root`, a selected index definition with roots, a `skills.root` value in the selected configuration, `SKILL_ROOT`, or an existing selected index file. The application-root fallback does not count, because moving a user's skills into the installation folder by accident is hard to undo.

On a fresh run, with no configuration, no environment variable and no index, `--skill-root PATH` is therefore required. Without it the command exits with code 2 before reading any agent folder: `No skills root is set. Run again with --skill-root PATH, for example: skill-finder migrate --agent claude --skill-root ./skills`.

When `--skill-root` is the only source of the root, it also selects the default index `<first root>/skill-finder.index.sqlite` for the closing build unless an explicit index is selected. `migrate` writes no root setting to configuration. After a successful run it prints the setting to persist for the entire ordered list using `skills.root` or `SKILL_ROOT`. This is the only case in which `--skill-root` influences index selection; for `build` and `rebuild` it still does not.

## Candidate skills

For agent and explicit folder sources, a candidate is a direct child folder that contains a valid `SKILL.md` under the [discovery rules](skill-indexer-discovery.md#required-behavior). Deeper folders are not candidates. Reported but never moved:

- an invalid skill, with its failure codes;
- a symbolic link, a junction, or a folder that contains one (plugin-managed and linked skills belong to their owner);
- the `skill-finder` bootstrap folder, comparing its name without regard to ASCII case.

How each is classified and reported (the dry-run stage 5 shows the reason and, when known, the owner or target):

| Case | Disposition | Report and advice |
| --- | --- | --- |
| A link or junction whose final target lies inside the skills root | `skip_link`, reason `already in the root` | Names the target. The skill is already findable. Removing the link is the owner's choice. `migrate` does not remove it. |
| A link or junction to any other place | `skip_link`, reason `owned elsewhere` | Names the target and says the skill stays advertised by the agent until the user removes the link. |
| A folder that contains a link | `skip_link`, reason `contains a link` | Names the link. |
| A skill whose folder is a plugin package or lies inside a plugin cache (a folder named `plugins`, or one with a plugin manifest above it) | `skip_plugin` | Names the plugin when its manifest gives a name. Says that native registration belongs to the agent and the plugin, and that `migrate` never edits either. |
| A `skill-finder` bootstrap folder in a named or explicit source | `skip_bootstrap` | Identifies the bootstrap. No filter can select it for a move to the root or removal as a duplicate. Bootstrap refresh after migrating other skills follows the [bootstrap rules](#bootstrap-installation). |
| Dot-prefixed children such as `.system`, and folders named `plugins`, `commands` or `prompts` | not candidates | Counted under `kept` in stage 1, not listed as skills. |

A skill that is not moved because of one of these rules stays advertised by its agent. Making an agent stop advertising it is native registration work outside this command.

For each `skip_bootstrap` folder, print `Warning: skill-finder was skipped during migration: {absolute folder path}` once in a real run or in Stage 5 of a text dry run. Report it even when the checklist or a name filter selects no other skills. For JSON reports, put the warning in `reason` and preserve a single JSON document. For case variants append `The folder name matches skill-finder ignoring ASCII case.` The warning alone does not change the exit code.

## Duplicate detection

For index transfers use the [scope-preserving conflict rules](#index-sources-and-destinations) instead of the folder-source rules below.

After finding candidates, `migrate` groups them by skill name across all selected sources. For each candidate it computes a **folder digest**: the sorted list of (relative path with forward slashes, MD5 of the file bytes) for every file in the skill folder. Two candidates are **identical** when their digests are equal. The comparison covers `SKILL.md`, scripts and reference files. Skill names are compared exactly after Unicode NFC normalisation.

Each name group is classified:

| Class | Meaning | Default action |
| --- | --- | --- |
| unique | One agent holds the name. | Move to the global root. |
| identical | Two or more agents hold the name and every digest is equal. | Move one copy to the global root. Remove the copy from every holding agent. |
| differing | Two or more agents hold the name and at least two digests differ. | Move each agent's copy to that agent's scope folder in the root. Report the difference. |

With explicit sources, unique and identical skills move to the global root under the same digest rules. When two or more selected copies have the same name and different contents, report a conflict and leave every selected copy in place. One differing copy selected in the checklist can move to the global root subject to the destination check. Explicit sources create no agent scopes.

A skill whose name already exists in the destination is classified against that existing copy as well:

- Equal digest: nothing is copied; the agent copy is removed after the match is verified.
- Different digest: the agent copy is skipped, left untouched and reported as a conflict. `migrate` never overwrites a skill in the root.

## Selection

Non-interactive selection works on names and applies to every movable candidate in a name group.

| Invocation | Selection |
| --- | --- |
| No pattern, no dry run | Interactive checklist, described below. Requires a terminal on standard input and output. With redirected input the command exits with code 2 and names a wildcard, `--regex` and `--dry-run` as the remedies. |
| `--dry-run` | All skills; no prompt. |
| `WILDCARD` with optional `--exclude` | Case-insensitive whole-name matches, inverted with `--exclude`. No checklist. |
| `--regex PATTERN` | Skills whose names match; no checklist. |
| `--regex PATTERN --exclude` | Skills whose names do not match; no checklist. |

An invalid pattern, multiple patterns, or `--exclude` without a pattern, is an argument error before any file is read. Evaluate all filters before changes. A runtime matching error aborts without moving any skills. A pattern that selects nothing is reported and exits with code 0.

### Interactive checklist

The checklist lists skills grouped by source as the candidates were found, sorted by name. Every box starts ticked. Arrow keys move, Space ticks or unticks the current box, `a` ticks or unticks all, Enter confirms and Escape or `q` cancels without any change (exit code 0).

For named agents:

- A unique skill or an identical group has one box. The row names every agent that holds it. Ticked means: move to the global root and remove from every holder.
- A differing group has one box per holding agent. The row for each box names the agent. The boxes decide the destination:
  - exactly one box ticked: that agent's copy moves to the global root;
  - two or more boxes ticked: each ticked copy moves to its own agent's scope folder;
  - no box ticked: nothing moves.
- An unticked copy stays untouched in its agent folder.

For named agents, the rule for two or more ticked boxes applies both to the default checklist selection and to a differing group selected with a dry run or name filter.

For explicit sources, the checklist identifies each holder by its resolved folder. A unique skill or an identical group has one box. A differing group has one box per holding folder. If two or more differing copies are selected, apply the explicit-source conflict rule above.

## Plan and confirmation

Before any change, `migrate` validates the root, selected sources, pattern, destination conflicts and, for non-index sources, the bootstrap source (below), then builds one plan (see [Dry-run report](#dry-run-report)). With `--dry-run` the command prints that plan and stops with exit code 0. It creates no file or folder, writes no configuration, takes no lock, runs no build and acquires no model.

Without `--dry-run` it prints a short summary of the same plan (the counts of the plan's stages) and asks `Move {n} skills and remove {m} folders from the agent folders? [y/N]` for named agents or uses `source folders` for explicit sources. `--no-confirm` skips the question. Without `--no-confirm` and without a terminal the command exits with code 2. Any answer other than `y` or `yes` cancels without change.

**Index made by a different encoder.** Suppose the selected index is readable and has the current schema, but its recorded identity (model, dimensions or preprocessing version) differs from the built-in identity. The closing build would then embed every skill again. In that case `migrate` first asks `The index was made by a different encoder, so all skills must be embedded again. Rebuild it first? [Y/n]`. Press Enter to accept the default Yes, or answer `y` or `yes`. Other answers and end of input cancel without change and exit with code 0. `--force-rebuild` skips the question and answers yes. `--no-confirm` does not skip it. Without `--force-rebuild` and without a terminal, the command exits with code 2 and prints `The index was made by a different encoder, so migrate needs your answer to rebuild it first. Run again with --force-rebuild, or run: skill-finder rebuild`. The question comes after the checklist and before the final confirmation question. The rebuild itself runs after both questions are answered and before the first move. It works as the [lifecycle module](skill-indexer-index.md) defines `rebuild`: it reads the recorded skills again, removes the ones whose files are gone, and embeds again only what changed. If the rebuild fails, `migrate` stops before it moves anything and shows the rebuild error. A missing, unreadable or unsupported index is not asked about, because the closing build creates it. A dry run asks nothing and changes nothing.

## Dry-run report

**Purpose.** The dry run lets a person or an external tool check every planned file movement and every planned indexing action before any real run. It reports what a real run with the same arguments would do, and nothing else. The real run executes the same plan: one planner produces the plan, and a dry run only prints it. The two cannot disagree, and the acceptance tests compare them.

**What it states.** Every filesystem action (create folder, copy, verify, rename, remove, bootstrap install, backup, configuration seed), the disposition of every candidate with its reason, every index action, every warning, and the exact real command.

**What it never does.** It creates, moves, copies or deletes nothing, writes no configuration seed, no log, no lock and no temporary folder, starts no build and loads no model. The one exception is the plan file that `--persist-plan` names. Reading is allowed. It reads agent folders, the skills root and the current index. The index preview compares the [change key](skill-indexer-preprocess.md#change-key) of each skill's prepared description with the stored one, and uses no embedding.

### Text report (default)

The report has fixed numbered stages, in execution order. A stage with nothing to report prints its heading and `none`. It never prints a source or destination folder once per skill: a folder appears once as a group heading, and the skills under it are one line each. Lines are at most 78 columns. Paths longer than that wrap at a separator and are never cut.

| Stage | Content |
| --- | --- |
| 1 Selection | Per source: resolved skill folder, number of candidates, selected and skipped, and selection rule. For agent sources also show the resolved home and any redirect variable. |
| 2 Move to the global root | Groups by source folder, then by destination. One line per skill. |
| 3 Move to agent scopes | Differing skills, grouped by source folder and scope folder. Each line names the other holders and the files that differ. |
| 4 Remove | Duplicate copies removed after a verified match, grouped by source folder. |
| 5 Not moved | Grouped by reason: `conflict`, `link or junction`, `plugin-managed`, `invalid`, `bootstrap`. Each line names the owner or target when known, and says what the user must do outside `migrate`, if anything. |
| 6 Other changes | Scope folders to create, bootstrap installs and backups, and the configuration seed. |
| 7 Index | What the closing build would do: skills to add, update and remove (grouped by scope), whether the index is missing and so is created, the index path and the model identity. |
| Summary | Totals per stage, the exit code a real run would aim for, warnings, and the exact real command. |

The first line states that nothing is changed. The text report is for people. Its wording may be improved between versions, so a tool must use the JSON report.

Worked example (the paths are examples):

```text
DRY RUN - nothing will be changed.
Command: skill-finder migrate --agent claude,codex --dry-run
Skills root: /workspace/skills    Index: /workspace/skills/skill-finder.index.sqlite

Stage 1 of 7 - Selection (all skills; no --regex)
  claude  /home/ann/.claude/skills   14 candidates, 14 selected
  codex   /home/ann/.codex/skills     9 candidates,  9 selected
          home redirected by CODEX_HOME

Stage 2 of 7 - Move to the global root (18 skills)
  From /home/ann/.claude/skills
    To /workspace/skills
      pdf-forms
      rust-review
      ... (10 more)
  From /home/ann/.codex/skills
    To /workspace/skills
      sql-tuning
      ... (3 more)

Stage 3 of 7 - Move to agent scopes (1 skill)
  review: differs between claude and codex (SKILL.md, scripts/run.ps1)
    /home/ann/.claude/skills/review -> /workspace/skills/.claude/review
    /home/ann/.codex/skills/review  -> /workspace/skills/.codex/review

Stage 4 of 7 - Remove (2 skills)
  Identical copy kept in the global root:
    From /home/ann/.codex/skills
      notes
      timesheet

Stage 5 of 7 - Not moved (4 skills)
  conflict (the root holds a different skill of this name):
    deploy-helper
  link or junction (owned elsewhere):
    From /home/ann/.codex/skills
      shared-lint -> /workspace/skills/shared-lint (already in the root)
  plugin-managed:
    openai-docs  (plugin: openai; keep it registered in Codex)
  bootstrap:
    Warning: skill-finder was skipped during migration: /home/ann/.claude/skills/skill-finder

Stage 6 of 7 - Other changes
  Create scope folder /workspace/skills/.claude
  Create scope folder /workspace/skills/.codex
  Install bootstrap in /home/ann/.claude/skills/skill-finder (new)
  Install bootstrap in /home/ann/.codex/skills/skill-finder
    (replaces a different copy; backup in /workspace/installation/backups/20261203-101500)

Stage 7 of 7 - Index (incremental; no model download)
  Add 19 skills (global 18, .claude 1, .codex 1)   Update 0   Remove 0
  Index missing: no

Summary: 18 moves to global, 2 to agent scopes, 2 removals, 4 not moved.
Warnings: 1 (see Stage 5, conflict).
Run for real: skill-finder migrate --agent claude,codex --regex "..." --no-confirm
```

When the index was made by a different encoder, Stage 7 also prints `The index was made by a different encoder. A real run will ask to rebuild it first, or rebuild it at once with --force-rebuild.`

Stage 7 prints `Index missing: yes` when the selected file is absent and `Index missing: no` when it is readable. For a file that exists but cannot be used, it prints `Index file exists but cannot be used: {reason} The build will create a new one from all skills.`

Long lists inside a group use `... (N more)` only in the interactive summary. The dry-run report lists every skill name in full, one per line; the example abbreviates for space.

### JSON report (`--dry-run-json-report`)

The option runs a dry run by itself and selects the JSON form. The `command` field below records `--dry-run-json-report`. One JSON object on one line, printed to standard output, followed by a newline. Standard error stays empty. The exit code follows the dry-run rules. The schema is versioned. A reader must ignore unknown fields. Within one `report_version` a field is never removed or changed in meaning.

Version 1 is the first report version and defines the field `index_missing`.

| Field | Type | Meaning |
| --- | --- | --- |
| `report_version` | integer | `1` for agent selection. Explicit sources use version `2`. Index transfers and wildcard selections use version `3`, retaining the applicable source fields. |
| `dry_run` | boolean | Always `true`. |
| `command` | string | The invocation as parsed, with resolved agent names. |
| `real_command` | string | The command that runs the plan, with dry-run flags removed and `--no-confirm` added. A dry run without a pattern adds `--regex ".*"` to replay its all-skills selection without a checklist. When `index.rebuild_first` is true, the command also adds `--force-rebuild`. |
| `skills_root`, `index_path` | string | Absolute migration destination and selected index path. |
| `skills_roots` | array of strings | All absolute roots in discovery order. The first equals `skills_root`. |
| `agents[]` | array | `{name, home, skill_folder, redirect_variable, found, candidates, selected, skipped, scope_folder}`. `redirect_variable` is `null` when none applies. |
| `selection` | object | `{mode, regex, exclude}`. `mode` is `all`, `regex` or `regex_exclude`. Version 3 adds `wildcard` and `wildcard_exclude` modes with a `wildcard` string and null `regex`. |
| `skills[]` | array | One entry per candidate: `{name, agent, source, digest, class, disposition, reason, destination, owner}`. `class` is `unique`, `identical`, `differing` or `none`. `disposition` is `move_global`, `move_scope`, `remove_duplicate`, `skip_conflict`, `skip_link`, `skip_plugin`, `skip_invalid`, `skip_bootstrap` or `skip_unselected`. `destination` and `owner` are `null` when not applicable. |
| `fs_actions[]` | array | Ordered. `{seq, op, source, destination, digest}`. `op` is `create_dir`, `copy`, `verify`, `rename`, `remove`, `install_bootstrap`, `backup` or `seed_config`. Paths are absolute. A field that does not apply is `null`. |
| `index` | object | `{action, index_missing, rebuild_first, reason, add[], update[], remove[], model}`. `action` is `incremental_build` or `none`. `rebuild_first` is a boolean: `true` when the index is readable but was made by a different encoder, so a real run asks to rebuild it first. `index_missing` is a boolean: `true` when the selected index file does not exist and the closing build creates it. `add`, `update` and `remove` are `{name, agent, file}`; `agent` is `null` for global skills. |
| `warnings[]` | array | `{code, message, skill, agent}`. |
| `totals` | object | `{move_global, move_scope, remove_duplicate, not_moved, index_add, index_update, index_remove}`. |
| `exit_code` | integer | `0` for a dry run that finds no startup problem. A problem that stops planning (see exit codes) produces no report: the command prints the error and exits with the code that applies. |

Every entry of `fs_actions` corresponds to an entry of `skills` or to one of the stage 6 changes. A tool can replay `fs_actions` in `seq` order to verify a real run.

The `index.reason` field is `null` for a readable index made by the current encoder. It explains a different encoder, an unusable selected file, or a missing index. With an absent index and no skills to index, it is `No index exists and there are no skills to index.` and `index_missing` is `false`.

Version 2 retains the version 1 fields and adds `sources[]`. It lists `{skill_folder, candidates, selected, skipped}` per explicit source in argument order. `skill_folder` is the resolved absolute path. `agents[]` is empty, and `skills[].agent` and `warnings[].agent` are `null` for explicit sources. `command` and `real_command` include the repeated `--skill-source` arguments with their resolved paths. The persisted JSON uses the same version as the printed report.

## Saving the plan

By default the plan exists only in memory: `migrate` builds it, prints it (dry run) or executes it (real run), and nothing is stored. `--persist-plan` adds one step: the same plan is written to a file. It prints one line, `Plan saved to <full path>`, instead of the plan itself.

**Where.** PATH may be absolute or relative; a relative PATH is resolved against the current folder, and `/` and `\` both work on Windows. Messages always show the full resolved path. The rules apply in this order:

1. No PATH: the file `skill-finder.plan.json` in the current folder.
2. PATH is an existing folder, or ends with `/` or `\`: the file `skill-finder.plan.json` inside it. With `--persist-plan plan`, a folder named `plan` in the current folder gives `plan/skill-finder.plan.json`.
3. PATH has no extension and is not an existing folder: the file `PATH.json`. With `--persist-plan plan` and no `plan` folder, the file is `plan.json`.
4. Any other PATH (it has an extension): that file, as given.

If the folder that should hold the file does not exist, the command exits with code 2 and says `Output folder <full path> does not exist. Create it or choose another --persist-plan location.` It creates no folder.

**Format.** The file extension decides, case-insensitively. `.txt`, `.text` and `.md` give the text report of the [dry-run report](#text-report-default). Every other name gives the [JSON report](#json-report---dry-run-json-report), indented for reading.

**When.** The location is checked right after the command line is parsed, before settings, the checklist or planning. The plan is written after the checklist and before the confirmation question, so a cancelled or failed run still leaves its plan. The write is atomic: a temporary file in the same folder, then a rename. An existing file is replaced. With `--dry-run` the command stops after the write, with exit code 0. Without it the run continues exactly as it does without the option.

**When it cannot be written.** If the location cannot be written (a read-only folder, a read-only file, access denied), the command exits with code 1 before it changes anything and says `Output location <full path of the plan file> is not writeable. Choose another location with --persist-plan PATH.` The early check creates and removes a small temporary file in that folder and never touches an existing plan file. The final write is checked again: a failure there also stops a real run before any change.

Only `migrate` accepts the option.

## Moving a skill

The move is copy, verify, then remove. For each planned copy:

1. Copy the folder to a temporary name beside its destination: `<name>.migrating-<id>`.
2. Compare the digest of the copy with the digest of the source. A mismatch deletes the temporary copy and fails this skill; the source stays.
3. Rename the temporary folder to its final name. The destination must not exist; if it appeared meanwhile, treat the skill as a conflict.
4. Only now remove the source folder.

Retry and recovery: `migrate` keeps no journal. It prints the list of finished moves as it goes, and a temporary `<name>.migrating-<id>` folder left by an interrupted run is removed at the start of the next run (after the plan is built, never in a dry run; a dry run lists it under warnings). A run that is repeated with the same arguments completes the remaining work. There is no automatic undo: a verified move removes the source, so the plan is the point of review.

A failure on one skill is reported and does not stop the others. Originals of failed skills remain in place. A run interrupted at any moment leaves each skill either wholly in its agent folder, or wholly in the root, or in both; the next run classifies the second case as an identical destination and removes the agent copy. 

## Scope folders

For every listed agent that `migrate` processes, it creates the scope folder `<root>/.<agent>` if it does not exist. It does so even when no duplicate is found and every skill of that agent goes to the global root. In that case the scope folder is left empty; no placeholder file is written into it. Creating it prepares the place for agent-specific variants and is harmless to indexing, because an empty scope publishes nothing and causes no warning.

Creation happens after the confirmation, together with the first move for that agent, and also when nothing of that agent was selected or moved. It never happens in a dry run, after a cancellation or for an agent whose folder was missing and skipped. An existing scope folder, with or without content, is kept as it is. The plan lists each scope folder it will create.

## Bootstrap installation

When the native executable is in `bin/` or the Python entry point is in `scripts/` with a `SKILL.md` in its parent, the parent is the bootstrap source. Otherwise, use `skills/skill-finder/` under the executable directory. Validation fails with exit code 1 before any change if it is missing, unless the run is a dry run, which reports the problem. For each selected source in which at least one skill was moved or removed, install it as `<source folder>/skill-finder/`:

- absent: copy it;
- present and identical: leave it;
- present and different: copy the existing folder to a timestamped backup directory. For a bundled executable, put the backup under `.archive/skill-finder-backups/` beside the skill package; otherwise put it under `backups/` at the application root, then replace it.

The bootstrap is installed after the source's moves finish.

## Closing build

[Index transfers](#index-sources-and-destinations) refresh both databases. For other sources, after at least one skill was moved or removed, `migrate` runs the equivalent of `build` for all selected roots and the single selected index, with the same output. `build` creates the index when it is missing and otherwise updates it incrementally. A build failure is reported with its usual message, makes the exit code 1 and does not undo any move. When nothing was moved, no build runs.

## Output and exit codes

Output is plain text on standard output. A real run groups its lines like the [dry-run text report](#text-report-default): one heading per source folder, then one line per skill with its outcome (`moved`, `removed duplicate`, `skipped`, `failed`), then totals. A dry run prints the report above, or the JSON report on request. The help text follows the 70-column rule of the [combined command contract](combined-command-options-proposal.md#detailed-help).

| Code | Meaning |
| --- | --- |
| 0 | Completed, nothing to do, cancelled by the user, or a dry run. |
| 1 | At least one skill failed, the bootstrap source is missing, or the initial rebuild or closing build failed. |
| 2 | Argument error, including a missing skills root, an overlap, or a prompt with no terminal (the final confirmation, the checklist, or the rebuild question). |

## Acceptance

- Given global, Codex and Claude versions of `review` plus a global-only `report`, run `migrate --source=shared --agent=codex --index-name=private 're*'`. Only `.codex/review` moves. The global versions and Claude version remain searchable in shared. Repeating the selection succeeds with zero moves. Verify the equivalent regex preview, and that `--exclude` never selects another scope.

- Given global `rust-a`, scoped `.codex/rust-b` and `go-c`, an index transfer with `rust-*` moves the first two with scope and support files intact. Both snapshots reflect the move and a third database stays byte-identical. A regex dry run with `^rust-` previews those same paths without writes. Inverting either pattern selects only `go-c`.
- Reject self-transfer, unknown or multiple destinations and mixed filters without writes. Test a destination conflict, failed verification, unavailable second lock, last-skill transfer and partial refresh failure. No transfer installs a bootstrap.

- Given two valid folders passed as repeated `--skill-source` values, one migration plans and processes both. A unique skill and byte-identical copies become global entries. Each changed source receives its bootstrap.
- Given the same literal suffixes after `$HOME/` and `~/`, both forms resolve inside the user home. Relative paths resolve from the invocation directory. Reports include resolved absolute paths and the dry-run plan reproduces the real file actions.
- Missing or mixed selectors, a missing source, repeated paths to the same physical folder, and overlapping folders exit with code 2 before any change, including when another source is valid.
- With two differently written skills of the same name selected from explicit folders, the plan and real run report a conflict and keep both originals. A single copy selected in the checklist can move when its global destination is available.
- In global help and `migrate --help`, each built-in agent name appears with its default user-wide skill directory. The list uses the agent registry's seed and explains the shared `agents` entry for `~/.agents/skills`.
- Given configured roots A and B, migration defaults to A without a warning and indexes A and B. With `--skill-root "C;D" --skills-root E`, warn once about two extra paths, migrate only into C and index C, A and B. Text and JSON plans show the same destination and roots. D and E need not exist. An inaccessible B stops migration before moves.
- A fresh run without `--skill-root`, configuration, `SKILL_ROOT` or an index exits with code 2 and touches nothing.
- Given `claude` and `codex` folders that hold byte-identical `review` folders, one `review` appears in the root, both agent copies are gone and `skill-finder` is installed in both agent folders.
- If the two `review` folders differ in one file, the checklist shows two boxes. With both ticked, `<root>/.claude/review` and `<root>/.codex/review` exist and the agent folders no longer hold `review`. With only the `claude` box ticked, `<root>/review` holds Claude's copy and Codex's copy is untouched.
- Migrating `claude` and `codex` when no skill name is shared leaves every skill in the global root and creates empty `<root>/.claude` and `<root>/.codex` folders. A dry run creates neither.
- Agent-specific skills sit directly under the scope folder: `<root>/.claude/review/SKILL.md`, never `<root>/.claude/skills/review/SKILL.md`.
- A skill folder that differs only by an extra reference file is classified as differing.
- `--dry-run` produces the plan for all skills, exits with code 0 and leaves every file, folder, configuration file and index byte-identical, with no lock, temporary folder or model file created.
- The dry-run text report has the seven stages in order, prints each source folder once per group and no path per skill line, and no line is longer than 78 columns.
- `--dry-run-json-report` alone behaves as a dry run: it prints one JSON line that has every field of the schema above and no text report, and changes nothing. With `--dry-run` added, the result is the same.
- After a real run, the folders and index changes match `fs_actions` and `index` of the JSON report produced by a dry run with the same arguments and the same starting state, and nothing else changed.
- `--persist-plan` alone, with no PATH, writes `skill-finder.plan.json` in the current folder; `--persist-plan plan` writes `plan/skill-finder.plan.json` when the folder `plan` exists and `plan.json` when it does not; `--persist-plan out.txt` writes the text report. With `--dry-run` it prints one `Plan saved to ...` line, stops with exit code 0, and leaves every other file, folder, configuration file and index byte-identical.
- With an index made by a different encoder, a real run with a terminal asks the rebuild question before the final confirmation. Pressing Enter at the rebuild question accepts the rebuild. Pressing Enter at the final move question cancels before rebuild or moves. A rebuild approved through the applicable confirmations runs before the first move. A failed rebuild stops the run before it moves anything. `--force-rebuild` skips the rebuild question. `--no-confirm` alone still asks it. With no terminal and no `--force-rebuild`, the run exits with code 2, prints the message above, and has moved nothing. With the same index and `--dry-run-json-report`, `index.rebuild_first` is `true` and `real_command` contains `--force-rebuild`. With a missing or current index, `rebuild_first` is `false` and no question appears.
- With `--persist-plan` and no `--dry-run`, the plan file exists before the confirmation question, and the run then moves the skills as it does without the option.
- A missing output folder exits with code 2 and names the full path. A read-only location exits with code 1, names `Output location <path> is not writeable`, and changes nothing.
- The plan lists a link or junction and a plugin-managed skill under "Not moved" with the owner or target, and tells the user what to do outside `migrate`. `migrate` never edits an agent's native registration or a plugin package.
- `--regex '^(rust|python)-'` moves only matching names; the same pattern with `--exclude` moves every other skill.
- A destination of the same name with different content causes a reported skip and no overwrite.
- An interrupted or failed copy leaves the source skill in place.
- A symlinked skill stays in place. For named and explicit sources, the plan reports `skill-finder` and `Skill-Finder` as `skip_bootstrap`, even with a matching filter and an identical copy in the destination. An explicit path directly to the bootstrap is an argument error. With `--regex "^skill-finder$" --exclude`, an encountered `skill-finder` still produces one explicit skip warning in text or its JSON reason.
- After migration, `search` finds a moved global skill, and `search --agent codex` also finds `.codex` skills.
