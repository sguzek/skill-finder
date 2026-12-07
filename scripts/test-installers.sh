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
# The installer reads its distribution (bootstrap, shipped models) from the folder that holds the
# script. Each scenario runs a copy of the installer in its own small repository fixture, so the
# checks do not depend on a models folder in the real working tree.
model_name=jinaai_jina-embeddings-v5-text-nano-retrieval
new_repo_copy() {
    mkdir -p "$1/skills/skill-finder"
    cp "$repo/install.sh" "$repo/LICENSE" "$1/"
    cp "$repo/skills/skill-finder/SKILL.md" "$1/skills/skill-finder/"
}
plain="$fixture/repo-without-model"
new_repo_copy "$plain"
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
    sh "$plain/install.sh" --install-root "$install" --skills-root "$fixture/skills library" --executable-path "$fixture/source/skill-finder" --runtime-directory "$fixture/source" > "$fixture/install-output.txt"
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
    grep -F "bin/skill-finder" "$install/skills/skill-finder/SKILL.md" >/dev/null
    cmp "$fixture/source/skill-finder" "$application/skill-finder"
    printf '\n# preserve this setting\n' >> "$application/skill-finder.toml"
    cp "$application/skill-finder.toml" "$fixture/config.before"
    sh "$plain/install.sh" --install-root "$install" --skills-root "$fixture/skills library" --executable-path "$fixture/source/skill-finder"
    cmp "$application/skill-finder.toml" "$fixture/config.before"
    test -d "$install/backups"
    sh "$plain/install.sh" --install-root "$install" --skills-root "$fixture/skills library" --executable-path "$fixture/source/skill-finder" --index-path "$fixture/selected index.sqlite" --replace-config
    grep 'selected index.sqlite' "$application/skill-finder.toml" >/dev/null
    cp "$application/skill-finder.toml" "$fixture/config.before"
    printf '[output]\n' > "$application/skill-finder.local.toml"
    if sh "$plain/install.sh" --install-root "$install" --skills-root "$fixture/skills library" --executable-path "$fixture/source/skill-finder" --replace-config; then
        printf 'Overlay replacement should fail\n' >&2; exit 1
    fi
    cmp "$application/skill-finder.toml" "$fixture/config.before"
    test ! -d "$application/models"
    test ! -d "$fixture/skills library/models"
    test ! -d "$selected_index.state"
    test ! -e "$fixture/selected index.sqlite"
done
# A distribution that ships a models folder: the first install copies it beside the executable.
shipped="$fixture/repo-with-model"
new_repo_copy "$shipped"
mkdir -p "$shipped/skills/skill-finder/bin/models/$model_name/onnx"
printf 'fake model weights\n' > "$shipped/skills/skill-finder/bin/models/$model_name/onnx/model.onnx"
printf 'fake tokenizer\n' > "$shipped/skills/skill-finder/bin/models/$model_name/tokenizer.json"
FIXTURE_HOST=Linux
export FIXTURE_HOST
install="$fixture/shipped application"
application="$install/skills/skill-finder/bin"
placed="$application/models/$model_name"
sh "$shipped/install.sh" --install-root "$install" --skills-root "$fixture/skills library" --executable-path "$fixture/source/skill-finder" > "$fixture/install-output.txt"
grep -F 'Placed model folder' "$fixture/install-output.txt" >/dev/null
cmp "$shipped/skills/skill-finder/bin/models/$model_name/onnx/model.onnx" "$placed/onnx/model.onnx"
cmp "$shipped/skills/skill-finder/bin/models/$model_name/tokenizer.json" "$placed/tokenizer.json"
test ! -e "$placed.partial"
# A second placement keeps the existing complete model folder.
printf 'edited by the user\n' > "$placed/tokenizer.json"
sh "$shipped/install.sh" --install-root "$install" --skills-root "$fixture/skills library" --executable-path "$fixture/source/skill-finder" > "$fixture/install-output.txt"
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
sh "$plain/install.sh" --install-root "$fixture/previous-keep" --skills-root "$fixture/skills library" --executable-path "$fixture/source/skill-finder" < /dev/null > "$fixture/install-output.txt"
grep -F 'Left ' "$fixture/install-output.txt" >/dev/null
test -d "$fixture/previous-keep/skills/skill-finder/scripts"
test -f "$fixture/previous-keep/skills/skill-finder/bin/skill-finder"
sh "$plain/install.sh" --install-root "$fixture/previous-rename" --skills-root "$fixture/skills library" --executable-path "$fixture/source/skill-finder" --rename-previous > "$fixture/install-output.txt"
grep -F 'Renamed ' "$fixture/install-output.txt" >/dev/null
test ! -e "$fixture/previous-rename/skills/skill-finder/scripts"
grep -F '# old settings' "$fixture/previous-rename/skills/skill-finder/bin/skill-finder.toml" >/dev/null
if sh "$plain/install.sh" --install-root "$fixture/missing" --skills-root "$fixture/skills library" --executable-path "$fixture/absent"; then
    printf 'Missing executable should fail\n' >&2; exit 1
fi
test ! -d "$fixture/missing"
printf 'Shell installer checks passed. Fixtures: %s\n' "$fixture"
