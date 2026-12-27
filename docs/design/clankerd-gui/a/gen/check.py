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
# One control per action: main windows have no +/- bars or in-content buttons (the toolbar owns create/delete),
# and no menu lists an action twice.
FIELD_BUTTONS = {"Copy", "Install Helper…"}  # act on one value or condition; no toolbar twin
class One(HTMLParser):
    def __init__(s, page): super().__init__(); s.page=page; s.stack=[]; s.button=None; s.menu=[]
    def handle_starttag(s, t, a):
        if t in ("meta", "link", "br", "hr", "input"): return
        c = (dict(a).get("class") or "").split()
        up = {x for _, cls in s.stack for x in cls}
        if "win" in up and not up & {"NSSheet", "NSMenu"}:
            if "NSTableView-bar" in c: bad.append(f"{s.page}: +/- bar under a main-window table")
            if "NSButton" in c and not {"checkbox", "radio"} & set(c): s.button = ""
        if "NSMainMenu" in c or "NSMenu" in c: s.menu.append(set())
        s.stack.append((t, c))
    def handle_data(s, d):
        if s.button is not None: s.button += d
        elif s.menu and s.stack and "NSMenuItem" in s.stack[-1][1]:
            if d in s.menu[-1]: bad.append(f"{s.page}: menu lists {d!r} twice")
            s.menu[-1].add(d)
    def handle_endtag(s, t):
        if not s.stack or s.stack[-1][0] != t: return
        _, c = s.stack.pop()
        if s.button is not None and "NSButton" in c:
            if s.button.strip() not in FIELD_BUTTONS: bad.append(f"{s.page}: button {s.button.strip()!r} in a main window duplicates the toolbar")
            s.button = None
for n in pages: One(n).feed((A/n).read_text())
want = ["index.html", "coverage.html"] + [f"s{i:02}.html" for i in range(1, 18)]
bad += [f"missing page {w}" for w in want if w not in pages]
if "<td></td>" in (A/"coverage.html").read_text(): bad.append("coverage.html: blank cell")
print("\n".join(bad) or f"ok: {len(pages)} pages, {count} links resolve, marks match notes, no blank coverage cells")
sys.exit(bool(bad))
