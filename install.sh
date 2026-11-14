#!/bin/sh
# Place a native Linux/macOS build and bootstrap; indexing is a separate command.
set -eu
repo=$(CDPATH= cd "$(dirname "$0")" && pwd)
install_root= skills_root= index_path= executable= runtime_dir= skill_dir=
replace_config=false
fail() { printf '%s\n' "$*" >&2; exit 1; }
usage() {
    printf '%s\n' 'Usage: install.sh --install-root PATH --skills-root PATH [--index-path PATH] [--executable-path PATH] [--runtime-directory PATH] [--skill-directory PATH] [--replace-config]'
}
while [ "$#" -gt 0 ]; do
    case "$1" in
        --help|-h) usage; exit 0 ;;
        --replace-config) replace_config=true; shift; continue ;;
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
[ -d "$skills_root" ] || fail "Cannot read skills root $skills_root. Supply an existing directory."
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
config=$install_root/skill-finder.toml
local_config=$install_root/skill-finder.local.toml
if [ "$replace_config" = true ] && [ -e "$local_config" ]; then fail "Local overlay $local_config would override replacement. Review or move it before --replace-config."; fi
plain_file() {
    [ ! -L "$1" ] || fail "Destination $1 is a link. Choose a regular installation file."
    if [ -e "$1" ] && [ ! -f "$1" ]; then fail "Destination $1 is not a regular file. Choose a file path."; fi
}
plain_file "$install_root/skill-finder"; plain_file "$config"; plain_file "$skill_dir/SKILL.md"
if [ -n "$runtime_dir" ]; then
    for source in "$runtime_dir"/*.so "$runtime_dir"/*.so.* "$runtime_dir"/*.dylib; do
        [ -f "$source" ] || continue
        plain_file "$install_root/$(basename "$source")"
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
mkdir -p "$install_root" "$skill_dir"
copy_file "$executable" "$install_root/skill-finder" skill-finder
chmod +x "$install_root/skill-finder"
if [ -n "$runtime_dir" ]; then
    for source in "$runtime_dir"/*.so "$runtime_dir"/*.so.* "$runtime_dir"/*.dylib; do
        [ -f "$source" ] || continue
        name=$(basename "$source")
        copy_file "$source" "$install_root/$name" "$name"
    done
fi
toml_string() { printf '%s' "$1" | sed 's/\\/\\\\/g; s/"/\\"/g'; }
if [ "$replace_config" = true ] || [ ! -e "$config" ]; then
    preserve "$config" skill-finder.toml
    printf '[skills]\nroot = "%s"\ndiscovery_depth = 0\n\n[index]\npath = "%s"\n\n[output]\nmax_results_default = 5\n' "$(toml_string "$skills_root")" "$(toml_string "$index_path")" > "$config"
else
    printf 'Preserved configuration: %s\n' "$config"
fi
preserve "$skill_dir/SKILL.md" bootstrap-SKILL.md
# Keep YAML frontmatter first and insert the literal path as prose, never shell code.
SKILL_FINDER_INSTALL_ROOT=$install_root awk '
    { print }
    $0 == "# Skill Finder" { printf "\nInstalled executable: %s/skill-finder\n", ENVIRON["SKILL_FINDER_INSTALL_ROOT"] }
' "$template" > "$skill_dir/SKILL.md"
printf 'Installed executable: %s/skill-finder\nBootstrap: %s/SKILL.md (register this directory with your agent)\n' "$install_root" "$skill_dir"
[ ! -d "$backup" ] || printf 'Replaced files backed up at: %s\n' "$backup"
printf 'No index or model data was changed. Run the installed build --summary, stats, and search commands to finish setup.\n'
