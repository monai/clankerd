"""Reusable screens: machine form, New Machine form."""
from ui import *

MACH = {
 'clankerd': dict(image='ghcr.io/monai/sandbox:full', mem='8 GB', cpus='2', net='default', ip='192.168.64.5', id='3f9a1c2b77e0',
     mounts=[('Volume','clankerd-home','/home/agent',''),('Volume','clankerd-storage','/storage',''),
             ('Folder','~/projects/agent/clankerd','/workspace','Read &amp; Write'),('Folder','~/projects/agent/pi','/mnt/pi','Read &amp; Write'),
             ('Folder','~/projects/agent/root','/mnt/root','Read &amp; Write'),('Folder','~/projects/agent/root/ssh','/run/sandbox/ssh','Read &amp; Write'),
             ('Folder','~/projects/agent/skills','/mnt/skills','Read &amp; Write')]),
 'dind': dict(image='localhost:5001/clankerd-dind', mem='2 GB', cpus='2', net='default', ip='192.168.64.6', id='a1d07c44be19',
     mounts=[('Volume','dind-data','/storage','')]),
 'sandbox': dict(image='debian:trixie', mem='Default (1 GiB)', cpus='Default (2)', net='default', ip='192.168.64.7', id='9c2e51f0aa3d',
     mounts=[('Volume','data','/data',''),('Folder','~/projects/old','/old','Read &amp; Write')]),
 'worker': dict(image='debian:trixie', mem='Default (1 GiB)', cpus='Default (2)', net='team', ip='192.168.65.2', id='5be8d2901c7f',
     mounts=[]),
 'builder': dict(image='alpine:3.20', mem='Default (1 GiB)', cpus='Default (2)', net='default', ip='', id='e07b9a3d12c6', mounts=[]),
}

def machine_form(name, status='', marks={}, adv=False, err_=None, workload=None, lock=None, v={}, extra='', banner=''):
    """The grouped form for one machine. Editable unless running/transitional."""
    d = dict(MACH[name]); d.update(v)
    running = status.startswith('Running') or status.endswith('…')
    edit = not running if lock is None else not lock
    g = marks.get
    dot = 'running' if status.startswith('Running') else ('error' if status == 'Dead' else '')
    icon = spin() if status.endswith('…') else f'<span class="dot {dot}"></span>'
    head = f'<div class="row mk" style="padding:0 10px 4px"><h2>{name}</h2>{icon}<span>{status}</span>{mark(g("head"))}</div>'
    if banner:
        head += f'<div class="group banner"><div class="row mk"><span>{banner[0]}</span><span class="val">{banner[1]}</span>{mark(g("banner"))}</div></div>'
    st = []
    if err_:
        st.append(row('Last error', f'<span class="error-message">{err_}</span>', g('error')))
    if workload:
        st.append(row('Workload', workload, g('workload')))
    fixed = lambda t: f'<span class="secondary">{t}</span>'
    image = row('Image', f'{fixed(d["image"])} {btn("Reimage…", "" if edit else "is-disabled")}', g('image'))
    res = group('Resources', [
        row('CPUs', stepper(d['cpus'], 96) if edit else fixed(d['cpus']), g('cpus')),
        row('Memory', stepper(d['mem'], 120) if edit else fixed(d['mem']), g('mem'))])
    if d['mounts']:
        mt = mounts(d['mounts'], sel=d.get('msel', ()), complete=adv, editable=edit, n=g('mounts'))
    else:
        mt = table(['Type','Source','Guest Path','Access'], [], bar_=edit, n=g('mounts'), empty='<span>No mounts</span>')
    sto = group('Storage', [block(mt)])
    netv = pop(d['net']) if edit else fixed(d['net'])
    nrows = [row('Virtual network', netv, g('net'))]
    if status.startswith('Running') and d['ip']:
        base = d['ip'].rsplit('.', 1)[0]
        nrows += [row('IPv4 address', f'{mono(d["ip"])} {btn("Copy")}', g('ip')),
                  row('Routes', mono(f'default via {base}.1 · eth0')), row('DNS', mono(f'{base}.1'))]
    net = group('Network', nrows)
    gen = group('Workload — fixed at creation', [
        row('Command', fixed(d.get('cmd', 'Image default')), g('cmd')),
        row('User', fixed(d.get('user', 'Image default'))),
        row('Working directory', fixed(d.get('workdir', 'Image default'))),
        row('Environment', fixed(d.get('env', 'Image default')))],
        'Name, command, entrypoint, environment, user, working directory, TTY, stdin and stop signal cannot be changed. To change one, create another machine (Save as Template… copies these settings).')
    a = ''
    if adv:
        sock = d.get('sockets', [])
        a = group('Advanced', [
            row('Pull policy', pop(d.get('pull', 'Missing')) if edit else fixed(d.get('pull', 'Missing')), g('pull')),
            block('<div class="help">Socket bindings: host socket exposed inside the guest</div>' +
                  (table(['Host Socket','Guest Path'], [[x, mono(y)] for x, y in sock], bar_=edit) if sock else
                   table(['Host Socket','Guest Path'], [], bar_=edit, empty='<span>None</span>').replace('class="NSTableView-empty"', 'class="NSTableView-empty short"')), g('sockets')),
            row('Entrypoint', fixed('Image default')), row('Stop signal', fixed('SIGTERM (image default)')),
            row('TTY', fixed('Off')), row('Keep stdin open', fixed('Off'))])
    ident = group('', [row('ID', mono(d['id'])), row('Created', fixed('20 Dec 2026 at 14:02'))])
    return form(head, group('', st + [image]) , res, sto, net, gen, advanced(adv, g('adv')), a, ident, extra)

def apply_footer(dirty, n=None, note=''):
    off = '' if dirty else 'is-disabled'
    return f'<span class="help">{note}</span>{SPACER}' + m(n, f'<span class="row">{btn("Revert", off)}{btn("Apply", "default" if dirty else "is-disabled")}</span>')

def new_footer(start=True, label='Create', disabled=False, n=None, busy=''):
    return (check('Start after creating', start) + SPACER + busy + btn('Cancel', 'is-disabled' if disabled else '') +
            btn(label, 'is-disabled' if disabled else 'default', n))

def create_form(marks={}, v={}, adv=False):
    """The New Machine form; also the machine-template editor."""
    g = marks.get
    d = dict(tmpl='None', name='<span class="placeholder">machine-⟨8 hex⟩</span>', image='', cmd='', cpus='2', mem='1 GB',
             mounts=[], net='default (shared)', env=[], user='', workdir='', pull='Missing', entry='', sig='Image default (SIGTERM)',
             tty=False, stdin=False, sockets=[], msel=(), nameerr=None, mounterr=None, nameLabel='Name', top=None, mounts_drop=False, vol_hint=True, warn=None)
    d.update(v)
    ph = lambda x, t: field(x, 330) if x else field(t, 330, 'placeholder')
    name = field(d['name'], 330, 'is-error' if d['nameerr'] else '')
    if d['nameerr']:
        name = f'<span class="col" style="gap:2px">{name}{err(d["nameerr"])}</span>'
    top = d['top'] if d['top'] is not None else row('Template', pop(d['tmpl']), g('tmpl'))
    general = group('', ([top] if top else []) + [
        row(d['nameLabel'], name, g('name')),
        row('OCI image', combo(d['image'] or '<span class="tertiary">e.g. debian:trixie</span>', 330), g('image')),
        row('Command', ph(d['cmd'], 'Image default (CMD)'), g('cmd'))])
    res = group('Resources', [row('CPUs', stepper(d['cpus']), g('cpus')), row('Memory', stepper(d['mem'], 80), g('mem'))],
                'Memory accepts 512M, 8G, … (1024-based, whole numbers). Below 128 MiB is raised to 128 MiB; CPUs above 255 are capped.')
    if d['mounts']:
        mt = mounts(d['mounts'], sel=d['msel'], complete=adv, n=g('mounts'))
    else:
        mt = table(['Type','Source','Guest Path','Access'], [], n=g('mounts'), empty='<span>Drag folders from Finder here, or click +</span>')
    if d['mounts_drop']:
        mt = mt.replace('class="NSScrollView"', 'class="NSScrollView is-drop-target"')
    extra = d['mounterr'] and err(d['mounterr']) or ''
    hint = ('A volume name that does not exist is created on first use (16 GiB, sparse). Folders must already exist; no single files.')
    sto = group('Storage', [block(mt + extra)] , hint if d['vol_hint'] else None)
    env = group('Environment', [
        row('Variables', tokens(d['env']) if d['env'] else field('KEY=value', 330, 'placeholder'), g('env')),
        row('User', ph(d['user'], 'Image default'), g('user')),
        row('Working directory', ph(d['workdir'], 'Image default, else /'), g('workdir'))])
    net = group('Network', [row('Virtual network', pop(d['net']), g('net'))], 'At most one network. Ports cannot be published; reach the guest by its address.')
    a = ''
    if adv:
        sk = table(['Host Socket','Guest Path'], [[x, mono(y)] for x, y in d['sockets']], bar_=True, n=g('sockets')) if d['sockets'] else \
             table(['Host Socket','Guest Path'], [], n=g('sockets'), empty='<span>None</span>').replace('class="NSTableView-empty"', 'class="NSTableView-empty short"')
        a = group('Advanced — fixed at creation unless noted', [
            row('Entrypoint', ph(d['entry'], 'Image default'), g('entry')),
            row('Stop signal', pop(d['sig']), g('sig')),
            row('Allocate a TTY', check('', d['tty']), g('tty')),
            row('Keep stdin open', check('', d['stdin']), g('stdin')),
            row('Pull policy (editable later)', pop(d['pull']), g('pull')),
            block('<div class="help">Socket bindings (editable later)</div>' + sk)],
            'Semantics (Simplified or Complete) is chosen per folder in the Storage table while Advanced is shown.')
    warn = f'<div class="group banner"><div class="row mk"><span>{d["warn"]}</span>{mark(g("warn"))}</div></div>' if d['warn'] else ''
    return form(warn, general, res, sto, env, net, advanced(adv, g('adv')), a)
