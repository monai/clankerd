#!/usr/bin/env python3
"""tiles.py OUTDIR page:steps ... : screenshot selected steps of a page, for reading at full size."""
import re, subprocess, sys
from pathlib import Path
from shoot import ROOT, CHROME
out = Path(sys.argv[1]); out.mkdir(parents=True, exist_ok=True)
for spec in sys.argv[2:]:
    page, steps = spec.split(':')
    html = (ROOT / f'{page}.html').read_text()
    head = html[:html.index('<body>') + 6]
    secs = dict(re.findall(r'(?s)<section class="wf-story" id="step-(\d+)">(.*?)</section>', html))
    body = ''.join(f'<section class="wf-story">{secs[s]}</section>' for s in steps.split(','))
    tmp = ROOT / '.tile.html'; tmp.write_text(head + body)
    probe = ROOT / '.tile-h.html'
    probe.write_text(head + body + '<script>document.body.dataset.h=document.documentElement.scrollHeight</script>')
    dom = subprocess.run(CHROME + ['--window-size=1400,400', '--dump-dom', probe.as_uri()], capture_output=True, text=True, check=True).stdout
    h = re.search(r'data-h="(\d+)"', dom).group(1)
    subprocess.run(CHROME + [f'--window-size=1400,{h}', f'--screenshot={out}/{page}-{steps.replace(",", "_")}.png', tmp.as_uri()], capture_output=True, check=True)
    tmp.unlink(); probe.unlink()
