#!/usr/bin/env bash
# Installs the pinned greengate the ref-only push test runs through
# (crates/greenlift/tests/it/programme_ids.rs), and names it to later CI steps as
# GREENLIFT_TEST_GREENGATE. PATH is left alone: the rest of the suite runs with no
# sibling tool present.
#
# Needs `gh` with GH_TOKEN, and GITHUB_ENV. macOS and Linux.
set -euo pipefail

version=6.24.0
: "${GITHUB_ENV:?ci-install-greengate: GITHUB_ENV is not set; this script runs in a workflow}"

case "$(uname -s)-$(uname -m)" in
  Darwin-arm64)
    target=aarch64-apple-darwin
    sha256=c1f3dbc601e888d9b33447fd44ca9fa6d0daa54c5a9abe970466550051ba52b8
    ;;
  Darwin-x86_64)
    target=x86_64-apple-darwin
    sha256=644189cf2295182d51df20f9849e220ecab5d32261993da7e6be3e0f45acf73c
    ;;
  Linux-x86_64)
    target=x86_64-unknown-linux-gnu
    sha256=6b3fa59733680e18c1eeb3f83def7a41847f2ff7cc65325d00d327ee59543996
    ;;
  *)
    echo "ci-install-greengate: no pinned greengate for $(uname -s)-$(uname -m)" >&2
    exit 1
    ;;
esac

name="greengate-$version-$target"
dir=$(mktemp -d "${RUNNER_TEMP:-${TMPDIR:-/tmp}}/greengate.XXXXXX")
gh release download "v$version" --repo greenharness/greengate \
  --pattern "$name.tar.gz" --dir "$dir"

if command -v sha256sum > /dev/null; then
  echo "$sha256  $dir/$name.tar.gz" | sha256sum -c -
else
  echo "$sha256  $dir/$name.tar.gz" | shasum -a 256 -c -
fi

tar -xzf "$dir/$name.tar.gz" -C "$dir"
binary="$dir/$name/greengate"
"$binary" --version
echo "GREENLIFT_TEST_GREENGATE=$binary" >> "$GITHUB_ENV"
