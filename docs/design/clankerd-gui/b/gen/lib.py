"""Shared window chrome and control helpers for version B pages."""

STYLE = """<style>
.NSToolbarItem.tertiary{color:var(--ink3)}
.NSTableView .NSPopUpButton{min-width:0}
.NSTableView tr.is-selected .NSPopUpButton{color:var(--ink)}
.NSTableView tr.is-selected .error-message{color:#fff;text-decoration:underline}
.dot.exited{background:#fff;border:2px solid var(--green)}
.dot.dead{background:var(--red)}
.sidefoot{margin-left:auto;font-size:11px;color:var(--ink2)}
.item.is-selected.is-focused .sidefoot{color:#fff}
.body{flex:1;overflow:hidden;padding:16px 20px}
.banner{border:1px solid var(--line2);background:var(--chrome);border-radius:8px;padding:8px 12px;margin-bottom:12px;display:flex;align-items:center;gap:10px}
.banner.is-error{border-color:var(--red)}
.cmd{white-space:pre-wrap;word-break:break-all}
.bar{border-top:1px solid var(--line);background:var(--chrome);padding:8px 14px;display:flex;align-items:center;gap:8px}
.cap{font-size:11px;color:var(--ink2);margin:0 0 4px}
.sheet-h{margin:14px 0 6px;font-size:12px;font-weight:600;border-bottom:1px solid var(--line);padding-bottom:3px}
.wf-frame>.NSAlert{margin:16px 0 0 280px}
.stack{display:flex;flex-direction:column;gap:16px;align-items:flex-start}
.kv{display:grid;grid-template-columns:120px 1fr;gap:4px 10px}
.kv>span:nth-child(odd){text-align:right;color:var(--ink2)}
</style>"""

def M(n):
    return f'<span class="wf-mark inline">{n}</span>'

def op(*names):
    return ' '.join(f'<span class="wf-op">{n}</span>' for n in names)

def beyond(name):
    return f'<span class="wf-op beyond">{name}</span>'

def btn(label, cls=''):
    return f'<span class="NSButton {cls}">{label}</span>'

def tf(text='', w=200, cls=''):
    return f'<span class="NSTextField {cls}" style="width:{w}px">{text}</span>'

def pop(text, cls=''):
    return f'<span class="NSPopUpButton {cls}">{text}</span>'

def check(label, on=False, cls=''):
    return f'<span class="NSButton checkbox {"is-on" if on else ""} {cls}">{label}</span>'

def radio(label, on=False):
    return f'<span class="NSButton radio {"is-on" if on else ""}">{label}</span>'

def helptext(t):
    return f'<div class="help">{t}</div>'

def err(t):
    return f'<div class="error-message">{t}</div>'

def grid(rows, w=140):
    out = f'<div class="NSGridView" style="grid-template-columns:{w}px minmax(0,1fr)">'
    for label, ctrl in rows:
        out += f'<span class="label top">{label}</span><div>{ctrl}</div>'
    return out + '</div>'

def table(head, rows, sel=(), cls='', empty=None):
    out = f'<div class="NSScrollView {cls}"><table class="NSTableView"><tr>' + ''.join(f'<th>{h}</th>' for h in head) + '</tr>'
    for i, r in enumerate(rows):
        out += f'<tr class="{"is-selected" if i in sel else ""}">' + ''.join(f'<td>{c}</td>' for c in r) + '</tr>'
    out += '</table>'
    if empty:
        out += f'<div class="NSTableView-empty">{empty}</div>'
    return out + '</div>'

def plusminus(minus=True):
    return f'<div class="NSTableView-bar"><span>+</span><span class="{"" if minus else "is-disabled"}">−</span></div>'

# ---- sidebar ----
# state -> (group, dot class, trailing hint)
STATES = {
    'running': ('Running', 'running', ''),
    'exited-workload': ('Running', 'exited', 'workload exited'),
    'stopping': ('Running', 'running', '<span class="NSProgressIndicator spinner"></span>'),
    'starting': ('Stopped', '', '<span class="NSProgressIndicator spinner"></span>'),
    'stopped': ('Stopped', '', ''),
    'created': ('Stopped', '', 'created'),
    'dead': ('Stopped', 'dead', 'dead'),
}
REST = [('clankerd', 'running'), ('dind', 'exited-workload'), ('sandbox', 'stopped'), ('worker', 'created'), ('builder', 'dead')]

def machines(**changes):
    """Sample machines with overrides; value None removes, new names are appended."""
    d = dict(REST)
    for k, v in changes.items():
        k = k.replace('_', '-')
        if v is None:
            d.pop(k, None)
        else:
            d[k] = v
    return list(d.items())

def sidebar(ms, sel=(), marks=None):
    marks = marks or {}
    out = '<div class="sidebar NSSourceList"><h4>Machines</h4>'
    if not ms:
        out += '<div class="item tertiary">No Machines</div>'
    for group in ('Running', 'Stopped'):
        rows = [(n, s) for n, s in ms if STATES[s][0] == group]
        if not rows:
            continue
        out += f'<div class="item secondary"><span class="disclosure open"></span>{group}</div>'
        for n, s in rows:
            _, dot, hint = STATES[s]
            cls = 'is-selected is-focused' if n in sel else ''
            out += f'<div class="item level-1 {cls}"><span class="dot {dot}" style="margin:0"></span>{n}{marks.get(n, "")}<span class="sidefoot">{hint}</span></div>'
    for header, items in (('Templates', [('tpl', 'All Templates')]), ('Resources', [('vol', 'Volumes'), ('net', 'Networks'), ('img', 'Images')])):
        out += f'<h4>{header}</h4>'
        for sym, label in items:
            cls = 'is-selected is-focused' if label in sel else ''
            out += f'<div class="item {cls}"><span class="sym">{sym}</span>{label}{marks.get(label, "")}</div>'
    return out + '</div>'

SUB = {'running': 'Running', 'exited-workload': 'Running — workload exited', 'stopping': 'Stopping…',
       'starting': 'Starting…', 'stopped': 'Stopped (exited 0)', 'created': 'Created', 'dead': 'Dead'}

def toolbar(title, subtitle='', tab=None, state=None, extra='', mark_tab='', mark_btn=''):
    out = ('<div class="NSToolbar"><span class="traffic-lights"><i></i><i></i><i></i></span>'
           '<span class="NSToolbarItem"><span class="sym">side</span></span>'
           f'<span class="title" style="min-width:190px">{title}<span class="subtitle">{subtitle}</span></span><span class="spacer"></span>')
    if tab:
        out += '<span class="NSSegmentedControl">' + ''.join(
            f'<span class="{"is-selected" if t == tab else ""}">{t}</span>' for t in ('Overview', 'Console', 'Settings')) + f'</span>{mark_tab}<span class="spacer"></span>'
    if state:
        live = state in ('running', 'exited-workload', 'stopping')
        dis = lambda on: '' if on else 'tertiary'
        out += (f'<span class="NSToolbarItem {dis(state in ("stopped", "created", "dead"))}">▶ Start</span>'
                f'<span class="NSToolbarItem {dis(live and state != "stopping")}">■ Stop</span>'
                f'<span class="NSToolbarItem {dis(state == "running")}">&gt;_ Shell</span>{mark_btn}')
    out += extra + '<span class="NSPopUpButton pull-down">+</span></div>'
    return out

def window(tb, side, content, overlay='', h=620, w=980, cls=''):
    return (f'<div class="NSWindow {cls}" style="width:{w}px;height:{h}px">{tb}<div class="NSSplitView">{side}'
            f'<div class="content">{content}</div></div>{overlay}</div>')

def mwin(name, state, tab, content, ms=None, overlay='', h=620, sub=None, marks=None, mark_tab='', mark_btn=''):
    """Main window with one machine selected."""
    ms = ms if ms is not None else machines(**{name.replace('-', '_'): state})
    return window(toolbar(name, sub or SUB[state], tab, state, mark_tab=mark_tab, mark_btn=mark_btn),
                  sidebar(ms, (name,), marks), content, overlay, h)

def rwin(section, content, sub='', ms=None, overlay='', h=620, extra='', marks=None):
    """Main window with Templates or a Resources section selected."""
    return window(toolbar(section, sub, extra=extra), sidebar(ms if ms is not None else machines(), (section,), marks), content, overlay, h)

def sheet(inner, w=460):
    return f'<div class="NSSheet-dim"></div><div class="NSSheet" style="width:{w}px">{inner}</div>'

def buttons(*items):
    return '<div class="buttons">' + ''.join(items) + '</div>'

SPACER = '<span class="spacer"></span>'

def assistant(step, title, body, default='Continue', back=True, extra='', cancel='Cancel', w=760):
    names = ('Choose', 'Configure', 'Review')
    crumb = ' › '.join(f'<b>{i} {n}</b>' if i == step else f'{i} {n}' for i, n in enumerate(names, 1))
    bs = [btn(cancel), extra, SPACER]
    if back:
        bs.append(btn('Back'))
    bs.append(btn(default, 'default'))
    return sheet(f'<div class="step-indicator">{crumb}</div><h3>{title}</h3>{body}{buttons(*bs)}', w)

def alert(title, body, btns, critical=False, extra=''):
    return (f'<div class="NSAlert {"critical" if critical else ""}"><span class="NSImageView app-icon">app</span><div class="body">'
            f'<h3>{title}</h3><p>{body}</p>{extra}{buttons(*btns)}</div></div>')

def alert_sheet(*a, **k):
    return f'<div class="NSSheet-dim"></div><div class="NSSheet" style="width:462px">{alert(*a, **k)}</div>'

def tile(name, kind, sel=False, icon='tpl', mark=''):
    return (f'<div class="NSCollectionViewItem {"is-selected" if sel else ""}"><span class="NSImageView">{icon}</span>'
            f'<b>{name}{mark}</b><small>{kind}</small></div>')

def gallery(*tiles):
    return '<div class="NSCollectionView">' + ''.join(tiles) + '</div>'

def term(text, h=None, dark=True, prompt=None):
    style = f' style="height:{h}px"' if h else ' style="flex:1"'
    p = f'<span class="prompt">{prompt}</span>' if prompt is not None else ''
    return f'<div class="NSTextView {"dark" if dark else ""}"{style}>{text}{p}</div>'

def overview(groups):
    """groups: list of (title, [(label, value)]) rendered in two columns."""
    half = (len(groups) + 1) // 2
    cols = ''
    for part in (groups[:half], groups[half:]):
        cols += '<div style="flex:1;min-width:0">'
        for title, rows in part:
            cols += f'<div class="NSBox-title">{title}</div><div class="NSBox-content" style="margin-bottom:10px"><div class="kv" style="grid-template-columns:112px minmax(0,1fr)">'
            cols += ''.join(f'<span>{a}</span><span>{b}</span>' for a, b in rows) + '</div></div>'
        cols += '</div>'
    return f'<div style="display:flex;gap:14px;align-items:flex-start">{cols}</div>'

def console(sub, body, bar=None, mark_sub=''):
    head = ('<div class="bar" style="border-top:0;border-bottom:1px solid var(--line)"><span class="NSSegmentedControl">'
            + ''.join(f'<span class="{"is-selected" if s == sub else ""}">{s}</span>' for s in ('Shell', 'Output', 'Log'))
            + f'</span>{mark_sub}<span class="spacer"></span>')
    head += {'Shell': pop('/bin/bash'), 'Output': btn('Copy') + btn('Clear'), 'Log': btn('Reload') + btn('Save…')}[sub] + '</div>'
    return head + body + (bar if bar is not None else execbar())

def execbar(cmd='', running=False, disabled=None, mark=''):
    if disabled:
        return f'<div class="bar"><span class="secondary">Run:</span>{tf(disabled, 560, "is-disabled")}{SPACER}{btn("Run", "is-disabled")}</div>'
    field = tf(cmd, 520) if cmd else tf('Command to run in this machine', 520, 'placeholder')
    action = btn('Stop', 'destructive') if running else btn('Run', 'default')
    return f'<div class="bar"><span class="secondary">Run:</span>{field}{mark}{SPACER}<span class="show-advanced"><span class="disclosure"></span>Options</span>{action}</div>'
