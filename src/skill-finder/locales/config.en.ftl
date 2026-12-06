config-max-results-out-of-range = output.max_results_default is { $value }, but it must be an integer from 1 to 100. Set it to a value in that range in skill-finder.toml or skill-finder.local.toml.
config-max-results-invalid = output.max_results_default must be an integer from 1 to 100. Set it to a value in that range in skill-finder.toml or skill-finder.local.toml.
config-language-invalid = output.language must be a string. Set it to "auto" or a language code such as "en" in skill-finder.toml or skill-finder.local.toml.
config-root-not-table = The configuration root must be a TOML table. Correct skill-finder.toml or skill-finder.local.toml.
config-skills-not-table = skills must be a table. Correct that section in the selected configuration file.
config-section-not-table = { $name } must be a table. Correct that section in skill-finder.toml or skill-finder.local.toml.
