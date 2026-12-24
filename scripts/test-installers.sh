#!/bin/sh
# Exercise Linux/macOS placement semantics with a native-shell executable fixture.
set -eu
repo=$(CDPATH= cd "$(dirname "$0")/.." && pwd)
mkdir -p "$repo/temp"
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
# The installer reads its distribution (bootstrap, shipped models) from the folder that holds the
# script. Each scenario runs a copy of the installer in its own small repository fixture, so the
# checks do not depend on a models folder in the real working tree.
model_name=jinaai_jina-embeddings-v5-text-nano-retrieval
new_repo_copy() {
    mkdir -p "$1/skills/skill-finder"
    mkdir -p "$1/scripts" "$1/skills/skill-finder/scripts"
    cp "$repo/scripts/update_config.py" "$1/scripts/"
    cp "$repo/skills/skill-finder/scripts/config_move.py" "$1/skills/skill-finder/scripts/"
    cp "$repo/install.sh" "$repo/README.md" "$repo/LICENSE" "$1/"
    cp "$repo/skills/skill-finder/SKILL.md" "$1/skills/skill-finder/"
}
plain="$fixture/repo-without-model"
new_repo_copy "$plain"
sh "$plain/install.sh" --help > "$fixture/usage"
for opt in --runtime --migrate-config --update-config; do grep -F -- "$opt" "$fixture/usage"; done
PATH="$fixture/tools:$PATH"
export PATH
sh "$repo/src/skill-finder/build.sh" build --release --locked > "$fixture/build-wrapper.txt"
grep "$repo/src/skill-finder" "$fixture/build-wrapper.txt" >/dev/null
grep -- '--locked' "$fixture/build-wrapper.txt" >/dev/null
for FIXTURE_HOST in Linux Darwin; do
    export FIXTURE_HOST
    install="$fixture/$FIXTURE_HOST application"
    application="$install/skills/skill-finder/bin"
    selected_index="$fixture/skills library/skill-finder.index.sqlite"
    printf 'pre-existing index contents\n' > "$fixture/index.before"
    cp "$fixture/index.before" "$selected_index"
    sh "$plain/install.sh" --install-root "$install" --skills-root "$fixture/skills library" --runtime native --executable-path "$fixture/source/skill-finder" --runtime-directory "$fixture/source" > "$fixture/install-output.txt"
    cmp "$fixture/index.before" "$selected_index"
    grep -F 'build --summary' "$fixture/install-output.txt" >/dev/null
    grep -F 'stats' "$fixture/install-output.txt" >/dev/null
    grep -F 'search' "$fixture/install-output.txt" >/dev/null
    cmp "$fixture/source/libonnxruntime.so" "$install/skills/skill-finder/lib/libonnxruntime.so"
    cmp "$fixture/source/libonnxruntime.dylib" "$install/skills/skill-finder/lib/libonnxruntime.dylib"
    test -x "$application/skill-finder"
    test -f "$install/skills/skill-finder/skill-finder.toml"
    test -f "$install/skills/skill-finder/SKILL.md"
    cmp "$repo/README.md" "$install/skills/skill-finder/README.md"
    cmp "$repo/LICENSE" "$install/skills/skill-finder/LICENSE"
    test "$(head -n 1 "$install/skills/skill-finder/SKILL.md")" = '---'
    grep -F "bin/skill-finder" "$install/skills/skill-finder/SKILL.md" >/dev/null
    cmp "$fixture/source/skill-finder" "$application/skill-finder"
    printf '\n# preserve this setting\n' >> "$install/skills/skill-finder/skill-finder.toml"
    cp "$install/skills/skill-finder/skill-finder.toml" "$fixture/config.before"
    sh "$plain/install.sh" --install-root "$install" --skills-root "$fixture/skills library" --runtime native --executable-path "$fixture/source/skill-finder"
    cmp "$install/skills/skill-finder/skill-finder.toml" "$fixture/config.before"
    test -d "$install/backups"
    sh "$plain/install.sh" --install-root "$install" --skills-root "$fixture/skills library" --runtime native --executable-path "$fixture/source/skill-finder" --index-path "$fixture/selected index.sqlite" --replace-config
    grep 'selected index.sqlite' "$install/skills/skill-finder/skill-finder.toml" >/dev/null
    cp "$install/skills/skill-finder/skill-finder.toml" "$fixture/config.before"
    printf '[output]\n' > "$install/skills/skill-finder/skill-finder.local.toml"
    if sh "$plain/install.sh" --install-root "$install" --skills-root "$fixture/skills library" --runtime native --executable-path "$fixture/source/skill-finder" --replace-config; then
        printf 'Overlay replacement should fail\n' >&2; exit 1
    fi
    cmp "$install/skills/skill-finder/skill-finder.toml" "$fixture/config.before"
    test ! -d "$install/skills/skill-finder/models"
    test ! -d "$fixture/skills library/models"
    test ! -d "$selected_index.state"
    test ! -e "$fixture/selected index.sqlite"
done
# A distribution that ships a models folder: the first install copies it beside SKILL.md.
shipped="$fixture/repo-with-model"
new_repo_copy "$shipped"
mkdir -p "$shipped/skills/skill-finder/models/$model_name/onnx"
printf 'fake model weights\n' > "$shipped/skills/skill-finder/models/$model_name/onnx/model.onnx"
printf 'fake tokenizer\n' > "$shipped/skills/skill-finder/models/$model_name/tokenizer.json"
FIXTURE_HOST=Linux
export FIXTURE_HOST
install="$fixture/shipped application"
application="$install/skills/skill-finder/bin"
placed="$install/skills/skill-finder/models/$model_name"
sh "$shipped/install.sh" --install-root "$install" --skills-root "$fixture/skills library" --runtime native --executable-path "$fixture/source/skill-finder" > "$fixture/install-output.txt"
grep -F 'Placed model folder' "$fixture/install-output.txt" >/dev/null
cmp "$shipped/skills/skill-finder/models/$model_name/onnx/model.onnx" "$placed/onnx/model.onnx"
cmp "$shipped/skills/skill-finder/models/$model_name/tokenizer.json" "$placed/tokenizer.json"
test ! -e "$placed.partial"
# A second placement keeps the existing complete model folder.
printf 'edited by the user\n' > "$placed/tokenizer.json"
sh "$shipped/install.sh" --install-root "$install" --skills-root "$fixture/skills library" --runtime native --executable-path "$fixture/source/skill-finder" > "$fixture/install-output.txt"
grep -F 'Kept existing model folder' "$fixture/install-output.txt" >/dev/null
test "$(cat "$placed/tokenizer.json")" = 'edited by the user'
# An earlier install keeps the executable in a scripts folder. Without a terminal the installer
# leaves that folder alone. With --rename-previous it renames the folder and keeps its settings.
for case_name in keep rename; do
    previous_install="$fixture/previous-$case_name"
    mkdir -p "$previous_install/skills/skill-finder/scripts"
    cp "$fixture/source/skill-finder" "$previous_install/skills/skill-finder/scripts/skill-finder"
    printf '# old settings
' > "$previous_install/skills/skill-finder/scripts/skill-finder.toml"
done
sh "$plain/install.sh" --install-root "$fixture/previous-keep" --skills-root "$fixture/skills library" --runtime native --executable-path "$fixture/source/skill-finder" < /dev/null > "$fixture/install-output.txt"
grep -F 'Left ' "$fixture/install-output.txt" >/dev/null
test -d "$fixture/previous-keep/skills/skill-finder/scripts"
test -f "$fixture/previous-keep/skills/skill-finder/bin/skill-finder"
sh "$plain/install.sh" --install-root "$fixture/previous-rename" --skills-root "$fixture/skills library" --runtime native --executable-path "$fixture/source/skill-finder" --rename-previous > "$fixture/install-output.txt"
grep -F 'Renamed ' "$fixture/install-output.txt" >/dev/null
test ! -e "$fixture/previous-rename/skills/skill-finder/scripts"
grep -F '# old settings' "$fixture/previous-rename/skills/skill-finder/bin/skill-finder.toml" >/dev/null
if sh "$plain/install.sh" --install-root "$fixture/missing" --skills-root "$fixture/skills library" --runtime native --executable-path "$fixture/absent"; then
    printf 'Missing executable should fail\n' >&2; exit 1
fi
test ! -d "$fixture/missing"
# Python placement and mixed upgrades keep interpreter files out of bin.
pkg="$fixture/python/skills/skill-finder"
mkdir -p "$plain/skills/skill-finder/scripts"
for f in skill-finder.py module.py requirements.txt; do
    echo '# fixture' > "$plain/skills/skill-finder/scripts/$f"
done
sh "$plain/install.sh" --install-root "$fixture/python" --skills-root "$fixture/skills library"
test ! -e "$pkg/bin"
test -f "$pkg/skill-finder.toml"
for f in skill-finder.py module.py requirements.txt; do cmp "$plain/skills/skill-finder/scripts/$f" "$pkg/scripts/$f"; done
echo '# user' > "$pkg/scripts/custom.py"
cp "$fixture/source/skill-finder" "$pkg/scripts/"
echo '# private' > "$pkg/scripts/skill-finder.toml"
sh "$plain/install.sh" --install-root "$fixture/python" --skills-root "$fixture/skills library" --runtime both --executable-path "$fixture/source/skill-finder" --rename-previous
grep '# user' "$pkg/scripts/custom.py"
grep '# private' "$pkg/bin/skill-finder.toml"
test -z "$(find "$pkg/bin" -mindepth 1 ! -name skill-finder ! -name skill-finder.toml ! -name skill-finder.local.toml)"
# Upgrade only with consent, preserving relative targets, comments and the overlay.
upgrade="$fixture/upgrade/skills/skill-finder"
mkdir -p "$upgrade/bin"
printf '[index]\npath = "old.sqlite" # keep\n[output]\nlanguage = "en"\n' > "$upgrade/bin/skill-finder.toml"
printf '[log]\npath = "logs"\n' > "$upgrade/bin/skill-finder.local.toml"
set -- --install-root "$fixture/upgrade" --skills-root "$fixture/skills library"
sh "$plain/install.sh" "$@" < /dev/null
test ! -e "$upgrade/skill-finder.toml"
sh "$plain/install.sh" "$@" --migrate-config --update-config
grep 'bin/old.sqlite.*# keep' "$upgrade/skill-finder.toml"
grep 'language = "en"' "$upgrade/skill-finder.toml"
grep 'max_results_default' "$upgrade/skill-finder.toml"
grep 'bin/logs' "$upgrade/skill-finder.local.toml"
test ! -e "$upgrade/bin/skill-finder.toml"
cp "$upgrade/skill-finder.toml" "$fixture/before.toml"
sh "$plain/install.sh" "$@" --update-config
cmp "$fixture/before.toml" "$upgrade/skill-finder.toml"
# Upgrade a former bin cache without replacing it with the distribution.
mkdir -p "$pkg/bin/models/$model_name"
echo 'legacy model' > "$pkg/bin/models/$model_name/tokenizer.json"
sh "$plain/install.sh" --install-root "$fixture/python" --skills-root "$fixture/skills library"
grep 'legacy model' "$pkg/models/$model_name/tokenizer.json"
test ! -e "$pkg/bin/models"
# Preserve repeated tables on a settings update.
printf '[[index]]\nroots=["/a"]\n[[index]]\nroots=["/b"]\n' > "$upgrade/skill-finder.toml"
sh "$plain/install.sh" "$@" --update-config
grep 'exclude_paths =' "$upgrade/skill-finder.toml"
test "$(grep -Fc '[[index]]' "$upgrade/skill-finder.toml")" = 2
if grep -Fx '[index]' "$upgrade/skill-finder.toml"; then exit 1; fi
printf 'Shell installer checks passed. Fixtures: %s\n' "$fixture"
