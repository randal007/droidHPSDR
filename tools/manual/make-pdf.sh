#!/bin/bash
# Makes the PDFs of the guide and the manual:  tools/manual/make-pdf.sh [version]
#   docs/GUIDE.md  -> build-android/release/droidHPSDR-guide-VERSION.pdf
#   docs/MANUAL.md -> build-android/release/droidHPSDR-manual-VERSION.pdf
# Needs chromium (or CHROMIUM=...) and Python's "markdown" package.
set -euo pipefail
cd "$(dirname "$0")/../.."
version=${1:-1.0-alpha1}
out=build-android/release
chromium=${CHROMIUM:-$(command -v chromium || command -v google-chrome-stable || command -v google-chrome || true)}
[ -n "$chromium" ] || { echo "chromium isn't installed" >&2; exit 1; }
python3 -c 'import markdown' 2>/dev/null || { echo "Python's markdown package isn't installed" >&2; exit 1; }
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT
mkdir -p "$out"
for kind in guide manual; do
  pdf=$out/droidHPSDR-$kind-$version.pdf
  python3 tools/manual/md2html.py "docs/${kind^^}.md" "$kind" "$version" > "$tmp/$kind.html"
  "$chromium" --headless --disable-gpu --user-data-dir="$tmp/profile" --allow-file-access-from-files --no-pdf-header-footer \
    --print-to-pdf="$tmp/$kind.pdf" "file://$tmp/$kind.html" 2>"$tmp/log" || { cat "$tmp/log" >&2; exit 1; }
  [ -s "$tmp/$kind.pdf" ] || { cat "$tmp/log" >&2; exit 1; }
  mv "$tmp/$kind.pdf" "$pdf"
  echo "$pdf: $(du -h "$pdf" | cut -f1)"
done
