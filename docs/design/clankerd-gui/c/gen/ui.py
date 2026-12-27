"""Window chrome and controls for version C, using only kit classes."""
import html

E = html.escape

def mark(n):
    return f'<i class="wf-mark">{n}</i>' if n else ''

def m(n, inner, style=''):
    """Anchor callout n on the top-left corner of inner."""
    return f'<span class="mk" style="{style}">{inner}{mark(n)}</span>'

# ---- controls
def btn(label, kind='', n=None):
    b = f'<span class="NSButton {kind}">{label}</span>'
    return m(n, b) if n else b
def pop(v, kind=''):  return f'<span class="NSPopUpButton {kind}">{v}</span>'
def field(v, w=200, kind=''): return f'<span class="NSTextField {kind}" style="width:{w}px">{v}</span>'
def combo(v, w=300, kind=''): return f'<span class="NSComboBox {kind}" style="width:{w}px">{v}</span>'
def tokens(items, w=330): return f'<span class="NSTokenField" style="width:{w}px">' + ''.join(f'<span class="token">{i}</span>' for i in items) + '</span>'
def check(label, on=False, kind=''): return f'<span class="NSButton checkbox {"is-on" if on else ""} {kind}">{label}</span>'
def stepper(v, w=56, kind=''): return f'<span class="row" style="gap:4px">{field(v, w, kind)}<span class="NSStepper"></span></span>'
def sec(t):  return f'<span class="secondary">{t}</span>'
def mono(t): return f'<span class="mono">{t}</span>'
def help_(t): return f'<div class="help">{t}</div>'
def err(t): return f'<span class="error-message">{t}</span>'
def spin(): return '<div class="NSProgressIndicator spinner"></div>'
def bar(w=220): return f'<div class="NSProgressIndicator indeterminate" style="width:{w}px"></div>'
def buttons(*b): return '<div class="buttons">' + ''.join(b) + '</div>'
SPACER = '<span class="spacer"></span>'

# ---- grouped form
def row(label, value='', n=None, cls=''):
    return f'<div class="row mk {cls}"><span>{label}</span><span class="val">{value}</span>{mark(n)}</div>'
def block(inner, n=None):
    return f'<div class="row mk">{"<div class=grow>"}{inner}</div>{mark(n)}</div>'
def group(title, rows, footer=None):
    h = f'<h4>{title}</h4>' if title else ''
    f = f'<div class="help">{footer}</div>' if footer else ''
    return f'{h}<div class="group">{"".join(rows)}</div>{f}'
def form(*parts):
    return '<div class="Form grouped">' + ''.join(parts) + '</div>'
def advanced(open_=False, n=None, label=None):
    label = label or ('Hide Advanced' if open_ else 'Show Advanced')
    return f'<div style="padding:8px 10px 0">{m(n, f"<span class=show-advanced><span class=\"disclosure {"open" if open_ else ""}\"></span>{label}</span>")}</div>'

# ---- tables
def table(head, rows, sel=(), bar_=True, n=None, empty=None):
    th = ''.join(f'<th>{h}</th>' for h in head)
    tr = ''.join(f'<tr class="{"is-selected" if i in sel else ""}">' + ''.join(f'<td>{c}</td>' for c in r) + '</tr>'
                 for i, r in enumerate(rows))
    body = f'<div class="NSScrollView"><table class="NSTableView"><tr>{th}</tr>{tr}</table>'
    if empty:
        body += f'<div class="NSTableView-empty">{empty}</div>'
    body += '</div>'
    if bar_:
        body += '<div class="NSTableView-bar"><span>+</span><span class="%s">−</span></div>' % ('' if sel else 'is-disabled')
    return f'<div class="mk" style="display:block">{body}{mark(n)}</div>'

def mounts(rows, sel=(), complete=False, editable=True, n=None):
    """rows: (kind, source, target, access[, semantics])"""
    head = ['Type', 'Source', 'Guest Path', 'Access'] + (['Semantics'] if complete else [])
    out = []
    for r in rows:
        kind, src, tgt, acc = r[:4]
        cells = [kind, src, mono(tgt), '—' if kind == 'Volume' else (pop(acc) if editable else acc)]
        if complete:
            cells.append('—' if kind == 'Volume' else (pop(r[4] if len(r) > 4 else 'Simplified') if editable else (r[4] if len(r) > 4 else 'Simplified')))
        out.append(cells)
    return table(head, out, sel=sel, bar_=editable, n=n)

# ---- main window
MACHINES = [  # name, dot, status
    ('clankerd', 'running', 'Running'),
    ('dind', 'running', 'Running — workload exited'),
    ('sandbox', '', 'Stopped (exited 0)'),
    ('worker', '', 'Created'),
    ('builder', 'error', 'Dead'),
]
TEMPLATES = [('Agent sandbox', 'vm'), ('Debian scratch', 'vm'), ('Isolated lab', 'net'), ('Workspace 32 GB', 'vol')]

def sidebar(sel, machines=None, templates=None, n=None):
    machines = MACHINES if machines is None else machines
    templates = TEMPLATES if templates is None else templates
    sel = [sel] if isinstance(sel, str) else list(sel)
    def item(key, icon, label, badge=''):
        c = 'item is-selected is-focused' if key in sel else 'item'
        b = f'<span class="badge">{badge}</span>' if badge else ''
        return f'<div class="{c}">{icon}{label}{b}</div>'
    def mitem(name, dot, status):
        icon = spin() if status.endswith('…') else f'<span class="dot {dot}"></span>'
        badge = 'exited' if status == 'Running — workload exited' else ('dead' if status == 'Dead' else '')
        return item(name, icon, name, badge)
    running = [x for x in machines if x[2].startswith(('Running', 'Stopping'))]
    stopped = [x for x in machines if x not in running]
    s = '<div class="sidebar NSSourceList">'
    s += f'<div class="mk" style="display:block">{mark(n)}<h4>Machines — Running</h4>' + ''.join(mitem(*x) for x in running)
    s += '<h4>Machines — Stopped</h4>' + ''.join(mitem(*x) for x in stopped) + '</div>'
    if not machines:
        s += '<div class="item tertiary">No Machines</div>'
    s += '<h4>Templates</h4>' + ''.join(item(t, f'<span class="sym">{i}</span>', t) for t, i in templates)
    if not templates:
        s += '<div class="item tertiary">No Templates</div>'
    s += '<h4>Resources</h4>' + ''.join(item(r, f'<span class="sym">{i}</span>', r) for r, i in (('Volumes', 'vol'), ('Networks', 'net'), ('Images', 'img')))
    return s + '</div>'

def tool(label, on=True, n=None):
    c = 'NSToolbarItem' + ('' if on else ' tertiary')
    return m(n, f'<span class="{c}">{label}</span>')

def toolbar(title, subtitle='', items='', back=False, n_plus=None, plus_open=False):
    s = '<div class="NSToolbar"><span class="traffic-lights"><i></i><i></i><i></i></span><span class="NSToolbarItem"><span class="sym">side</span></span>'
    if back:
        s += '<span class="NSToolbarItem">‹</span>'
    s += f'<span class="title">{title}<span class="subtitle">{subtitle}</span></span><span class="spacer"></span>{items}'
    s += m(n_plus, f'<span class="NSToolbarItem {"is-selected" if plus_open else ""}">+ ⌄</span>')
    return s + '</div>'

def machine_tools(status, n=None, kill_n=None):
    running = status.startswith('Running')
    if status == 'Starting…':
        return tool('Starting…', False) + tool('Shell', False) + tool('Logs')
    if status == 'Stopping…':
        return tool('Stopping…', False) + tool('Kill', True, kill_n) + tool('Logs')
    return (tool('■ Stop' if running else '▶ Start', True, n) + tool('Shell', status == 'Running') + tool('Logs'))

def window(sidebar_html, content, title, subtitle='', items='', overlay='', back=False, h=640, footer='', **kw):
    f = f'<div class="formfooter">{footer}</div>' if footer else ''
    return (f'<div class="NSWindow" style="width:980px;min-height:{h}px">' + toolbar(title, subtitle, items, back, **kw) +
            f'<div class="NSSplitView">{sidebar_html}<div class="content"><div class="pad grow">{content}</div>{f}</div></div>{overlay}</div>')

def panel(title, body, footer='', w=640, h=0, overlay=''):
    """A separate titled window (New Machine, Output, Log, …)."""
    f = f'<div class="formfooter">{footer}</div>' if footer else ''
    return (f'<div class="NSWindow" style="width:{w}px;min-height:{h}px"><div class="NSTitlebar"><span class="traffic-lights"><i></i><i></i><i></i></span>'
            f'<span class="title">{title}</span></div><div class="pad grow">{body}</div>{f}{overlay}</div>')

def terminal(title, text, w=720):
    return (f'<div class="NSWindow" style="width:{w}px"><div class="NSTitlebar"><span class="traffic-lights"><i></i><i></i><i></i></span>'
            f'<span class="title">{title}</span></div><div class="NSTextView dark" style="min-height:240px;border-radius:0 0 9px 9px">{text}</div></div>')

def textview(text, h=160):
    return f'<div class="NSTextView" style="height:{h}px;width:100%">{text}</div>'

def alert(title, body, btns, extra='', critical=False):
    return (f'<div class="NSAlert {"critical" if critical else ""}"><span class="NSImageView app-icon">app</span><div class="body">'
            f'<h3>{title}</h3><p>{body}</p>{extra}{buttons(*btns)}</div></div>')

def sheet(inner, w=460):
    return f'<div class="NSSheet-dim"></div><div class="NSSheet" style="width:{w}px">{inner}</div>'

def menu(items, n=None):
    """items: str label | (label, key) | (label, key, classes) | '-' | ('#', header)"""
    out = ''
    for it in items:
        if it == '-':
            out += '<hr>'; continue
        if isinstance(it, str):
            it = (it, '')
        if it[0] == '#':
            out += f'<div class="NSMenuItem header">{it[1]}</div>'; continue
        label, key = it[0], it[1]
        cls = it[2] if len(it) > 2 else ''
        k = f'<kbd>{key}</kbd>' if key else ''
        out += f'<div class="NSMenuItem {cls}">{label}{k}</div>'
    return m(n, f'<div class="NSMenu">{out}</div>')

def machine_menu(running=False, n=None, on=None):
    dis = 'is-disabled'
    items = [('Start', '⌘↩', dis if running else ''), ('Stop', '⌘.', '' if running else dis), ('Kill', '', '' if running else dis), '-',
             ('Open Shell', '⌃⌘T', '' if running else dis), ('Run Command in Machine…', '⌘E', '' if running else dis),
             ('Show Logs', '⌘L'), '-', ('Edit…', '⌘I'), ('Reimage…', '', dis if running else ''), ('Save as Template…', ''), '-',
             ('Remove', '⌘⌫')]
    if on:
        items = [(i[0], i[1], 'is-selected') if i != '-' and i[0] == on else i for i in items]
    return menu(items, n)

def menubar(sel='', status_sel=False, n=None):
    names = ['File', 'Edit', 'View', 'Machine', 'Window', 'Help']
    s = '<div class="NSMainMenu"><span><span class="sym">apl</span></span><span class="app-name">clankerd</span>'
    s += ''.join(f'<span class="{"is-selected" if x == sel else ""}">{x}</span>' for x in names)
    s += '<span class="spacer"></span>' + m(n, f'<span class="NSStatusItem {"is-selected" if status_sel else ""}"><span class="sym">ck</span></span>') + '<span>Sat 09:41</span></div>'
    return s
