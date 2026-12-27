#!/bin/sh
# Full-page screenshots of every page into ../shots (chromium headless, 1440 wide).
A=$(cd "$(dirname "$0")/.." && pwd)
for f in "$A"/*.html; do
  n=$(basename "$f" .html)
  h=$(/usr/bin/chromium --headless --disable-gpu --no-sandbox --window-size=1440,900 --virtual-time-budget=1000 --allow-file-access-from-files --dump-dom "file://$A/gen/measure.html#$n" 2>/dev/null | sed -n 's/.*data-h="\([0-9]*\)".*/\1/p' | head -1)
  timeout 60 /usr/bin/chromium --headless --disable-gpu --no-sandbox --hide-scrollbars --window-size=1440,${h:-5000} --screenshot="$A/shots/$n.png" "file://$f" >/dev/null 2>&1
  echo "$n ${h}"
done
