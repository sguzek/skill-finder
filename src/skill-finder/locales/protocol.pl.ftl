protocol-query-not-string = Pole "query" musi być tekstem. Wyślij zapytanie tekstowe, na przykład { "{" }"query": "code review"{ "}" }.
protocol-agent-not-string = Pole "agent" musi być tekstem. Wyślij jedną nazwę agenta, na przykład { "{" }"query": "code review", "agent": "claude"{ "}" }, albo pomiń pole.
protocol-multiple-queries = Polecenie zawiera wiele argumentów zapytania. Użyj parse_command_batch, aby przetworzyć niezależne wyszukiwania, albo ujmij zapytanie z wieloma słowami w cudzysłów jako jeden argument.
protocol-batch-entry-error = Element zbioru { $position }: { $error }
protocol-debug-not-boolean = Pole "debug" musi być wartością logiczną. Ustaw true lub false albo pomiń pole.
protocol-unknown-argument = Argument polecenia { $argument } nie jest obsługiwany. Uruchom: skill-finder search "code review" [--top-n N] albo wyślij żądanie JSON na standardowe wejście.
protocol-duplicate-debug = Flagę --debug podano więcej niż raz. Użyj jej tylko raz, aby włączyć komunikaty debugowania, albo pomiń ją, aby je wyłączyć.
