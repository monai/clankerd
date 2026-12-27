#!/usr/bin/env python3
"""Writes version B's HTML. Run: python3 gen/build.py (then python3 gen/check.py)."""
import pathlib, re, sys
sys.dont_write_bytecode = True
from lib import *
from menus import *
from s_a import s01, s02, s03, s04, s05, CL_OVERVIEW, dot
from s_b import s06, s07, s08, s09, s10, s11
from s_c import s12, s13, s14, s15, s16, s17
from coverage import coverage_page

OUT = pathlib.Path(__file__).resolve().parent.parent
STORIES = [s01, s02, s03, s04, s05, s06, s07, s08, s09, s10, s11, s12, s13, s14, s15, s16, s17]

def page(title, body, cur):
    nav = ('<nav class="wf-nav"><b>Version B — Machine Detail</b>'
           f'<a href="index.html" class="{"is-selected" if cur == "index" else ""}">Stories</a>'
           f'<a href="coverage.html" class="{"is-selected" if cur == "cov" else ""}">Coverage</a></nav>')
    return (f'<!doctype html>\n<meta charset="utf-8">\n<title>{title} — clankerd B</title>\n'
            f'<link rel="stylesheet" href="../kit/wireframe.css">\n{STYLE}\n{nav}\n{body}\n')

def pager(i):
    prev = f'<a href="s{i-1:02}.html">← S{i-1:02}</a>' if i > 1 else '<a href="index.html">← Overview</a>'
    nxt = f'<a href="s{i+1:02}.html">S{i+1:02} →</a>' if i < 17 else '<a href="coverage.html">Coverage →</a>'
    return f'<div class="wf-pager">{prev}{nxt}</div>'

def step_html(n, title, frame, notes):
    # A note list may hold '' for a mark number that needs no text of its own.
    lis = ''.join(f'<li><span class="wf-mark">{i}</span><span>{t}</span></li>' for i, t in enumerate(notes, 1) if t)
    return (f'<section class="wf-story" id="step-{n}"><header><span class="wf-step">{n}</span><h2>{title}</h2></header>'
            f'<div class="wf-body"><div class="wf-frame">{frame}</div><ol class="wf-notes">{lis}</ol></div></section>')

titles = []
for i, fn in enumerate(STORIES, 1):
    title, intent, steps = fn()
    titles.append((title, intent, len(steps)))
    body = f'{pager(i)}<header class="wf-header"><h1>S{i:02} · {title}</h1><p>{intent}</p></header>'
    body += ''.join(step_html(n, s[0], s[1], s[2]) for n, s in enumerate(steps, 1))
    (OUT / f's{i:02}.html').write_text(page(f'S{i:02} {title}', body + pager(i), ''))

# ---- index ----
rest = mwin('clankerd', 'running', 'Overview', f'<div class="body">{CL_OVERVIEW(dot("running", "Running"))}</div>', h=660,
            marks={'clankerd': M(1)}, mark_tab=M(2))
menus_html = ''.join(menu(items, name) for name, items in [
    ('clankerd', APP), ('File', FILE), ('File ▸ New from Template', TEMPLATES), ('Edit', EDIT), ('View', VIEW),
    ('Machine (running machine selected)', machine_items('running')), ('Window', WINDOW), ('Help', HELP)])
ctx = ''.join(menu(machine_items(s), t) for s, t in [('running', 'Running'), ('exited-workload', 'Running — workload exited'), ('stopped', 'Stopped / Created / Dead')])
stories = ''.join(f'<li><a href="s{i:02}.html">S{i:02} · {t}</a> <span class="secondary">({n} steps) {intent}</span></li>' for i, (t, intent, n) in enumerate(titles, 1))

def section(h, inner, notes=()):
    lis = ''.join(f'<li><span class="wf-mark">{i}</span><span>{t}</span></li>' for i, t in enumerate(notes, 1))
    side = f'<ol class="wf-notes">{lis}</ol>' if notes else ''
    return f'<section class="wf-story"><header><h2>{h}</h2></header><div class="wf-body"><div class="wf-frame">{inner}</div>{side}</div></section>'

idea = ('<header class="wf-header"><h1>Version B — Machine Detail</h1><p>A machine is a place you go to. Every machine is its own item in the source list, '
        'grouped Running and Stopped, and its detail view holds everything about it behind three tabs: Overview (what it is now), Console (shell, command output, log) and '
        'Settings (edit in place, Apply/Revert). Anything new is made in one three-step assistant sheet: choose a template, configure, review the equivalent command. '
        'The model apps are UTM, Mail and the Xcode navigator. No menu bar extra, no inspector. The embedded terminal is the one non-standard view (for example SwiftTerm).</p></header>')
body = idea + section('Main window at rest', rest, [
    'Source list: machines with status dot (green running, hollow green workload exited, grey stopped or created, red dead), then All Templates, then Volumes, Networks, Images.',
    'Toolbar segmented control switches the tabs of the selected machine.'])
body += section('Main menu', f'{menubar()}<div style="display:flex;flex-wrap:wrap;gap:16px;width:980px;margin-top:10px;align-items:flex-start">{menus_html}</div>')
body += section('Context menu on a machine (mirrors the Machine menu)', f'<div style="display:flex;gap:16px;align-items:flex-start">{ctx}</div>')
body += f'<section class="wf-story"><header><h2>Stories</h2></header><ul style="line-height:1.9">{stories}</ul><p style="margin-top:10px"><a href="coverage.html">Coverage table →</a></p></section>'
(OUT / 'index.html').write_text(page('Overview', body, 'index'))
(OUT / 'coverage.html').write_text(page('Coverage', coverage_page(), 'cov'))
print('wrote', len(STORIES), 'story pages, index.html, coverage.html')
