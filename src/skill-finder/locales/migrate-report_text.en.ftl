migrate-skill-count =
    { $count ->
        [one] { $count } skill
       *[other] { $count } skills
    }
migrate-report-text-move-count =
    { $count ->
        [one] { $count } move
       *[other] { $count } moves
    }
migrate-report-text-removal-count =
    { $count ->
        [one] { $count } removal
       *[other] { $count } removals
    }
migrate-report-text-stage-heading = Stage { $number } of 7 - { $title }
migrate-report-text-selection-all = all skills; no --regex
migrate-report-text-selection-regex = names matching "{ $pattern }"
migrate-report-text-selection-regex-exclude = names not matching "{ $pattern }"
migrate-report-text-selection-title = Selection ({ $selection })
migrate-report-text-move-global-title = Move to the global root ({ migrate-skill-count })
migrate-report-text-move-scope-title = Move to agent scopes ({ migrate-skill-count })
migrate-report-text-remove-title = Remove ({ migrate-skill-count })
migrate-report-text-not-moved-title = Not moved ({ migrate-skill-count })
migrate-report-text-other-title = Other changes
migrate-report-text-index-title = Index ({ $mode })
migrate-report-text-index-mode-incremental = incremental; no model download
migrate-report-text-index-mode-none = no build; nothing moves
migrate-report-text-none = none
migrate-report-text-source-counts = { $candidates } candidates, { $selected } selected, { $skipped } skipped
migrate-report-text-agent-line = { $name }  { $counts }{ $note }
migrate-report-text-skills-folder = skills { $folder }
migrate-report-text-home-redirected = home redirected by { $variable }
migrate-report-text-skipped-redirect-missing = home folder redirected by { $variable } and missing; skipped
migrate-report-text-skipped-not-usable = folder not usable; skipped (see warnings)
migrate-report-text-from = From { $folder }
migrate-report-text-to = To { $root }
migrate-report-text-scope-differs = { $name }: differs between { $agents } ({ $files })
migrate-report-text-agents-joined = { $left } and { $right }
migrate-report-text-copy-destination = { $holder } -> { $destination }
migrate-report-text-remove-intro-agent = Identical copy kept in the root; the agent copy is removed after a verified match:
migrate-report-text-remove-intro-source = Identical copy kept in the root; the source copy is removed after a verified match:
migrate-report-text-group-heading = { $title }:
migrate-report-text-group-conflict-explicit = conflict (different copies of the same name)
migrate-report-text-group-conflict-root = conflict (the root holds a different skill of this name; nothing is overwritten)
migrate-report-text-group-link = link or junction (the agent keeps advertising it until its owner removes the link)
migrate-report-text-group-plugin = plugin-managed (registration belongs to the agent and the plugin)
migrate-report-text-group-invalid = invalid
migrate-report-text-group-bootstrap = bootstrap
migrate-report-text-group-unselected = not selected
migrate-report-text-skill-reason = { $name }  ({ $reason })
migrate-report-text-link-owner = { $name } -> { $owner } ({ $reason })
migrate-report-text-link-plain = { $name } ({ $reason })
migrate-report-text-plugin-owner = { $name }  (plugin: { $owner }; keep it registered in { $keeper })
migrate-report-text-plugin-package = { $name }  (plugin package; keep it registered in { $keeper })
migrate-report-text-owning-application = its owning application
migrate-report-text-seed-config = Write the default agent list to { $destination }
migrate-report-text-create-scope-folder = Create scope folder { $destination }
migrate-report-text-create-skills-root = Create skills root { $destination }
migrate-report-text-remove-leftover = Remove leftover temporary folder { $source }
migrate-report-text-install-replaces = Install bootstrap in { $destination } (replaces a different copy; backup in { $backup })
migrate-report-text-install-new = Install bootstrap in { $destination } (new)
migrate-report-text-scope-global = global
migrate-report-text-scope-count = { $scope } { $count }
migrate-report-text-scope-counts = { " " }({ $parts })
migrate-report-text-index-add-count = Add { $count }{ $scopes }
migrate-report-text-index-update-count = Update { $count }{ $scopes }
migrate-report-text-index-remove-count = Remove { $count }{ $scopes }
migrate-report-text-index-counts = { $add }   { $update }   { $remove }
migrate-report-text-index-add-entry = Add { $name }{ $agent }
migrate-report-text-index-update-entry = Update { $name }{ $agent }
migrate-report-text-index-remove-entry = Remove { $name }{ $agent }
migrate-report-text-index-missing-yes = Index missing: yes
migrate-report-text-index-missing-no = Index missing: no
migrate-report-text-index-unusable = Index file exists but cannot be used: { $reason } The build will create a new one from all skills.
migrate-report-text-index-rebuild-first = { $encoder } A real run will ask to rebuild it first, or rebuild it at once with --force-rebuild.
migrate-report-text-index-path = Index path: { $path }
migrate-report-text-model = Model: { $model }
migrate-report-text-model-unknown = unknown
migrate-report-text-summary = Summary: { $global } to global, { $scope } to agent scopes, { $removals }, { $not_moved } not moved.
migrate-report-text-warnings-none = Warnings: none
migrate-report-text-warnings-count = Warnings: { $count }
migrate-report-text-warning-item = - { $message }
migrate-report-text-exit-code-aim = Exit code a real run aims for: { $code }
migrate-report-text-run-for-real = Run for real: { $command }
migrate-report-text-heading-dry-run = DRY RUN - nothing will be changed.
migrate-report-text-heading-plan = PLAN - nothing has been changed yet.
migrate-report-text-command = Command: { $command }
migrate-report-text-skills-root = Skills root: { $root }
migrate-report-text-index = Index: { $path }
migrate-report-text-totals = Totals: { $global } moved to global, { $scope } to agent scopes, { $removed } duplicates removed, { $not_moved } not moved.
migrate-report-text-exit-code = Exit code: { $code }
migrate-report-text-outcome-skipped = { $name }: skipped ({ $reason })
migrate-report-text-outcome = { $name }: { $outcome }
migrate-report-text-extra-outcome = { $key }: { $value }
migrate-report-text-keep-root = To keep this root for search and build, set in the configuration: skills.root = '{ $root }'
migrate-report-text-outcome-moved = moved
migrate-report-text-outcome-removed-duplicate = removed duplicate
migrate-report-text-outcome-skipped-word = skipped
migrate-report-text-outcome-failed = failed
migrate-report-text-note-create-folder = (create folder { $dest })
migrate-report-text-note-config-seed = (configuration seed)
migrate-report-text-note-skill-reason = { $skill } (reason)
migrate-report-text-note-leftover = (leftover { $source })
migrate-report-text-note-bootstrap-backup = (bootstrap backup)
migrate-report-text-note-bootstrap = (bootstrap { $dest })
migrate-report-text-note-closing-build = (closing build)
migrate-report-text-note-failed = failed: { $detail }
migrate-report-text-note-failed-exit-code = failed: exit code { $code }
