#!/bin/sh
# Place the Linux/macOS utility and bootstrap files.
set -eu
repo=$(CDPATH= cd "$(dirname "$0")" && pwd)
install_root= skills_root= index_path= executable= runtime_dir= skill_dir=
replace_config=false rename_previous=false
runtime=python update=false migrate=false interactive=true
confirm() {
    [ "$interactive" = true ] && [ -t 0 ] || return 1
    printf '%s [y/N] ' "$1" >&2
    read -r answer || return 1
    case "$answer" in y|Y|[Yy][Ee][Ss]) return 0 ;; *) return 1 ;; esac
}
fail() { printf '%s\n' "$*" >&2; exit 1; }
usage() {
    printf '%s\n' 'Usage: install.sh --install-root PATH --skills-root PATH [--index-path PATH] [--executable-path PATH] [--runtime-directory PATH] [--skill-directory PATH] [--replace-config] [--rename-previous]'
    printf '%s\n' '  --runtime python|native|both  Default python, no runtime prompt.' \
        '  --migrate-config  Move native TOML and overlay beside SKILL.md.' \
        '  --update-config   Add missing options with defaults.' \
        '  --non-interactive Preserve settings unless explicitly changed.'
}
while [ "$#" -gt 0 ]; do
    case "$1" in
        --help|-h) usage; exit 0 ;;
        --runtime) [ "$#" -ge 2 ] || fail 'Supply python, native or both.'; runtime=$2; shift 2; continue ;;
        --migrate-config) migrate=true; shift; continue ;;
        --update-config) update=true; shift; continue ;;
        --non-interactive) interactive=false; shift; continue ;;
        --replace-config) replace_config=true; shift; continue ;;
        --rename-previous) rename_previous=true; shift; continue ;;
        --install-root|--skills-root|--index-path|--executable-path|--runtime-directory|--skill-directory)
            [ "$#" -ge 2 ] || fail "Missing value for $1. See install.sh --help."
            option=$1; value=$2; shift 2 ;;
        *) fail "Unknown option $1. See install.sh --help." ;;
    esac
    case "$option" in
        --install-root) install_root=$value ;;
        --skills-root) skills_root=$value ;;
        --index-path) index_path=$value ;;
        --executable-path) executable=$value ;;
        --runtime-directory) runtime_dir=$value ;;
        --skill-directory) skill_dir=$value ;;
    esac
done
absolute() {
    case "$1" in /*) ;; *) fail "Path must be absolute: $1. Supply a full installation/source path." ;; esac
    if printf '%s' "$1" | LC_ALL=C grep '[[:cntrl:]]' >/dev/null; then fail 'Installation paths cannot contain control characters.'; fi
}
case "$(uname -s)" in Linux|Darwin) ;; *) fail 'Use install.ps1 for Windows, or run install.sh on Linux/macOS.' ;; esac
[ -n "$install_root" ] && [ -n "$skills_root" ] || { usage >&2; exit 1; }
absolute "$install_root"; absolute "$skills_root"
[ -n "$index_path" ] || index_path=$skills_root/skill-finder.index.sqlite
[ -n "$skill_dir" ] || skill_dir=$install_root/skills/skill-finder
[ -n "$executable" ] || executable=$repo/src/skill-finder/target/release/skill-finder
absolute "$index_path"; absolute "$skill_dir"; absolute "$executable"
dist=$repo/skills/skill-finder
case "$runtime" in python|native|both) ;; *) fail 'Choose --runtime python, native or both.' ;; esac
if [ "$runtime" != native ]; then
    for name in skill-finder.py requirements.txt; do
        [ -f "$dist/scripts/$name" ] || fail "Missing $name. Use a complete checkout."
    done
fi
[ -f "$repo/LICENSE" ] || fail 'Missing LICENSE. Use a complete checkout.'
[ "$runtime" = python ] || { [ -f "$executable" ] && [ -x "$executable" ]; } || fail "Native executable $executable is missing or not executable. Build with sh src/skill-finder/build.sh build --release."
[ -f "$repo/README.md" ] || fail "Missing $repo/README.md. Use a complete checkout."
template=$repo/skills/skill-finder/SKILL.md
[ -f "$template" ] || fail "Missing bootstrap template $template. Use a complete checkout."
if [ -n "$runtime_dir" ]; then
    absolute "$runtime_dir"
    [ -d "$runtime_dir" ] || fail "Runtime directory $runtime_dir is missing."
fi
application=$skill_dir/bin
previous=$skill_dir/scripts
config=$skill_dir/skill-finder.toml
local_config=$skill_dir/skill-finder.local.toml
[ -d "$skills_root" ] && [ -r "$skills_root" ] && [ -x "$skills_root" ] || fail "Cannot read skills root $skills_root. Supply an accessible directory."
if [ "$replace_config" = true ]; then
    [ "$migrate" = false ] || fail 'Choose replacement or migration separately.'
    for overlay in "$local_config" "$application/skill-finder.local.toml" "$previous/skill-finder.local.toml"; do
        [ ! -e "$overlay" ] || fail "Local overlay $overlay would override replacement. Review or move it before --replace-config."
    done
fi
for dir in "$previous" "$application" "$skill_dir/lib" "$skill_dir/locales"; do
    [ ! -L "$dir" ] || fail "Linked destination $dir. Choose a regular folder."
done
plain_file() {
    [ ! -L "$1" ] || fail "Destination $1 is a link. Choose a regular installation file."
    if [ -e "$1" ] && [ ! -f "$1" ]; then fail "Destination $1 is not a regular file. Choose a file path."; fi
}
plain_file "$application/skill-finder"; plain_file "$config"; plain_file "$skill_dir/SKILL.md"; plain_file "$skill_dir/README.md"; plain_file "$skill_dir/LICENSE"
if [ -n "$runtime_dir" ]; then
    for source in "$runtime_dir"/*.so "$runtime_dir"/*.so.* "$runtime_dir"/*.dylib; do
        [ -f "$source" ] || continue
        plain_file "$skill_dir/lib/$(basename "$source")"
    done
fi
backup=$install_root/backups/$(date '+%Y%m%dT%H%M%S')-$$
preserve() {
    [ -e "$1" ] || return 0
    mkdir -p "$backup"
    cp -p "$1" "$backup/$2"
}
copy_file() {
    [ "$1" != "$2" ] || return 0
    plain_file "$2"
    preserve "$2" "$3"
    cp -L "$1" "$2"
    cmp "$1" "$2" >/dev/null || fail "Copy verification failed for $2. Restore its backup."
}
plain_file "$local_config"
plain_file "$application/skill-finder.toml"
plain_file "$application/skill-finder.local.toml"
if [ "$runtime" != python ] && [ -f "$previous/skill-finder" ] && [ ! -e "$application" ]; then
    if [ "$rename_previous" = true ] || confirm "Move native files from $previous to $application?"; then
        mkdir -p "$application"
        for name in skill-finder skill-finder.toml skill-finder.local.toml; do
            plain_file "$previous/$name"
            [ ! -f "$previous/$name" ] || mv "$previous/$name" "$application/"
        done
        rmdir "$previous" 2>/dev/null || :
        printf 'Renamed native files from %s to %s\n' "$previous" "$application"
    else
        printf 'Left %s in place. Installing into %s.\n' "$previous" "$application"
    fi
fi
mkdir -p "$install_root" "$skill_dir"
if [ "$runtime" != python ]; then
    mkdir -p "$application"
    copy_file "$executable" "$application/skill-finder" skill-finder
    chmod +x "$application/skill-finder"
    printf 'Installed executable: %s/skill-finder\n' "$application"
fi
if [ "$runtime" != native ]; then
    mkdir -p "$previous"
    for source in "$dist/scripts/"*.py "$dist/scripts/requirements.txt"; do
        name=$(basename "$source")
        copy_file "$source" "$previous/$name" "$name"
    done
    printf 'From %s run python -m pip install -r scripts/requirements.txt then python scripts/skill-finder.py --help\n' "$skill_dir"
fi
if [ -f "$dist/locales/skill-finder.en.ftl" ]; then
    mkdir -p "$skill_dir/locales"
    copy_file "$dist/locales/skill-finder.en.ftl" "$skill_dir/locales/skill-finder.en.ftl" skill-finder.en.ftl
fi
if [ -n "$runtime_dir" ] && [ "$runtime" != python ]; then
    mkdir -p "$skill_dir/lib"
    for source in "$runtime_dir"/*.so "$runtime_dir"/*.so.* "$runtime_dir"/*.dylib; do
        [ -f "$source" ] || continue
        name=$(basename "$source")
        copy_file "$source" "$skill_dir/lib/$name" "$name"
    done
fi
# The model folder has the sanitised model name. A folder with this name is complete, because
# the application renames its download into place only after every file is written.
model_name=jinaai_jina-embeddings-v5-text-nano-retrieval
place_models() {
    model_source=$1/models/$model_name
    [ -d "$model_source" ] || return 0
    model_destination=$skill_dir/models/$model_name
    if [ -e "$model_destination" ]; then
        printf 'Kept existing model folder: %s\n' "$model_destination"
        return 0
    fi
    [ "$model_source" != "$model_destination" ] || return 0
    # Copy beside the final name and rename at the end, so an interrupted copy is never taken for a complete folder.
    [ ! -e "$model_destination.partial" ] || fail "Review unfinished model copy at $model_destination.partial and retry."
    mkdir -p "$skill_dir/models"
    cp -R -L "$model_source" "$model_destination.partial"
    mv "$model_destination.partial" "$model_destination"
    printf 'Placed model folder: %s\n' "$model_destination"
}
# Keep custom paths intact while upgrading the previous default cache.
custom_cache=false
for file in "$config" "$local_config" "$application/skill-finder.toml" "$application/skill-finder.local.toml"; do
    if [ -f "$file" ] && grep -Eq '^[[:space:]]*(model\.)?location[[:space:]]*=[[:space:]]*[^ #[:space:]]' "$file"; then
        custom_cache=true
    fi
done
if [ -d "$application/models/$model_name" ] && [ ! -e "$skill_dir/models" ] && [ "$custom_cache" = false ]; then
    mv "$application/models" "$skill_dir/models"
fi
for source in "$application" "$previous" "$dist"; do place_models "$source"; done
upgrade() {
    "${PYTHON:-python3}" -B "$repo/scripts/update_config.py" "$1" "$skill_dir"
}
pending=false
if [ ! -e "$config" ] && [ -f "$application/skill-finder.toml" ] && [ "$replace_config" = false ]; then
    if [ "$migrate" = true ] || confirm "Move $application/skill-finder.toml and its overlay beside SKILL.md at $skill_dir for both runtimes?"; then
        for name in skill-finder.toml skill-finder.local.toml; do preserve "$application/$name" "native-$name"; done
        upgrade move
    else
        pending=true
    fi
fi
toml_string() { printf '%s' "$1" | sed 's/\\/\\\\/g; s/"/\\"/g'; }
if [ "$pending" = true ]; then
    printf 'Kept native-only settings. Use --migrate-config to share them.\n'
elif [ "$replace_config" = true ] || [ ! -e "$config" ]; then
    preserve "$config" skill-finder.toml
    printf '[skills]\nroot = "%s"\ndiscovery_depth = 0\nexclude_paths =\ninclude_dirs =\n\n[index]\npath = "%s"\n\n[model]\nlocation =\n\n[log]\npath =\nname =\n\n[output]\nmax_results_default = 5\nlanguage =\n' "$(toml_string "$skills_root")" "$(toml_string "$index_path")" > "$config"
elif [ "$update" = true ] || confirm "Add missing options with default values to $config?"; then
    preserve "$config" skill-finder.toml
    upgrade update
else
    printf 'Preserved configuration: %s\n' "$config"
fi
copy_file "$template" "$skill_dir/SKILL.md" bootstrap-SKILL.md
copy_file "$repo/README.md" "$skill_dir/README.md" bootstrap-README.md
copy_file "$repo/LICENSE" "$skill_dir/LICENSE" bootstrap-LICENSE
printf 'Bootstrap: %s/SKILL.md (register this directory with your agent)\n' "$skill_dir"
[ ! -d "$backup" ] || printf 'Replaced files backed up at: %s\n' "$backup"
printf 'Run the installed build --summary, stats, and search commands to finish setup.\n'
