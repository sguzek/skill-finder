# skill-finder interface text, language `pl`.
# One section per source module; identifiers keep their module prefix.

## app

app-no-search-entries = Żądanie nie zawiera żadnych elementów wyszukiwania. Dodaj zapytanie i spróbuj ponownie.
app-results-not-serializable = Nie można przekształcić wyników wyszukiwania do formatu wyjściowego. Sprawdź opublikowany indeks i uruchom: skill-finder build
app-ranked-skill-unmatched = Nie udało się dopasować ocenionej umiejętności do jej zaindeksowanego rekordu. Zbuduj indeks ponownie, uruchamiając: skill-finder build
app-batch-entry-error = Element zbioru { $position }: { $error }
app-path-unresolved = Nie można ustalić ścieżki: { $name }. Sprawdź bieżący folder i podaj dostępną ścieżkę pliku.
app-path-required = Opcja { $option } wymaga niepustej ścieżki. Podaj ścieżkę po opcji albo jako { $option }=PATH.
app-config-conflict = Podano sprzeczne wybory pliku konfiguracji. Wybierz jedną ścieżkę { $option }.
app-index-conflict = Podano sprzeczne wybory pliku indeksu. Wybierz jedną ścieżkę { $option }.

## checklist

checklist-help = Wybierz umiejętności do przeniesienia. Strzałki w górę i w dół przesuwają kursor, Spacja zaznacza, klawisz a zaznacza wszystkie, Enter zatwierdza, Esc lub q anuluje.
checklist-ticked-count = Zaznaczono { $ticked } z { $total }

## cli

cli-implicit-search-options = Opcje wymagają jawnego polecenia. Uruchom `skill-finder search`, aby zobaczyć opcje wyszukiwania, albo wybierz: build, rebuild, list, stats, migrate.
cli-exclude-needs-regex = Opcja --exclude odwraca działanie --regex. Dodaj --regex PATTERN albo usuń --exclude i uruchom polecenie ponownie.
cli-list-one-pattern = Polecenie list przyjmuje jeden wzorzec z symbolami wieloznacznymi. Ujmij wzorzec z wieloma słowami w cudzysłów i usuń dodatkowe argumenty.
cli-positional-not-accepted = Polecenie `{ $command }` nie przyjmuje tutaj argumentów pozycyjnych. Uruchom `skill-finder { $command } --help`, aby zobaczyć jego opcje.
cli-option-no-value = Opcja `{ $option }` nie przyjmuje wartości. Usuń wartość i uruchom polecenie ponownie.
cli-option-repeated = Opcję `{ $option }` podano więcej niż raz. Podaj ją raz i uruchom polecenie ponownie.
cli-option-ambiguous = Opcja `{ $option }` jest niejednoznaczna dla polecenia `{ $command }`. Użyj jednej z tych pełnych nazw opcji: { $names }.
cli-option-unsupported-anywhere = Polecenie `{ $command }` nie obsługuje opcji `{ $option }`. Usuń ją albo użyj obsługiwanej opcji. Uruchom `skill-finder { $command } --help`, aby zobaczyć jego opcje.
cli-option-unsupported-here = Polecenie `{ $command }` nie obsługuje opcji `{ $option }`. Dotyczy ona: { $owners }. Uruchom `skill-finder { $command } --help`, aby zobaczyć jego opcje.
cli-agent-twice = Opcję --agent podano dwa razy. Podaj ją raz; dla migrate rozdziel nazwy przecinkami, na przykład --agent claude,codex.
cli-agent-one-name = Opcja --agent przyjmuje tutaj dokładnie jedną nazwę agenta, a nie `{ $raw }`. Tylko migrate przyjmuje listę rozdzieloną przecinkami.
cli-agent-names-invalid = Opcja --agent wymaga nazw agentów bez spacji i bez pustych elementów, na przykład claude lub claude,codex.
cli-agent-repeated = Agent `{ $name }` powtarza się w --agent. Podaj każdego agenta raz.
cli-scope-conflict = Opcje --root-only i --all są sprzeczne. Zostaw jedną opcję widoczności i spróbuj ponownie.
cli-depth-invalid = Głębokość wykrywania `{ $raw }` jest nieprawidłowa. Podaj w `--discovery-depth` nieujemną liczbę całkowitą; 0 oznacza brak limitu.
cli-directory-unresolved = Nie można ustalić folderu wywołania. Uruchom polecenie z dostępnego folderu.
cli-skill-source-missing = Opcja --skill-source wymaga ścieżki. Podaj istniejący, czytelny folder umiejętności.
cli-value-missing = Opcja `{ $option }` wymaga wartości. Dodaj jej ścieżkę lub wartość ustawienia i uruchom polecenie ponownie.

## config

config-max-results-out-of-range = Wartość output.max_results_default to { $value }, ale musi to być liczba całkowita od 1 do 100. Ustaw wartość z tego zakresu w skill-finder.toml lub skill-finder.local.toml.
config-max-results-invalid = Wartość output.max_results_default musi być liczbą całkowitą od 1 do 100. Ustaw wartość z tego zakresu w skill-finder.toml lub skill-finder.local.toml.
config-language-invalid = Wartość output.language musi być tekstem. Ustaw "auto" albo kod języka, na przykład "en", w skill-finder.toml lub skill-finder.local.toml.
config-root-not-table = Główny element konfiguracji musi być tabelą TOML. Popraw skill-finder.toml lub skill-finder.local.toml.
config-skills-not-table = Wartość skills musi być tabelą. Popraw tę sekcję w wybranym pliku konfiguracji.
config-section-not-table = Wartość { $name } musi być tabelą. Popraw tę sekcję w skill-finder.toml lub skill-finder.local.toml.

## embed

embed-query-failed = Lokalny model nie zdołał osadzić zapytania. Sprawdź pliki modelu w pamięci podręcznej, w folderze modeli (ustawienie model.location albo folder models obok pliku wykonywalnego).

## errors

errors-missing-query = Żądanie nie zawiera pola "query". Dodaj je, na przykład { "{" }"query": "code review"{ "}" }.
errors-empty-query = Zapytanie wyszukiwania jest puste. Po usunięciu znaków formatujących, znaków interpunkcyjnych i dodatkowych spacji nic nie zostaje do wyszukania. Wyślij zapytanie z co najmniej jednym słowem, na przykład { "{" }"query": "code review"{ "}" }.
errors-no-command-query = Nie podano zapytania wyszukiwania. Uruchom: skill-finder search "code review" albo wyślij żądanie JSON na standardowe wejście.
errors-invalid-json = Żądanie nie jest poprawnym JSON ({ $detail }). Wyślij jeden obiekt żądania JSON albo niepustą tablicę żądań wyszukiwania, na przykład [{ "{" }"query":"code review"{ "}" },{ "{" }"query":"write tests"{ "}" }].
errors-invalid-top-level = Żądanie musi być obiektem JSON albo niepustą tablicą żądań wyszukiwania. Wyślij { "{" }"query":"code review"{ "}" } albo ["code review","write tests"].
errors-empty-batch = Zbiór wyszukiwań jest pusty. Dodaj do tablicy co najmniej jedno zapytanie tekstowe albo obiekt żądania wyszukiwania.
errors-invalid-batch-entry = Element zbioru { $position }: oczekiwano zapytania tekstowego albo obiektu żądania wyszukiwania. Zastąp ten element tekstem albo obiektem zawierającym query.
errors-top-n = Wartość top_n to { $value }, ale musi to być liczba całkowita od 1 do 100. Wyślij wartość z tego zakresu albo pomiń top_n, aby użyć wartości domyślnej { $default }.
errors-unknown-tool = Narzędzie "{ $value }" nie jest obsługiwane. Ta wyszukiwarka obsługuje "skill_search". Użyj tej wartości albo pomiń pole "tool".
errors-no-index = Nie znaleziono indeksu umiejętności w { $path }. Najpierw zbuduj indeks, uruchamiając: skill-finder build
errors-selected-missing = Nie można odczytać wybranego pliku indeksu w { $path }. Sprawdź ścieżkę i uprawnienia pliku albo zbuduj indeks, uruchamiając: skill-finder build --index-path "{ $path }"
errors-index-file = Nie można odczytać wybranego pliku indeksu w { $path } albo zawiera on nieprawidłowe metadane. Sprawdź plik i uprawnienia albo zbuduj indeks ponownie, uruchamiając: skill-finder build --index-path "{ $path }"
errors-selected-database-schema = Wybrana baza danych w { $path } używa wersji schematu aplikacji { $version }, ale ta wyszukiwarka wymaga wersji { $expected }. Zbuduj ją ponownie, uruchamiając: skill-finder build --index-path "{ $path }"
errors-capability = Wyszukiwarka nie może odczytać { $path }, ponieważ wymagana funkcja { $capability } jest niedostępna. Zainstaluj zgodną wersję skill-finder z sqlite-vec 0.1.9, a następnie spróbuj ponownie. Baza danych nie została zmieniona.
errors-vector-version = Baza danych w { $path } wymaga sqlite-vec { $required }, ale ta wyszukiwarka zawiera { $available }. Użyj wersji skill-finder z zapisaną wersją rozszerzenia albo zbuduj bazę danych ponownie, używając zgodnej wersji skill-finder.
errors-recovery = Baza danych w { $path } nie jest kompletną, samodzielną migawką i nie można jej bezpiecznie otworzyć tylko do odczytu. Zbuduj ją ponownie, uruchamiając: skill-finder build --index-path "{ $path }". Wyszukiwarka nie odtworzy dzienników i nie zmieni bazy danych.
errors-selected-records = Wybrany plik indeksu w { $path } zawiera nieprawidłowe rekordy umiejętności. Zbuduj go ponownie, uruchamiając: skill-finder build --index-path "{ $path }"
errors-identity-mismatch = Indeks w { $path } zbudowała inna wersja skill-finder albo inny koder, więc nie można go przeszukiwać. Zbuduj go ponownie, uruchamiając: skill-finder rebuild --index-path "{ $path }"
errors-missing-model = Lokalny model osadzania "{ $model }" jest niedostępny w { $path }. Pobierz go, uruchamiając: skill-finder build
errors-unknown-agent = Agent "{ $value }" nie jest obsługiwany. Użyj jednego z: { $list } albo pomiń pole "agent", aby przeszukać tylko umiejętności globalne.
errors-none-indexed = (brak zaindeksowanych)
errors-rebuild-missing-source = Umiejętność "{ $name }" została usunięta z indeksu, ponieważ jej pliku już nie ma: { $path }
errors-rebuild-invalid-source = Umiejętność "{ $name }" została usunięta z indeksu, ponieważ { $path } nie jest już prawidłową umiejętnością: { $reason }
errors-no-valid-rebuild-skills = Żadna zapisana umiejętność nie jest już prawidłowa, więc nic nie zmieniono i zachowano poprzedni indeks. Uruchom: skill-finder build
errors-stats-identity-warning = ostrzeżenie: ten indeks zbudował inny koder, więc wyszukiwanie nie może go użyć. Aby osadzić go ponownie, uruchom: skill-finder rebuild --index-path "{ $path }"
errors-index-lock-busy = Na tym indeksie trwa już inne budowanie skill-finder (plik blokady { $path }). Nic nie zmieniono. Poczekaj na jego zakończenie, a następnie uruchom polecenie ponownie.
errors-model-lock-busy = Inne budowanie skill-finder pobiera model (plik blokady { $path }). Nic nie zmieniono. Poczekaj na jego zakończenie, a następnie uruchom polecenie ponownie.
errors-unsupported-lock = System plików w { $path } nie obsługuje blokad plików, więc skill-finder nie może tu budować. Użyj --index-path, aby wybrać folder na dysku lokalnym.

## encoder

encoder-download-failed = Nie udało się pobrać lokalnego modelu { $model } do { $path }. Sprawdź dostęp do sieci i folder modeli (ustawienie model.location albo folder models obok pliku wykonywalnego).
encoder-cache-incomplete = Model { $model } w pamięci podręcznej ({ $path }) jest niekompletny. Przenieś niekompletną pamięć podręczną w inne miejsce i uruchom skill-finder build, aby pobrać model ponownie.
encoder-activation-failed = Nie można aktywować modelu { $model } z pamięci podręcznej w { $path }. Sprawdź pliki ONNX i tokenizatora albo przenieś pamięć podręczną w inne miejsce i uruchom skill-finder build.
encoder-runtime-path-missing = Ścieżka do pliku DLL środowiska ONNX Runtime jest niedostępna. Ustaw ORT_DYLIB_PATH albo umieść onnxruntime.dll obok pliku wykonywalnego.
encoder-runtime-load-failed = Nie udało się załadować biblioteki ONNX Runtime z { $path }. Ustaw ORT_DYLIB_PATH na zgodny plik DLL środowiska uruchomieniowego.

## help

help-opt-config = (wszystkie polecenia) Użyj tego pliku konfiguracji. Bez tej opcji program czyta skill-finder.toml i opcjonalny skill-finder.local.toml obok pliku wykonywalnego. Jawnie podany plik musi istnieć; obok niego nie jest ładowana lokalna nakładka.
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

    Język:
      Wyszukiwanie:   wbudowany model obsługuje wyszukiwanie semantyczne tylko po angielsku. Pisz zapytania i opisy umiejętności po angielsku.
      Komunikaty:     program mówi po angielsku. Aby użyć innego języka, połóż plik skill-finder.<code>.ftl w folderze locales obok programu i ustaw output.language na <code> w konfiguracji.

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

## indexing-config

indexing-config-invalid-setting = Konfiguracja zawiera nieprawidłowe ustawienie lub wartość. Sprawdź ustawienia umiejętności w wybranych plikach konfiguracji.
indexing-config-root-unresolvable = Nie można ustalić ścieżki --skills-root względem folderu wywołania. Podaj ścieżkę dostępnego folderu umiejętności.
indexing-config-root-relative = skills.root musi być ścieżką bezwzględną, a { $path } jest względna. Ustaw skills.root lub SKILL_ROOT na bezwzględną ścieżkę folderu.
indexing-config-root-missing = Nie można znaleźć folderu umiejętności: { $path } nie istnieje lub nie można go odczytać. Ustaw skills.root w wybranym pliku konfiguracji albo ustaw zmienną środowiskową SKILL_ROOT.
indexing-config-unsafe-glob = { $setting } zawiera niebezpieczny wzorzec ścieżki { $pattern }. Usuń ścieżki bezwzględne i składniki odwołujące się do folderu nadrzędnego.
indexing-config-invalid-glob = { $setting } zawiera nieprawidłowy wzorzec. Popraw składnię wzorca w konfiguracji.
indexing-config-root-not-table = Główny element konfiguracji musi być tabelą TOML. Popraw skill-finder.toml lub skill-finder.local.toml.
indexing-config-section-not-table = { $section } musi być tabelą. Popraw tę sekcję w skill-finder.toml lub skill-finder.local.toml.
indexing-config-field-not-string = { $section }.{ $name } musi być tekstem. Popraw to ustawienie w skill-finder.toml lub skill-finder.local.toml.
indexing-config-field-not-list = { $section }.{ $name } musi być tablicą tekstów. Popraw to ustawienie w skill-finder.toml lub skill-finder.local.toml.
indexing-config-depth-invalid = skills.discovery_depth musi być nieujemną liczbą całkowitą. Ustaw 0 dla nieograniczonej głębokości albo dodatnią liczbę poziomów.

## indexing-database

indexing-database-reason-inconsistent-version-count = ma niespójną wersję schematu lub liczbę umiejętności
indexing-database-reason-bad-vectors = zawiera puste, nieskończone lub niespójne wektory
indexing-database-reason-create-failed = nie został utworzony: { $error }
indexing-database-reason-journal-mode-failed = zgłosił błąd podczas ustawiania trybu dziennika wycofywania: { $error }
indexing-database-reason-schema-failed = zgłosił błąd podczas tworzenia schematu: { $error }
indexing-database-reason-transaction-failed = zgłosił błąd transakcji: { $error }
indexing-database-reason-duplicate-skill-ids = zawiera zduplikowane lub nieprawidłowe stałe identyfikatory umiejętności
indexing-database-reason-skill-insert-failed = zgłosił błąd podczas wstawiania umiejętności: { $error }
indexing-database-reason-vector-insert-failed = zgłosił błąd podczas wstawiania wektora: { $error }
indexing-database-reason-commit-failed = zgłosił błąd podczas zatwierdzania zmian: { $error }
indexing-database-reason-close-failed = nie zamknął połączenia zapisującego: { $error }
indexing-database-reason-not-a-file = nie istnieje lub nie jest plikiem
indexing-database-reason-sidecar = ma towarzyszący plik SQLite i nie jest samodzielną migawką
indexing-database-reason-not-rollback-journal = nie jest samodzielną bazą z dziennikiem wycofywania
indexing-database-reason-open-failed = nie został otwarty w trybie tylko do odczytu: { $error }
indexing-database-reason-read-start-failed = nie umożliwił rozpoczęcia spójnego odczytu: { $error }
indexing-database-reason-schema-version = używa wersji schematu { $version }, a ten moduł zapisu wymaga wersji { $schema_version }
indexing-database-reason-vec-unavailable = wymaga sqlite-vec, które jest niedostępne: { $error }
indexing-database-reason-vec-version = używa niezgodnej wersji sqlite-vec
indexing-database-reason-integrity = nie przeszedł kontroli integralności struktury SQLite
indexing-database-reason-duplicate-metadata-keys = zawiera zduplikowane klucze metadanych
indexing-database-reason-invalid-json-metadata = ma nieprawidłowe metadane JSON: { $error }
indexing-database-reason-missing-metadata = nie ma wymaganych metadanych lub ma niezgodną tożsamość rozszerzenia
indexing-database-reason-description-type = zawiera opis indeksu, który nie jest tekstem
indexing-database-reason-storage-profile = używa niezgodnego profilu przechowywania
indexing-database-reason-skill-id = zawiera niedodatni identyfikator umiejętności
indexing-database-reason-flags = zawiera flagi klasyfikacji umiejętności, które nie są wartościami logicznymi
indexing-database-reason-agent-name = zawiera nieprawidłową nazwę agenta
indexing-database-reason-vector-data = zawiera nieprawidłowe dane wektorowe
indexing-database-reason-name-path = zawiera nieprawidłową nazwę umiejętności, opis lub ścieżkę źródłową
indexing-database-reason-row-counts = ma niespójne liczby wierszy umiejętności lub wektorów
indexing-database-reason-orphan-rows = zawiera osierocone wiersze wektorowe
indexing-database-reason-build-identity = zawiera nieprawidłowy czas budowania lub tożsamość osadzania
indexing-database-reason-skills-table = nie zawiera wymaganej tabeli umiejętności z kolumną agenta dopuszczającą wartość pustą
indexing-database-reason-vec-table = nie zawiera wymaganej tabeli vec0 z miarą cosinusową
indexing-database-reason-missing-table = nie ma tabeli { $name }: { $error }
indexing-database-reason-dictionary = zawiera nieprawidłową definicję słownika metadanych
indexing-database-reason-unsupported-key = wymaga nieobsługiwanego klucza metadanych
indexing-database-reason-undocumented = ma nieudokumentowane wartości lub nieprawidłowe wymagane metadane
indexing-database-failure = Indeks SQLite { $path } { $reason }. { $remedy }
indexing-database-build-remedy = Uruchom skill-finder build, aby utworzyć działający indeks.
indexing-database-index-path-remedy = { $reason } Uruchom skill-finder build --index-path "{ $path }", aby utworzyć działający indeks.

## indexing-discovery

indexing-discovery-root-unreadable = Nie można odczytać głównego folderu umiejętności { $path }. Sprawdź, czy istnieje i czy jest dostępny.
indexing-discovery-invalid-glob = Nieprawidłowy wzorzec wykrywania { $pattern }. Popraw skonfigurowany wzorzec ścieżki.
indexing-discovery-globs-uncompilable = Nie można skompilować wzorców ścieżek wykrywania. Sprawdź exclude_paths i include_dirs.
indexing-discovery-dir-unreadable = Nie można odczytać przeszukiwanego folderu { $path }. Sprawdź jego uprawnienia i dostępność systemu plików.
indexing-discovery-entry-unreadable = Nie można odczytać wpisu w przeszukiwanym folderze { $path }. Sprawdź jego uprawnienia i dostępność systemu plików.
indexing-discovery-skill-uninspectable = Nie można sprawdzić pliku umiejętności { $path }. Sprawdź jego uprawnienia i dostępność systemu plików.
indexing-discovery-skill-unreadable = Nie można odczytać pliku umiejętności { $path }. Sprawdź jego uprawnienia i kodowanie.
indexing-discovery-validation-not-a-file = ścieżka nie wskazuje zwykłego pliku
indexing-discovery-validation-not-utf8 = plik nie jest prawidłowym UTF-8
indexing-discovery-validation-no-frontmatter = brak frontmatter
indexing-discovery-validation-unclosed-frontmatter = frontmatter nie jest zamknięty
indexing-discovery-validation-invalid-yaml = frontmatter nie jest prawidłowym YAML
indexing-discovery-validation-missing-name = frontmatter nie zawiera nazwy umiejętności
indexing-discovery-validation-missing-description = frontmatter nie zawiera opisu umiejętności
indexing-discovery-validation-name-mismatch = nazwa umiejętności nie zgadza się z nazwą jej folderu
indexing-discovery-validation-failed = plik umiejętności nie przeszedł walidacji
indexing-discovery-nested-skill = umiejętność zagnieżdżona
indexing-discovery-duplicate-skill = duplikat umiejętności { $winner }; odrzucona ścieżka { $loser }
indexing-discovery-in-scope = { $message } w zakresie { $agent }

## indexing-embed

indexing-embed-partial-cache-failed = Nie udało się usunąć niekompletnej lokalnej pamięci podręcznej modelu w { $path }: { $error }. Sprawdź dostęp do folderu modeli.
indexing-embed-download-dir-failed = Nie udało się utworzyć folderu pobierania modelu w { $path }: { $error }. Sprawdź dostęp do folderu modeli.
indexing-embed-models-folder-failed = Nie można utworzyć folderu modeli { $path } wybranego przez { $setting }: { $error }. Ustaw { $setting } na folder, do którego możesz zapisywać, albo udostępnij ten folder do zapisu.
indexing-embed-download-move-failed = Nie udało się przenieść pobranego modelu do { $path }: { $error }. Sprawdź dostęp do folderu modeli.
indexing-embed-download-starting = Rozpoczęto pobieranie: { $model } ({ $repository })
indexing-embed-download-completed = Zakończono pobieranie: { $model }; pamięć podręczna: { $path }
indexing-embed-failure = Lokalny model nie osadził opisów umiejętności. Sprawdź pliki modelu w pamięci podręcznej, w folderze modeli (ustawienie model.location albo folder models obok pliku wykonywalnego).

## indexing-index

indexing-index-failed = Błąd: { $error }
indexing-index-scopes = Zakresy: { $scopes }
indexing-index-scope-entry = { $scope } { $count }
indexing-index-scope-global = globalny
indexing-index-embedding-progress = Osadzanie umiejętności: { $done }/{ $total }
indexing-index-done = Gotowe: zindeksowane { $indexed }, uszkodzone { $broken }, zagnieżdżone { $nested }, duplikaty { $duplicate }
indexing-index-completion-warning = Ostrzeżenie: indeks został opublikowany, ale nie udało się zapisać diagnostyki zakończenia w { $path }: { $error }. Zamknij programy używające dziennika, a potem sprawdź go ponownie.
indexing-index-discovery-found = Wykrywanie umiejętności: znaleziono { $count }
indexing-index-no-valid-skills = Nie znaleziono prawidłowych umiejętności w { $root }. Możliwe przyczyny: folder jest pusty, każdy SKILL.md jest nieprawidłowy albo exclude_paths je ukrywa. Sprawdź szczegóły walidacji w { $log }. Poprzedni indeks został zachowany.
indexing-index-embedding-failures = Nie udało się osadzić { $failed } z { $total } umiejętności, więc nic nie opublikowano, a poprzedni indeks został zachowany. Pierwszy błąd dotyczył { $path }: { $reason }. Otwórz { $log }, aby zobaczyć wszystkie błędy, a potem uruchom: skill-finder build
indexing-index-wrong-vector-count = Partia osadzania zwróciła niewłaściwą liczbę wektorów. Sprawdź lokalne pliki modelu i uruchom: skill-finder build
indexing-index-bad-vector = Koder musi zwrócić { $dimensions } skończonych wartości dla każdej umiejętności. Sprawdź lokalne pliki modelu.
indexing-index-invalid-snapshot = { $reason } Indeks jest budowany z umiejętności źródłowych.

## indexing-logging

indexing-logging-invalid-severity = Nie można zapisać dziennika indeksu: poziom { $severity } jest nieprawidłowy; użyj INFO, WARN lub ERROR.
indexing-logging-invalid-utf8 = Nie można odczytać dziennika indeksu { $path }: zawiera nieprawidłowy UTF-8; sprawdź lub zastąp uszkodzony plik dziennika.
indexing-logging-io-error = Nie można { $operation } w { $path }: { $error }; sprawdź ścieżkę i jej uprawnienia, a potem ponów polecenie indeksowania.
indexing-logging-op-create-directory = utworzyć folder dziennika
indexing-logging-op-open = otworzyć dziennik
indexing-logging-op-write = zapisać dziennik
indexing-logging-op-inspect = sprawdzić dziennik
indexing-logging-op-rotate = wykonać rotację dziennika
indexing-logging-op-read = odczytać dziennik
indexing-logging-op-remove-rotation = usunąć stary plik rotacji dziennika
indexing-logging-debug = Debug: { $message }

## indexing-publication

indexing-publication-path-error = { $path }: { $error }. Sprawdź, czy ścieżka jest dostępna do zapisu oraz czy jest wolne miejsce na dysku, a potem ponów polecenie.
indexing-publication-file-in-use = Nie można zastąpić { $file }, bo inny program ma ten plik otwarty, prawdopodobnie skill-finder. Zamknij ten program, a potem uruchom: skill-finder build. Poprzedni indeks został zachowany.
indexing-publication-replace-failed = Nie można zastąpić { $file }: { $error }. Poprzedni indeks został zachowany.

## indexing-summary

indexing-summary-block =
    Podsumowanie:
      Model: { $model }
      Długość wektora: { $dimension }
      Umiejętności objęte próbą: { $attempted }
      Umiejętności użyte ponownie: { $reused }
      Czas indeksowania na umiejętność (uśredniony w partii, ms): { $timing }{ "\u000A" }
indexing-summary-not-available = brak
indexing-summary-timing = min={ $minimum }, max={ $maximum }, średnia={ $average }
indexing-summary-no-skills-embedded = brak (nie osadzono żadnych umiejętności)

## listing

listing-two-filters = Polecenie list przyjmuje jeden wzorzec z symbolami wieloznacznymi albo --regex. Usuń jeden filtr i spróbuj ponownie.
listing-wildcard-invalid = Wzorzec z symbolami wieloznacznymi dla polecenia list jest nieprawidłowy. Podaj prawidłowy wzorzec nazwy, na przykład '[AB]*'.
listing-regex-invalid = Wzorzec --regex jest nieprawidłowy. Podaj obsługiwane wyrażenie, na przykład '^[AB]'.
listing-regex-limit = Wzorzec --regex przekroczył obsługiwany limit dopasowania. Uprość wyrażenie i spróbuj ponownie.

## main
main-move-index = Przenieść z { $name }? [t/N]
main-overlap = Katalogi źródłowe i docelowe nakładają się

main-language-unsupported = Język "{ $language }" jest niedostępny, więc używany jest angielski.
main-failed = Błąd: { $message }
main-warning = Ostrzeżenie: { $message }
main-internal-failure = Narzędzie zatrzymało się, ponieważ wystąpił błąd wewnętrznej zależności. Sprawdź konfigurację i wybrany indeks, a następnie ponów polecenie.
main-executable-unknown = Narzędzie nie może ustalić położenia swojego pliku wykonywalnego. Sprawdź dostęp do pliku wykonywalnego i ponów polecenie.
main-current-folder-unreadable = Nie można odczytać bieżącego folderu. Uruchom polecenie z dostępnego folderu albo podaj pełną ścieżkę w --persist-plan.
main-agents-not-saved = Ostrzeżenie: domyślna lista agentów nie została zapisana w konfiguracji. { $error }
main-terminal-needed = Polecenie migrate potrzebuje terminala, aby pokazać listę wyboru, a przekierowane wejście nigdy nie jest odczytywane. Uruchom je w terminalu albo dodaj --regex PATTERN, aby wybrać umiejętności według nazwy, albo dodaj --dry-run, aby zobaczyć podgląd planu.
main-cancelled = Anulowano. Nic nie zmieniono.
main-plan-saved = Plan zapisano w { $path }
main-checklist-terminal-failed = Lista wyboru nie mogła użyć terminala: { $error }. Użyj zamiast tego --regex lub --dry-run.
main-confirm-terminal-needed = Polecenie migrate potrzebuje terminala, aby poprosić o potwierdzenie. Uruchom je w terminalu albo dodaj --no-confirm.
main-answer-unreadable = Nie udało się odczytać odpowiedzi: { $error }.
main-rebuild-question = Indeks zbudował inny koder, więc wszystkie umiejętności trzeba osadzić ponownie. Czy najpierw zbudować indeks ponownie? [T/n]
main-rebuild-needs-answer = Indeks zbudował inny koder, więc migrate potrzebuje Twojej odpowiedzi, aby najpierw zbudować go ponownie. Uruchom ponownie z --force-rebuild albo uruchom: skill-finder rebuild
main-move-question-agents = Przenieść umiejętności: { $moves } i usunąć foldery: { $folders } z folderów agentów? [t/N]
main-move-question-sources = Przenieść umiejętności: { $moves } i usunąć foldery: { $folders } z folderów źródłowych? [t/N]
main-stdin-not-utf8 = Nie można odczytać żądania ze standardowego wejścia jako tekstu UTF-8. Wyślij jeden obiekt JSON w UTF-8 z polem query.
main-answer-yes = y yes tak t

## maintenance

maintenance-using-model = używany model: { $model }
maintenance-inferred-root = Użyto wywnioskowanego folderu głównego umiejętności: { $path }
maintenance-failed = Błąd: { $error }
maintenance-skills-total = umiejętności: { $total }
maintenance-scope-count = zakres { $scope }: { $count }
maintenance-no-index = stan: nie znaleziono indeksu w { $path }. Zbuduj go, uruchamiając: skill-finder build
maintenance-warnings = ostrzeżenia: { $count }
maintenance-log = dziennik: { $path }
maintenance-description = opis: { $text }
maintenance-description-unset = (nie ustawiono)
maintenance-built = zbudowano: { $built }
maintenance-age = wiek: { $age }
maintenance-model = model: { $model }
maintenance-index-file = plik indeksu: { $name }
maintenance-index-location = położenie indeksu: { $path }
maintenance-no-filename = Wybrana ścieżka indeksu { $path } nie ma nazwy pliku. Podaj ścieżkę pliku indeksu w --index-path lub index.path w skill-finder.toml.
maintenance-cannot-resolve-location = Nie można ustalić wybranego położenia indeksu { $path }: { $error }. Sprawdź ten folder i podaj użyteczną ścieżkę w --index-path lub index.path.
maintenance-age-seconds =
    { $amount ->
        [one] { $amount } sekundę temu
        [few] { $amount } sekundy temu
        [many] { $amount } sekund temu
       *[other] { $amount } sekundy temu
    }
maintenance-age-minutes =
    { $amount ->
        [one] { $amount } minutę temu
        [few] { $amount } minuty temu
        [many] { $amount } minut temu
       *[other] { $amount } minuty temu
    }
maintenance-age-hours =
    { $amount ->
        [one] { $amount } godzinę temu
        [few] { $amount } godziny temu
        [many] { $amount } godzin temu
       *[other] { $amount } godziny temu
    }
maintenance-age-days =
    { $amount ->
        [one] { $amount } dzień temu
        [few] { $amount } dni temu
        [many] { $amount } dni temu
       *[other] { $amount } dnia temu
    }

## migrate-checklist

migrate-checklist-only-in = tylko w { $agent }
migrate-checklist-identical-in = identyczne w { $agents }
migrate-checklist-differs-explicit = kopia w { $agent } różni się od pozostałych źródeł
migrate-checklist-differs-agents = kopia agenta { $agent } różni się od kopii pozostałych agentów

## migrate-classify

migrate-classify-link-in-root = już w folderze głównym
migrate-classify-link-elsewhere = zarządzane gdzie indziej
migrate-classify-link-inside = zawiera dowiązanie

## migrate-execute
migrate-execute-projection = Usunięcia ze źródła: { $removed }. Cel, dodania: { $add }, zmiany: { $update }, usunięcia: { $remove }.
migrate-execute-skip = pominięto
migrate-execute-scope = globalny
migrate-execute-rebuild-src = Nieaktualny indeks { $name }. Ponów publikację lub uruchom build: { $error }
migrate-execute-rebuild-dest = Uruchom build --index-name { $name }: { $error }
migrate-execute-remaining = { $file }: { $error }. Sprawdź kopię źródłową.
migrate-execute-moved-folder = Przeniesiono { $file }
migrate-execute-pending = Opublikowano oczekującą kopię { $file }
migrate-execute-restore = Przywrócono źródło: { $file }
migrate-execute-stale = Nieaktualne źródło { $file }. Uruchom build dla indeksu źródłowego.
migrate-execute-transfer-file = Nieprawidłowy plik źródłowy
migrate-execute-transfer-mismatch = Kopia nie odpowiada źródłu.
migrate-execute-transfer-conflict = Konflikt oczekującej kopii. Sprawdź źródło przed przebudową.
migrate-execute-transfer-check = Nie udało się sprawdzić celu
migrate-execute-transfer-exists = Cel już istnieje
migrate-execute-transfer-verify = Nie udało się sprawdzić kopii
migrate-execute-transfer-changed = Plan przenoszenia uległ zmianie. Ponów podgląd.
migrate-execute-transfer-unsafe = Niebezpieczny cel
migrate-execute-transfer-invalid = Błędny cel
migrate-execute-transfer-folder = Nieprawidłowy katalog źródłowy
migrate-execute-transfer-missing = Brak indeksu źródłowego. Uruchom build.

migrate-execute-copy-failed = kopiowanie nie powiodło się: { $error }
migrate-execute-digest-mismatch = sumy kontrolne nie są zgodne
migrate-execute-rename-failed = zmiana nazwy nie powiodła się: { $error }
migrate-execute-remove-failed = nie udało się usunąć źródła: { $error }
migrate-execute-rebuild-failed = Ponowne zbudowanie indeksu nie powiodło się. Napraw błąd widoczny powyżej i uruchom migrate ponownie.
migrate-execute-bootstrap-missing = Źródło umiejętności startowej { $path } nie istnieje. Zainstaluj skill-finder ponownie, a potem uruchom migrate jeszcze raz. Nic nie zostało zmienione.

## migrate-mod

migrate-mod-selector-required = Polecenie migrate wymaga opcji --agent NAME[,NAME...] albo jednej lub kilku opcji --skill-source PATH. Wybierz jedno źródło, na przykład: skill-finder migrate --agent claude --dry-run.

## migrate-persist

migrate-persist-missing-folder = Folder wyjściowy { $path } nie istnieje. Utwórz go albo wybierz inną lokalizację w opcji --persist-plan.
migrate-persist-not-writeable = Lokalizacja wyjściowa { $path } nie jest dostępna do zapisu. Wybierz inną lokalizację w opcji --persist-plan PATH.

## migrate-plan

migrate-plan-differs = różnice: { $files }
migrate-plan-index-missing = Brak indeksu w { $path }.
migrate-plan-index-no-index-or-skills = Indeks nie istnieje i nie ma umiejętności do zaindeksowania.
migrate-plan-index-different-encoder = Indeks został utworzony przez inny koder.

## migrate-plan_build

migrate-plan-build-no-root = Nie ustawiono folderu głównego umiejętności. Uruchom ponownie z opcją --skills-root PATH, na przykład: skill-finder migrate --agent claude --skills-root ./skills
migrate-plan-build-exclude-needs-regex = Opcja --exclude jest poprawna tylko z --regex. Dodaj --regex PATTERN albo usuń --exclude.
migrate-plan-build-regex-invalid = Wzorzec --regex jest niepoprawny. Podaj obsługiwane wyrażenie, na przykład '^(rust|python)-'.
migrate-plan-build-regex-limit = Wzorzec --regex przekroczył obsługiwany limit dopasowania. Uprość wyrażenie i spróbuj ponownie.
migrate-plan-build-agent-overlap = Folder agenta { $agent } ({ $folder }) nakłada się na folder główny umiejętności { $root }. Źródło i cel muszą być oddzielnymi folderami. Wybierz inny folder główny umiejętności.
migrate-plan-build-bootstrap-name = umiejętność startowa skill-finder
migrate-plan-build-bootstrap-case = Umiejętność { $name } nie została przeniesiona. Jej nazwa pasuje do folderu umiejętności startowej skill-finder, bez względu na wielkość liter. Aby ją przenieść, zmień nazwę folderu i uruchom migrate ponownie.
migrate-plan-build-not-selected = nazwa nie została wybrana przez --regex
migrate-plan-build-not-ticked = nie zaznaczono
migrate-plan-build-copies-differ = Wybrane foldery źródłowe zawierają różne kopie tej umiejętności. Wybierz tylko jedną kopię, aby ją przenieść.
migrate-plan-build-root-differs = folder główny zawiera inną umiejętność o tej nazwie
migrate-plan-build-in-scope = już w zakresie agenta
migrate-plan-build-in-root = już w folderze głównym
migrate-plan-build-identical-kept = zachowano identyczną kopię z { $keeper }
migrate-plan-build-plugin-managed = zarządzana przez wtyczkę
migrate-plan-build-preview-failed = Podgląd indeksu jest niedostępny: { $message }
migrate-plan-build-agent-missing = Agent { $agent }: folder umiejętności { $folder } nie istnieje.
migrate-plan-build-agent-missing-hint = Nic nie zmieniono. Jeśli umiejętności są w innym folderze, uruchom: skill-finder migrate --skill-source PATH. Migrate przeniesie wtedy umiejętności z tego folderu i zainstaluje tam umiejętność skill-finder.
migrate-plan-build-agent-redirect = Agent { $agent }: folder domowy jest przekierowany przez { $variable } i nie istnieje ({ $home }). Pominięto; folder domyślny nie jest używany.
migrate-plan-build-agent-unreadable = Agent { $agent }: nie można odczytać { $folder }: { $why }. Pominięto.
migrate-plan-build-agent-same-folder = Agent { $agent } używa tego samego folderu co { $first }. Folder jest przetwarzany raz, jako { $first }.
migrate-plan-build-agent-discovered = Agent { $agent } został znaleziony automatycznie. Aby go zachować, dodaj ten wiersz do [agents.home]: { $agent } = "{ $relative }"
migrate-plan-build-leftover-temp = Zostanie usunięty tymczasowy folder pozostały po przerwanym uruchomieniu: { $path }
migrate-plan-build-conflict-stays = Umiejętność { $name } w { $holder } pozostaje na miejscu: { $reason }.
migrate-plan-build-bootstrap-source-missing = Źródło umiejętności startowej { $path } nie istnieje. Rzeczywiste uruchomienie zakończy się kodem wyjścia 1, zanim cokolwiek zmieni.

## migrate-registry

migrate-registry-home-not-table = agents.home musi być tabelą. Popraw tę sekcję w wybranym pliku konfiguracji.
migrate-registry-home-folder = agents.home.{ $name } musi być folderem względnym bez `..`. Popraw ten klucz w wybranym pliku konfiguracji.
migrate-registry-home-name = agents.home.{ $name } nie jest poprawną nazwą agenta. Użyj małych liter, cyfr i łączników.
migrate-registry-redirect-no-home = agents.redirect.{ $name } nie ma odpowiadającego klucza w agents.home. Dodaj agenta do [agents.home].
migrate-registry-redirect-not-table = agents.redirect musi być tabelą. Popraw tę sekcję w wybranym pliku konfiguracji.
migrate-registry-redirect-empty = agents.redirect.{ $name } musi być niepustą wartością tekstową. Popraw ten klucz.
migrate-registry-no-profile = Nie można ustalić folderu profilu użytkownika. Ustaw USERPROFILE (lub HOME) i uruchom ponownie.
migrate-registry-unknown-agent = Nieznany agent '{ $first }'. Skonfigurowani agenci: { $configured }. Znalezieni w tym uruchomieniu: { $found }.
migrate-registry-unknown-agent-ambiguous = Znaleziono w dwóch miejscach i nie użyto: { $list }.
migrate-registry-unknown-agent-hint = Dodaj agenta do [agents.home] w konfiguracji, aby go użyć.
migrate-registry-none = brak
migrate-registry-read-failed = Nie można odczytać { $path }: { $error }
migrate-registry-parse-failed = Nie można przeanalizować { $path }: { $error }
migrate-registry-write-failed = Nie można zapisać { $path }: { $error }

## migrate-report_text

migrate-report-text-skill-count =
    { $count ->
        [one] { $count } umiejętność
        [few] { $count } umiejętności
        [many] { $count } umiejętności
       *[other] { $count } umiejętności
    }
migrate-report-text-move-count =
    { $count ->
        [one] { $count } przeniesienie
        [few] { $count } przeniesienia
        [many] { $count } przeniesień
       *[other] { $count } przeniesienia
    }
migrate-report-text-removal-count =
    { $count ->
        [one] { $count } usunięcie
        [few] { $count } usunięcia
        [many] { $count } usunięć
       *[other] { $count } usunięcia
    }
migrate-report-text-stage-heading = Etap { $number } z 7 - { $title }
migrate-report-text-selection-all = wszystkie umiejętności; bez --regex
migrate-report-text-selection-regex = nazwy pasujące do "{ $pattern }"
migrate-report-text-selection-regex-exclude = nazwy niepasujące do "{ $pattern }"
migrate-report-text-selection-title = Wybór ({ $selection })
migrate-report-text-move-global-title = Przeniesienie do globalnego folderu głównego ({ migrate-report-text-skill-count })
migrate-report-text-move-scope-title = Przeniesienie do zakresów agentów ({ migrate-report-text-skill-count })
migrate-report-text-remove-title = Usunięcie ({ migrate-report-text-skill-count })
migrate-report-text-not-moved-title = Nie przeniesiono ({ migrate-report-text-skill-count })
migrate-report-text-other-title = Inne zmiany
migrate-report-text-index-title = Indeks ({ $mode })
migrate-report-text-index-mode-incremental = przyrostowo; bez pobierania modelu
migrate-report-text-index-mode-none = bez budowania; nic nie jest przenoszone
migrate-report-text-none = brak
migrate-report-text-source-counts = kandydatów: { $candidates }, wybranych: { $selected }, pominiętych: { $skipped }
migrate-report-text-agent-line = { $name }  { $counts }{ $note }
migrate-report-text-skills-folder = folder umiejętności { $folder }
migrate-report-text-home-redirected = folder domowy przekierowany przez { $variable }
migrate-report-text-skipped-redirect-missing = { "; " }folder domowy jest przekierowany przez { $variable } i nie istnieje; pominięto
migrate-report-text-skipped-not-usable = { "; " }folder nie nadaje się do użycia; pominięto (zobacz ostrzeżenia)
migrate-report-text-from = Z { $folder }
migrate-report-text-to = Do { $root }
migrate-report-text-scope-differs = { $name }: różnice między { $agents } ({ $files })
migrate-report-text-agents-joined = { $left } i { $right }
migrate-report-text-copy-destination = { $holder } -> { $destination }
migrate-report-text-remove-intro-agent = Identyczna kopia pozostaje w folderze głównym; kopia agenta zostanie usunięta po potwierdzeniu zgodności:
migrate-report-text-remove-intro-source = Identyczna kopia pozostaje w folderze głównym; kopia źródłowa zostanie usunięta po potwierdzeniu zgodności:
migrate-report-text-group-heading = { $title }:
migrate-report-text-group-conflict-explicit = konflikt (różne kopie o tej samej nazwie)
migrate-report-text-group-conflict-root = konflikt (folder główny zawiera inną umiejętność o tej nazwie; nic nie zostanie nadpisane)
migrate-report-text-group-link = dowiązanie lub punkt połączenia (agent nadal ją udostępnia, dopóki jej właściciel nie usunie dowiązania)
migrate-report-text-group-plugin = zarządzane przez wtyczkę (rejestracja należy do agenta i wtyczki)
migrate-report-text-group-invalid = niepoprawne
migrate-report-text-group-bootstrap = umiejętność startowa
migrate-report-text-group-unselected = niewybrane
migrate-report-text-skill-reason = { $name }  ({ $reason })
migrate-report-text-link-owner = { $name } -> { $owner } ({ $reason })
migrate-report-text-link-plain = { $name } ({ $reason })
migrate-report-text-plugin-owner = { $name }  (wtyczka: { $owner }; zachowaj rejestrację w { $keeper })
migrate-report-text-plugin-package = { $name }  (pakiet wtyczki; zachowaj rejestrację w { $keeper })
migrate-report-text-owning-application = aplikacji będącej właścicielem
migrate-report-text-seed-config = Zapisz domyślną listę agentów w { $destination }
migrate-report-text-create-scope-folder = Utwórz folder zakresu { $destination }
migrate-report-text-create-skills-root = Utwórz folder główny umiejętności { $destination }
migrate-report-text-remove-leftover = Usuń pozostały folder tymczasowy { $source }
migrate-report-text-install-replaces = Zainstaluj umiejętność startową w { $destination } (zastępuje inną kopię; kopia zapasowa w { $backup })
migrate-report-text-install-new = Zainstaluj umiejętność startową w { $destination } (nowa)
migrate-report-text-scope-global = globalny
migrate-report-text-scope-count = { $scope } { $count }
migrate-report-text-scope-counts = { " " }({ $parts })
migrate-report-text-index-add-count = Do dodania: { $count }{ $scopes }
migrate-report-text-index-update-count = Do aktualizacji: { $count }{ $scopes }
migrate-report-text-index-remove-count = Do usunięcia: { $count }{ $scopes }
migrate-report-text-index-counts = { $add }   { $update }   { $remove }
migrate-report-text-index-add-entry = Dodaj { $name }{ $agent }
migrate-report-text-index-update-entry = Zaktualizuj { $name }{ $agent }
migrate-report-text-index-remove-entry = Usuń { $name }{ $agent }
migrate-report-text-index-missing-yes = Brak indeksu: tak
migrate-report-text-index-missing-no = Brak indeksu: nie
migrate-report-text-index-unusable = Plik indeksu istnieje, ale nie można go użyć: { $reason } Budowanie utworzy nowy indeks ze wszystkich umiejętności.
migrate-report-text-index-rebuild-first = { $encoder } Rzeczywiste uruchomienie najpierw poprosi o ponowne zbudowanie indeksu albo zbuduje go od razu z opcją --force-rebuild.
migrate-report-text-index-path = Ścieżka indeksu: { $path }
migrate-report-text-model = Model: { $model }
migrate-report-text-model-unknown = nieznany
migrate-report-text-summary = Podsumowanie: { $global } do folderu globalnego, { $scope } do zakresów agentów, { $removals }; nie przeniesiono: { $not_moved }.
migrate-report-text-warnings-none = Ostrzeżenia: brak
migrate-report-text-warnings-count = Ostrzeżenia: { $count }
migrate-report-text-warning-item = - { $message }
migrate-report-text-exit-code-aim = Oczekiwany kod wyjścia rzeczywistego uruchomienia: { $code }
migrate-report-text-run-for-real = Uruchom rzeczywiście: { $command }
migrate-report-text-heading-dry-run = PRÓBNY PRZEBIEG - nic nie zostanie zmienione.
migrate-report-text-heading-plan = PLAN - nic nie zostało jeszcze zmienione.
migrate-report-text-command = Polecenie: { $command }
migrate-report-text-skills-root = Folder główny umiejętności: { $root }
migrate-report-text-index = Indeks: { $path }
migrate-report-text-totals = Razem: przeniesiono do folderu globalnego: { $global }; do zakresów agentów: { $scope }; usunięto duplikaty: { $removed }; nie przeniesiono: { $not_moved }.
migrate-report-text-exit-code = Kod wyjścia: { $code }
migrate-report-text-outcome-skipped = { $name }: pominięto ({ $reason })
migrate-report-text-outcome = { $name }: { $outcome }
migrate-report-text-extra-outcome = { $key }: { $value }
migrate-report-text-keep-root = Aby zachować ten folder główny dla wyszukiwania i budowania, ustaw w konfiguracji: skills.root = '{ $root }'
migrate-report-text-outcome-moved = przeniesiono
migrate-report-text-outcome-removed-duplicate = usunięto duplikat
migrate-report-text-outcome-skipped-word = pominięto
migrate-report-text-outcome-failed = nie udało się
migrate-report-text-note-create-folder = (utworzenie folderu { $dest })
migrate-report-text-note-config-seed = (domyślna konfiguracja)
migrate-report-text-note-skill-reason = { $skill } (powód)
migrate-report-text-note-leftover = (pozostałość { $source })
migrate-report-text-note-bootstrap-backup = (kopia zapasowa umiejętności startowej)
migrate-report-text-note-bootstrap = (umiejętność startowa { $dest })
migrate-report-text-note-closing-build = (końcowe budowanie)
migrate-report-text-note-failed = nie udało się: { $detail }
migrate-report-text-note-failed-exit-code = nie udało się: kod wyjścia { $code }

## migrate-sources

migrate-sources-bootstrap = Ścieżka --skill-source { $path } wskazuje umiejętność startową skill-finder. Wybierz folder umiejętności, który ją zawiera.
migrate-sources-administrator = Ścieżka --skill-source { $path } wskazuje folder umiejętności administratora. Podaj istniejący, czytelny folder umiejętności użytkownika.
migrate-sources-invalid = Nie można użyć --skill-source { $path }. Podaj istniejący, czytelny folder umiejętności.
migrate-sources-overlap = Folder --skill-source { $path } nakłada się na { $other }. Wybierz oddzielne foldery źródła i celu.

## protocol

protocol-query-not-string = Pole "query" musi być tekstem. Wyślij zapytanie tekstowe, na przykład { "{" }"query": "code review"{ "}" }.
protocol-agent-not-string = Pole "agent" musi być tekstem. Wyślij jedną nazwę agenta, na przykład { "{" }"query": "code review", "agent": "claude"{ "}" }, albo pomiń pole.
protocol-multiple-queries = Polecenie zawiera wiele argumentów zapytania. Użyj parse_command_batch, aby przetworzyć niezależne wyszukiwania, albo ujmij zapytanie z wieloma słowami w cudzysłów jako jeden argument.
protocol-batch-entry-error = Element zbioru { $position }: { $error }
protocol-debug-not-boolean = Pole "debug" musi być wartością logiczną. Ustaw true lub false albo pomiń pole.
protocol-unknown-argument = Argument polecenia { $argument } nie jest obsługiwany. Uruchom: skill-finder search "code review" [--top-n N] albo wyślij żądanie JSON na standardowe wejście.
protocol-duplicate-debug = Flagę --debug podano więcej niż raz. Użyj jej tylko raz, aby włączyć komunikaty debugowania, albo pomiń ją, aby je wyłączyć.

## search

search-query-embedding-nonfinite = Osadzenie zapytania zawiera wartość nieskończoną lub nieliczbową. Ponów wyszukiwanie z prawidłowym osadzeniem.
search-skill-embedding-dimension = Osadzenie umiejętności ma inny wymiar niż zapytanie. Zbuduj indeks ponownie ze skonfigurowanym modelem osadzania.
search-skill-embedding-nonfinite = Osadzenie umiejętności zawiera wartość nieskończoną lub nieliczbową. Zbuduj indeks ponownie ze skonfigurowanym modelem osadzania.

## settings
settings-collision = Powtórzona nazwa lub ścieżka indeksu { $name }
settings-name-invalid = Błędna nazwa indeksu '{ $name }'
settings-catalog-path-empty = Pusta wartość index.path
settings-catalog-missing = Brak katalogów indeksu
settings-catalog-empty = Wymagany jest co najmniej jeden indeks
settings-catalog-mix = Nie łącz [[index]] z dawnymi ustawieniami lokalizacji

settings-folder-unknown = Nie można ustalić folderu konfiguracji na podstawie ścieżki pliku wykonywalnego. Sprawdź ścieżkę pliku wykonywalnego i uruchom narzędzie ponownie.
settings-skill-root-empty = Zmienna SKILL_ROOT jest pusta. Ustaw ją na dostępny folder umiejętności albo usuń zmienną.
settings-root-not-table = Główny element konfiguracji musi być tabelą TOML. Popraw wybrany plik konfiguracji.
settings-section-not-table = Ustawienie { $setting } musi być w tabeli. Popraw tę sekcję w wybranym pliku konfiguracji.
settings-string-required = Ustawienie { $setting } musi być tekstem. Popraw to ustawienie w wybranym pliku konfiguracji.
settings-index-path-empty = Ustawienie index.path jest puste. Ustaw w nim ścieżkę pliku indeksu w wybranym pliku konfiguracji albo usuń ustawienie, aby użyć wartości domyślnej.
settings-model-location-is-file = Ustawienie { $setting } wskazuje { $path }, a to jest plik. Ustaw w wybranym pliku konfiguracji ścieżkę folderu albo usuń ustawienie, aby użyć folderu models obok pliku wykonywalnego.
settings-cli-path-unresolved = Nie można ustalić ścieżki z wiersza poleceń na podstawie folderu wywołania. Sprawdź bieżący folder i uruchom narzędzie ponownie.
settings-root-relative = Ustawienie skills.root musi być ścieżką bezwzględną, ale { $root } jest względna. Ustaw skills.root lub SKILL_ROOT na bezwzględną ścieżkę folderu.
settings-selected-unreadable = Nie można odczytać jawnie wybranego pliku konfiguracji { $path }. Sprawdź uprawnienia i kodowanie pliku albo wybierz inny plik za pomocą --config PATH.
settings-file-unreadable = Nie można odczytać pliku konfiguracji { $path }. Sprawdź uprawnienia i kodowanie pliku albo zmień jego nazwę, aby uruchomić z ustawieniami domyślnymi.
settings-file-invalid = Nie można odczytać pliku konfiguracji { $path }: { $detail } w wierszu { $line }, w kolumnie { $column }. Popraw ten wiersz albo zmień nazwę pliku, aby uruchomić z ustawieniami domyślnymi.

settings-root-entry = Pusta ścieżka w { $source }, pozycja { $entry }. Podaj ścieżkę lub usuń wpis.
settings-path-env = Ustawienie { $setting } odwołuje się do pustej lub nieistniejącej zmiennej { $name }. Ustaw zmienną lub zmień ścieżkę.
settings-log-name = Nieprawidłowa wartość log.name. Podaj nazwę pliku bez ścieżki.
settings-no-skills = Nie znaleziono umiejętności w { $root }. Sprawdź pliki i wykluczenia. Zachowano poprzedni indeks.
settings-embed-failed = Nie udało się zakodować { $failed } z { $total } umiejętności. Pierwszy błąd { $path }: { $reason }. Popraw go i uruchom skill-finder build.
settings-disabled = ostrzeżenia: niedostępne
    dziennik: wyłączony
settings-skip-build = Ostrzeżenie: pominięto skill-finder podczas indeksowania: { $path }
settings-migrate-help = Podaj jeden katalog docelowy. Pozostałe ścieżki będą pominięte z ostrzeżeniem.
settings-extra-roots = Ostrzeżenie: migrate obsługuje jeden katalog docelowy. Użyto { $path }. Liczba pominiętych ścieżek: { $count }.
settings-skip-migrate = Ostrzeżenie: pominięto skill-finder podczas migracji: { $path }
settings-case = Nazwa folderu odpowiada skill-finder bez uwzględniania wielkości liter ASCII.
settings-repository = Przetwarzanie repozytorium umiejętności: { $path }
settings-root = katalog: { $path }
settings-unavailable = katalogi: niedostępne (uruchom skill-finder build)
settings-invalid-roots = Metadane skill_roots są niespójne. Uruchom skill-finder build.
settings-secondary = Nie można przenieść do { $path } w dodatkowym katalogu { $root }. Wybierz inną ścieżkę przez --skill-root.

## cli
cli-selector-conflict = Wybierz --index-name albo --index-path.
cli-transfer-selectors = Wybierz jedno źródło --source i inny cel --index-name bez --skill-source.
## help
help-opt-index-name = Wybierz indeksy po dokładnej nazwie. Domyślnie wszystkie w kolejności konfiguracji. Dla migrate wybierz jeden cel. Nie łącz z --index-path.
help-opt-source = Przenieś umiejętności do --index-name. Filtruj przez --agent, wzorzec lub --regex. Zachowaj zakres i odśwież oba indeksy bez instalacji programu.
## main
main-invalid-name = Nieznana lub powtórzona nazwa indeksu "{ $name }".
main-one-target = Wybierz jeden cel przez --index-name.
main-root-outside = Wybierz katalog indeksu docelowego.
main-unset = (nie ustawiono)
main-group =
    indeks: { $name }
    opis: { $description }
    ścieżka: { $path }
