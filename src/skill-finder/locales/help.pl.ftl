help-opt-config = (wszystkie polecenia) Użyj tego pliku konfiguracji. Bez tej opcji program czyta skill-finder.toml i opcjonalny skill-finder.local.toml obok pliku wykonywalnego. Jawnie podany plik musi istnieć; obok niego nie jest ładowana lokalna nakładka.
help-opt-lang = (wszystkie polecenia) Pokaż komunikaty w tym języku, na przykład en lub pl. Zastępuje SKILL_FINDER_LANG i output.language. Bez żadnego z nich używany jest język systemu; dla niedostępnego języka używany jest angielski.
help-opt-index-path = (wszystkie polecenia) Wybierz dokładny plik indeksu. Polecenie build może utworzyć brakujący plik; odczyt kończy się błędem, gdy plik nie istnieje lub jest nieprawidłowy.
help-opt-skills-root = (build, migrate) Build: wybierz folder źródłowy do przeszukania; nie zmienia to położenia wybranego indeksu. Bez tej opcji używany jest skonfigurowany folder główny lub SKILL_ROOT. Migrate: wybierz docelowy folder główny umiejętności; opcja jest wymagana, gdy żaden folder główny nie jest skonfigurowany.
help-opt-summary = (build, rebuild) Wypisz podsumowanie przetworzonych i użytych ponownie umiejętności oraz czasów przetwarzania. Domyślnie wyłączone.
help-opt-description = (build, rebuild) Ustaw opis indeksu pokazywany przez stats i search --debug. Pomiń, aby zachować istniejący opis; --description= czyści go. Nowy indeks domyślnie otrzymuje opis swojego folderu źródłowego.
help-opt-discovery-depth = (build) Wykrywaj umiejętności do N poziomów folderów (domyślnie 1). Wartość 0 oznacza brak limitu głębokości.
help-opt-exclude-path = (build) Wyklucz pasujące foldery względem folderu głównego wraz z ich podfolderami. Powtórz opcję, aby dodać kolejne wykluczenia.
help-opt-top-n = (search) Zwróć 1-100 wyników na zapytanie. Domyślnie: output.max_results_default, a gdy nie ustawiono, 5.
help-opt-root-only = (list, search) Uwzględnij tylko umiejętności z poziomu głównego. To ustawienie domyślne dla search.
help-opt-all = (list, search) Uwzględnij umiejętności z poziomu głównego i zagnieżdżone. To ustawienie domyślne dla list. Nie można łączyć z --root-only.
help-opt-verbose = (list) Pokaż umiejętność, opis, typ (główna/zagnieżdżona), ścieżkę pliku i agenta. Domyślnie: tylko nazwy.
help-opt-regex = (list, migrate) Wybierz nazwy za pomocą wyrażenia regularnego. Dopasowanie ignoruje wielkość liter. W list zastępuje wzorzec pozycyjny. W migrate wybiera umiejętności do przeniesienia i zastępuje listę wyboru.
help-opt-exclude = (migrate) Razem z --regex wybierz umiejętności, których nazwy nie pasują.
help-opt-agent = (search, list, stats, migrate) Search, list i stats: użyj umiejętności globalnych oraz umiejętności jednego agenta, na przykład claude. Umiejętność agenta ukrywa umiejętność globalną o tej samej nazwie. Migrate: podaj nazwy oddzielone przecinkami, na przykład claude,codex, albo użyj --skill-source. Powtórzenie nazwy jest błędem.
help-opt-skill-source = (migrate) Wybierz folder, który bezpośrednio zawiera foldery umiejętności. Powtórz opcję, aby wybrać więcej folderów. Używaj jej zamiast --agent. Początkowe ~/ lub dosłowne $HOME/ rozwija się do folderu domowego.
help-opt-dry-run = (migrate) Wypisz pełny plan jako tekst i nic nie zmieniaj. Nie są zadawane żadne pytania, a planowana jest każda umiejętność albo każdy wybór z --regex.
help-opt-dry-run-json-report = (migrate) Próbny przebieg, który wypisuje plan jako jeden wiersz JSON dla zewnętrznych narzędzi. Włącza też --dry-run.
help-opt-persist-plan = (migrate) Zapisz plan do pliku i kontynuuj; z --dry-run zatrzymaj się po zapisie. Bez PATH: skill-finder.plan.json w bieżącym folderze. Gdy PATH jest folderem, plik o tej nazwie powstaje w tym folderze; nazwa bez rozszerzenia dostaje .json; .txt, .text lub .md zapisują raport tekstowy, każde inne rozszerzenie zapisuje JSON.
help-opt-no-confirm = (migrate) Pomiń końcowe potwierdzenie. Lista wyboru i pytanie o ponowne zbudowanie nadal obowiązują.
help-opt-force-rebuild = (migrate) Zbuduj ponownie niezgodny indeks przed przeniesieniem umiejętności. Pomiń pytanie o ponowne zbudowanie.
help-opt-debug = (search) Dodaj do wyników diagnostykę zapytania i dopasowań. Domyślnie wyłączone.
help-opt-help = Pokaż pomoc bez ładowania ustawień i bez czytania danych wejściowych.
help-ambiguous-shortcut = Skrót polecenia `{ $word }` jest niejednoznaczny: { $matches }. Użyj pełnej nazwy polecenia albo użyj `skill-finder search`, aby wyszukać dosłowne słowa.
help-options-heading = Opcje:
help-agent-paths-heading = Wbudowani agenci i domyślne foldery umiejętności użytkownika:
help-agent-paths-note = Codex czyta też ~/.agents/skills. Użyj --agent agents dla folderu wspólnego. Konfiguracja i zmienne środowiskowe mogą wskazać inne foldery.
help-header =
    skill-finder - znajdź umiejętności w indeksie i zarządzaj nimi

    Użycie:
      skill-finder <command> [options]
      skill-finder search <query> [options]
      skill-finder <query>
      skill-finder --help

    Ujmij zapytania wielowyrazowe w cudzysłów. Bez polecenia domyślnie działa search. Przy przekierowanym wejściu search czyta żądanie JSON lub tablicę. Polecenia i długie opcje przyjmują unikalne prefiksy. Wypróbuj b, r, se, l, st lub m. Skrót polecenia s jest niejednoznaczny. W skryptach używaj pełnych nazw.
    Opcje wymagają jawnego polecenia.
help-commands =
    Polecenia:
      build    Wykryj umiejętności i utwórz lub zaktualizuj indeks.
      rebuild  Odśwież umiejętności zapisane w wybranym indeksie.
      search   Znajdź odpowiednie umiejętności w istniejącym indeksie.
      list     Wypisz nazwy zindeksowanych umiejętności, z opcjonalnymi filtrami i szczegółami.
      stats    Pokaż opis indeksu, liczbę umiejętności, czas budowania i diagnostykę.
      migrate  Przenieś umiejętności z wybranych folderów, a potem zindeksuj je.
help-build =
    Użycie: skill-finder build [options]

    Utwórz lub zaktualizuj wybrany indeks. Przetwórz nowe i zmienione umiejętności oraz usuń umiejętności usunięte lub wykluczone.
help-rebuild =
    Użycie: skill-finder rebuild [options]

    Odczytaj pliki źródłowe umiejętności, które już są w wybranym indeksie. Usuń brakujące lub nieprawidłowe umiejętności z ostrzeżeniem. Użyj ponownie zapisanych wektorów, gdy opisy umiejętności są w praktyce niezmienione, a bieżący koder może ich użyć. Uruchom skill-finder build, aby utworzyć indeks lub dodać nowe umiejętności. Gdy ponowne zbudowanie się nie powiedzie, poprzedni indeks pozostaje dostępny.
help-search =
    Użycie: skill-finder search <query> [<query> ...] [options]

    Znajdź odpowiednie umiejętności w wybranym indeksie. Ujmij zapytania wielowyrazowe w cudzysłów; osobne argumenty są wyszukiwane niezależnie. Search domyślnie szuka umiejętności z poziomu głównego; --all uwzględnia umiejętności zagnieżdżone. Przekierowany JSON dostarcza żądania wyszukiwania; opcje lokalizacji i zakresu z wiersza poleceń nadal obowiązują.
help-list =
    Użycie: skill-finder list [PATTERN] [options]

    Domyślnie wypisz wszystkie zindeksowane nazwy. --root-only wyklucza umiejętności zagnieżdżone. Bez --verbose wynik zawiera tylko nazwy. --verbose dodaje kolumny rozdzielone tabulatorami: umiejętność, opis, typ (główna/zagnieżdżona) i plik.

    Ujmij wzorzec z symbolami wieloznacznymi, na przykład '[AB]*', w cudzysłów, aby dopasować całe nazwy, albo użyj --regex '^[AB]' dla wyrażenia regularnego. Oba ignorują wielkość liter. Wyrażenia regularne obsługują lookahead, lookbehind i odwołania wsteczne. Na przykład --regex '^(?!al).*' wyklucza nazwy zaczynające się od al. Użyj jednego wzorca albo jednego wyrażenia regularnego. Gdy nic nie pasuje, wynik jest pusty albo zawiera tylko nagłówek dla --verbose. Jeśli wystąpi błąd limitu dopasowań, uprość wyrażenie.
help-migrate =
    Użycie: skill-finder migrate SOURCE_OPTIONS [options]

    Wybierz źródła za pomocą --agent NAME[,NAME...] lub powtórz --skill-source PATH. Przenieś unikalne umiejętności i identyczne kopie do globalnego folderu głównego. Różniące się kopie agentów trafiają do zakresów agentów. Różniące się kopie wybrane z jawnych folderów zostają na miejscu. Zainstaluj umiejętność startową skill-finder w każdym zmienionym źródle i zaktualizuj indeks.

    Bez --regex lub --dry-run polecenie migrate pokazuje listę wyboru i wymaga terminala: klawisze strzałek przesuwają, Spacja zaznacza, a zaznacza wszystko, Enter potwierdza, Escape lub q anuluje. Bez --no-confirm potem pyta o zgodę przed zmianą czegokolwiek. Przekierowane wejście nigdy nie jest odczytywane. Folder główny umiejętności należy ustawić za pomocą --skills-root, skills.root, SKILL_ROOT lub istniejącego indeksu. Najpierw użyj --dry-run, aby zobaczyć każdy krok.

    Dowiązania i umiejętności zarządzane przez wtyczki zostają w swoich folderach źródłowych. Raport wymienia je jako pominięte i podaje ich właściciela, gdy jest znany.
help-stats =
    Użycie: skill-finder stats [options]

    Pokaż opis wybranego indeksu, liczbę umiejętności, czas budowania, wiek, ostrzeżenia i lokalizację diagnostyki.
help-common =
    Opcje z wartością przyjmują --option VALUE lub --option=VALUE. Unikalne prefiksy są akceptowane; niejednoznaczne prefiksy kończą się błędem. Wartości opcji pozostają dosłowne.

    Lokalizacje:
      Biblioteka:     skills.root lub SKILL_ROOT; w przeciwnym razie folder pliku wykonywalnego.
      Indeks:         <skills root>/skill-finder.index.sqlite
      Konfiguracja:   skill-finder.toml obok pliku wykonywalnego, z opcjonalnymi nadpisaniami skill-finder.local.toml.
      Diagnostyka:    <selected index file>.state/index.log

    Względne ścieżki z wiersza poleceń używają bieżącego folderu roboczego. Względne ustawienia index.path używają folderu pliku konfiguracji. Bez --index-path wybór indeksu używa kolejno jawnej konfiguracji, SKILL_ROOT, sąsiedniej konfiguracji, a potem folderu pliku wykonywalnego. Dla biblioteki umiejętności tylko do odczytu wybierz indeks w miejscu dostępnym do zapisu za pomocą --index-path.
help-examples-migrate =
    Przykłady PowerShell:
      skill-finder migrate --agent claude,codex --dry-run
      skill-finder migrate --skill-source "~/skills" --dry-run
      skill-finder migrate --agent claude --skills-root "./skills"
      skill-finder migrate --agent codex --regex "^(rust|python)-" `
        --no-confirm
      skill-finder migrate --agent claude --dry-run-json-report
help-examples =
    Przykłady PowerShell:
      skill-finder "rust integration tests"
      skill-finder build --summary
      skill-finder rebuild --summary
      skill-finder search "python code review" --top-n 5
      skill-finder search "branching fiction" --all
      skill-finder list "[AB]*" --root-only
      skill-finder list --all --verbose
      skill-finder list --regex "^(?!al).*"
      skill-finder search --agent claude "code review"
      skill-finder migrate --agent claude,codex --dry-run
      skill-finder stats --index-path "./skills.sqlite"
      skill-finder build --skills-root "./team-skills" `
        --index-path "./team.sqlite"
      skill-finder build --description "Platform team skills"
      skill-finder search --debug "rust testing"
      '[{ "{" }"query":"code review"{ "}" },{ "{" }"query":"python"{ "}" }]' |
        skill-finder search --config ".\settings\team.toml"

    Użyj jawnego search dla zapytania, które wygląda jak polecenie:
      skill-finder search stats
