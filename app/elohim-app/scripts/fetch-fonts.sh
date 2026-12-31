#!/bin/bash
# Download bundled fonts for offline capability
# Fetches Google Fonts (Noto Sans, Source Sans 3). Icons are not fetched: their face is committed
# in elohim-core (icons/elohim-icons.woff2) and both bundles take it from there.
# Can be run from anywhere; finds paths relative to script location

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
APP_DIR="$(dirname "$SCRIPT_DIR")"   # app/elohim-app (script lives in app/elohim-app/scripts/)
FONTS_DIR="$APP_DIR/src/assets/fonts"

UA="Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 Chrome/120"

# One download path for every CDN fetch. Bounded (connect 15s, transfer 120s),
# retried (5x, every curl error class — a CDN stall on the CI agent surfaced
# 2026-09-22 as elohim/dev #1717 `script returned exit code 28` with no URL
# named), fails on HTTP errors instead of saving the error page as a font, and
# writes through a temp file so a partial download can never satisfy the
# "already present" short-circuit on the next run. Names the URL on failure.
fetch_url() {
  local url="$1" out="$2"
  local tmp="$out.part" rc=0
  curl -fsSL \
      --connect-timeout 15 --max-time 120 \
      --retry 5 --retry-delay 3 --retry-all-errors \
      -H "User-Agent: $UA" \
      -o "$tmp" "$url" || rc=$?
  if [ "$rc" -ne 0 ]; then
    rm -f "$tmp"
    echo "fetch-fonts: FAILED (curl exit $rc) after retries: $url" >&2
    return "$rc"
  fi
  if [ ! -s "$tmp" ]; then
    rm -f "$tmp"
    echo "fetch-fonts: FAILED (empty body): $url" >&2
    return 1
  fi
  mv -f "$tmp" "$out"
}

# ── Google Fonts (Noto Sans + Source Sans 3, Latin/Latin-ext/Vietnamese) ─
fetch_google_fonts() {
  local dir="$FONTS_DIR/google"
  if [ -f "$dir/google-fonts.css" ] && [ "$(find "$dir" -name '*.woff2' | wc -l)" -ge 12 ]; then
    echo "Google Fonts: already present"
    return
  fi
  echo "Google Fonts: downloading..."
  mkdir -p "$dir"

  # Fetch the CSS with a modern UA to get woff2 format
  local css
  fetch_url \
    'https://fonts.googleapis.com/css2?family=Noto+Sans:ital,wght@0,100..900;1,100..900&family=Source+Sans+3:ital,wght@0,200..900;1,200..900&display=swap' \
    "$dir/google-fonts.remote.css"
  css=$(cat "$dir/google-fonts.remote.css")
  rm -f "$dir/google-fonts.remote.css"

  # Extract and download only latin, latin-ext, and vietnamese subset files
  # Use grep to find the font URLs following subset comments
  local urls
  urls=$(echo "$css" | grep -A8 -E '/\* (latin-ext|latin|vietnamese) \*/' \
    | grep -oP 'url\(\Khttps://[^)]+' || true)
  if [ -z "$urls" ]; then
    echo "fetch-fonts: FAILED: Google Fonts CSS carried no latin/latin-ext/vietnamese woff2 URLs (UA or CSS shape changed?)" >&2
    return 1
  fi

  for url in $urls; do
    local fname
    fname=$(basename "$url")
    fetch_url "$url" "$dir/$fname"
  done

  # Generate local CSS: keep only latin/latin-ext/vietnamese blocks,
  # rewrite URLs to local filenames
  local in_block=0
  while IFS= read -r line; do
    if echo "$line" | grep -qP '/\* (latin-ext|latin|vietnamese) \*/'; then
      in_block=1
      echo "$line"
    elif echo "$line" | grep -qP '/\* [a-z]'; then
      in_block=0
    elif [ "$in_block" -eq 1 ]; then
      echo "$line" | sed 's|url(https://[^)]*/\([^)]*\))|url(\1)|g'
    fi
  done <<< "$css" > "$dir/google-fonts.css"

  echo "Google Fonts: done ($(find "$dir" -name '*.woff2' | wc -l) files)"
}

# ── Main ────────────────────────────────────────────────────────────
echo "Fetching bundled fonts for offline capability..."
fetch_google_fonts
echo "All fonts ready in $FONTS_DIR"
