#!/usr/bin/env bash
# "~/..." are row labels, not paths; the bash -c bodies expand in the child.
# shellcheck disable=SC2088,SC2010,SC2012,SC2016
# relais -> greenlift census: names a program reads, counted. Prose and history excluded.
# Usage: t34-name-census.sh [fleet-root]. LIST=1 also prints each tracked-file hit.
# Allowlist: t34-name-census.allow beside this file (or $CENSUS_ALLOW), one ERE per
# line matched against "<repo>/<path>:<line>:<text>"; "#" lines and blanks ignored.
# Read-only. Reads origin refs as last fetched: run `git fetch` in the fleet first.
# Takes several minutes. The window closes when "total" is 0.
set -u
root=${1:-$HOME/Developer/Perso}
P='RELAIS_[A-Z][A-Z_]*|mcp__relais__[a-z_]+|relais@relais-local|relais-local|relais:[a-z]|relais\.(toml|sock|programme-watch)|\.relais[/-]|refs/relais/|(state|config|share)/relais|fredericrous/(tap/)?relais([^-a-z]|$)|relais (hook|run|doctor|trust|init|install|programme|report|status|wait|quiet|decide|resume|drive)|bin/relais|--bin relais|"relais"|relais-(primary|actor|batch|classifier|fabric|worker|reviewer|planner|research|implementation|review|verified-push|architecture-conflict|inplace|holdout|owned|blocked|stderr)|RELAIS-(BLOCKED|SPAWN|CONTINUE)|<!-- relais|relais:(begin|end)'
X=(':!docs' ':!adr' ':!features' ':!changes' ':!CHANGELOG.md' ':!*/CHANGELOG.md' ':!*.pack' ':!*HEADS.md' ':!*.lock' ':!.changeset')
total=0
ALLOW=${CENSUS_ALLOW:-$(dirname "$0")/t34-name-census.allow}
# drop allowlisted hits on stdin, list them on stderr when LIST=1, print the count
hits() {
  local kept
  if [ -f "$ALLOW" ] && grep -qvE '^(#|$)' "$ALLOW"; then
    kept=$(grep -vE -f <(grep -vE '^(#|$)' "$ALLOW") || true)
  else kept=$(cat); fi
  [ -z "$kept" ] && { echo 0; return; }
  [ "${LIST:-0}" = 1 ] && printf '%s\n' "$kept" | cut -c1-200 >&2
  printf '%s\n' "$kept" | wc -l
}
row() { printf '%6d  %s\n' "$2" "$1"; total=$((total + $2)); }

echo "## repositories (tracked files on origin's default branch)"
for d in "$root"/*/; do
  d=${d%/}; [ -d "$d/.git" ] || continue
  r=origin/HEAD; git -C "$d" rev-parse -q --verify "$r" >/dev/null || r=origin/main
  git -C "$d" rev-parse -q --verify "$r" >/dev/null || { echo "  skipped (no origin ref): ${d##*/}"; continue; }
  n=$(git -C "$d" grep -InE "$P" "$r" -- . "${X[@]}" 2>/dev/null | sed "s#^$r:#${d##*/}/#" | hits)
  [ "$n" -gt 0 ] && row "${d##*/}" "$n"
done

echo "## tracked files named after it (relais.toml and the like)"
row "file names" "$(for d in "$root"/*/; do [ -d "$d.git" ] && git -C "$d" ls-tree -r --name-only origin/HEAD 2>/dev/null | grep -vE '(^|/)(docs|features|changes)/' | grep -E '(^|/)\.?relais[^/]*$'; done | wc -l)"

echo "## chezmoi"
n=$(git -C "$HOME/.local/share/chezmoi" grep -InE "$P" -- . ':!docs' 2>/dev/null | sed 's#^#chezmoi/#' | hits); row chezmoi "$n"

echo "## ~/.claude and git config"
for f in "$HOME/.claude/settings.json" "$HOME/.claude/settings.local.json" "$HOME/.claude/CLAUDE.md" \
         "$HOME/.claude/plugins/known_marketplaces.json" "$HOME/.claude/plugins/installed_plugins.json"; do
  [ -f "$f" ] && row "${f/#$HOME/\~}" "$(command grep -HnE "$P" "$f" | hits)"
done
for f in skills agents hooks commands tools; do
  [ -d "$HOME/.claude/$f" ] && row "~/.claude/$f/" "$(command grep -rInE "$P" "$HOME/.claude/$f" 2>/dev/null | hits)"
done
row "~/.claude memory files naming it" "$(command grep -rIlE "$P" "$HOME"/.claude/projects/*/memory 2>/dev/null | hits)"
row "git config --global" "$(git config --global --list | grep -E "$P" | sed "s#^#gitconfig/#" | hits)"
row "git config of each checkout" "$(for d in "$root"/*/; do [ -d "$d.git" ] && git -C "$d" config --local --list 2>/dev/null; done | grep -E "$P" | sed "s#^#gitconfig/#" | hits)"

echo "## this machine"
row "binaries named relais on PATH" "$(which -a relais 2>/dev/null | wc -l)"
row "state and config directories (not symlinks)" "$(for x in "$HOME/.local/state/relais" "$HOME/.config/relais"; do [ -d "$x" ] && [ ! -L "$x" ] && echo x; done | wc -l)"
row "launchd plists" "$(ls "$HOME/Library/LaunchAgents" 2>/dev/null | grep -c relais)"
row "refs/relais/* in checkouts" "$(for d in "$root"/*/; do [ -d "$d.git" ] && git -C "$d" for-each-ref --format=x refs/relais; done | wc -l)"
row ".relais/ directories in checkouts" "$(ls -d "$root"/*/.relais 2>/dev/null | wc -l)"
row "RELAIS_* in shell and session env" "$(env | grep -c '^RELAIS_')"

echo "## tickets and plans that carry the repository name"
tp=0; tt=0
for d in "$root"/*/; do
  d=${d%/}; [ -d "$d/.git" ] || continue
  r=origin/HEAD; git -C "$d" rev-parse -q --verify "$r" >/dev/null || r=origin/main
  git -C "$d" rev-parse -q --verify "$r" >/dev/null || continue
  open=$(git -C "$d" grep -lE '^status *[=:] *"?(open|in-progress|proposed|approved|active)' "$r" -- docs/programmes docs/plans 2>/dev/null | sed "s#^$r:##")
  [ -n "$open" ] || continue
  tp=$((tp + $(printf '%s\n' "$open" | tr '\n' '\0' | xargs -0 bash -c 'git -C "$0" grep -lE "^ticket: *relais:" "$1" -- "${@:2}"' "$d" "$r" 2>/dev/null | wc -l)))
  tt=$((tt + $(printf '%s\n' "$open" | tr '\n' '\0' | xargs -0 bash -c 'git -C "$0" grep -lE "^repos *=.*\"relais\"" "$1" -- "${@:2}"' "$d" "$r" 2>/dev/null | wc -l)))
done
row "open ticket files naming relais in repos" "$tt"
row "active plans with ticket: relais:" "$tp"
echo; echo "total $total"
