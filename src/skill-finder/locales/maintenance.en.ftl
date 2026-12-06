maintenance-using-model = using: { $model }
maintenance-inferred-root = Using inferred skills root: { $path }
maintenance-failed = Failed: { $error }
maintenance-skills-total = skills: { $total }
maintenance-scope-count = scope { $scope }: { $count }
maintenance-no-index = status: no index found at { $path }. Build one by running: skill-finder build
maintenance-warnings = warnings: { $count }
maintenance-log = log: { $path }
maintenance-description = description: { $text }
maintenance-description-unset = (not set)
maintenance-built = built: { $built }
maintenance-age = age: { $age }
maintenance-model = model: { $model }
maintenance-index-file = index file: { $name }
maintenance-index-location = index location: { $path }
maintenance-no-filename = The selected index path { $path } has no filename. Supply an index file path with --index-path or index.path in skill-finder.toml.
maintenance-cannot-resolve-location = Cannot resolve the selected index location { $path }: { $error }. Check that directory and supply a usable path with --index-path or index.path.
maintenance-age-seconds =
    { $amount ->
        [one] { $amount } second ago
       *[other] { $amount } seconds ago
    }
maintenance-age-minutes =
    { $amount ->
        [one] { $amount } minute ago
       *[other] { $amount } minutes ago
    }
maintenance-age-hours =
    { $amount ->
        [one] { $amount } hour ago
       *[other] { $amount } hours ago
    }
maintenance-age-days =
    { $amount ->
        [one] { $amount } day ago
       *[other] { $amount } days ago
    }
