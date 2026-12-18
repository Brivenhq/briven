#!/usr/bin/env bash
# Writes the third-party notices for a release archive to stdout: every crate
# compiled into briven (with the https feature) and briven-mock for one
# target, with its declared license and the license files the crate ships.
#
# Usage: scripts/third-party-notices.sh <target-triple>
#
# The list comes from `cargo tree` with the locked dependencies, so it is what
# a build for that target compiles: normal and build dependencies, no test
# dependencies. The texts are read from Cargo's registry sources on this
# machine, which a build or `cargo fetch` puts there.
#
# The script fails, and writes nothing useful, when
#   - a crate's sources are missing or hold no license file, so that a notice
#     cannot be left out without anyone noticing;
#   - a crate declares a license identifier that is not in the list below, so
#     that a license nobody has looked at stops a release instead of shipping.
#
# This collects what the crates publish. It is not a legal review.
set -euo pipefail
export LC_ALL=C

target="${1:-}"
# A target name: letters, digits, `_` and `-`, and not an option.
case "$target" in
  '' | -* | *[!A-Za-z0-9_-]*)
    echo "usage: scripts/third-party-notices.sh <target-triple>" >&2
    exit 2
    ;;
esac

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root"
cargo_home="${CARGO_HOME:-$HOME/.cargo}"
rule="================================================================================"

# The license identifiers docs/licensing.md discusses. A crate may combine
# them with AND and OR. Add one here only after reading that license and
# recording it in docs/licensing.md.
known=" MIT Apache-2.0 ISC BSD-3-Clause Unicode-3.0 Unlicense MIT-0 CC0-1.0 Zlib "

# Whether every identifier in a declared license expression is a known one.
known_license() {
  local words="${1//[()\/]/ }" word status=0
  if [ -z "${words// /}" ]; then
    return 1
  fi
  # The words are split on spaces; no word is expanded as a file pattern.
  set -f
  for word in $words; do
    case "$word" in
      AND | OR) continue ;;
    esac
    case "$known" in
      *" $word "*) ;;
      *) status=1 ;;
    esac
  done
  set +f
  return "$status"
}

# Appends one license file of the crate in $source to $texts, under its path
# inside the crate. Line endings become LF.
take() {
  if [ -f "$1" ]; then
    texts="$texts"$'\n'"--- ${1#"$source"/} ---"$'\n\n'"$(tr -d '\r' <"$1")"$'\n'
  fi
}

crates="$(cargo tree --locked -p briven -p briven-mock --features briven/https \
  --target "$target" -e normal,build --prefix none --no-dedupe \
  --format '{p}|{l}|{r}' | tr -d '\r' | sort -u)"

count=0
body=""
missing=""
while IFS='|' read -r package license repository; do
  if [ -z "$package" ]; then
    continue
  fi
  # `name v1.2.3`, then for some a note in parentheses: `(proc-macro)`, or the
  # folder of a crate of this workspace, which is not third-party.
  name="${package%% *}"
  rest="${package#* }"
  version="${rest%% *}"
  version="${version#v}"
  case "$name" in
    briven | briven-contract | briven-runner | briven-mock) continue ;;
  esac
  source=""
  for candidate in "$cargo_home"/registry/src/*/"$name-$version"; do
    if [ -d "$candidate" ]; then
      source="$candidate"
    fi
  done
  if ! known_license "$license"; then
    missing="$missing  $name $version: declares a license that is not in this script's list: ${license:-none}"$'\n'
    continue
  fi
  if [ -z "$source" ]; then
    missing="$missing  $name $version: sources not found"$'\n'
    continue
  fi
  texts=""
  # A file in the crate's own folder counts by its name, and so does every
  # file in a folder named LICENSES or LICENSE, in any letter case. Each
  # entry of the crate's folder is looked at once, so that a file system
  # which ignores letter case does not list a folder's files twice.
  shopt -s nocasematch
  for entry in "$source"/*; do
    if [ -d "$entry" ]; then
      case "${entry##*/}" in
        LICENSES | LICENSE)
          for file in "$entry"/*; do
            take "$file"
          done
          ;;
      esac
    else
      case "${entry##*/}" in
        LICENSE* | LICENCE* | COPYING* | COPYRIGHT* | NOTICE* | UNLICENSE* | PATENTS*)
          take "$entry"
          ;;
      esac
    fi
  done
  shopt -u nocasematch
  if [ -z "$texts" ]; then
    missing="$missing  $name $version: no license file in the crate"$'\n'
    continue
  fi
  count=$((count + 1))
  body="$body"$'\n'"$rule"$'\n'"$name $version"$'\n'"Declared license: $license"$'\n'
  if [ -n "$repository" ]; then
    body="$body""Source: $repository"$'\n'
  fi
  body="$body$texts"
done <<<"$crates"

if [ -n "$missing" ]; then
  printf 'error: third-party notices are incomplete for %s:\n%s' "$target" "$missing" >&2
  exit 1
fi
if [ "$count" -eq 0 ]; then
  echo "error: cargo tree listed no third-party crate for $target" >&2
  exit 1
fi

cat <<EOF
Third-party notices for the Briven binaries (briven and briven-mock), target $target

The binaries in this archive contain code from the $count Rust crates listed
below, or were built with them. Each entry gives the crate's name and version,
the license it declares, where its source is published, and the license files
the crate itself ships, unchanged.

Briven itself is licensed under MIT OR Apache-2.0; see LICENSE-MIT and
LICENSE-APACHE in this archive. The Rust standard library, which every binary
contains, is licensed under MIT OR Apache-2.0 by the Rust project and its
contributors (https://www.rust-lang.org/policies/licenses).
EOF
printf '%s\n' "$body"
