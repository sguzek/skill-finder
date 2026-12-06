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
