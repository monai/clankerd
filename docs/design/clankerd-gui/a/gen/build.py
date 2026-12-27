#!/usr/bin/env python3
"""Stamp version A into ../*.html. Run: python3 build.py && python3 check.py"""
import pathlib, sys
sys.dont_write_bytecode = True
from kit import *
from forms import *
from stories import STORIES, main

OUT = pathlib.Path(__file__).resolve().parent.parent

def page(title, body, sel="Stories", prev=None, nxt=None):
    nav = (f'<nav class="wf-nav"><b>Version A — Library</b><a href="index.html" class="{"is-selected" if sel=="Stories" else ""}">Stories</a>'
           f'<a href="coverage.html" class="{"is-selected" if sel=="Coverage" else ""}">Coverage</a><span class="spacer"></span>'
           + (f'<a href="{prev}.html">← {prev.upper()}</a>' if prev else "") + (f'<a href="{nxt}.html">{nxt.upper()} →</a>' if nxt else "") + '</nav>')
    pager = ""
    if prev or nxt:
        pager = '<div class="wf-pager">' + (f'<a href="{prev}.html">← Previous</a>' if prev else "<span></span>") + (f'<a href="{nxt}.html">Next →</a>' if nxt else "<span></span>") + "</div>"
    return f'<!doctype html>\n<meta charset="utf-8">\n<title>{title}</title>\n<link rel="stylesheet" href="../kit/wireframe.css">\n<style>{PAGE_CSS}</style>\n{nav}\n{body}\n{pager}\n'

def tag(op):
    return f'<span class="wf-op beyond">{op[1:]}</span>' if op.startswith("*") else f'<span class="wf-op">{op}</span>'

def note(n, text, ops):
    mark = f'<b class="wf-mark">{n}</b>' if n else ""
    return f'<li>{mark}<div>{text}{"<br>" + " ".join(map(tag, ops)) if ops else ""}</div></li>'

ids = [s[0].lower() for s in STORIES]
for i, (sid, title, intent, steps) in enumerate(STORIES):
    body = f'<header class="wf-header"><h1>{sid} · {title}</h1><p>{intent}</p></header>'
    for k, (stitle, frame, notes) in enumerate(steps, 1):
        body += (f'<section class="wf-story" id="step-{k}"><header><span class="wf-step">{k}</span><h2>{stitle}</h2></header>'
                 f'<div class="wf-body"><div class="wf-frame">{frame}</div><ol class="wf-notes">{"".join(note(*n) for n in notes)}</ol></div></section>')
    (OUT / f"{sid.lower()}.html").write_text(page(f"A · {sid} {title}", body, prev=ids[i-1] if i else None, nxt=ids[i+1] if i+1 < len(ids) else None))

# ---- index ----
def menu(items):
    out = ""
    for it in items:
        if it == "-": out += "<hr>"; continue
        label, key, cls = (list(it) + ["", ""])[:3] if isinstance(it, tuple) else (it, "", "")
        out += f'<div class="NSMenuItem {cls}">{label}{f"<kbd>{key}</kbd>" if key else ""}</div>'
    return f'<div class="NSMenu">{out}</div>'

MENUS = {
    "Roger Roger": ["About Roger Roger", "-", ("Settings…", "⌘,"), "-", ("Hide Roger Roger", "⌘H"), "-", ("Quit Roger Roger", "⌘Q")],
    "File": [("New Machine…", "⌘N"), ("New from Template", "", "has-submenu is-selected"), ("Run Command…", "⇧⌘R"), "-", "New Template…", "New Volume…", "New Network…", "Pull Image…", "-", ("Close", "⌘W")],
    "Edit": [("Undo", "⌘Z"), ("Redo", "⇧⌘Z"), "-", ("Cut", "⌘X"), ("Copy", "⌘C"), ("Paste", "⌘V"), ("Select All", "⌘A"), ("Find…", "⌘F"), "-", "Edit Template…", "Rename", ("Duplicate", "⌘D"), ("Delete", "⌘⌫")],
    "View": ["Show Sidebar", ("Show Inspector", "⌥⌘I", "is-checked"), "Customize Toolbar…", "-", ("Reload", "⌘R"), "-", ("Show All Machines", "", "is-checked"), "Show Running Only"],
    "Machine": None,
    "Window": [("Minimize", "⌘M"), "Zoom", "-", "Bring All to Front"],
    "Help": ["Roger Roger Help"],
}
def screen(sel):
    bar_ = '<span><span class="sym">apl</span></span>' + "".join(f'<span class="{"app-name " if n=="Roger Roger" else ""}{"is-selected" if n==sel else ""}">{n}</span>' for n in MENUS)
    return f'<div class="NSMainMenu">{bar_}</div>'
def panel(name):
    sub = menu(["Agent sandbox", "Debian scratch"]) if name == "File" else ""
    return f'<div><p class="help" style="margin-bottom:4px"><b>{name}</b></p><div style="display:flex;align-items:flex-start;gap:2px">{menu(MENUS[name]) if MENUS[name] else machine_menu()}{f"<div style=margin-top:22px>{sub}</div>" if sub else ""}</div></div>'
menus = f'<div class="NSScreen" style="width:1080px;padding-bottom:16px">{screen("File")}<div style="display:flex;flex-wrap:wrap;gap:18px;padding:12px;align-items:flex-start">{"".join(map(panel, MENUS))}</div></div>'

def sec(anchor, title, frame, notes):
    return f'<section class="wf-story" id="{anchor}"><header><h2>{title}</h2></header><div class="wf-body"><div class="wf-frame">{frame}</div><ol class="wf-notes">{"".join(note(*n) for n in notes)}</ol></div></section>'

rest = main(mounts=[("Volumes", "clankerd-home → /home/agent<br>clankerd-storage → /storage"), ("Folders", "5 shared")])
ctx = f'<div style="position:relative">{main(over=floating(machine_menu(), 250, 112))}</div>'
LEGEND = [
    ("sidebar.left", "sidebar.left", "Hide Sidebar / Show Sidebar", "View ▸ Show Sidebar", "Leading"),
    ("play.fill", "play.fill", "Start", "Machine ▸ Start ⌘↩", "Center, every page"),
    ("stop.fill", "stop.fill", "Stop", "Machine ▸ Stop ⌘.", "Center, every page"),
    ("terminal", "terminal", "Open Shell", "Machine ▸ Open Shell ⌃⌘T", "Center, every page"),
    ("plus", "plus", "New Machine, New Template, New Volume, New Network or Pull Image", "File ▸ the same name with …", "Trailing"),
    ("magnifyingglass", "magnifyingglass", "Search", "Edit ▸ Find… ⌘F", "Trailing"),
    ("sidebar.right", "sidebar.right", "Show Inspector / Hide Inspector", "View ▸ Show Inspector ⌥⌘I", "Trailing"),
    ("trash", "trash", "Remove", "Machine ▸ Remove ⌘⌫, Edit ▸ Delete ⌘⌫", "Not in the default set; View ▸ Customize Toolbar…"),
]
legend = table(["Glyph", "SF Symbol", "Tooltip", "Menu command", "Place"], [[sym(g), f'<span class="mono">{n}</span>', t, m, p] for g, n, t, m, p in LEGEND], cls="legend-table")
TOOLBAR_NOTES = [
    (None, "Leading (navigational, not customizable): <span class=mono>.toggleSidebar</span>, <span class=mono>NSTrackingSeparatorToolbarItem</span> on the sidebar divider, then the window title and subtitle.", []),
    (None, "Center (customizable, moves to the system overflow menu when narrow, listed in <span class=mono>centeredItemIdentifiers</span>): Start, Stop and Open Shell share one capsule.", []),
    (None, "Center items never appear or disappear by page, so positions stay stable and the user’s customized toolbar is untouched. <span class=mono>NSToolbarItemValidation</span> (<span class=mono>validateToolbarItem(_:)</span>) enables them from the selection: Start with any stopped, created or dead machine; Stop with any running one; Open Shell with exactly one running machine whose workload runs. Otherwise, and on resource pages, they are disabled. <span class=mono>NSToolbarItem.isHidden</span> (macOS 15+) was rejected: hiding breaks muscle memory and raises the OS floor.", []),
    (None, "Trailing (always visible): + is an <span class=mono>NSMenuToolbarItem</span> in its own capsule, not tinted: adding is important but is not a Done-style primary action. A click performs the page’s add action; where there are other ways to add, the ▾ (showsIndicator) or press-and-hold opens them. Then <span class=mono>NSSearchToolbarItem</span>, then <span class=mono>.toggleInspector</span>, placed after <span class=mono>.inspectorTrackingSeparator</span> while the inspector is open.", []),
    (None, "No Remove or Delete by default. Removing a machine, volume, network or image is rare and destructive. Mail keeps Delete in the toolbar because triage is frequent, in its own group far from Compose; Finder, Music and Reminders leave delete out of the default toolbar. Use Machine ▸ Remove or Edit ▸ Delete (⌘⌫), the context menu, or the Delete key on a selected row; each asks with an NSAlert.", []),
    (None, "allowsUserCustomization: View ▸ Customize Toolbar… offers Remove (S15). The delegate’s <span class=mono>toolbar(_:itemIdentifier:canBeInsertedAt:)</span> accepts it only in the center area, so it can never sit next to +.", []),
]
stories_list = "<ul style='line-height:2'>" + "".join(f'<li><a href="{s.lower()}.html">{s} · {t}</a> <span class="secondary">{i}</span></li>' for s, t, i, _ in STORIES) + "</ul>"
body = ('<header class="wf-header"><h1>Version A — Library</h1><p>Roger Roger, the Mac app for clankerd, is a library app, like Finder or Music: the sidebar picks a collection, a sortable multi-select table shows all of it, '
        'and a trailing inspector (⌥⌘I) explains the selection. Creating and editing happen in one sheet with four tabs (General, Storage, Network, Advanced), reused for run and templates. A template is a saved set of machine settings. '
        'Long output opens in a sheet; shells open in Terminal.app. No menu bar extra.</p></header>'
        + sec("window", "Main window at rest", rest, [(None, "Sidebar: Machines, the Running smart item and Templates, then Resources. The table is the library; select to inspect.", ["machine_ls", "machine_inspect"]), (None, "Toolbar: symbols only, each in a glass capsule; the tooltip has the words (legend below). Leading: sidebar toggle and title. Center: Start, Stop and Open Shell on every page, enabled by the selection. Trailing: +, search, inspector toggle. Nothing in the default toolbar deletes.", [])])
        + sec("toolbar", "Toolbar legend and placement", legend, TOOLBAR_NOTES)
        + sec("menu", "Main menu", menus, [(None, "Items and key equivalents follow the shared catalogue. Items that do not apply to the selection are disabled.", []), (None, "File holds the New commands. They work from any page: the sheet opens over it, and after Create the app switches to the new item’s page and selects it (S11). Edit holds Find (the search field), rename, duplicate and delete for volumes, networks, images and templates. Inspect is View ▸ Show Inspector.", [])])
        + sec("context", "Context menu (machine row)", ctx, [(None, "Same items, order and enablement as the Machine menu. Resource and template rows offer the Edit-menu commands, including Delete; template rows add Create from Template….", [])])
        + f'<section class="wf-story" id="stories"><header><h2>Stories</h2></header>{stories_list}</section>')
(OUT / "index.html").write_text(page("A · Library", body))

# ---- coverage ----
TOOLS = [("machine_create","s02",1),("machine_run","s05",1),("machine_start","s04",1),("machine_update","s08",5),("machine_reimage","s09",2),("machine_stop","s04",5),("machine_kill","s04",7),
 ("machine_ls","s01",1),("machine_inspect","s07",1),("machine_logs","s07",2),("machine_exec","s06",2),("machine_exec_result","s06",3),("machine_rm","s15",1),
 ("volume_ls","s11",2),("volume_create","s11",1),("volume_inspect","s11",2),("volume_rm","s11",3),
 ("network_ls","s10",4),("network_create","s10",1),("network_inspect","s10",4),("network_rm","s10",6),
 ("image_pull","s12",1),("image_ls","s12",4),("image_rm","s12",5)]
GLOBALS = [("--state-dir","s16",1,"Settings ▸ General"),("--insecure-registry","s16",2,"Settings ▸ Registries"),("--runtime-dir","s16",1,"Settings ▸ General (CLI only)"),("--cache-dir","s16",1,"Settings ▸ General (CLI only)"),
 ("--vmspawn","s16",3,"Settings ▸ Advanced (CLI only)"),("--guest-management-environment-source","s16",3,"Settings ▸ Advanced (CLI only)"),("--dev-guestd","s16",3,"Hidden Linux test backend: deliberately no control")]
PARAMS = [("IMAGE / image","s02",1,"General ▸ Image"),("name","s02",1,"General ▸ Name"),("CMD / cmd","s05",1,"General ▸ Command"),("entrypoint","s02",7,"Advanced ▸ Entrypoint pop-up: Image default / Custom / None"),("env","s02",1,"General ▸ Environment"),
 ("user","s02",1,"General ▸ User"),("workdir","s02",1,"General ▸ Working directory"),("interactive","s02",7,"Advanced checkbox (CLI only)"),("tty","s02",7,"Advanced checkbox (CLI only)"),("stop_signal","s02",7,"Advanced ▸ Stop signal"),
 ("cpus","s02",1,"General ▸ CPUs"),("memory","s02",2,"General ▸ Memory (one size field)"),("pull","s02",7,"Advanced ▸ Pull policy"),("network","s02",6,"Network ▸ popup"),
 ("mount type=bind","s02",5,"Storage ▸ folder rows"),("mount type=volume","s02",3,"Storage ▸ volume rows"),("mount readonly","s02",5,"Storage ▸ Read Only column"),("mount semantics (simplified, complete)","s02",5,"Storage ▸ row editor ▸ Advanced ▸ Ownership"),
 ("-v / volume (shorthand)","s02",5,"Same mount rows; no separate control"),("socket","s08",5,"Advanced ▸ Socket bindings"),
 ("-d / detach (run)","s05",5,"Run Command ▸ Detached"),("timeout_seconds (run, MCP only)","s05",2,"No control: foreground runs are unbounded, with Stop")]
OTHER = [("-t/--time (stop)","s04",6,"Stop with Timeout…"),("force (machine rm)","s15",1,"Force Remove"),("force (image rm)","s12",6,"Force Remove"),("all (machine ls)","s07",1,"View ▸ Show All Machines"),
 ("mount_add / mount_remove","s08",3,"Storage +/−"),("socket_add / socket_remove","s08",5,"Advanced +/−"),("mode, subnet","s10",2,"New Network"),("bridge_interface","s10",3,"New Network ▸ Bridged"),("volume size","s11",1,"New Volume ▸ Size (one size field)")]
DIFF = [("tty, interactive (create, run, exec)","s02",7,"CLI only. Checkboxes for create; Open Shell and Interactive run use Terminal.app."),
 ("exec jobs, job_id, offsets, wait_seconds, cancel","s06",3,"MCP only. The exec sheet streams live; Stop is cancel; job IDs are not shown."),
 ("timeout_seconds (run, exec)","s06",4,"MCP only. The GUI sets none and offers Stop."),
 ("run output","s05",2,"GUI follows the CLI live stream, not MCP’s 64 KiB head."),
 ("run -d result","s05",5,"Neither shape is shown: the new row is selected on Machines."),
 ("logs","s07",2,"GUI reads all bytes like the CLI; MCP stops at 64 KiB."),
 ("image ls --no-trunc","s12",4,"Table shows 12 hex; inspector shows the full ID."),
 ("--output table|json","s14",2,"No equivalent; result sheets have Copy."),
 ("relative and ~/ bind sources","s02",4,"The app always sends absolute paths."),
 ("error kind spelling","s02",9,"Kinds are mapped to plain sentences.")]

steps_of = {s[0].lower(): s[3] for s in STORIES}
def rows(data, check_op=False):
    out = ""
    for r in data:
        item, sid, k = r[:3]
        how = r[3] if len(r) > 3 else ""
        stitle, _, notes = steps_of[sid][k-1]
        if check_op and item.startswith(("machine_", "volume_", "network_", "image_", "--")):
            assert any(item in n[2] for n in notes), f"{item}: {sid} step {k} has no tag for it"
        out += f'<tr><td class="mono">{item}</td>{f"<td>{how}</td>" if how else ""}<td><a href="{sid}.html#step-{k}">{sid.upper()} step {k}: {stitle}</a></td></tr>'
    return out
def cov(title, data, how=True, check_op=False):
    head = f'<tr><th>Item</th>{"<th>In the GUI</th>" if how else ""}<th>Shown in</th></tr>'
    return f'<section class="wf-story"><header><h2>{title}</h2></header><table class="NSTableView" style="width:auto;border:1px solid var(--line)">{head}{rows(data, check_op)}</table></section>'
assert len(TOOLS) == 24 and len(GLOBALS) == 7
(OUT / "coverage.html").write_text(page("A · Coverage", '<header class="wf-header"><h1>Coverage</h1><p>Every MCP tool, global option and create parameter, with the step that shows it.</p></header>'
    + cov("MCP tools (24)", TOOLS, False, True) + cov("Global options (7)", GLOBALS, True, True) + cov("Create parameters", PARAMS) + cov("Other operation parameters", OTHER) + cov("CLI / MCP differences", DIFF), sel="Coverage"))
