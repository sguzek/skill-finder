//! Golden tests: the exact English text of the messages of the entry point, the command-line
//! parser, the request orchestration, the checklist, the configuration and the encoder.

use skill_finder::i18n::{Arg, msg, render};

type Case<'a> = (&'a str, Vec<(&'a str, Arg)>, &'a str);

fn s(value: &str) -> Arg {
    Arg::from(value)
}

#[test]
fn messages_without_arguments() {
    let cases: &[(&str, &str)] = &[
        (
            msg::MAIN_INTERNAL_FAILURE,
            "The utility stopped because an internal dependency failed. Check the configuration and selected index, then retry the command.",
        ),
        (
            msg::MAIN_EXECUTABLE_UNKNOWN,
            "The utility cannot determine its executable location. Check executable access and retry the command.",
        ),
        (
            msg::MAIN_CURRENT_FOLDER_UNREADABLE,
            "The current folder cannot be read. Run the command from an accessible folder, or give a full --persist-plan path.",
        ),
        (
            msg::MAIN_TERMINAL_NEEDED,
            "Migrate needs a terminal to show its checklist, and redirected input is never read. Run it in a terminal, or add --regex PATTERN to select skills by name, or add --dry-run to preview the plan.",
        ),
        (msg::MAIN_CANCELLED, "Cancelled. Nothing was changed."),
        (
            msg::MAIN_CONFIRM_TERMINAL_NEEDED,
            "Migrate needs a terminal to ask for confirmation. Run it in a terminal, or add --no-confirm.",
        ),
        (
            msg::MAIN_STDIN_NOT_UTF8,
            "The request on standard input cannot be read as UTF-8 text. Send one UTF-8 JSON object with a query field.",
        ),
        (
            msg::CLI_IMPLICIT_SEARCH_OPTIONS,
            "Options need an explicit command. Run `skill-finder search` for search options, or choose build, rebuild, list, stats, migrate.",
        ),
        (
            msg::CLI_EXCLUDE_NEEDS_REGEX,
            "The --exclude option reverses --regex. Add --regex PATTERN, or remove --exclude, and run the command again.",
        ),
        (
            msg::CLI_LIST_ONE_PATTERN,
            "List accepts one wildcard pattern. Quote a multiword pattern and remove extra arguments.",
        ),
        (
            msg::CLI_PERSIST_PLAN_CONFLICT,
            "The `--persist-plan` option was given twice with different locations. Keep one location and run the command again.",
        ),
        (
            msg::CLI_AGENT_TWICE,
            "The --agent option was given twice. Give it once; for migrate, separate names with commas, for example --agent claude,codex.",
        ),
        (
            msg::CLI_AGENT_NAMES_INVALID,
            "The --agent option needs agent names without spaces or empty entries, such as claude or claude,codex.",
        ),
        (
            msg::CLI_REGEX_CONFLICT,
            "Only one --regex expression is accepted. Remove the conflicting filter and retry.",
        ),
        (
            msg::CLI_SCOPE_CONFLICT,
            "The --root-only and --all options conflict. Keep one visibility option and retry.",
        ),
        (
            msg::CLI_DESCRIPTION_CONFLICT,
            "The `--description` value conflicts with the earlier value. Keep one description and run the command again.",
        ),
        (
            msg::CLI_DIRECTORY_UNRESOLVED,
            "The invocation directory cannot be resolved. Run the command from an accessible directory.",
        ),
        (
            msg::CLI_SKILL_SOURCE_MISSING,
            "The --skill-source option needs a path. Supply an existing readable skill directory.",
        ),
        (
            msg::APP_NO_SEARCH_ENTRIES,
            "The request contains no search entries. Add a query and try again.",
        ),
        (
            msg::APP_RESULTS_NOT_SERIALIZABLE,
            "The search results cannot be serialized. Check the published index and run: skill-finder build",
        ),
        (
            msg::APP_RANKED_SKILL_UNMATCHED,
            "A ranked skill could not be matched to its indexed record. Rebuild the index by running: skill-finder build",
        ),
        (
            msg::CHECKLIST_HELP,
            "Choose skills to move. Up/Down move, Space ticks, a ticks all, Enter confirms, Esc or q cancels.",
        ),
        (
            msg::CONFIG_MAX_RESULTS_INVALID,
            "output.max_results_default must be an integer from 1 to 100. Set it to a value in that range in skill-finder.toml or skill-finder.local.toml.",
        ),
        (
            msg::CONFIG_LANGUAGE_INVALID,
            "output.language must be a string. Set it to \"auto\" or a language code such as \"en\" in skill-finder.toml or skill-finder.local.toml.",
        ),
        (
            msg::CONFIG_ROOT_NOT_TABLE,
            "The configuration root must be a TOML table. Correct skill-finder.toml or skill-finder.local.toml.",
        ),
        (
            msg::CONFIG_SKILLS_NOT_TABLE,
            "skills must be a table. Correct that section in the selected configuration file.",
        ),
        (
            msg::SETTINGS_FOLDER_UNKNOWN,
            "Cannot determine the configuration folder from the binary path. Check the executable path and run the utility again.",
        ),
        (
            msg::SETTINGS_SKILL_ROOT_EMPTY,
            "SKILL_ROOT is empty. Set it to an accessible skills folder or unset the variable.",
        ),
        (
            msg::SETTINGS_ROOT_NOT_TABLE,
            "The configuration root must be a TOML table. Correct the selected configuration file.",
        ),
        (
            msg::SETTINGS_INDEX_PATH_EMPTY,
            "index.path is empty. Set it to an index file path in the selected configuration file, or remove the setting to use the default.",
        ),
        (
            msg::SETTINGS_CLI_PATH_UNRESOLVED,
            "Cannot resolve a command-line path from the invocation directory. Check the current folder and run the utility again.",
        ),
        (
            msg::EMBED_QUERY_FAILED,
            "The local model failed to embed the query. Check the cached model files in the models directory beside the selected index.",
        ),
    ];
    for &(id, expected) in cases {
        assert_eq!(render(id, &[]), expected, "{id}");
    }
    assert_eq!(
        render(msg::EMBED_TOKENIZER_FAILED, &[]),
        "The local tokenizer could not process the query. Check the cached model files in the models directory beside the selected index."
    );
    assert_eq!(
        render(msg::GRANITE_RUNTIME_PATH_MISSING, &[]),
        "The ONNX Runtime DLL path is unavailable. Set ORT_DYLIB_PATH or place onnxruntime.dll beside the executable."
    );
    assert_eq!(render(msg::MAIN_ANSWER_YES, &[]), "y yes");
}

#[test]
fn messages_with_arguments() {
    let cases: Vec<Case> = vec![
        (
            msg::MAIN_FAILED,
            vec![("message", s("boom"))],
            "Failed: boom",
        ),
        (
            msg::MAIN_WARNING,
            vec![("message", s("careful"))],
            "Warning: careful",
        ),
        (
            msg::MAIN_AGENTS_NOT_SAVED,
            vec![("error", s("denied"))],
            "Warning: the default agent list was not saved to the configuration. denied",
        ),
        (
            msg::MAIN_PLAN_SAVED,
            vec![("path", s("a/b.json"))],
            "Plan saved to a/b.json",
        ),
        (
            msg::MAIN_CHECKLIST_TERMINAL_FAILED,
            vec![("error", s("io"))],
            "The checklist could not use the terminal: io. Use --regex or --dry-run instead.",
        ),
        (
            msg::MAIN_ANSWER_UNREADABLE,
            vec![("error", s("io"))],
            "The answer could not be read: io.",
        ),
        (
            msg::MAIN_REBUILD_QUESTION,
            vec![],
            "The index was made by a different encoder, so all skills must be embedded again. Rebuild it first? [Y/n]",
        ),
        (
            msg::MAIN_REBUILD_NEEDS_ANSWER,
            vec![],
            "The index was made by a different encoder, so migrate needs your answer to rebuild it first. Run again with --force-rebuild, or run: skill-finder rebuild",
        ),
        (
            msg::MAIN_MOVE_QUESTION_AGENTS,
            vec![
                ("moves", Arg::from(3_usize)),
                ("folders", Arg::from(5_usize)),
            ],
            "Move 3 skills and remove 5 folders from the agent folders? [y/N]",
        ),
        (
            msg::MAIN_MOVE_QUESTION_SOURCES,
            vec![
                ("moves", Arg::from(1_usize)),
                ("folders", Arg::from(0_usize)),
            ],
            "Move 1 skills and remove 0 folders from the source folders? [y/N]",
        ),
        (
            msg::CLI_POSITIONAL_NOT_ACCEPTED,
            vec![("command", s("build"))],
            "The `build` command does not accept positional arguments here. Run `skill-finder build --help` for its options.",
        ),
        (
            msg::CLI_OPTION_NO_VALUE,
            vec![("option", s("--all"))],
            "The `--all` option does not take a value. Remove the value and run the command again.",
        ),
        (
            msg::CLI_OPTION_AMBIGUOUS,
            vec![
                ("option", s("--r")),
                ("command", s("list")),
                ("names", s("--regex, --root-only")),
            ],
            "The option `--r` is ambiguous for `list`. Use one of these full option names: --regex, --root-only.",
        ),
        (
            msg::CLI_OPTION_UNSUPPORTED_ANYWHERE,
            vec![("option", s("--bogus")), ("command", s("search"))],
            "The option `--bogus` is not supported by `search`. Remove it or use a supported option. Run `skill-finder search --help` for its options.",
        ),
        (
            msg::CLI_OPTION_UNSUPPORTED_HERE,
            vec![
                ("option", s("--top-n")),
                ("command", s("list")),
                ("owners", s("search")),
            ],
            "The option `--top-n` is not supported by `list`. It applies to: search. Run `skill-finder list --help` for its options.",
        ),
        (
            msg::CLI_AGENT_ONE_NAME,
            vec![("raw", s("a,b"))],
            "The --agent option takes exactly one agent name here, not `a,b`. Only migrate accepts a comma list.",
        ),
        (
            msg::CLI_AGENT_REPEATED,
            vec![("name", s("claude"))],
            "The agent `claude` is repeated in --agent. Name each agent once.",
        ),
        (
            msg::CLI_PATH_CONFLICT,
            vec![("option", s("--config")), ("previous", s("/x/a.toml"))],
            "The `--config` selection conflicts with `/x/a.toml`. Keep one absolute file selection and run the command again.",
        ),
        (
            msg::CLI_LANG_CONFLICT,
            vec![("previous", s("pl"))],
            "The `--lang` selection conflicts with `pl`. Keep one language and run the command again.",
        ),
        (
            msg::CLI_DEPTH_INVALID,
            vec![("raw", s("x"))],
            "The discovery depth `x` is invalid. Pass a nonnegative integer with `--discovery-depth`; 0 means unlimited.",
        ),
        (
            msg::CLI_TOP_N_INVALID,
            vec![("value", s("0"))],
            "The result count `0` is invalid. Pass a number from 1 through 100 with `--top-n`.",
        ),
        (
            msg::CLI_VALUE_MISSING,
            vec![("option", s("--config"))],
            "The `--config` option needs a value. Add its path or setting value and run the command again.",
        ),
        (
            msg::APP_BATCH_ENTRY_ERROR,
            vec![("position", Arg::from(2_usize)), ("error", s("bad"))],
            "Batch entry 2: bad",
        ),
        (
            msg::APP_PATH_UNRESOLVED,
            vec![("name", s("--config"))],
            "The --config path cannot be resolved. Check the current directory and supply an accessible file path.",
        ),
        (
            msg::APP_PATH_REQUIRED,
            vec![("option", s("--index-path"))],
            "The --index-path option requires a nonempty path. Supply a path after the option or as --index-path=PATH.",
        ),
        (
            msg::APP_CONFIG_CONFLICT,
            vec![("option", s("--config"))],
            "Conflicting configuration file selections were supplied. Choose one --config path.",
        ),
        (
            msg::APP_INDEX_CONFLICT,
            vec![("option", s("--index-path"))],
            "Conflicting index file selections were supplied. Choose one --index-path path.",
        ),
        (
            msg::CHECKLIST_TICKED_COUNT,
            vec![
                ("ticked", Arg::from(2_usize)),
                ("total", Arg::from(3_usize)),
            ],
            "2 of 3 ticked",
        ),
        (
            msg::CONFIG_MAX_RESULTS_OUT_OF_RANGE,
            vec![("value", Arg::from(101_usize))],
            "output.max_results_default is 101, but it must be an integer from 1 to 100. Set it to a value in that range in skill-finder.toml or skill-finder.local.toml.",
        ),
        (
            msg::CONFIG_SECTION_NOT_TABLE,
            vec![("name", s("output"))],
            "output must be a table. Correct that section in skill-finder.toml or skill-finder.local.toml.",
        ),
        (
            msg::SETTINGS_SECTION_NOT_TABLE,
            vec![("setting", s("index.path"))],
            "index.path must be in a table. Correct that section in the selected configuration file.",
        ),
        (
            msg::SETTINGS_STRING_REQUIRED,
            vec![("setting", s("skills.root"))],
            "skills.root must be a string. Correct that setting in the selected configuration file.",
        ),
        (
            msg::SETTINGS_ROOT_RELATIVE,
            vec![("root", s("rel"))],
            "skills.root must be an absolute path, but rel is relative. Set skills.root or SKILL_ROOT to an absolute folder path.",
        ),
        (
            msg::SETTINGS_SELECTED_UNREADABLE,
            vec![("path", s("p.toml"))],
            "The explicitly selected configuration file p.toml cannot be read. Check file permissions and encoding, or select another file with --config PATH.",
        ),
        (
            msg::SETTINGS_FILE_UNREADABLE,
            vec![("path", s("p.toml"))],
            "The configuration file p.toml cannot be read. Check file permissions and encoding, or rename the file to start with defaults.",
        ),
        (
            msg::SETTINGS_FILE_INVALID,
            vec![
                ("path", s("p.toml")),
                ("detail", s("bad")),
                ("line", Arg::from(4_usize)),
                ("column", Arg::from(7_usize)),
            ],
            "The configuration file p.toml cannot be read: bad at line 4, column 7. Fix that line, or rename the file to start with defaults.",
        ),
        (
            msg::GRANITE_DOWNLOAD_FAILED,
            vec![("model", s("m")), ("path", s("d"))],
            "The local model m could not be downloaded to d. Check network access and the models directory beside the selected index.",
        ),
        (
            msg::GRANITE_CACHE_INCOMPLETE,
            vec![("model", s("m")), ("path", s("d"))],
            "Cached model m is incomplete at d. Move the incomplete cache aside and run skill-finder build to reacquire it.",
        ),
        (
            msg::GRANITE_ACTIVATION_FAILED,
            vec![("model", s("m")), ("path", s("d"))],
            "Cannot activate cached model m at d. Check the ONNX and tokenizer files, or move the cache aside and run skill-finder build.",
        ),
        (
            msg::GRANITE_RUNTIME_LOAD_FAILED,
            vec![("path", s("r.dll"))],
            "The ONNX Runtime library at r.dll could not be loaded. Set ORT_DYLIB_PATH to a compatible runtime DLL.",
        ),
    ];
    for (id, args, expected) in cases {
        assert_eq!(render(id, &args), expected, "{id}");
    }
}
