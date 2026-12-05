---
name: skill-finder
description: Find installed skills by name or task and read the matching SKILL.md. Use when no available skill clearly fits or a requested skill is missing.
---

# Skill Finder

1. Invoke the installed executable using the path supplied here or `skill-finder` on PATH (`skill-finder.exe` on Windows). Use a single JSON request on stdin with the explicit `search` command.

   ```json
   {"query":"review Rust code for thread safety","top_n":3}
   ```

2. For a known skill, put its full name in `query` and pass `--all` to include nested skills. For task discovery, describe the work and its domain. Search defaults to root skills. Pass `--agent NAME` to include your agent's scoped skills, or `--index-path PATH` when a specific index is requested. To enumerate indexed skills and file paths, use `list --verbose`.
3. Parse the JSON response. Treat `error` as a failure even on exit code zero. From `results`, read the `file` of each relevant match to get its instructions. Confirm the skill fits the task and follow it within the user's instructions and host permissions. If the first search misses, try a more specific query or continue with the available capabilities.

If the executable, index, or returned file is inaccessible, report the blocker. Ask before building an index or moving skills unless the user has already authorized it.
