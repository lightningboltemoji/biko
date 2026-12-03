#!/bin/sh
# Cuts a release: `make release VERSION=0.1.1`. Sets the version in
# rust/Cargo.toml (and its lockfile) and web/package.json, commits, tags v0.1.1
# and pushes main and the tag together. The tag runs the Release workflow.
#
# The version has to be in the source at the tag, not just in the tag's name:
# it's compiled into the web build (biko-core's client version, in the wasm), so
# building the tag wouldn't reproduce the release's hash otherwise
# (spec/reproducible-builds.md).
#
# A tag that was pushed but never released (the workflow failed) is moved to the
# new commit. A released one is refused.
set -eu

version="${1:-}"
if ! printf '%s\n' "$version" | grep -Eq '^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.-]+)?$'; then
  echo "usage: make release VERSION=<major.minor.patch>[-<prerelease>]" >&2
  exit 2
fi
tag="v$version"
cd "$(git rev-parse --show-toplevel)"

die() { echo "release: $*" >&2; exit 1; }
cargo_version() { sed -n '/^\[workspace\.package\]/,/^\[/ s/^version = "\(.*\)"$/\1/p' rust/Cargo.toml; }
# Edits a file in place with sed, the same on macOS and Linux.
edit() { sed "$1" "$2" > "$2.tmp" && mv "$2.tmp" "$2"; }

[ "$(git symbolic-ref --short HEAD 2>/dev/null)" = main ] || die "not on main"
[ -z "$(git status --porcelain)" ] || die "the working tree isn't clean"
git fetch --quiet origin main
git merge-base --is-ancestor origin/main HEAD || die "main is behind origin/main: pull first"

current="$(cargo_version)"
[ -n "$current" ] || die "no version in rust/Cargo.toml's [workspace.package]"

# A tag that exists here or on GitHub can only be reused if nothing was released
# from it.
move=
if git rev-parse -q --verify "refs/tags/$tag" >/dev/null || [ -n "$(git ls-remote --tags origin "refs/tags/$tag")" ]; then
  command -v gh >/dev/null || die "$tag exists, and without gh there's no checking whether it was released"
  if out="$(gh release view "$tag" --json tagName 2>&1)"; then
    die "$tag is already released"
  fi
  case "$out" in
    *"release not found"*) move=1 ;;
    *) die "couldn't check whether $tag is released: $out" ;;
  esac
fi

echo "Release $tag (rust/Cargo.toml says $current)."
[ -z "$move" ] || echo "$tag exists but wasn't released, so it moves to the release commit."
printf 'Commit, tag and push? [y/N] '
read -r answer
case "$answer" in y | Y | yes) ;; *) exit 1 ;; esac

if [ "$version" != "$current" ]; then
  edit "/^\[workspace\.package\]/,/^\[/ s/^version = \".*\"\$/version = \"$version\"/" rust/Cargo.toml
  [ "$(cargo_version)" = "$version" ] || die "couldn't set the version in rust/Cargo.toml"
  (cd rust && cargo update --workspace --offline --quiet)
  edit "s/^  \"version\": \".*\",\$/  \"version\": \"$version\",/" web/package.json
  grep -q "^  \"version\": \"$version\",\$" web/package.json || die "couldn't set the version in web/package.json"
  git commit --quiet -am "$tag"
fi

if [ -n "$move" ]; then
  git tag -f "$tag" >/dev/null
  git push --atomic origin main "+refs/tags/$tag"
else
  git tag "$tag"
  git push --atomic origin main "refs/tags/$tag"
fi

echo "Pushed $tag. Follow the release with: gh run watch \$(gh run list --workflow release.yml --branch $tag --limit 1 --json databaseId --jq '.[0].databaseId')"
