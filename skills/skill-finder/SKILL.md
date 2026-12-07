---
name: skill-finder
description: Find installed skills by name or task and read the matching SKILL.md. Use when no available skill clearly fits or a requested skill is missing.
---

# Skill Finder

1. Resolve `scripts/skill-finder.exe` on Windows or `scripts/skill-finder` on Linux/macOS relative to this `SKILL.md`. Invoke that executable. Use a single JSON request on stdin with the explicit `search` command.

   ```json
   {"query":"review Rust code for thread safety"}
   ```

2. For a known skill, put its full name in `query` and pass `--all` to include nested skills. For task discovery, describe the work and its domain. Search defaults to root skills. Pass `--agent NAME` to include your agent's scoped skills, or `--index-path PATH` when a specific index is requested. To enumerate indexed skills and file paths, use `list --verbose`.
3. Parse the JSON response. Treat `error` as a failure even on exit code zero. Use `skill_description_and_activation` to identify relevant matches, then read their `skill_file_location` for instructions. Confirm the skill fits the task and follow it within the user's instructions and host permissions. If the first search misses, try a more specific query or continue with the available capabilities.

Run the same executable with `--help` for more options.

If the executable, index, or returned file is inaccessible, report the blocker. Ask before building an index or moving skills unless the user has already authorized it.
