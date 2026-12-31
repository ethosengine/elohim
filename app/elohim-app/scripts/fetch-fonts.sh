#!/bin/bash
# Put the bundled fonts in src/assets/fonts: Material Icons, Font Awesome 6.4.0,
# Noto Sans and Source Sans 3 (latin, latin-ext, vietnamese).
# Each font has its licence with it.
# They come from npm packages pinned in pnpm-lock.yaml, so `pnpm install` must run
# first and this script needs no network.
# Can be run from anywhere; finds paths relative to script location

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
APP_DIR="$(dirname "$SCRIPT_DIR")"   # app/elohim-app (script lives in app/elohim-app/scripts/)
FONTS_DIR="$APP_DIR/src/assets/fonts"

fail() {
  echo "fetch-fonts: FAILED: $1" >&2
  exit 1
}

# Print the directory of an installed package: the app's node_modules, then the workspace's.
package_dir() {
  local base
  for base in "$APP_DIR" "$APP_DIR/../.."; do
    if [ -d "$base/node_modules/$1" ]; then
      echo "$base/node_modules/$1"
      return
    fi
  done
  fail "package $1 is not installed. Run: pnpm install"
}

# copy_file <package> <file in the package> <destination>
copy_file() {
  local dir
  dir="$(package_dir "$1")"
  [ -s "$dir/$2" ] || fail "package $1 has no $2 (missing or empty). Run: pnpm install"
  cp "$dir/$2" "$3"
}

# Everything is written here first and moved into place at the end, so a failed run
# leaves the previous fonts as they were. Outside src/assets, which the build copies.
STAGE="$(mktemp -d "$APP_DIR/.fonts.XXXXXX")"
cleanup() {
  if [ -d "$STAGE/previous" ] && [ ! -e "$FONTS_DIR" ]; then
    mv "$STAGE/previous" "$FONTS_DIR"
  fi
  rm -rf "$STAGE"
}
trap cleanup EXIT
NEW="$STAGE/fonts"

# ── Material Icons ──────────────────────────────────────────────────
# The package's own LICENSE says OFL; Google publishes these icons under Apache 2.0, so the
# app keeps Google's licence file and the stylesheet names it.
copy_material_icons() {
  local dir="$NEW/material-icons" license=src/assets/licenses/material-icons.txt
  [ -s "$APP_DIR/$license" ] || fail "$license is missing or empty. Restore it from the repository"
  mkdir -p "$dir"
  copy_file @fontsource/material-icons files/material-icons-latin-400-normal.woff2 \
    "$dir/material-icons.woff2"
  cat > "$dir/material-icons.css" <<'CSS'
/* Material Icons. Copyright 2018 Google, Inc. Apache License 2.0: ../../licenses/material-icons.txt */
@font-face {
  font-family: 'Material Icons';
  font-style: normal;
  font-weight: 400;
  src: url(material-icons.woff2) format('woff2');
}
.material-icons {
  font-family: 'Material Icons';
  font-weight: normal;
  font-style: normal;
  font-size: 24px;
  line-height: 1;
  letter-spacing: normal;
  text-transform: none;
  display: inline-block;
  white-space: nowrap;
  word-wrap: normal;
  direction: ltr;
  -webkit-font-feature-settings: 'liga';
  -webkit-font-smoothing: antialiased;
}
CSS
  echo "Material Icons: done"
}

# ── Font Awesome ────────────────────────────────────────────────────
copy_fontawesome() {
  local package=@fortawesome/fontawesome-free font
  mkdir -p "$NEW/fontawesome" "$NEW/webfonts"
  copy_file "$package" css/all.min.css "$NEW/fontawesome/all.min.css"
  copy_file "$package" LICENSE.txt "$NEW/fontawesome/LICENSE.txt"
  for font in fa-brands-400 fa-regular-400 fa-solid-900 fa-v4compatibility; do
    copy_file "$package" "webfonts/$font.woff2" "$NEW/webfonts/$font.woff2"
    copy_file "$package" "webfonts/$font.ttf" "$NEW/webfonts/$font.ttf"
  done
  echo "Font Awesome: done"
}

# ── Noto Sans and Source Sans 3 ─────────────────────────────────────
# copy_text_font <package name> <font-family>
# Weights and unicode ranges are read from the package's own CSS. The package calls
# the family '<name> Variable'; the app's styles use the plain name.
copy_text_font() {
  local slug="$1" family="$2" package="@fontsource-variable/$1"
  local dir="$NEW/google" style sheet subset name css block want
  mkdir -p "$dir"
  copy_file "$package" LICENSE "$dir/$slug-LICENSE.txt"
  css="$(package_dir "$package")"
  for style in italic normal; do
    sheet=wght.css
    [ "$style" = normal ] || sheet=wght-italic.css
    [ -s "$css/$sheet" ] || fail "package $package has no $sheet (missing or empty). Run: pnpm install"
    # latin is last: where ranges overlap, the last block wins.
    for subset in vietnamese latin-ext latin; do
      name="$slug-$subset-wght-$style"
      copy_file "$package" "files/$name.woff2" "$dir/$name.woff2"
      block="$(sed -n "\|^/\* $name \*/|,/^}/p" "$css/$sheet" | sed \
        -e "s|^/\*.*|/* $subset */|" \
        -e "s|font-family: .*|font-family: '$family';|" \
        -e "s|src: .*|src: url($name.woff2) format('woff2');|")"
      for want in "font-family: '$family';" "font-style: $style;" 'font-weight: ' \
          "url($name.woff2)" 'unicode-range: U+'; do
        [[ "$block" == *"$want"* ]] \
          || fail "package $package: $sheet has no usable block for $name (no \"$want\"). Did the package's CSS change shape?"
      done
      echo "$block" >> "$dir/text-fonts.css"
    done
  done
  echo "$family: done"
}

# ── The page's links ────────────────────────────────────────────────
# A peer refuses a release whose page links a path that is not a file in it, and it looks
# the path up as written, ?v= included. Stop the build here instead.
check_page_links() {
  local page="$APP_DIR/src/index.html" links link
  links="$(grep -o 'href="assets/fonts/[^"]*"' "$page")" || fail "src/index.html links no bundled font"
  while IFS= read -r link; do
    link="${link#href=\"assets/fonts/}"
    link="${link%\"}"
    [ -s "$NEW/$link" ] || fail "src/index.html links assets/fonts/$link, which is not one of the font files"
  done <<< "$links"
}

# ── Main ────────────────────────────────────────────────────────────
echo "Copying bundled fonts from the installed packages..."
copy_material_icons
copy_fontawesome
copy_text_font noto-sans 'Noto Sans'
copy_text_font source-sans-3 'Source Sans 3'
check_page_links

# One run at a time from here on: of two at once, one would move its fonts inside the other's.
# The lock ends with the script. Without flock (macOS) runs are not kept apart.
if command -v flock > /dev/null; then
  exec 9< "$APP_DIR"
  flock 9
fi
if [ -e "$FONTS_DIR" ]; then
  mv "$FONTS_DIR" "$STAGE/previous"
fi
mkdir -p "$(dirname "$FONTS_DIR")"
mv "$NEW" "$FONTS_DIR"
echo "All fonts ready in $FONTS_DIR"
