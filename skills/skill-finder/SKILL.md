---
name: skill-finder
description: Proactively discover specialised skills that could improve the quality, accuracy or efficiency of answering a question or completing a task. Use before starting work whenever additional expertise, tools, established workflows or validation methods may help, even when an available skill already fits or the task can be completed without one. Search by task description, broader topic or skill name. Always use when a requested skill is missing from context.
---

# Skill Finder

## Search

Resolve the launcher relative to this file. Use `bin/skill-finder.exe` on Windows, `bin/skill-finder` on Linux or macOS, or `python scripts/skill-finder.py` with installed dependencies when needed or required by host policy.

1. Describe the task and its broader topic in at least six words. If the best skill is unclear, first run `list --verbose` and filter the output locally for relevant entries. Keep the full catalogue out of context.
2. Send one JSON request on stdin to `search --all` to include nested skills. For discovery, send just the task object. For a requested skill, send two queries in one array, exact name first and task description second.

   ```json
   [{"query":"skill-creator"},{"query":"improve activation instructions for a Codex skill"}]
   ```

3. Read the single `results` list. Batch searches merge matches by file. Treat JSON `error` as failure even on exit code zero. Compare `skill_description_and_activation` and `index_name` when present. Read only the relevant files at `skill_file_location` and follow them within user instructions and host permissions. If needed, refine the query or continue with available capabilities. Report inaccessible resources.

Search spans all configured indexes by default. Focus it with `--index-name NAME[,NAME...]` or `--index-path PATH` for one database. Add `--agent NAME` to include agent-scoped skills.

## Other operations

For listing beyond routine discovery, stats, build, rebuild, migration, configuration or installation, run the launcher with `--help` and read only the relevant README section (adjacent when installed, repository root in a checkout). Use the platform installer from a checkout or copy the entire installed package.

Separate named indexes can target different skill roots and database paths. For sync conflicts, keep affected skill folders, including their executables, outside the synced tree. Moving only the database leaves those files in sync scope.

Build and rebuild default to all configured indexes. Confirm scope before changes. Obtain authorization before building, rebuilding or moving skills. Preview migrations with `--dry-run`, exclude the skill-finder bootstrap and keep it installed locally. Never retry a failed build, rebuild or migration automatically with another runtime.
