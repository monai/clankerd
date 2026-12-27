#!/usr/bin/env python3
"""Checks links, coverage rows, mark/note pairing and the S02 command. Quiet unless something fails."""
import html, pathlib, re, sys
sys.dont_write_bytecode = True
from coverage import SECTIONS, TOOLS, GLOBALS

B = pathlib.Path(__file__).resolve().parent.parent
pages = {p.name: p.read_text() for p in B.glob('*.html')}
fails, links = [], 0
for name, text in pages.items():
    for href in re.findall(r'href="([^"]+)"', text):
        links += 1
        path, _, frag = href.partition('#')
        target = (B / path).resolve() if path else B / name
        if not target.is_file():
            fails.append(f'{name}: missing file {href}')
        elif frag and f'id="{frag}"' not in target.read_text():
            fails.append(f'{name}: missing anchor {href}')

def step(s, n):
    m = re.search(rf'<section class="wf-story" id="step-{n}">.*?</section>', pages[f's{s:02}.html'], re.S)
    return m.group(0) if m else ''

rows = 0
for _, sec in SECTIONS:
    for item, s, n, needle, how in sec:
        rows += 1
        plain = html.unescape(re.sub(r'<[^>]+>', '', step(s, n)))
        if needle not in plain or not how:
            fails.append(f'coverage: "{item}" expects "{needle}" in s{s:02} step {n}')
if len(TOOLS) != 24 or len(GLOBALS) != 7:
    fails.append(f'coverage: {len(TOOLS)} tools, {len(GLOBALS)} globals')

for name, text in pages.items():
    for m in re.finditer(r'<section class="wf-story" id="(step-\d+)">(.*?)</section>', text, re.S):
        frame, _, notes = m.group(2).partition('<ol class="wf-notes">')
        used = set(re.findall(r'wf-mark inline">(\d+)<', frame))
        noted = set(re.findall(r'wf-mark">(\d+)<', notes))
        if noted - used:
            fails.append(f'{name} {m.group(1)}: notes without a mark in the frame {sorted(noted - used)}')
        if used - noted:
            print(f'note: {name} {m.group(1)}: marks without a note {sorted(used - noted)}')

surface = (B.parent / 'surface.md').read_text()
row1 = re.search(r'\| 1 \| Long-lived agent sandbox.*?`(\$v machine create.*?)` \|', surface).group(1)
m = re.search(r'id="real-cmd"[^>]*>(.*?)</pre>', pages['s02.html'], re.S)
got = ' '.join(html.unescape(m.group(1)).replace('\\\n', ' ').split())
if got != row1.replace('$v', 'vmctl'):
    fails.append(f'S02 command differs\n expected {row1.replace("$v", "vmctl")}\n got      {got}')

if fails:
    print('\n'.join(fails)); sys.exit(1)
print(f'OK: {len(pages)} pages, {links} links resolve, {rows} coverage rows verified, S02 command matches surface.md row 1')
