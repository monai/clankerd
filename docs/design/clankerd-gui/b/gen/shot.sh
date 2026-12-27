#!/bin/sh
# Usage: gen/shot.sh s02   -> shots/s02.png, width 1400, full page height
cd "$(dirname "$0")/.." || exit 1
chrome() { /usr/bin/chromium --headless --no-sandbox --disable-gpu --hide-scrollbars "$@" 2>/dev/null; }
# A throwaway copy with a script reports the page height; the pages themselves have no JavaScript.
cp "$1.html" .measure.html
echo '<script>document.title="H="+document.documentElement.scrollHeight</script>' >> .measure.html
h=$(chrome --window-size=1400,800 --dump-dom "file://$PWD/.measure.html" | sed -n 's/.*<title>H=\([0-9]*\).*/\1/p')
rm .measure.html
chrome --window-size=1400,"$h" --screenshot="$PWD/shots/$1.png" "file://$PWD/$1.html"
