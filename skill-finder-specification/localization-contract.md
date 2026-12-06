# Localization contract

## Purpose

This contract defines the language of the text that `skill-finder` shows to a person: results of commands, errors, warnings, help, prompts and log messages. It covers interface text only. It does not translate skill names or skill descriptions, and it does not change search results. Translation of skill text is a separate feature that the [configuration contract](config-contract.md#supported-agents) reserves for a later version.

## Language choice

The utility chooses one language for each invocation. Apply the following sources from highest to lowest priority. Use the first source that supplies a usable value.

| Priority | Source | Notes |
| --- | --- | --- |
| 1 | `--lang CODE` or `--lang=CODE` | All commands. Repeating it with a different value is an argument error. |
| 2 | Environment variable `SKILL_FINDER_LANG` | A language code. |
| 3 | `language` in the `[output]` section of the configuration | A language code or `auto`. |
| 4 | Operating-system locale | `LC_ALL`, `LC_MESSAGES`, then `LANG`; on Windows, the default locale of the user. |
| 5 | `en` | English. |

The values `auto`, `C`, `POSIX` and an empty value mean no preference, so the utility uses the next source. A code such as `pl_PL.UTF-8` or `pl-PL` selects the language `pl`.

An explicit choice (priorities 1 to 3) that has no catalogue falls back to English and prints one warning for the invocation. A locale from the operating system (priority 4) that has no catalogue falls back to English without a warning. The warning goes to standard error for commands that write JSON, so standard output stays valid JSON.

## What is translated

- Messages of every command, including results, errors, warnings, prompts, reports and checklists.
- Help text.
- The message text of log records.

## What is not translated

These items are stable contracts. Their text is the same in every language.

- Command names, option names and the usage patterns in help text.
- Configuration keys and section names.
- JSON protocol fields and values, such as `query`, `top_n` and `skill_search`.
- The layout of log records and their markers: `INFO`, `WARN`, `ERROR`, and `[INFO] BUILD START`, `BUILD COMPLETE`, `BUILD FAILED`.
- Text stored in the shared index file.
- Skill names and skill descriptions.
- SQL.
- Dates and times, which stay in RFC 3339 form.

Skill search quality does not depend on the interface language. The encoder is English-focused and skill text is not translated.

## Catalogue layout

All interface text is in Fluent files in the source folder `src/skill-finder/locales`. There is one file for each Rust source file and each language, named `<source>.<code>.ftl`, for example `search.en.ftl` and `search.pl.ftl`. The English files `*.en.ftl` are the source of truth. The build embeds every file in the executable, and `build.rs` generates the identifier constants from the English files. The program reads text through identifiers and never from literal strings.

Rules for identifiers:

- An identifier has the form `<source-file-stem>-<meaning>` in kebab-case, for example `main-answer-yes`.
- The meaning names the purpose of the message. Never derive it from the English words.
- A translation keeps the identifiers and the `$variables` of the English message and changes only the text.

Rules for translators:

- Write a literal `{` as `{ "{" }`.
- Write a plural message as a select expression with the variants `[one]`, `[few]`, `[many]` and `*[other]`, as the language requires. Put each variant on its own line.

## Fallback

A message that is missing in the selected language falls back to the English message. A message that is missing in English too is shown as its identifier. A missing message never stops the program.

## Override folder

A folder `locales` in the directory of the executable adds or replaces messages at run time. A file `*.<code>.ftl` in that folder replaces the embedded messages with the same identifiers for that language and may add messages. A language that has files only in this folder counts as available. A new language therefore needs no rebuild.

## Adding a language

1. Copy each `locales/*.en.ftl` file to `*.<code>.ftl`, where `<code>` is the language code, for example `pl`.
2. Translate the values only. Keep the identifiers and the `$variables`.
3. Put the files in `src/skill-finder/locales` and rebuild, or put them in a `locales` folder beside the executable.
4. Run the command with `--lang <code>` to check the text.
5. Run the parity test: `cargo test --test i18n_parity`. It checks that each language has the same identifiers and `$variables` as English. A partial language is allowed to omit messages; those messages use English.

## Answer words

A confirmation prompt accepts `y` and `yes` in every language. It also accepts the words in the catalogue message `main-answer-yes`, separated by spaces. A translation lists its own words there. Comparison ignores case and surrounding white space.

## Log text

The message text of a log record is localized. The record layout, the level names and the build markers are not.

## Acceptance conditions

- With English selected, the output is identical to the output before localization.
- A language switch needs no code change: a new set of catalogue files is enough.
- A message missing in the selected language appears in English, and a message missing everywhere appears as its identifier.
- An explicit choice of an unavailable language gives one warning and English output. An unavailable operating-system locale gives English output without a warning.
- `--lang` is accepted by every command and takes priority over `SKILL_FINDER_LANG`, `output.language` and the operating-system locale, in that order.
- A test fails when a language lacks an identifier or a `$variable` that English has.
- A test fails when new user-facing text is hard-coded in the source.
