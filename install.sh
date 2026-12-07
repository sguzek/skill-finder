#!/bin/sh
# Place the native Linux/macOS utility and bootstrap files.
set -eu
repo=$(CDPATH= cd "$(dirname "$0")" && pwd)
install_root= skills_root= index_path= executable= runtime_dir= skill_dir=
replace_config=false rename_previous=false
fail() { printf '%s\n' "$*" >&2; exit 1; }
usage() {
    printf '%s\n' 'Usage: install.sh --install-root PATH --skills-root PATH [--index-path PATH] [--executable-path PATH] [--runtime-directory PATH] [--skill-directory PATH] [--replace-config] [--rename-previous]'
}
while [ "$#" -gt 0 ]; do
    case "$1" in
        --help|-h) usage; exit 0 ;;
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
[ -f "$executable" ] && [ -x "$executable" ] || fail "Native executable $executable is missing or not executable. Build with sh src/skill-finder/build.sh build --release."
template=$repo/skills/skill-finder/SKILL.md
[ -f "$template" ] || fail "Missing bootstrap template $template. Use a complete checkout."
if [ -n "$runtime_dir" ]; then
    absolute "$runtime_dir"
    [ -d "$runtime_dir" ] || fail "Runtime directory $runtime_dir is missing."
fi
application=$skill_dir/bin
previous=$skill_dir/scripts
if [ -f "$previous/skill-finder" ]; then
    if [ -e "$application" ]; then
        printf 'Warning: the previous folder %s and the folder %s both exist. The installer uses %s. Move any settings you need from the previous folder and delete it.\n' "$previous" "$application" "$application" >&2
    elif [ -L "$previous" ]; then
        printf 'Warning: the previous folder %s is a link, so the installer cannot rename it. Installing into %s.\n' "$previous" "$application" >&2
    else
        answer=n
        if [ "$rename_previous" = true ]; then
            answer=y
        elif [ -t 0 ]; then
            printf 'The executable sits in the previous folder %s. Rename it to %s and keep its configuration and models? [Y/n] ' "$previous" "$application"
            read -r answer || answer=n
            [ -n "$answer" ] || answer=y
        fi
        case "$answer" in
            y|Y|yes|YES|Yes)
                if mv "$previous" "$application"; then printf 'Renamed %s to %s\n' "$previous" "$application"
                else printf 'Warning: cannot rename %s. Rename it yourself. Installing into %s.\n' "$previous" "$application" >&2; fi ;;
            *) printf 'Left %s in place. Installing into %s.\n' "$previous" "$application" ;;
        esac
    fi
fi
config=$application/skill-finder.toml
local_config=$application/skill-finder.local.toml
[ -d "$skills_root" ] && [ -r "$skills_root" ] && [ -x "$skills_root" ] || fail "Cannot read skills root $skills_root. Supply an accessible directory."
if [ "$replace_config" = true ] && [ -e "$local_config" ]; then fail "Local overlay $local_config would override replacement. Review or move it before --replace-config."; fi
plain_file() {
    [ ! -L "$1" ] || fail "Destination $1 is a link. Choose a regular installation file."
    if [ -e "$1" ] && [ ! -f "$1" ]; then fail "Destination $1 is not a regular file. Choose a file path."; fi
}
plain_file "$application/skill-finder"; plain_file "$config"; plain_file "$skill_dir/SKILL.md"; plain_file "$skill_dir/LICENSE"
if [ -n "$runtime_dir" ]; then
    for source in "$runtime_dir"/*.so "$runtime_dir"/*.so.* "$runtime_dir"/*.dylib; do
        [ -f "$source" ] || continue
        plain_file "$application/$(basename "$source")"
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
    preserve "$2" "$3"
    cp -L "$1" "$2"
    cmp "$1" "$2" >/dev/null || fail "Copy verification failed for $2. Restore its backup."
}
mkdir -p "$install_root" "$application"
copy_file "$executable" "$application/skill-finder" skill-finder
chmod +x "$application/skill-finder"
if [ -n "$runtime_dir" ]; then
    for source in "$runtime_dir"/*.so "$runtime_dir"/*.so.* "$runtime_dir"/*.dylib; do
        [ -f "$source" ] || continue
        name=$(basename "$source")
        copy_file "$source" "$application/$name" "$name"
    done
fi
# The model folder has the sanitised model name. A folder with this name is complete, because
# the application renames its download into place only after every file is written.
model_name=jinaai_jina-embeddings-v5-text-nano-retrieval
place_models() {
    model_source=$repo/skills/skill-finder/bin/models/$model_name
    [ -d "$model_source" ] || return 0
    model_destination=$application/models/$model_name
    if [ -e "$model_destination" ]; then
        printf 'Kept existing model folder: %s\n' "$model_destination"
        return 0
    fi
    [ "$model_source" != "$model_destination" ] || return 0
    # Copy beside the final name and rename at the end, so an interrupted copy is never taken for a complete folder.
    rm -rf "$model_destination.partial"
    mkdir -p "$application/models"
    cp -R -L "$model_source" "$model_destination.partial"
    mv "$model_destination.partial" "$model_destination"
    printf 'Placed model folder: %s\n' "$model_destination"
}
place_models
toml_string() { printf '%s' "$1" | sed 's/\\/\\\\/g; s/"/\\"/g'; }
if [ "$replace_config" = true ] || [ ! -e "$config" ]; then
    preserve "$config" skill-finder.toml
    printf '[skills]\nroot = "%s"\ndiscovery_depth = 0\n\n[index]\npath = "%s"\n\n[output]\nmax_results_default = 5\n' "$(toml_string "$skills_root")" "$(toml_string "$index_path")" > "$config"
else
    printf 'Preserved configuration: %s\n' "$config"
fi
copy_file "$template" "$skill_dir/SKILL.md" bootstrap-SKILL.md
copy_file "$repo/LICENSE" "$skill_dir/LICENSE" bootstrap-LICENSE
printf 'Installed executable: %s/skill-finder\nBootstrap: %s/SKILL.md (register this directory with your agent)\n' "$application" "$skill_dir"
[ ! -d "$backup" ] || printf 'Replaced files backed up at: %s\n' "$backup"
printf 'Run the installed build --summary, stats, and search commands to finish setup.\n'
