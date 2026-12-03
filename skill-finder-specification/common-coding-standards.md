# Common coding standards

## Separation of concerns

Implement indexing and search within one `skill-finder` utility under the [application boundary](unified-utility-contract.md#application-boundary). Share configuration and location resolution across operations. Each module owns one coherent behavior; command dispatch coordinates modules without duplicating their rules. Isolate external systems so discovery, ranking, and validation can be verified independently.

## Error messages

Every error message shown to a person or returned to an agent has three parts, written in plain sentences: what went wrong, the specific value, path, or setting involved, and the exact action that resolves it (a command to run, a setting to change, or a thing to check). A message that only names the failed rule is not acceptable. Messages never contain API keys, secrets, or the text of a query or skill. The finder's messages are listed in the [finder protocol module](skill-finder-protocol.md) and are the single source for their wording; other files refer to them by name.

## Minimal, explicit code

Write the smallest code that satisfies the specified behavior. Avoid speculative abstractions, unused options, pass-through wrappers, redundant state, and boilerplate. Reuse a clear function when it reduces duplication within a binary; keep shared behavior inside the application rather than duplicating it across operation-specific paths. Favor explicit data and direct control flow over hidden defaults.

## Failure behavior

Reject invalid configuration and unavailable dependencies at the point they become known. Return specific errors with the affected setting, path, or operation. Do not swallow errors, silently skip required work, or use null checks that turn broken assumptions into apparently successful results. Preserve the finder protocol's specified JSON error responses for handled requests; reserve startup failure for states in which the utility cannot run. Never log API keys, request headers containing secrets, or sensitive query contents.

## Complexity and documentation

Target cyclomatic complexity of about 5 per function; the aim is a flow that is easy to follow and debug, with small functions that each do one clearly named thing and comments that explain why. A few functions (well under 10%) may reach 6 or 7 when a short comment says why they are not split further. Clippy's cognitive-complexity lint at threshold 5 flags the rest; an accepted exception is `#[allow(clippy::cognitive_complexity)]` with that comment. A `match` that only dispatches, one call or value per arm, counts as 1. Split functions at domain boundaries, use early returns, and name meaningful constants. Use standard Rust formatting and pass Clippy with warnings treated as errors. Document every public item with its purpose and observable contract. Add comments for non-obvious business rules and invariants; avoid comments that merely repeat code.

Function names must describe their purpose meaningfully and contain fewer than 40 characters (at most 39), including underscores. This limit applies to production functions, methods, and non-test helpers. Test function names are exempt from the length limit. Do not shorten production names into cryptic abbreviations to meet the limit.

Use judgment to keep test names concise and descriptive. Name the behavior or scenario being tested; avoid turning an entire explanatory sentence into an identifier. Put detailed setup, edge cases, and expected outcomes in the test's explanatory comment and assertions.

## Test discipline

Write a failing behavior test before each implementation change, then make it pass and simplify. Give tests readable, behavior-oriented names and a one-line explanation of the assertion and why it matters. Test boundaries, invalid inputs, dependency failures, recovery, and the publication-to-search data contract. Keep fixtures small and representative; avoid tests that merely mirror an implementation branch.
