#!/usr/bin/env python3
"""Check every href in ../*.html (files and anchors), duplicate ids, numbered marks vs notes, coverage blanks."""
import pathlib, re, sys
from html.parser import HTMLParser
sys.dont_write_bytecode = True
from kit import CREATE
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
# One control per action: main windows have no +/- bars or in-content buttons (the toolbar owns create),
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
# The toolbar "+" is a button (never a pull-down) that matches the page per kit.CREATE: indicator and menu
# only where there are other ways to add, and the menu holds nothing but "New …" items.
def adds_only(where, label):
    if not label.startswith("New "): bad.append(f"{where}: + menu item {label!r} is not an add action")
for page, (_, menu) in CREATE.items():
    for label in menu: adds_only(f"kit.CREATE {page}", label)
class Plus(HTMLParser):
    def __init__(s, page): super().__init__(); s.page=page; s.win=None; s.plus=None; s.depth=0; s.menu=0; s.item=False
    def handle_starttag(s, t, a):
        a = dict(a); c = (a.get("class") or "").split()
        if "win" in c: s.win = a["data-page"]
        if "data-create" in a:
            label, menu = CREATE[s.win]
            if "pull-down" in c or "NSPopUpButton" in c: bad.append(f"{s.page}: {s.win} toolbar + is a pull-down")
            got = (a.get("title"), a.get("aria-label"))
            if got != (label, label): bad.append(f"{s.page}: {s.win} toolbar + is labelled {got}, expected {label!r}")
            s.plus, s.depth = False, 0
        if s.plus is not None and t == "span":
            s.depth += 1
            if "indicator" in c: s.plus = True
        if "create-menu" in c and (a["data-page"] != s.win or not CREATE[s.win][1]):
            bad.append(f"{s.page}: {a['data-page']} + menu open on {s.win}")
        if "data-add-menu" in a: s.menu = 1
        elif s.menu and t == "div": s.menu += 1; s.item = "NSMenuItem" in c
    def handle_data(s, d):
        if s.item and d.strip(): adds_only(s.page, d.strip())
    def handle_endtag(s, t):
        if s.menu and t == "div": s.menu -= 1; s.item = False
        if s.plus is not None and t == "span":
            s.depth -= 1
            if not s.depth:
                if s.plus != bool(CREATE[s.win][1]):
                    bad.append(f"{s.page}: {s.win} toolbar + {'shows' if s.plus else 'lacks'} a menu indicator")
                s.plus = None
for n in pages:
    text = (A/n).read_text()
    Plus(n).feed(text)
    wins, plus = len(re.findall(r'class="NSWindow win"', text)), text.count(" data-create ")
    if wins != plus: bad.append(f"{n}: {wins} main windows but {plus} toolbar + buttons")
# Default toolbar of every main window: symbol-only items inside group capsules (title and search aside),
# "+" alone in the trailing add group, nothing that removes or deletes.
VOID = {"meta", "link", "br", "hr", "input", "img"}
class Bar(HTMLParser):
    def __init__(s, page): super().__init__(); s.page=page; s.stack=[]; s.spacers=0
    def fail(s, msg): bad.append(f"{s.page}: {s.stack[0][2]} toolbar: {msg}")
    def handle_starttag(s, t, a):
        if t in VOID: return
        a = dict(a); c = (a.get("class") or "").split()
        if not s.stack:
            if "win" in c: s.stack, s.spacers = [(t, c, a["data-page"], None)], 0
            return
        page, grp = s.stack[0][2], a.get("data-group")
        s.stack.append((t, c, page, grp))
        if not any("NSToolbar" in cls for _, cls, _, _ in s.stack): return
        inside = next((g for *_, g in reversed(s.stack) if g), None)
        search = any("NSSearchField" in cls for _, cls, _, _ in s.stack)
        words = " ".join(a.get(k) or "" for k in ("title", "aria-label", "data-symbol"))
        if re.search(r"remove|delete|trash", words, re.I): s.fail(f"default item {words!r} removes or deletes")
        if {"NSToolbarItem", "NSButton", "NSPopUpButton", "NSSegmentedControl", "sf"} & set(c) and not (inside or search):
            s.fail(f"item {words or ' '.join(c)!r} is outside a group capsule")
        if "spacer" in c: s.spacers += 1
        if "data-create" in a and (inside != "add" or s.spacers < 2): s.fail(f"+ is in group {inside!r}, expected the trailing 'add' group")
        if inside == "add" and "NSToolbarItem" in c and "data-create" not in a: s.fail(f"{words!r} shares the + group")
    def handle_data(s, d):
        if not d.strip() or not any("NSToolbar" in cls for _, cls, _, _ in s.stack): return
        if any({"title", "NSSearchField", "indicator", "wf-mark"} & set(cls) for _, cls, _, _ in s.stack): return
        if re.search(r"remove|delete", d, re.I): s.fail(f"text {d.strip()!r} removes or deletes")
        s.fail(f"text label {d.strip()!r}; items are symbol-only")
    def handle_endtag(s, t):
        if s.stack and s.stack[-1][0] == t: s.stack.pop()
for n in pages: Bar(n).feed((A/n).read_text())
# Start/Stop/Open Shell are in every main window; validation enables them from the selected table rows.
def expected(statuses):
    startable = [s for s in statuses if s in ("Created", "Dead") or re.fullmatch(r"Stopped \(exited \d+\)", s)]
    running = [s for s in statuses if s in ("Running", "Running — workload exited")]
    return {"Start": bool(startable), "Stop": bool(running), "Open Shell": statuses == ["Running"]}
class Lifecycle(HTMLParser):
    def __init__(s, page): super().__init__(); s.page=page; s.stack=[]; s.n=0
    def handle_starttag(s, t, a):
        if t in VOID: return
        a = dict(a); c = (a.get("class") or "").split()
        if not s.stack:
            if "win" not in c: return
            s.n += 1
            s.win, s.items, s.rows, s.row = a["data-page"], [], [], None
        up = [x for _, cls, _ in s.stack for x in cls]
        if "NSToolbarItem" in c and any(g == "center" for *_, g in s.stack):
            s.items.append((a.get("title"), "is-disabled" not in c))
        if t == "tr" and "is-selected" in c and "content" in up and s.win in ("Machines", "Running"): s.row = []
        if t == "td" and s.row is not None: s.row.append("")
        s.stack.append((t, c, a.get("data-group")))
    def handle_data(s, d):
        if s.stack and s.row and any(t == "td" for t, *_ in s.stack): s.row[-1] += d
    def handle_endtag(s, t):
        if not s.stack or s.stack[-1][0] != t: return
        s.stack.pop()
        if t == "tr" and s.row is not None: s.rows.append(s.row[1].strip()); s.row = None
        if not s.stack:
            where = f"{s.page}: main window {s.n} ({s.win}, selected {s.rows})"
            want = expected(s.rows)
            if [name for name, _ in s.items] != list(want):
                bad.append(f"{where}: center group is {[name for name, _ in s.items]}, expected {list(want)}")
            elif dict(s.items) != want:
                bad.append(f"{where}: enabled {[k for k, v in s.items if v]}, expected {[k for k, v in want.items() if v]}")
for n in pages: Lifecycle(n).feed((A/n).read_text())
want = ["index.html", "coverage.html"] + [f"s{i:02}.html" for i in range(1, 18)]
bad += [f"missing page {w}" for w in want if w not in pages]
if "<td></td>" in (A/"coverage.html").read_text(): bad.append("coverage.html: blank cell")
print("\n".join(dict.fromkeys(bad)) or f"ok: {len(pages)} pages, {count} links resolve, marks match notes, no blank coverage cells")
sys.exit(bool(bad))
