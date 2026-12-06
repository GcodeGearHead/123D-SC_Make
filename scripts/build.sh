#!/usr/bin/env sh
# Builds the plugin into dist/<id>/, the package folder, and dist/<id>.zip, the file you install
# and release. The zip holds the package without its tests. <id> is plugin.json's "id".
set -eu
cd "$(dirname "$0")/.."

id=$(sed -n 's/^  "id": *"\([^"]*\)".*/\1/p' plugin.json)
if [ -z "$id" ]; then
  echo 'plugin.json has no "id" line' >&2
  exit 1
fi

cargo build --release --target wasm32-unknown-unknown
rm -rf "dist/$id" "dist/$id.zip"
mkdir -p "dist/$id"
wasm-tools component new target/wasm32-unknown-unknown/release/plugin.wasm -o "dist/$id/plugin.wasm"
cp plugin.json "dist/$id/"
if [ -d tests ]; then cp -R tests "dist/$id/"; fi
# Copy runtime assets referenced by the plugin. Project images and test fixtures are not package assets.
if [ -d assets ]; then
  find assets -type f ! -path 'assets/images/*' ! -path 'assets/test_files/*' -print |
    while IFS= read -r file; do
      mkdir -p "dist/$id/$(dirname "$file")"
      cp "$file" "dist/$id/$file"
    done
fi
(cd "dist/$id" && zip -qr "../$id.zip" . -x 'tests/*')

version=$(sed -n 's/^  "version": *"\([^"]*\)".*/\1/p' "dist/$id/plugin.json")
if ! printf '%s\n' "$version" | grep -Eq '^[0-9]+\.[0-9]+\.[0-9]+$'; then
  echo "Package has an invalid or missing version: $version" >&2
  exit 1
fi
roadmap=ROADMAP.md
heading_count=$(awk '/^## Available in / { count++ } END { print count+0 }' "$roadmap")
if [ "$heading_count" -ne 1 ]; then
  echo 'ROADMAP.md must contain exactly one "## Available in <version>" heading.' >&2
  exit 1
fi
roadmap_tmp="$roadmap.tmp.$$"
if ! awk -v version="$version" '
  /^## Available in / {
    sub(/^## Available in .*/, "## Available in " version)
    count++
  }
  { print }
  END { if (count != 1) exit 1 }
' "$roadmap" > "$roadmap_tmp"; then
  rm -f "$roadmap_tmp"
  echo 'Failed to update the version heading in ROADMAP.md.' >&2
  exit 1
fi
mv "$roadmap_tmp" "$roadmap"

# In GitHub Actions, later steps read the id from PLUGIN_ID.
if [ -n "${GITHUB_ENV:-}" ]; then echo "PLUGIN_ID=$id" >> "$GITHUB_ENV"; fi
echo "Built dist/$id/ and dist/$id.zip"
