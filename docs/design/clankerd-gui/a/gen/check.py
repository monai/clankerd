#!/usr/bin/env python3
"""Check every href in ../*.html (files and anchors), duplicate ids, numbered marks vs notes, coverage blanks."""
import pathlib, re, sys
from html.parser import HTMLParser
A = pathlib.Path(__file__).resolve().parent.parent

class P(HTMLParser):
    def __init__(s): super().__init__(); s.ids=[]; s.links=[]
    def handle_starttag(s, t, a):
        a = dict(a)
        if "id" in a: s.ids.append(a["id"])
        if a.get("href"): s.links.append(a["href"])

pages = {f.name: P() for f in A.glob("*.html")}
for n, p in pages.items(): p.feed((A/n).read_text())
bad, count = [], 0
for n, p in pages.items():
    if len(p.ids) != len(set(p.ids)): bad.append(f"{n}: duplicate id")
    for href in p.links:
        count += 1
        path, _, frag = href.partition("#")
        target = (A/(path or n)).resolve()
        if not target.exists(): bad.append(f"{n}: missing file {href}")
        elif frag and frag not in pages[target.name].ids: bad.append(f"{n}: missing anchor {href}")
    for sec in re.findall(r'<section class="wf-story".*?</section>\n?(?=<section class="wf-story"|\n)', (A/n).read_text(), re.S):
        frame, _, notes = sec.partition('<ol class="wf-notes">')
        f = set(re.findall(r'<b class="wf-mark">(\d+)</b>', frame)); t = set(re.findall(r'<b class="wf-mark">(\d+)</b>', notes))
        if f != t: bad.append(f"{n}: {re.search(r'id=.([\w-]+)', sec)[1]} marks in frame {sorted(f)} != notes {sorted(t)}")
want = ["index.html", "coverage.html"] + [f"s{i:02}.html" for i in range(1, 18)]
bad += [f"missing page {w}" for w in want if w not in pages]
if "<td></td>" in (A/"coverage.html").read_text(): bad.append("coverage.html: blank cell")
print("\n".join(bad) or f"ok: {len(pages)} pages, {count} links resolve, marks match notes, no blank coverage cells")
sys.exit(bool(bad))
