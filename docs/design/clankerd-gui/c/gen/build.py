#!/usr/bin/env python3
"""Writes index.html, s01..s17.html and coverage.html into the parent directory.
Fails if a callout has no note (or the reverse) or a coverage row points at a step that lacks its op."""
import re, sys
from pathlib import Path
from stories4 import *

OUT = Path(__file__).resolve().parent.parent

CSS = '''
.mk { position: relative; }
span.mk { display: inline-block; }
.mk > .wf-mark { top: -9px; left: -9px; }
.grow { flex: 1; min-width: 0; }
.pad.grow { flex: 1; }
.val { display: inline-flex; align-items: center; gap: 8px; flex-wrap: wrap; justify-content: flex-end; }
.formfooter { display: flex; align-items: center; gap: 8px; padding: 10px 20px; border-top: 1px solid var(--line); }
.formfooter .buttons { margin: 0; }
.formfooter > .NSButton { flex: none; }
.NSSourceList .spinner { width: 8px; height: 8px; border-width: 2px; margin-right: 6px; }
.Form.grouped .group.banner { border-color: var(--ink2); }
.Form.grouped .group > .row > .grow { padding: 2px 0; }
.expansion { padding-left: 24px; }
.formfooter > .row { flex: 0 1 auto; min-width: 0; flex-wrap: nowrap; }
.formfooter > .row > .help { min-width: 0; }
.formfooter > .help { flex: 0 1 auto; }
.formfooter > .row .NSProgressIndicator { flex: none; }
.Form .NSTableView td, .Form .NSTableView th { padding: 0 7px; }
.Form .NSTableView .NSPopUpButton { min-width: 0; }
.buttons + .help { margin-top: 10px; }
.Form .row > span > .NSProgressIndicator.spinner { display: inline-block; vertical-align: middle; margin-right: 6px; }
.badge-new { font-size: 10px; border: 1px solid var(--line2); border-radius: 4px; padding: 0 4px; }
.stack { position: relative; }
.float { position: absolute; z-index: 20; display: flex; gap: 2px; align-items: flex-start; }
.NSTableView tr.is-selected .NSPopUpButton { color: var(--ink); }
.show-advanced + .wf-mark { left: -18px; top: 0; }
.toast { position: absolute; right: 12px; top: 60px; z-index: 12; }
.NSTableView-empty.short { min-height: 40px; padding: 8px; }
.NSToolbar.prefs { justify-content: flex-start; height: 64px; }
.NSToolbar.prefs .tabs { display: flex; gap: 4px; }
.NSToolbarItem.tab { flex-direction: column; height: 50px; font-size: 11px; }
.NSSheet h3 + table { width: 100%; }
.NSSheet td { white-space: normal; }
.wf-notes { width: 270px; overflow-wrap: anywhere; }
.wf-notes .wf-op { margin-right: 3px; }
.wf-story { padding-left: 32px; }
.index { padding: 8px 32px 32px; display: flex; flex-direction: column; gap: 20px; align-items: flex-start; }
.cov { border-collapse: collapse; margin: 8px 32px 24px; background: #fff; }
.cov td, .cov th { border: 1px solid var(--line); padding: 4px 8px; text-align: left; vertical-align: top; }
'''

def shell(title, body, current=''):
    nav = lambda h, t: f'<a href="{h}" class="{"is-selected" if current == h else ""}">{t}</a>'
    return (f'<!doctype html>\n<html lang="en"><meta charset="utf-8"><title>{title} — clankerd C</title>\n'
            f'<link rel="stylesheet" href="../kit/wireframe.css">\n<style>{CSS}</style>\n<body>\n'
            f'<nav class="wf-nav"><b>Version C — Inline Forms</b>{nav("index.html", "Stories")}{nav("coverage.html", "Coverage")}<span class="spacer"></span></nav>\n{body}\n</body></html>\n')

def optag(o):
    if o.startswith('beyond:'):
        return f'<span class="wf-op beyond">{o[7:]}</span>'
    return f'<span class="wf-op">{o}</span>'

problems = []
stories = []
for i, fn in enumerate(ALL, 1):
    title, intent, steps = fn()
    stories.append((f's{i:02d}', title, intent, steps))

OPS = {}
for sid, title, intent, steps in stories:
    body = ''
    for k, (st, frame, notes) in enumerate(steps, 1):
        marks = sorted({int(x) for x in re.findall(r'<i class="wf-mark">(\d+)</i>', frame)})
        if marks and marks != list(range(1, marks[-1] + 1)):
            problems.append(f'{sid} step {k}: callouts {marks} have gaps')
        if marks and marks[-1] > len(notes):
            problems.append(f'{sid} step {k}: callout {marks[-1]} has no note')
        lis = ''
        for j, (text, ops) in enumerate(notes, 1):
            head = f'<span class="wf-mark">{j}</span>' if j in marks else '<span class="wf-mark" style="visibility:hidden">0</span>'
            lis += f'<li>{head}<div>{text}<br>{"".join(optag(o) for o in ops)}</div></li>'
        OPS[(sid, k)] = {o for _, ops in notes for o in ops}
        body += (f'<section class="wf-story" id="step-{k}"><header><span class="wf-step">{k}</span><h2>{st}</h2></header>'
                 f'<div class="wf-body"><div class="wf-frame">{frame}</div><ol class="wf-notes">{lis}</ol></div></section>\n')
    n = int(sid[1:])
    prev = f'<a href="s{n-1:02d}.html">← S{n-1:02d}</a>' if n > 1 else '<a href="index.html">← Overview</a>'
    nxt = f'<a href="s{n+1:02d}.html">S{n+1:02d} →</a>' if n < len(stories) else '<a href="coverage.html">Coverage →</a>'
    pager = f'<div class="wf-pager">{prev}{nxt}</div>'
    (OUT / f'{sid}.html').write_text(shell(f'{sid.upper()} {title}', f'{pager}<header class="wf-header"><h1>{sid.upper()} · {title}</h1><p>{intent}</p></header>{body}{pager}'))

# ---------------------------------------------------------------- index
def index():
    w = mainw('clankerd', machine_form('clankerd', 'Running'), 'clankerd', 'Running', 'Running', h=620, footer='<span class="help">Settings can be edited when the machine is stopped.</span>')
    bar_ = '<div class="NSScreen" style="min-height:250px">' + menubar('', True) + '<div class="float" style="right:60px;top:26px">' + menu([('Start','','is-disabled'), ('Stop',''), ('Open Shell','')]) + menu([('#','Machines'), ('<span class="dot running"></span>clankerd','','has-submenu is-selected'), ('<span class="dot running"></span>dind — workload exited','','has-submenu'), ('<span class="dot"></span>sandbox','','has-submenu'), ('<span class="dot"></span>worker','','has-submenu'), ('<span class="dot error"></span>builder','','has-submenu'), '-', ('Open clankerd',''), ('Quit clankerd','⌘Q')]) + '</div></div>'
    mm = lambda title, items: f'<div class="col"><b>{title}</b>{menu(items)}</div>'
    menus = [
        mm('clankerd', [('About clankerd',''), '-', ('Settings…','⌘,'), '-', ('Quit clankerd','⌘Q')]),
        mm('File', [('New Machine…','⌘N'), ('New from Template','','has-submenu'), ('Run Command…','⇧⌘R'), '-', ('New Volume…',''), ('New Network…',''), ('Pull Image…',''), '-', ('Close','⌘W')]),
        mm('New from Template ▸', TEMPLATE_SUB),
        mm('Edit', [('Undo','⌘Z'), ('Redo','⇧⌘Z'), '-', ('Cut','⌘X'), ('Copy','⌘C'), ('Paste','⌘V'), ('Delete',''), ('Select All','⌘A')]),
        mm('View', [('Show Sidebar','⌃⌘S'), ('Show Inspector','⌥⌘I','is-disabled'), ('Reload','⌘R'), '-', ('Show All Machines','','is-checked'), ('Running Only','')]),
        f'<div class="col"><b>Machine</b>{machine_menu(True)}</div>',
        mm('Window', [('Minimize','⌘M'), ('Zoom',''), '-', ('Bring All to Front','')]),
        mm('Help', [('clankerd Help','')]),
    ]
    ctx = f'<div class="row" style="align-items:flex-start"><div class="NSSourceList" style="width:220px;background:var(--side)"><div class="item is-selected"><span class="dot"></span>sandbox</div></div>{machine_menu(False)}</div>'
    lst = ''.join(f'<li><a href="{s}.html">{s.upper()} · {t}</a> <span class="secondary">{i}</span></li>' for s, t, i, _ in stories)
    body = ('<header class="wf-header"><h1>Version C — Inline Forms</h1><p>The model is System Settings and Disk Utility. Every machine and template is its own sidebar item, and its detail is one grouped form that is also the editor: fields are live when the machine is stopped, plain text when it is running, with Apply and Revert in the form footer. Creating things happens in separate windows, so the library stays in view; Volumes, Networks and Images are tables that drill into forms. The shell opens in Terminal.app, logs and command output get their own windows, and a menu bar extra covers the daily start, shell and stop.</p></header>'
            f'<div class="index"><h2>Main window at rest</h2>{w}<h2>Menu bar extra, opened</h2>{bar_}<h2>Main menu</h2><div class="row" style="align-items:flex-start;gap:16px">{"".join(menus)}</div>'
            f'<h2>Context menu (sidebar machine; same items as Machine menu)</h2>{ctx}<h2>Stories</h2><ul>{lst}</ul><p><a href="coverage.html">Coverage table</a></p></div>')
    (OUT / 'index.html').write_text(shell('Overview', body, 'index.html'))

# ---------------------------------------------------------------- coverage
def coverage():
    def link(ref):
        s, k = ref
        if (s, k) not in OPS:
            problems.append(f'coverage: no step {s}#{k}')
        return f'<a href="{s}.html#step-{k}">{s.upper()} step {k}</a>'
    def table_(title, head, rows):
        return f'<header class="wf-header"><h2>{title}</h2></header><table class="cov"><tr>{"".join(f"<th>{h}</th>" for h in head)}</tr>{"".join("<tr>" + "".join(f"<td>{c}</td>" for c in r) + "</tr>" for r in rows)}</table>'
    tools = dict(machine_create=('s02',4), machine_run=('s05',2), machine_start=('s04',2), machine_update=('s08',4), machine_reimage=('s09',3),
        machine_stop=('s04',7), machine_kill=('s04',8), machine_ls=('s17',3), machine_inspect=('s07',1), machine_logs=('s07',2),
        machine_exec=('s06',3), machine_exec_result=('s06',4), machine_rm=('s15',1),
        volume_ls=('s11',1), volume_create=('s11',2), volume_inspect=('s11',4), volume_rm=('s11',6),
        network_ls=('s10',1), network_create=('s10',2), network_inspect=('s10',6), network_rm=('s10',9),
        image_pull=('s12',2), image_ls=('s12',1), image_rm=('s12',6))
    assert len(tools) == 24
    for name, ref in tools.items():
        if name not in OPS.get(ref, ()):
            problems.append(f'coverage: {name} not tagged at {ref}')
    opt = [('--state-dir','Settings ▸ Directories',('s16',2)), ('--insecure-registry','Settings ▸ Registries',('s16',3)), ('--runtime-dir','Settings ▸ Directories',('s16',2)),
           ('--cache-dir','Settings ▸ Directories',('s16',2)), ('--vmspawn','Settings ▸ Advanced',('s16',4)), ('--guest-management-environment-source','Settings ▸ Advanced',('s16',4)),
           ('--dev-guestd (hidden, Linux test backend)','Deliberately not surfaced on macOS; stated in the Advanced pane',('s16',4))]
    params = [('IMAGE','OCI image combo box',('s02',1)), ('--name','Name field',('s02',1)), ('CMD…','Command field',('s02',1)), ('--entrypoint','Advanced ▸ Entrypoint',('s02',5)),
        ('-e, --env','Environment token field',('s02',1)), ('-u, --user','User field',('s02',1)), ('-w, --workdir','Working directory field',('s02',1)),
        ('-i, --interactive','Advanced ▸ Keep stdin open (CLI only)',('s02',5)), ('-t, --tty','Advanced ▸ Allocate a TTY (CLI only)',('s02',5)), ('--stop-signal','Advanced ▸ Stop signal',('s02',5)),
        ('--cpus','CPUs stepper',('s02',1)), ('-m, --memory','Memory stepper',('s02',4)), ('--pull','Advanced ▸ Pull policy',('s02',5)), ('--network','Virtual network pop-up (default, any, none)',('s02',1)),
        ('--mount type=bind','Storage table ▸ Folder row',('s02',4)), ('--mount type=volume','Storage table ▸ Volume row',('s02',4)), ('mount readonly','Access column / open panel checkbox',('s02',2)),
        ('mount semantics','Semantics column when Advanced is shown',('s02',5)), ('-v, --volume','Same Storage table (GUI sends typed mounts)',('s02',4)), ('--socket','Advanced ▸ Socket bindings',('s02',5)),
        ('run -d, --detach','Run window ▸ Run detached',('s05',5)), ('run timeout_seconds (MCP)','Not offered for Run: the GUI streams like the CLI, unbounded; explained',('s05',2))]
    upd = [('--network','Network pop-up',('s08',3)), ('--cpus','CPUs',('s08',3)), ('-m, --memory','Memory',('s08',3)), ('--pull','Pull policy',('s08',3)), ('--mount-add','Storage +',('s08',3)), ('--mount-remove','Storage −',('s08',3)), ('--socket-add','Sockets +',('s08',3)), ('--socket-remove','Sockets −',('s08',7))]
    diff = [('tty / interactive: CLI only','Offered (the app links the library); Run -it goes to Terminal.app',('s02',5)),
        ('exec jobs, job_id, cancel, offsets: MCP only','Run Command window: state, streams, Stop',('s06',3)),
        ('wait_seconds (MCP)','Not a control: the window polls until the job ends',('s06',3)),
        ('timeout_seconds: MCP only','Exec: “Stop after” field. Run: unbounded',('s06',2)),
        ('foreground run: CLI streams, MCP captures 64 KiB','Streams live',('s05',2)),
        ('logs: CLI complete, MCP first 64 KiB','Complete log, Reload',('s07',2)),
        ('--output table|json, --no-trunc','Not applicable: tables and forms; full digest copyable',('s12',1)),
        ('machine ls default: running only','App always lists all; View ▸ Running Only filters',('s07',4)),
        ('relative and ~/ bind sources','The open panel yields absolute paths; ~/ shown for brevity',('s02',2)),
        ('global options: MCP takes only two','Settings offers all six macOS options',('s16',2))]
    rows = lambda L: [(f'<code>{a}</code>', b, link(c)) for a, b, c in L]
    body = ('<header class="wf-header"><h1>Coverage</h1><p>All 24 MCP tools, the 7 global options and every create parameter.</p></header>'
            + table_('24 MCP tools', ['Tool','Step'], [(f'<code>{k}</code>', link(v)) for k, v in tools.items()])
            + table_('7 global options', ['Option','In the GUI','Step'], rows(opt))
            + table_('Create parameters (create and run)', ['Parameter','In the GUI','Step'], rows(params))
            + table_('Update parameters', ['Parameter','In the GUI','Step'], rows(upd))
            + table_('CLI / MCP differences', ['Difference','How the GUI handles it','Step'], rows(diff)))
    (OUT / 'coverage.html').write_text(shell('Coverage', body, 'coverage.html'))

index()
coverage()
if problems:
    sys.exit('\n'.join(problems))
