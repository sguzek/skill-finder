#!/bin/sh
# Exercise Linux/macOS placement semantics with a native-shell executable fixture.
set -eu
repo=$(CDPATH= cd "$(dirname "$0")/.." && pwd)
fixture=$(mktemp -d "$repo/temp/shell-install-test.XXXXXX")
mkdir -p "$fixture/tools" "$fixture/source" "$fixture/skills library"
printf 'shared runtime fixture\n' > "$fixture/source/libonnxruntime.so"
printf 'macOS runtime fixture\n' > "$fixture/source/libonnxruntime.dylib"
printf '#!/bin/sh\nprintf "%%s\\n" "$FIXTURE_HOST"\n' > "$fixture/tools/uname"
cat > "$fixture/source/skill-finder" <<'FIXTURE'
#!/bin/sh
printf 'The installer unexpectedly ran the executable.\n' >&2
exit 1
FIXTURE
chmod +x "$fixture/tools/uname" "$fixture/source/skill-finder"
printf '#!/bin/sh\nprintf "%%s\\n" "$PWD" "$@"\n' > "$fixture/tools/cargo"
chmod +x "$fixture/tools/cargo"
PATH="$fixture/tools:$PATH"
export PATH
sh "$repo/src/skill-finder/build.sh" build --release --locked > "$fixture/build-wrapper.txt"
grep "$repo/src/skill-finder" "$fixture/build-wrapper.txt" >/dev/null
grep -- '--locked' "$fixture/build-wrapper.txt" >/dev/null
for FIXTURE_HOST in Linux Darwin; do
    export FIXTURE_HOST
    install="$fixture/$FIXTURE_HOST application"
    application="$install/skills/skill-finder/scripts"
    selected_index="$fixture/skills library/skill-finder.index.sqlite"
    printf 'pre-existing index contents\n' > "$fixture/index.before"
    cp "$fixture/index.before" "$selected_index"
    sh "$repo/install.sh" --install-root "$install" --skills-root "$fixture/skills library" --executable-path "$fixture/source/skill-finder" --runtime-directory "$fixture/source" > "$fixture/install-output.txt"
    cmp "$fixture/index.before" "$selected_index"
    grep -F 'build --summary' "$fixture/install-output.txt" >/dev/null
    grep -F 'stats' "$fixture/install-output.txt" >/dev/null
    grep -F 'search' "$fixture/install-output.txt" >/dev/null
    cmp "$fixture/source/libonnxruntime.so" "$application/libonnxruntime.so"
    cmp "$fixture/source/libonnxruntime.dylib" "$application/libonnxruntime.dylib"
    test -x "$application/skill-finder"
    test -f "$application/skill-finder.toml"
    test -f "$install/skills/skill-finder/SKILL.md"
    cmp "$repo/LICENSE" "$install/skills/skill-finder/LICENSE"
    test "$(head -n 1 "$install/skills/skill-finder/SKILL.md")" = '---'
    grep -F "scripts/skill-finder" "$install/skills/skill-finder/SKILL.md" >/dev/null
    cmp "$fixture/source/skill-finder" "$application/skill-finder"
    printf '\n# preserve this setting\n' >> "$application/skill-finder.toml"
    cp "$application/skill-finder.toml" "$fixture/config.before"
    sh "$repo/install.sh" --install-root "$install" --skills-root "$fixture/skills library" --executable-path "$fixture/source/skill-finder"
    cmp "$application/skill-finder.toml" "$fixture/config.before"
    test -d "$install/backups"
    sh "$repo/install.sh" --install-root "$install" --skills-root "$fixture/skills library" --executable-path "$fixture/source/skill-finder" --index-path "$fixture/selected index.sqlite" --replace-config
    grep 'selected index.sqlite' "$application/skill-finder.toml" >/dev/null
    cp "$application/skill-finder.toml" "$fixture/config.before"
    printf '[output]\n' > "$application/skill-finder.local.toml"
    if sh "$repo/install.sh" --install-root "$install" --skills-root "$fixture/skills library" --executable-path "$fixture/source/skill-finder" --replace-config; then
        printf 'Overlay replacement should fail\n' >&2; exit 1
    fi
    cmp "$application/skill-finder.toml" "$fixture/config.before"
    test ! -d "$application/models"
    test ! -d "$fixture/skills library/models"
    test ! -d "$selected_index.state"
    test ! -e "$fixture/selected index.sqlite"
done
if sh "$repo/install.sh" --install-root "$fixture/missing" --skills-root "$fixture/skills library" --executable-path "$fixture/absent"; then
    printf 'Missing executable should fail\n' >&2; exit 1
fi
test ! -d "$fixture/missing"
printf 'Shell installer checks passed. Fixtures: %s\n' "$fixture"
