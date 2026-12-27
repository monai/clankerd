#!/usr/bin/env python3
"""Every relative href in c/*.html must reach an existing file and, if given, an id in it."""
import sys
from html.parser import HTMLParser
from pathlib import Path

class Page(HTMLParser):
    def __init__(self, path):
        super().__init__(); self.links, self.ids = [], set(); self.feed(path.read_text())
    def handle_starttag(self, tag, attrs):
        a = dict(attrs)
        if a.get('id'): self.ids.add(a['id'])
        self.links += [a[k] for k in ('href', 'src') if a.get(k)]

root = Path(__file__).resolve().parent.parent
pages = {p.name: Page(p) for p in root.glob('*.html')}
want = {'index.html', 'coverage.html', *(f's{i:02d}.html' for i in range(1, 18))}
bad = [f'missing page {n}' for n in sorted(want - set(pages))]
count = 0
for name, page in pages.items():
    for link in page.links:
        count += 1
        if '://' in link:
            bad.append(f'{name}: external link {link}'); continue
        file, _, frag = link.partition('#')
        target = (root / (file or name)).resolve()
        if not target.is_file():
            bad.append(f'{name}: {link} -> no such file')
        elif frag and frag not in pages[target.name].ids:
            bad.append(f'{name}: {link} -> no such anchor')
print('\n'.join(bad) or f'OK: {len(pages)} pages, {count} links, 0 broken')
sys.exit(1 if bad else 0)
