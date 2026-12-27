"""Window chrome and control helpers for version A. Markup only uses kit classes plus PAGE_CSS."""
from html import escape as e

PAGE_CSS = """
.m{position:relative;display:inline-block;width:0;height:0;vertical-align:top;z-index:40}
.m>.wf-mark{top:-9px;left:-15px}
.win{width:1120px;height:660px}
.win .NSSplitView>.sidebar{width:164px}
.win .NSSplitView>.inspector{width:232px}
.win .NSTableView{font-size:12px}
.win .NSTableView th,.win .NSTableView td,.NSSheet .NSTableView th,.NSSheet .NSTableView td{padding:0 6px}
.NSSheet .NSTableView{font-size:12px}
.wf-notes{width:240px}
.wf-body{gap:24px}
.banner{display:flex;gap:8px;align-items:center;justify-content:space-between;padding:6px 10px;margin-bottom:10px;background:var(--chrome);border:1px solid var(--line);border-radius:6px;font-size:12px}
.NSSheet .NSGridView{grid-template-columns:120px minmax(0,1fr);gap:8px}
.NSSheet .NSTextField{width:260px}
.NSSheet .NSTextField.s{width:56px}
.NSTextField.m2{width:180px!important}
.wf-header .legend{font-size:12px}
.NSTokenField.is-disabled,.NSComboBox.is-disabled{color:var(--ink3);background:var(--chrome);border-color:var(--line)}
.statusline{padding:4px 10px;border-top:1px solid var(--line);font-size:11px;color:var(--ink2)}
"""

def M(n):
    return f'<span class="m"><b class="wf-mark">{n}</b></span>'

def btn(label, cls=""):
    return f'<span class="NSButton {cls}">{label}</span>'

def tf(v="", cls="", ph=False):
    return f'<span class="NSTextField {"placeholder " if ph else ""}{cls}">{v}</span>'

def pop(v, cls=""):
    return f'<span class="NSPopUpButton {cls}">{v}</span>'

def check(label, on=False, cls=""):
    return f'<span class="NSButton checkbox {"is-on" if on else ""} {cls}">{label}</span>'

def buttons(*b, left=""):
    l = f'{left}<span class="spacer"></span>' if left else ""
    return f'<div class="buttons">{l}{"".join(b)}</div>'

def grid(*rows):
    out = []
    for r in rows:
        if r is None: continue
        if r[0] == "help": out.append(f'<span class="help">{r[1]}</span>'); continue
        label, ctl = r
        out.append(f'<span class="label">{label}</span><span>{ctl}</span>')
    return f'<div class="NSGridView">{"".join(out)}</div>'

def table(cols, rows, sel=(), cls="", marks=None):
    head = "".join(f'<th{" class=sorted" if i == 0 else ""}>{c}</th>' for i, c in enumerate(cols))
    body = ""
    for i, r in enumerate(rows):
        body += f'<tr{" class=is-selected" if i in sel else ""}>' + "".join(f"<td>{c}</td>" for c in r) + "</tr>"
    return f'<table class="NSTableView {cls}"><tr>{head}</tr>{body}</table>'

def bar(minus=True):
    return f'<div class="NSTableView-bar"><span>+</span><span class="{"" if minus else "is-disabled"}">−</span></div>'

# ---- sample data ----
RUN = '<span class="dot running"></span>'
OFF = '<span class="dot"></span>'
ERR = '<span class="dot error"></span>'
SPIN = '<span class="NSProgressIndicator spinner" style="display:inline-block;vertical-align:-3px;width:13px;height:13px;margin-right:5px"></span>'
STATUS = {
    "run": RUN + "Running", "wx": RUN + "Running — workload exited", "stop": OFF + "Stopped (exited 0)",
    "created": OFF + "Created", "dead": ERR + "Dead", "starting": SPIN + "Starting…", "stopping": SPIN + "Stopping…",
    "k137": OFF + "Stopped (exited 137)",
}
MACHINES = {
    "builder": ["dead", "alpine:3.20", "2", "1 GB", "default", "—"],
    "clankerd": ["run", "ghcr.io/monai/sandbox:full", "2", "8 GB", "default", "192.168.64.5"],
    "dind": ["wx", "localhost:5001/clankerd-dind", "2", "2 GB", "default", "192.168.64.6"],
    "sandbox": ["stop", "debian:trixie", "2", "1 GB", "default", "—"],
    "worker": ["created", "debian:trixie", "2", "1 GB", "team", "—"],
}

def machine_data(over=None, drop=(), extra=None):
    """over: name -> {col index: value}; extra: name -> full row."""
    data = {k: list(v) for k, v in MACHINES.items() if k not in drop}
    for k, v in (extra or {}).items(): data[k] = v
    for k, cols in (over or {}).items():
        for i, v in cols.items(): data[k][i] = v
    return data

def machines_table(sel=(), over=None, drop=(), extra=None, running_only=False):
    data = machine_data(over, drop, extra)
    names = sorted(data)
    if running_only: names = [n for n in names if data[n][0] in ("run", "wx")]
    rows = [[n, STATUS.get(data[n][0], data[n][0])] + data[n][1:] for n in names]
    return table(["Name", "Status", "Image", "CPUs", "Memory", "Network", "IPv4"], rows,
                 sel={i for i, n in enumerate(names) if n in sel})

SIDEBAR = [("Machines", [("Machines", "vm"), ("Running", "run")]),
           ("Templates", [("Machine Templates", "tpl"), ("Network Templates", "tpl"), ("Volume Templates", "tpl")]),
           ("Resources", [("Volumes", "vol"), ("Networks", "net"), ("Images", "img")])]

def sidebar(sel, badges=None):
    badges = {"Machines": "5", "Running": "2", **(badges or {})}
    out = ""
    for head, items in SIDEBAR:
        out += f"<h4>{head}</h4>"
        for name, sym in items:
            b = f'<span class="badge">{badges[name]}</span>' if name in badges else ""
            out += f'<div class="item {"is-selected" if name == sel else ""}"><span class="sym">{sym}</span>{name}{b}</div>'
    return f'<div class="sidebar"><div class="NSSourceList">{out}</div></div>'

def tb(label, off=False, sel=False):
    return f'<span class="NSToolbarItem {"is-selected" if sel else ""}" style="{"opacity:.35" if off else ""};font-size:12px">{label}</span>'

def window(content, sel="Machines", title=None, sub="", insp=None, over="", actions=None, badges=None, mark_tb=None):
    title = title or sel
    if actions is None:
        actions = ("start", "stop", "shell") if sel in ("Machines", "Running") else ()
    items = ""
    if sel in ("Machines", "Running"):
        items = tb("▶ Start", "start" not in actions) + tb("■ Stop", "stop" not in actions) + tb("&gt;_ Shell", "shell" not in actions)
    new = '<span class="NSPopUpButton pull-down">+ New</span>'
    inspector = f'<div class="inspector NSInspector">{insp}</div>' if insp is not None else ""
    return (f'<div class="NSWindow win"><div class="NSToolbar"><span class="traffic-lights"><i></i><i></i><i></i></span>{tb("side")}'
            f'<span class="title" style="min-width:130px">{title}<span class="subtitle">{sub}</span></span><span class="spacer"></span>'
            f'{mark_tb or ""}{items}{new}<span class="NSSearchField" style="width:150px">Search</span>{tb("insp", sel=insp is not None)}</div>'
            f'<div class="NSSplitView">{sidebar(sel, badges)}<div class="content">{content}</div>{inspector}</div>{over}</div>')

def section(title, pairs, open=True, extra=""):
    if not open:
        return f'<section><h4><span class="disclosure"></span>{title}</h4></section>'
    dl = "".join(f"<dt>{k}</dt><dd>{v}</dd>" for k, v in pairs)
    return f'<section><h4><span class="disclosure open"></span>{title}</h4><dl>{dl}</dl>{extra}</section>'

def insp_machine(name, state=None, net=True, error=None, workload=None, mounts=None, mem=None, cpus=None, network=None, extra=""):
    d = MACHINES.get(name, ["created", "ghcr.io/monai/sandbox:full", "2", "8 GB", "default", "—"])
    state = state or d[0]
    if network: d = d[:4] + [network] + d[5:]
    st = [("Status", STATUS[state])]
    if workload: st.append(("Workload", workload))
    elif state == "run": st.append(("Workload", "running"))
    if error: st.append(("Error", error))
    out = f'<section><b>{name}</b><br><span class="secondary mono">{ID.get(name, "7c1e09ab44d2")}</span></section>'
    out += section("State", st)
    out += section("Resources", [("Image", d[1]), ("CPUs", cpus or d[2]), ("Memory", mem or d[3]), ("Pull policy", "missing")])
    if net and state in ("run", "wx") and d[5] != "—":
        out += section("Network", [("Network", d[4]), ("IPv4", d[5] + " " + btn("Copy")), ("Route", "default via 192.168.64.1"), ("DNS", "192.168.64.1")])
    else:
        out += section("Network", [("Network", d[4]), ("Addresses", "only while running")])
    if mounts is not None:
        out += section("Mounts", mounts)
    else:
        out += section("Mounts", [], open=False)
    out += section("Sockets", [], open=False) + section("Process", [], open=False)
    return out + extra

ID = {"clankerd": "3f9a1c2b77e0", "dind": "b41d0e9a2c15", "sandbox": "90aa17c3e5f8", "worker": "d2674b1f09ac", "builder": "5e8c3a70b2d4"}

MACHINE_MENU = [("Start", "⌘↩"), ("Stop", "⌘."), ("Kill", ""), None, ("Open Shell", "⌃⌘T"), ("Run Command in Machine…", "⌘E"), ("Show Logs", "⌘L"), None,
                ("Edit…", "⌘I"), ("Reimage…", ""), ("Save as Template…", ""), None, ("Remove", "⌘⌫")]

def machine_menu(selected="", disabled=("Start", "Reimage…"), rename={}, marks={}):
    out = ""
    for it in MACHINE_MENU:
        if it is None: out += "<hr>"; continue
        label, key = it
        shown, key = rename.get(label, (label, key))
        cls = "is-disabled" if label in disabled else "is-selected" if label == selected else ""
        out += f'<div class="NSMenuItem {cls}">{M(marks[label]) if label in marks else ""}{shown}{f"<kbd>{key}</kbd>" if key else ""}</div>'
    return f'<div class="NSMenu">{out}</div>'

def floating(inner, left, top):
    return f'<div style="position:absolute;left:{left}px;top:{top}px;z-index:20">{inner}</div>'

# ---- sheets, alerts, other windows ----
def sheet(inner, w=620, top=52):
    return f'<div class="NSSheet-dim"></div><div class="NSSheet" style="width:{w}px;max-width:none;top:{top}px">{inner}</div>'

def alert(title, text, btns, critical=False, extra=""):
    return sheet(f'<div class="NSAlert {"critical" if critical else ""}"><span class="NSImageView app-icon">clankerd</span><div class="body"><h3>{title}</h3><p>{text}</p>{extra}</div></div>{buttons(*btns)}', w=460, top=90)

def progress(title, text, extra="", cancel=True):
    return (f'<h3>{title}</h3><div class="NSProgressIndicator indeterminate" style="width:100%;margin:10px 0"></div><p class="help">{text}</p>{extra}'
            + buttons(btn("Cancel", "is-disabled")) if cancel else "")

def terminal(title, text, inactive=False):
    return (f'<div class="NSWindow w-720x480"><div class="NSTitlebar"><span class="traffic-lights"><i></i><i></i><i></i></span><span class="title">{title}</span></div>'
            f'<div class="NSTextView dark" style="flex:1;border-radius:0 0 9px 9px">{text}</div></div>')

def tabs(sel, body):
    seg = "".join(f'<span class="{"is-selected" if t == sel else ""}">{t}</span>' for t in ["General", "Storage", "Network", "Advanced"])
    return f'<div class="NSTabView"><div class="tabs"><span class="NSSegmentedControl">{seg}</span></div><div class="pane" style="min-height:360px">{body}</div></div>'
