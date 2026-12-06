migrate-skill-count =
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
migrate-report-text-move-global-title = Przeniesienie do globalnego folderu głównego ({ migrate-skill-count })
migrate-report-text-move-scope-title = Przeniesienie do zakresów agentów ({ migrate-skill-count })
migrate-report-text-remove-title = Usunięcie ({ migrate-skill-count })
migrate-report-text-not-moved-title = Nie przeniesiono ({ migrate-skill-count })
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
