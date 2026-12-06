protocol-query-not-string = The "query" field must be a string. Send a text query, for example { "{" }"query": "code review"{ "}" }.
protocol-agent-not-string = The "agent" field must be a string. Send one agent name, for example { "{" }"query": "code review", "agent": "claude"{ "}" }, or leave the field out.
protocol-multiple-queries = The command contains multiple query arguments. Use parse_command_batch to parse independent searches, or quote a multiword query as one argument.
protocol-batch-entry-error = Batch entry { $position }: { $error }
protocol-debug-not-boolean = The "debug" field must be a boolean. Set it to true or false, or leave it out.
protocol-unknown-argument = The command argument { $argument } is not supported. Run: skill-finder search "code review" [--top-n N], or send a JSON request on standard input.
protocol-duplicate-debug = The --debug flag was provided more than once. Use it only once to enable debug output, or omit it to disable debug output.
