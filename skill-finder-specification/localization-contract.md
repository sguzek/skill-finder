# Localization contract

## Purpose

This contract defines the **utility language**: the language of the text that `skill-finder` shows to a person (results of commands, errors, warnings, help, prompts and log messages). It covers interface text only. It is not the language of skills. The **description language** is the language in which skill descriptions and search queries are written. The utility language never changes search results, and the contract does not translate skill names or skill descriptions. Translation of skill text is a separate feature that the [configuration contract](config-contract.md#supported-agents) reserves for a later version.

The global help and every command's help state that [semantic search](skill-finder-search.md#production-retrieval-method) supports matching queries and descriptions written in different languages.

## Language choice

The utility chooses one language for each invocation. Apply the following sources from highest to lowest priority. Use the first source that supplies a usable value.

| Priority | Source | Notes |
| --- | --- | --- |
| 1 | `language` in the `[output]` section of the configuration | A language code or `auto`. |
| 2 | Operating-system locale | The default locale of the user on Windows. Other systems give no answer, because the utility reads no locale environment variable (`LC_ALL`, `LC_MESSAGES`, `LANG`). |
| 3 | `en` | English. |

There is no command-line option and no dedicated environment variable for the language.

The values `auto`, `C` and `POSIX` mean no preference, so the utility uses the next source. A blank assignment resets the language to automatic detection from the operating-system locale, overriding lower configuration files. A quoted empty string supplies no language preference. A code such as `pl_PL.UTF-8` or `pl-PL` selects the language `pl`.

A configured language (priority 1) that has no catalogue falls back to English. Every command except `search` prints one warning for the invocation. `search` falls back silently, because it never writes to standard error. A locale from the operating system (priority 2) that has no catalogue falls back to English without a warning. The warning goes to standard error for commands that write JSON, so standard output stays valid JSON.

The utility reads the command line before the configuration. The language from `output.language` therefore applies once the configuration is loaded. Help text, command-line errors and errors raised while the configuration loads use the operating-system locale, then English. This keeps `--help` working when the configuration file is damaged.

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

Changing the utility language leaves the search inputs and ranking unchanged.

## Catalogue layout

All interface text of one language is in one Fluent file, `skill-finder.<code>.ftl`, for example `skill-finder.en.ftl`. The folder is `src/skill-finder/locales`. Only the English file ships: the build embeds `skill-finder.en.ftl` in the executable. English is the source of truth, and `build.rs` generates the identifier constants from it. The program reads text through identifiers and never from literal strings.

Other languages are not shipped. A translation sits in `src/skill-finder/translations/skill-finder.<code>.ftl`, which the build ignores. The repository keeps Polish there as a worked example and for the plural-form tests.

Rules for identifiers:

- An identifier has the form `<module>-<meaning>` in kebab-case, where `<module>` names the Rust source file that uses the message, for example `main-answer-yes`. The prefix only groups messages inside the single file; the file has one `## <module>` heading above each group.
- The meaning names the purpose of the message. Never derive it from the English words.
- A translation keeps the identifiers and the `$variables` of the English message and changes only the text.

Rules for translators:

- Write a literal `{` as `{ "{" }`.
- Write a plural message as a select expression with the variants `[one]`, `[few]`, `[many]` and `*[other]`, as the language requires. Put each variant on its own line.

## Fallback

A message that is missing in the selected language falls back to the English message. A message that is missing in English too is shown as its identifier. A missing message never stops the program.

## Override folder

A folder `locales` at the application root adds or replaces messages at run time. A file `skill-finder.<code>.ftl` (any `*.<code>.ftl` is read) in that folder replaces the embedded messages with the same identifiers for that language and may add messages. A language that has files only in this folder counts as available. A new language therefore needs no rebuild.

## Adding a language

1. Copy `locales/skill-finder.en.ftl` to `skill-finder.<code>.ftl`, where `<code>` is the language code, for example `pl`.
2. Translate the values only. Keep the identifiers and the `$variables`.
3. Put the file in a `locales` folder at the application root. No rebuild is needed. To keep it in the repository, put it in `src/skill-finder/translations`.
4. Set `language = "<code>"` in the `[output]` section of `skill-finder.toml` and run a command to check the text.
5. Run the parity test: `cargo test --test i18n_parity`. It checks each catalogue in `locales` and `translations` against English: the same identifiers and `$variables`. A partial language is allowed to omit messages; those messages use English.

## Answer words

A confirmation prompt accepts `y` and `yes` in every language. It also accepts the words in the catalogue message `main-answer-yes`, separated by spaces. A translation lists its own words there. Comparison ignores case and surrounding white space.

## Log text

The message text of a log record is localized. The record layout, the level names and the build markers are not.

## Acceptance conditions

- With English selected, the output is identical to the output before localization.
- A language switch needs no code change: one new catalogue file is enough.
- Only the English catalogue ships in the executable and in the release package.
- A message missing in the selected language appears in English, and a message missing everywhere appears as its identifier.
- A configured unavailable language gives one warning and English output. An unavailable operating-system locale gives English output without a warning.
- `--lang` and `SKILL_FINDER_LANG` are not supported. `output.language` takes priority over the operating-system locale.
- Global help and every command's help state that semantic search supports matching queries and descriptions written in different languages.
- A test fails when a language lacks an identifier or a `$variable` that English has.
- A test fails when new user-facing text is hard-coded in the source.
