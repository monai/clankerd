"""Window chrome and control helpers for version A. Markup only uses kit classes plus PAGE_CSS."""
from html import escape as e
import re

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
.warn-message{display:block;font-size:11px;color:#a04b00}
.NSSheet .help.under,.NSSheet .error-message,.NSBox-content .help.under,.NSBox-content .error-message{display:block}
.NSTableView .NSTextField{color:var(--ink);height:18px}
.info-i{display:inline-block;width:11px;height:11px;line-height:11px;border:1px solid currentColor;border-radius:50%;text-align:center;font:italic 9px/11px serif}
.win .NSToolbar{gap:8px;position:relative}
.win .NSToolbar [data-group=center]{position:absolute;left:50%;transform:translateX(-50%)}
.win .NSToolbar .spacer{flex:1}
.tb-side,.tb-insp{display:flex;flex:none;align-items:center;justify-content:flex-end;align-self:stretch}
.tb-side{width:152px;gap:10px;padding-right:8px;margin-right:4px;border-right:1px solid var(--line)}
.tb-side .traffic-lights{margin-right:auto}
.tb-insp{width:220px;border-left:1px solid var(--line)}
.tbg,.win .NSToolbar .NSSearchField{display:inline-flex;flex:none;align-items:center;height:30px;border:1px solid var(--line2);border-radius:15px;background:var(--bg);box-shadow:0 1px 3px rgba(0,0,0,.08)}
.tbg{padding:0 3px}
.win .NSToolbar .NSToolbarItem{min-width:32px;height:24px;padding:0;gap:0;border-radius:12px}
.win .NSToolbar .NSToolbarItem.is-disabled{opacity:.3}
.NSToolbarItem[data-create]>span{display:inline-flex;align-items:center;justify-content:center;height:100%}
.NSToolbarItem[data-create]>span:first-child{min-width:30px}
.NSToolbarItem[data-create]>.indicator{min-width:13px;margin-right:3px;font-size:10px}
svg.sf{width:16px;height:16px;fill:none;stroke:currentColor;stroke-width:1.4;stroke-linecap:round;stroke-linejoin:round;flex:none}
.win .NSToolbar .NSSearchField{gap:6px;padding:0 10px}
.win .NSToolbar .NSSearchField::before{content:none}
.win .NSToolbar .NSSearchField svg.sf{width:13px;height:13px}
.create-menu{position:absolute;right:214px;top:43px;z-index:20}
.win[data-insp] .create-menu{right:398px}
.customize .palette,.customize .default-set{display:flex;gap:18px;justify-content:center;align-items:flex-start;margin:10px 0 14px}
.customize .default-set{align-items:center;gap:10px;padding:8px;border:1px solid var(--line);border-radius:8px;background:var(--chrome)}
.customize .pal{display:flex;flex-direction:column;align-items:center;gap:4px;font-size:11px;position:relative}
.customize .pal>.tbg{width:40px;justify-content:center}
.customize .default-set .tbg{gap:14px;padding:0 10px}
.create-menu .NSMenu{min-width:0}
.create-menu .NSMenu.submenu{position:absolute;right:calc(100% + 2px);top:0;min-width:150px}
.create-menu .m>.wf-mark{left:-19px}
.indicator .m>.wf-mark{top:-25px;left:-6px}
.legend-table th.sorted::after{content:none}
.legend-table{width:760px!important;border:1px solid var(--line)}
.legend-table td{height:26px;vertical-align:middle;white-space:normal}
.NSImageView.app-icon{flex-direction:column;justify-content:flex-start;padding-top:4px;gap:1px;font-size:9px;color:var(--ink);white-space:nowrap}
.app-icon svg.sf{width:28px;height:28px}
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

# ---- byte sizes: one text field, binary units ----
UNITS = ["KiB", "MiB", "GiB", "TiB"]

def parse_size(text):
    """Whole bytes, or None. Plain bytes, or a (decimal) number with k/m/g/t and optional B/iB."""
    m = re.fullmatch(r"(\d+)|(\d+(?:\.\d+)?) ?([kmgt])(?:i?b)?", text.strip(), re.I)
    if not m: return None
    return int(m[1]) if m[1] else int(float(m[2]) * 1024 ** ("kmgt".index(m[3].lower()) + 1))

def size_text(n):
    exact = f"{n:,} bytes"
    if n < 1024: return exact
    i = min((n.bit_length() - 1) // 10, 4)
    return f"{round(n / 1024 ** i, 2):g} {UNITS[i - 1]} ({exact})"

def size_field(value, kind="memory", disabled=False):
    """The NSTextField and what the app shows under it once the value is committed."""
    n = parse_size(value)
    field = tf(value, "m2 " + ("is-disabled" if disabled else "is-error" if n is None else ""))
    if n is None:
        return field + '<span class="error-message">Not a size. Type bytes, or a number with K, M, G or T (512M, 1.5G).</span>'
    out = field + f'<span class="help under">{size_text(n)}</span>'
    if kind == "memory" and n < 128 << 20: out += '<span class="warn-message">⚠ clankerd raises this to 128 MiB.</span>'
    if kind == "volume" and n < 1 << 20: out += '<span class="warn-message">⚠ Below the 1 MiB minimum; clankerd rejects it.</span>'
    return out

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
    "builder": ["dead", "alpine:3.20", "2", "1 GiB", "default", "—"],
    "clankerd": ["run", "ghcr.io/monai/sandbox:full", "2", "8 GiB", "default", "192.168.64.5"],
    "dind": ["wx", "localhost:5001/clankerd-dind", "2", "2 GiB", "default", "192.168.64.6"],
    "sandbox": ["stop", "debian:trixie", "2", "1 GiB", "default", "—"],
    "worker": ["created", "debian:trixie", "2", "1 GiB", "team", "—"],
}

# What each local image declares ("" = no entrypoint). The app reads it from the image config.
SANDBOX_EP = "/usr/local/bin/docker-entrypoint.sh"
IMAGE_DEFAULTS = {
    "ghcr.io/monai/sandbox:full": dict(entrypoint=SANDBOX_EP, cmd="bash", user="agent", workdir="/workspace", signal="SIGTERM"),
    "debian:trixie": dict(entrypoint="", cmd="bash", user="root", workdir="/", signal="SIGTERM"),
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

SIDEBAR = [("Machines", [("Machines", "vm"), ("Running", "run"), ("Templates", "tpl")]),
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

# Symbol-like glyphs, keyed by the SF Symbol they stand for.
SYMBOLS = {
    "sidebar.left": '<rect x="1.5" y="2.5" width="13" height="11" rx="2"/><path d="M6 2.5v11M3 5h1.5M3 7h1.5"/>',
    "sidebar.right": '<rect x="1.5" y="2.5" width="13" height="11" rx="2"/><path d="M10 2.5v11M11.5 5H13M11.5 7H13"/>',
    "play.fill": '<path d="M4.5 3l8 5-8 5z" fill="currentColor"/>',
    "stop.fill": '<rect x="3.5" y="3.5" width="9" height="9" rx="1.5" fill="currentColor"/>',
    "terminal": '<rect x="1.5" y="2.5" width="13" height="11" rx="2"/><path d="M4 5.5L6.5 8 4 10.5M8 10.5h4"/>',
    "plus": '<path d="M8 2.5v11M2.5 8h11"/>',
    "magnifyingglass": '<circle cx="7" cy="7" r="4.5"/><path d="M10.5 10.5L14 14"/>',
    "trash": '<path d="M2.5 4h11M6 4V2.5h4V4M4 4l.7 9.5h6.6L12 4M6.5 6.5v4.5M9.5 6.5v4.5"/>',
}

def sym(name):
    return f'<svg class="sf" viewBox="0 0 16 16" data-symbol="{name}">{SYMBOLS[name]}</svg>'

def tool(symbol, tip, off=False):
    """A symbol-only toolbar item. The tooltip carries the words."""
    return f'<span class="NSToolbarItem{" is-disabled" if off else ""}" title="{tip}" aria-label="{tip}">{sym(symbol)}</span>'

def group(name, *items):
    """One capsule. name is its place: navigation, center, add or inspector."""
    return f'<span class="tbg" data-group="{name}">{"".join(items)}</span>'

LIFECYCLE = [("play.fill", "Start", "start"), ("stop.fill", "Stop", "stop"), ("terminal", "Open Shell", "shell")]

def validate(selected):
    """What validateToolbarItem(_:) enables, given the STATUS key of each selected machine."""
    on = set()
    if {"created", "stop", "k137", "dead"} & set(selected): on.add("start")
    if {"run", "wx"} & set(selected): on.add("stop")
    if list(selected) == ["run"]: on.add("shell")  # "wx" has no running workload
    return on

# Toolbar "+" per sidebar page: (primary add action, run by a click; other ways to add the same kind,
# each a submenu item in the attached menu). Only pages with the latter get the indicator.
MACHINE_ADD = ("New Machine", ["New from Template"])
CREATE = {
    "Machines": MACHINE_ADD, "Running": MACHINE_ADD,
    "Templates": ("New Template", ["New Template from Machine"]), "Volumes": ("New Volume", []),
    "Networks": ("New Network", []), "Images": ("Pull Image", []),
}

def create_button(page, mark_menu=""):
    label, menu = CREATE[page]
    ind = f'<span class="indicator">{mark_menu}▾</span>' if menu else ""
    return f'<span class="NSToolbarItem" data-create title="{label}" aria-label="{label}"><span>{sym("plus")}</span>{ind}</span>'

def create_menu(targets, page="Machines", mark=""):
    """The "+" menu, opened from its indicator, with its submenu (on the left: the window edge is close)."""
    items = "".join(f'<div class="NSMenuItem has-submenu is-selected">{label}</div>' for label in CREATE[page][1])
    sub = "".join(f'<div class="NSMenuItem {"" if i else "is-selected"}">{"" if i else mark}{t}</div>' for i, t in enumerate(targets))
    return (f'<div class="create-menu" data-page="{page}"><div class="NSMenu submenu">{sub}</div>'
            f'<div class="NSMenu" data-add-menu>{items}</div></div>')

def toolbar(sel, title, sub, selected, inspector, mark_new="", mark_menu=""):
    """Leading: sidebar toggle, tracking separator, title. Center: machine lifecycle, the same items on every page.
    Trailing: add, search, inspector toggle (past the inspector separator when the inspector is open)."""
    enabled = validate(selected)
    center = group("center", *[tool(s, tip, key not in enabled) for s, tip, key in LIFECYCLE])
    toggle = group("inspector", tool("sidebar.right", "Hide Inspector" if inspector else "Show Inspector"))
    if inspector: toggle = f'<span class="tb-insp">{toggle}</span>'
    return (f'<div class="NSToolbar"><span class="tb-side"><span class="traffic-lights"><i></i><i></i><i></i></span>{group("navigation", tool("sidebar.left", "Hide Sidebar"))}</span>'
            f'<span class="title" style="min-width:130px">{title}<span class="subtitle">{sub}</span></span><span class="spacer"></span>'
            f'{center}<span class="spacer"></span>{group("add", mark_new, create_button(sel, mark_menu))}'
            f'<span class="NSSearchField" style="width:150px">{sym("magnifyingglass")}Search</span>{toggle}</div>')

def window(content, sel="Machines", title=None, sub="", insp=None, over="", selected=(), badges=None, mark_new="", mark_menu=""):
    title = title or sel
    inspector = f'<div class="inspector NSInspector">{insp}</div>' if insp is not None else ""
    tall = ' style="height:860px"' if 'open"></span>Process' in inspector else ""
    shown = " data-insp" if insp is not None else ""
    return (f'<div class="NSWindow win" data-page="{sel}"{shown}{tall}>{toolbar(sel, title, sub, selected, insp is not None, mark_new, mark_menu)}'
            f'<div class="NSSplitView">{sidebar(sel, badges)}<div class="content">{content}</div>{inspector}</div>{over}</div>')

def section(title, pairs, open=True, extra=""):
    if not open:
        return f'<section><h4><span class="disclosure"></span>{title}</h4></section>'
    dl = "".join(f"<dt>{k}</dt><dd>{v}</dd>" for k, v in pairs)
    return f'<section><h4><span class="disclosure open"></span>{title}</h4><dl>{dl}</dl>{extra}</section>'

def resolved(image, key, value=None):
    """Read-only text for a setting that can override the image."""
    own = IMAGE_DEFAULTS.get(image, {}).get(key)
    if key == "entrypoint":
        if value == "": return "None — runs the command directly"
        if value: return f"Custom — {value}"
        return f"Image default — {own}" if own else "Image default — none"
    return value or (f"Image default — {own}" if own else "Image default")

def insp_machine(name, state=None, net=True, error=None, workload=None, mounts=None, mem=None, cpus=None, network=None, extra="", process=False):
    d = MACHINES.get(name, ["created", "ghcr.io/monai/sandbox:full", "2", "8 GiB", "default", "—"])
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
    out += section("Sockets", [], open=False)
    proc = [(label, resolved(d[1], key)) for label, key in
            [("Entrypoint", "entrypoint"), ("Command", "cmd"), ("User", "user"), ("Directory", "workdir"), ("Stop signal", "signal")]]
    out += section("Process", proc, open=process)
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
# Placeholder app icon: a walkie-talkie and the app name.
APP_ICON = ('<span class="NSImageView app-icon"><svg class="sf" viewBox="0 0 16 16"><path d="M5.5 5.5V1"/><rect x="4" y="5.5" width="8" height="9.5" rx="1.5"/>'
            '<path d="M6 8h4M6 10h4M7 12.5h2"/></svg>Roger Roger</span>')

def sheet(inner, w=620, top=52):
    return f'<div class="NSSheet-dim"></div><div class="NSSheet" style="width:{w}px;max-width:none;top:{top}px">{inner}</div>'

def alert(title, text, btns, critical=False, extra=""):
    return sheet(f'<div class="NSAlert {"critical" if critical else ""}">{APP_ICON}<div class="body"><h3>{title}</h3><p>{text}</p>{extra}</div></div>{buttons(*btns)}', w=460, top=90)

def progress(title, text, extra="", cancel=True):
    return (f'<h3>{title}</h3><div class="NSProgressIndicator indeterminate" style="width:100%;margin:10px 0"></div><p class="help">{text}</p>{extra}'
            + buttons(btn("Cancel", "is-disabled")) if cancel else "")

def terminal(title, text, inactive=False):
    return (f'<div class="NSWindow w-720x480"><div class="NSTitlebar"><span class="traffic-lights"><i></i><i></i><i></i></span><span class="title">{title}</span></div>'
            f'<div class="NSTextView dark" style="flex:1;border-radius:0 0 9px 9px">{text}</div></div>')

def tabs(sel, body):
    seg = "".join(f'<span class="{"is-selected" if t == sel else ""}">{t}</span>' for t in ["General", "Storage", "Network", "Advanced"])
    return f'<div class="NSTabView"><div class="tabs"><span class="NSSegmentedControl">{seg}</span></div><div class="pane" style="min-height:360px">{body}</div></div>'
