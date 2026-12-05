#!/bin/sh
# Exercise Linux/macOS placement semantics with a native-shell executable fixture.
set -eu
repo=$(CDPATH= cd "$(dirname "$0")/.." && pwd)
fixture=$(mktemp -d "$repo/temp/shell-install-test.XXXXXX")
mkdir -p "$fixture/tools" "$fixture/source" "$fixture/skills library"
printf 'shared runtime fixture\n' > "$fixture/source/libonnxruntime.so"
printf 'macOS runtime fixture\n' > "$fixture/source/libonnxruntime.dylib"
printf '#!/bin/sh\nprintf "%%s\\n" "$FIXTURE_HOST"\n' > "$fixture/tools/uname"
printf '#!/bin/sh\nprintf "skill-finder fixture\\n"\n' > "$fixture/source/skill-finder"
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
    sh "$repo/install.sh" --install-root "$install" --skills-root "$fixture/skills library" --executable-path "$fixture/source/skill-finder" --runtime-directory "$fixture/source"
    cmp "$fixture/source/libonnxruntime.so" "$application/libonnxruntime.so"
    cmp "$fixture/source/libonnxruntime.dylib" "$application/libonnxruntime.dylib"
    test -x "$application/skill-finder"
    test -f "$application/skill-finder.toml"
    test -f "$install/skills/skill-finder/SKILL.md"
    cmp "$repo/LICENSE" "$install/skills/skill-finder/LICENSE"
    test "$(head -n 1 "$install/skills/skill-finder/SKILL.md")" = '---'
    grep -F "scripts/skill-finder" "$install/skills/skill-finder/SKILL.md" >/dev/null
    "$application/skill-finder" --help >/dev/null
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
done
if sh "$repo/install.sh" --install-root "$fixture/missing" --skills-root "$fixture/skills library" --executable-path "$fixture/absent"; then
    printf 'Missing executable should fail\n' >&2; exit 1
fi
test ! -d "$fixture/missing"
printf 'Shell installer checks passed. Fixtures: %s\n' "$fixture"
