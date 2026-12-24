---
name: skill-finder
description: Find installed skills by name or task and read the matching SKILL.md. Use when no available skill clearly fits or a requested skill is missing.
---

# Skill Finder

For installation or configuration questions, consult the adjacent `README.md`. When installing from a checkout, use the platform installer so the repository README accompanies this file. When copying an installed package, include the whole folder.

1. Choose an installed runtime that the host permits before invoking any command. Resolve paths relative to this `SKILL.md`. Use `bin/skill-finder.exe` on Windows, `bin/skill-finder` for a native Linux/macOS build, or `python scripts/skill-finder.py` with the environment containing the installed dependencies. On hosts that disallow supplied executables, select Python. If dependencies are missing, report the remedy `python -m pip install -r scripts/requirements.txt` from this folder. Never automatically retry a failed build, rebuild or migration with another runtime. Use a single JSON request on stdin with the explicit `search` command.

   ```json
   {"query":"review Rust code for thread safety"}
   ```

2. For a known skill, put its full name in `query` and pass `--all` to include nested skills. For task discovery, describe the work and its domain. Search defaults to root skills. Pass `--agent NAME` to include your agent's scoped skills, and use `--index-name NAME[,NAME...]` for named collections or `--index-path PATH` for one database. Otherwise search spans all configured indexes. Check each result’s `index_name` when present. To enumerate indexed skills and file paths, use `list --verbose`.
3. Parse the JSON response. Treat `error` as a failure even on exit code zero. Use `skill_description_and_activation` to identify relevant matches, then read their `skill_file_location` for instructions. Confirm the skill fits the task and follow it within the user's instructions and host permissions. If the first search misses, try a more specific query or continue with the available capabilities.

Run the same launcher with `--help` for more options.

If the launcher, index, or returned file is inaccessible, report the blocker. Ask before building an index or moving skills unless the user has already authorized it.
