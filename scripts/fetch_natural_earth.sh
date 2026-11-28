#!/usr/bin/env bash
# Fetches the Natural Earth source data used by mapgen.
# Natural Earth data is public domain: https://www.naturalearthdata.com/about/terms-of-use/
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
DEST="$ROOT/data/map/src/natural_earth"
mkdir -p "$DEST"

fetch() {
  local name="$1" url="$2" sha="$3"
  local zip="$DEST/$name.zip"
  if [[ ! -f "$zip" ]]; then
    echo "Downloading $url"
    curl -fL --retry 3 -o "$zip.part" "$url"
    mv "$zip.part" "$zip"
  fi
  if [[ -n "$sha" ]]; then
    echo "$sha  $zip" | shasum -a 256 -c -
  else
    echo "SHA-256 (record this in the script): $(shasum -a 256 "$zip" | cut -d' ' -f1)"
  fi
  mkdir -p "$DEST/$name"
  unzip -o -q "$zip" -d "$DEST/$name"
}

fetch ne_10m_admin_1_states_provinces \
  https://naciscdn.org/naturalearth/10m/cultural/ne_10m_admin_1_states_provinces.zip \
  "${NE_ADMIN1_SHA256:-efc59726337323058f9446210adc96673179cd344e053666ee3d28cb58ba2b05}"
fetch ne_10m_lakes \
  https://naciscdn.org/naturalearth/10m/physical/ne_10m_lakes.zip \
  "${NE_LAKES_SHA256:-0803a06f9c3cb4671d89b68c48b142aad9366ba40f665245e12a913fbc61722a}"
fetch ne_10m_rivers_lake_centerlines \
  https://naciscdn.org/naturalearth/10m/physical/ne_10m_rivers_lake_centerlines.zip \
  "${NE_RIVERS_SHA256:-ded71b01870855ccfe19b51f2ec14c9bb48fae23c0e9f3c11974d426433b5c38}"
echo "Done: $DEST"
