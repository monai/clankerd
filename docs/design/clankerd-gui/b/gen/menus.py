def menu(items, title=None):
    """items: '-' separator, or (label, key, classes)."""
    out = '<div>' + (f'<div class="cap">{title}</div>' if title else '') + '<div class="NSMenu">'
    for it in items:
        if it == '-':
            out += '<hr>'
            continue
        label, key, cls = (list(it) + ['', ''])[:3] if isinstance(it, tuple) else (it, '', '')
        out += f'<div class="NSMenuItem {cls}">{label}' + (f'<kbd>{key}</kbd>' if key else '') + '</div>'
    return out + '</div></div>'

D = 'is-disabled'

def machine_items(state):
    stopped = state in ('stopped', 'created', 'dead')
    running = state in ('running', 'exited-workload')
    g = lambda on: '' if on else D
    return [('Start', '⌘↩', g(stopped)), ('Stop', '⌘.', g(running)), ('Kill', '', g(running)), '-',
            ('Open Shell', '⌃⌘T', g(state == 'running')), ('Run Command in Machine…', '⌘E', g(state == 'running')), ('Show Logs', '⌘L'), '-',
            ('Edit…', '⌘I'), ('Reimage…', '', g(stopped)), ('Save as Template…',), '-',
            ('Remove', '⌘⌫')]

FILE = [('New Machine…', '⌘N'), ('New from Template', '', 'has-submenu'), ('Run Command…', '⇧⌘R'), '-',
        ('New Volume…',), ('New Network…',), ('Pull Image…',), '-', ('Close', '⌘W')]
APP = [('About clankerd',), '-', ('Settings…', '⌘,'), '-', ('Quit clankerd', '⌘Q')]
EDIT = [('Undo', '⌘Z'), ('Redo', '⇧⌘Z'), '-', ('Cut', '⌘X'), ('Copy', '⌘C'), ('Paste', '⌘V'), ('Delete',), ('Select All', '⌘A')]
VIEW = [('Show Sidebar', '⌃⌘S', 'is-checked'), ('Show Inspector', '⌥⌘I', D), '-', ('Reload', '⌘R'), '-',
        ('Show All Machines', '', 'is-checked'), ('Show Running Only',)]
WINDOW = [('Minimize', '⌘M'), ('Zoom',), '-', ('clankerd', '', 'is-checked')]
HELP = [('clankerd Help',)]
TEMPLATES = [('Agent sandbox',), ('Debian scratch',)]

def menubar(sel=''):
    names = ['clankerd', 'File', 'Edit', 'View', 'Machine', 'Window', 'Help']
    out = '<div class="NSMainMenu"><span><span class="sym">apl</span></span>'
    for n in names:
        cls = ('app-name ' if n == 'clankerd' else '') + ('is-selected' if n == sel else '')
        out += f'<span class="{cls}">{n}</span>'
    return out + '</div>'
