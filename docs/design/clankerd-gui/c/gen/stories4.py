from stories3 import *

# ------------------------------------------------------------------ S13
def teditor(kind, name, body, dirty=False, marks={}, templates=None, sel=None, h=620, overlay=''):
    foot = f'<span class="help">{marks.get("note","")}</span>{SPACER}' + btn('Duplicate', '', marks.get('dup')) + btn('Create from Template…', '', marks.get('use')) + m(marks.get('apply'), f'<span class="row">{btn("Revert", "" if dirty else "is-disabled")}{btn("Apply", "default" if dirty else "is-disabled")}</span>')
    return window(sidebar(sel or name, templates=templates), body, name, f'{kind} template', '', overlay, h=h, footer=foot)

def mtemplate(marks={}, v={}):
    g = marks.get
    d = dict(name='sandbox-{n}', image='ghcr.io/monai/sandbox:full', mem='8 GB', mounts=REAL, nameLabel='Name pattern', vol_hint=True,
             top=row('Template name', field('Agent sandbox', 330), g('tname')))
    d.update(v)
    body = create_form(marks, d)
    return body[:-6] + group('', [row('Start after creating', check('', True), g('start'))]) + '</div>'

def s13():
    few = [('Agent sandbox','vm'), ('Debian scratch','vm')]
    vform = lambda marks={}, size='32 GB': form(group('', [row('Template name', field('Workspace 32 GB', 260), marks.get('t')), row('Name pattern', field('workspace-{n}', 260), marks.get('p')), row('Size', stepper(size, 100), marks.get('s'))], '{n} is the only variable: the first unused number.'))
    nform = lambda marks={}: form(group('', [row('Template name', field('Isolated lab', 260), marks.get('t')), row('Name pattern', field('lab-{n}', 260), marks.get('p')), row('Mode', pop('Host-only'), marks.get('m')), row('IPv4 subnet', field('192.168.121.0/24', 260), marks.get('v4')), row('IPv6 subnet', field('Automatic', 260, 'placeholder'))], 'Same fields and rules as New Network.'))
    refs = [('Volume', 'New from template ▸ Workspace 32 GB', '/home/agent', ''), ('Volume', 'clankerd-storage', '/storage', '')] + REAL[2:]
    return ('Manage templates', 'Create volume, network and machine templates; edit, duplicate, delete; save a network as a template.', [
      S('New Template menu', withmenu(mainw('clankerd', machine_form('clankerd', 'Running'), 'clankerd', 'Running', 'Running', templates=few, plus_open=True, h=600), plusmenu('New Template', 1, [('Machine Template', ''), ('Network Template', ''), ('Volume Template', '')], 2)),
        N('Templates are app data, not clankerd resources. Each appears in the sidebar; selecting one shows its form.', 'beyond:templates'),
        N('New Template ▸ kind adds “Untitled” to the sidebar and shows its empty form.', 'beyond:templates')),
      S('Volume template', teditor('Volume', 'Workspace 32 GB', vform(dict(t=1, p=2, s=3)), True, dict(apply=4), templates=few + [('Workspace 32 GB','vol')], h=420),
        N('Renaming is editing this field (or Rename in the sidebar item’s context menu).', 'beyond:templates'), N('Name pattern.'), N('Size.'), N('Apply saves. Nothing is sent to clankerd.', 'beyond:templates')),
      S('Network template', teditor('Network', 'Isolated lab', nform(dict(t=1, m=2, v4=3)), False, dict(apply=4), h=460),
        N('Template name.', 'beyond:templates'), N('Mode; Bridged would swap subnets for the interface.'), N('A subnet of its own: reusing lab’s 192.168.120.0/24 would fail at start.'), N('Apply is enabled only when changed.')),
      S('Machine template referencing both', teditor('Machine', 'Agent sandbox', mtemplate(dict(tname=1, name=2, mounts=3, net=4, start=5), dict(mounts=refs, net='New from template ▸ Isolated lab')), True, dict(apply=6), h=900),
        N('The editor is the New Machine form (same code), plus Template name.', 'beyond:templates'),
        N('Name becomes Name pattern.'),
        N('A volume row can point at an existing volume or a volume template.'),
        N('The network likewise. At use time the app creates whatever does not exist (S03).', 'beyond:templates'),
        N('Template-only option.'),
        N('Apply.', 'beyond:templates')),
      S('Duplicate', withmenu(teditor('Machine', 'Debian scratch', mtemplate({}, dict(name='scratch-{n}', image='debian:trixie', mem='1 GB', mounts=[], top=row('Template name', field('Debian scratch', 330)))), False, {}), menu([('New Machine from Template…', ''), '-', ('Rename', ''), ('Duplicate', '', 'is-selected'), ('Delete…', '')], 1), right=520, top=250),
        N('Context menu on a template item: Create, Rename, Duplicate, Delete. Duplicate adds “Debian scratch copy” and selects it. Delete also works through Edit ▸ Delete.', 'beyond:templates')),
      S('Delete', teditor('Machine', 'Debian scratch copy', mtemplate({}, dict(name='scratch-{n}', image='debian:trixie', mem='1 GB', mounts=[], top=row('Template name', field('Debian scratch copy', 330)))), templates=TEMPLATES[:2] + [('Debian scratch copy','vm')] + TEMPLATES[2:],
            overlay=sheet(alert('Delete template “Debian scratch copy”?', 'Machines, volumes and networks already created from it are not affected.', [btn('Cancel', 'default'), btn('Delete', 'destructive', 1)]))),
        N('Destructive but not default. Deleting a volume or network template that a machine template references is refused with the referencing names.', 'beyond:templates')),
      S('Save as Template from a network', res('Networks', netdetail('lab', 'Host-only', '192.168.120.0/24', 'fd42:1::/64', [], dict(tmpl=1)), 'lab', 'Virtual network', back=True, h=520,
              overlay=sheet(alert('Save “lab” as a template', 'Stores mode, subnets and a name pattern.', [btn('Cancel'), btn('Save', 'default', 2)], extra='<div class="col"><span class="row"><span>Name:</span>' + field('Isolated lab', 200) + '</span><span class="row"><span>Name pattern:</span>' + field('lab-{n}', 160) + '</span></div>'))),
        N('Volumes and machines offer the same action on their forms and context menus.', 'network_inspect', 'beyond:templates'),
        N('A saved subnet would collide with lab, so the template editor is where it gets changed.', 'beyond:templates')),
      S('Create from a volume template', panel('New Volume', form(group('', [row('Template', pop('Workspace 32 GB'), 1), row('Name', field('workspace-1', 220)), row('Size', stepper('32 GB', 100))])), SPACER + btn('Cancel') + btn('Create', 'default', 2), w=480),
        N('File ▸ New from Template ▸ Workspace 32 GB opens the normal New Volume window prefilled; every field can be overridden. Network templates open New Network the same way.', 'beyond:templates'),
        N('Create.', 'volume_create')),
    ])

# ------------------------------------------------------------------ S14
def multiform(names, marks={}):
    g = marks.get
    rows = [row(f'<span class="dot {"running" if s.startswith("Running") else ""}"></span>{n}', sec(s)) for n, s in names]
    return form(f'<h2 class="mk" style="padding:0 10px">{len(names)} machines selected{mark(g("head"))}</h2>', group('', rows),
                buttons(SPACER, btn('Start', 'is-disabled' if all(s.startswith('Running') for _, s in names) else ''), btn('Stop', '', g('stop')), btn('Kill…'), btn('Remove…', 'destructive', g('rm'))))

def results(title, rows, n=None):
    return sheet(f'<h3>{title}</h3>' + table(['Machine','Result'], rows, bar_=False, n=n) + buttons(btn('Copy'), btn('Done', 'default')), w=520)

def s14():
    sel = ['clankerd','dind','sandbox']
    st = mset(sandbox=RUN)
    names = [('clankerd','Running'), ('dind','Running — workload exited'), ('sandbox','Running')]
    w = lambda content, overlay='', machines=st, selected=sel, sub='3 selected', h=480: window(sidebar(selected, machines), content, 'Machines', sub, tool('■ Stop') + tool('▶ Start', False), overlay, h=h)
    ok = '✓ Stopped'
    return ('Act on many at once', 'Select three machines and stop them; one fails. Remove several.', [
      S('Multi-selection', w(multiform(names, dict(head=1, stop=2))),
        N('⌘-click or ⇧-click in the sidebar (NSOutlineView multiple selection). The detail shows a summary instead of a form: no multi-editing.', 'machine_ls'),
        N('Stop, or ⌘. from the Machine menu; acts on every selected target.', 'machine_stop')),
      S('Stopping', w(multiform([(n, 'Stopping…') for n, _ in names]).replace('<span class="dot "></span>', spin()).replace('<span class="NSButton ">', '<span class="NSButton is-disabled">').replace('NSButton destructive', 'NSButton destructive is-disabled'), machines=mset(sandbox=('running','Stopping…'), clankerd=('running','Stopping…'), dind=('running','Stopping…'))),
        N('One batch call; targets are processed in order, with no rollback.', 'machine_stop')),
      S('Per-target results, one failure', w(multiform([('clankerd','Stopped (exited 0)'), ('dind','Stopped (exited 0)')]), results('Stopped 2 of 3 machines', [['clankerd', ok], ['dind', ok], ['sandbox', '<span class="error-message">Not found: it was removed outside the app (not_found)</span>']], 1), machines=mset(clankerd=STOP, dind=STOP, sandbox=None), selected=['clankerd','dind'], sub='2 selected'),
        N('Same result sheet in all versions: each target’s success or error from the Ops array. Stopping a machine that is not running counts as success, so a failure needs a cause such as a concurrent removal.', 'machine_stop')),
      S('Remove several', w(multiform([('clankerd','Running'), ('worker','Created'), ('builder','Dead')], dict(rm=1)), machines=MACHINES, selected=['clankerd','worker','builder']),
        N('Remove (⌘⌫).', 'machine_rm')),
      S('Confirm', w(multiform([('clankerd','Running'), ('worker','Created'), ('builder','Dead')]), sheet(alert('Remove 3 machines?', 'Their root disks are deleted. Named volumes are kept.', [btn('Cancel', 'default'), btn('Remove', 'destructive', 2)], extra=m(1, check('Force: also remove running machines (1)', False)), critical=True)), machines=MACHINES, selected=['clankerd','worker','builder']),
        N('Force is off by default.'), N('Sends one call for all three.', 'machine_rm')),
      S('Partial result', w(multiform([('clankerd','Running')]), results('Removed 2 of 3 machines', [['clankerd', '<span class="error-message">It is running; stop it or use Force (conflict)</span>'], ['worker','✓ Removed'], ['builder','✓ Removed']], 1), machines=mset(worker=None, builder=None), selected=['clankerd'], sub='1 selected'),
        N('Removed machines leave the sidebar; the failed one stays selected for a retry.', 'machine_rm')),
    ])

# ------------------------------------------------------------------ S15
def s15():
    wm = mset(worker=RUN); gone = mset(worker=None)
    nopath = [('Volume','data','/data','')]
    return ('Clean up', 'Force-remove a running machine, then its volume, network and image.', [
      S('Remove a running machine', mainw('worker', machine_form('worker', 'Running', dict(head=1), v=dict(mounts=nopath)), 'worker', 'Running', 'Running', wm,
              overlay=sheet(alert('Remove “worker”?', 'It is running. Its root disk is deleted. Named volumes (data) are kept.', [btn('Cancel', 'default'), btn('Remove', 'destructive is-disabled', 3)], extra=m(2, check('Force: kill and remove', False)), critical=True))),
        N('Here worker was started earlier and mounts data. Machine ▸ Remove (⌘⌫).', 'machine_rm'),
        N('For a running machine, Remove stays disabled until Force is checked.', 'machine_rm'),
        N('Disabled until then.')),
      S('Forced', mainw('clankerd', machine_form('clankerd', 'Running'), 'clankerd', 'Running', 'Running', gone, h=520,
              overlay='<div class="toast">' + m(1, '<div class="UNNotification"><span class="NSImageView app-icon"></span><div><b>Removed “worker”</b><div>Volume “data” was kept.</div></div><span class="time">now</span></div>') + '</div>'),
        N('force=true. The reminder names the volumes left behind.', 'machine_rm')),
      S('Delete its volume', res('Volumes', vols(sel=(2,)), 'Volumes', '4 volumes', machines=gone, overlay=sheet(alert('Delete volume “data”?', 'All data in this volume is permanently deleted. You can’t undo this.', [btn('Cancel', 'default'), btn('Delete', 'destructive', 1)], critical=True))),
        N('Possible now that no machine mounts it (sandbox’s mount was removed first).', 'volume_rm')),
      S('Delete its network', res('Networks', nets([NETS[0], ['team','Shared','192.168.65.0/24','fd9b:5a0e::/64','—'], NETS[2], NETS[3]], (1,)), 'Networks', '4 networks', machines=gone, overlay=sheet(alert('Delete network “team”?', 'No machine uses it.', [btn('Cancel', 'default'), btn('Delete', 'destructive', 1)]))),
        N('default can be deleted too when unused; it is recreated on demand.', 'network_rm')),
      S('Remove its image', res('Images', imgs(sel=(1,)), 'Images', '4 images', machines=gone, overlay=sheet(alert('Remove “debian:trixie”?', 'Machines already created from it (sandbox) keep working.', [btn('Cancel', 'default'), btn('Remove', 'destructive', 1)]))),
        N('worker’s image. There is no in-use check for images: existing machines have their own root disk and are unaffected.', 'image_rm')),
    ])

# ------------------------------------------------------------------ S16
PANES = [('General','gen'), ('Directories','dir'), ('Registries','reg'), ('Advanced','adv'), ('Network Helper','net')]
def settings(pane, body, n=None, w=600):
    tabs = ''.join(f'<span class="NSToolbarItem tab {"is-selected" if p == pane else ""}"><span class="sym">{i}</span>{p}</span>' for p, i in PANES)
    return (f'<div class="NSWindow" style="width:{w}px"><div class="NSToolbar prefs"><span class="traffic-lights"><i></i><i></i><i></i></span><span class="mk tabs">{tabs}{mark(n)}</span></div><div class="pad">{body}</div></div>')

def grid(*cells):
    return '<div class="NSGridView" style="grid-template-columns:170px 1fr">' + ''.join(cells) + '</div>'
def gr(label, ctl, n=None, help_text=None):
    h = f'<div class="help">{help_text}</div>' if help_text else ''
    return f'<span class="label">{label}</span><span class="mk">{ctl}{mark(n)}</span>{h}'

def s16():
    base = '~/Library/Application Support/clankerd'
    helper = lambda state, btns, n: settings('Network Helper', grid(gr('Status:', state, n.get('st')), gr('Service:', mono('io.clankerd.network')), gr('Log:', mono('/var/log/clankerd-network.log') + ' ' + btn('Reveal'))) + f'<div class="buttons">{btns}</div>' + help_('Restarting or replacing the helper cuts networking for running machines until they are stopped and started.'), n.get('tab'))
    return ('Settings', 'State, cache and runtime directories, insecure registries, tool paths, the network helper and refresh.', [
      S('General', settings('General', grid(gr('Refresh every:', pop('2 seconds'), 2, 'Also refreshes when the app becomes active. View ▸ Reload (⌘R) at any time.'), gr('Menu bar:', check('Show clankerd in the menu bar', True), 3), gr('Shell to open:', field('/bin/bash', 200), 4, 'Passed to vmctl machine exec -it. Use /bin/sh for images without bash.')), 1),
        N('clankerd ▸ Settings… (⌘,). Standard toolbar-pane Settings window; changes apply at once.'),
        N('How often the app lists and inspects.', 'machine_ls', 'beyond:refresh interval'),
        N('NSStatusItem (version C).', 'beyond:menu bar extra'),
        N('App preference.', 'machine_exec', 'beyond:shell preference')),
      S('Directories', settings('Directories', grid(gr('State directory:', field(base, 300, 'placeholder') + ' ' + btn('Choose…'), 1, '--state-dir. When set, runtime and cache default to runtime/ and cache/ inside it.'), gr('Cache directory:', field('~/Library/Caches/clankerd', 300, 'placeholder') + ' ' + btn('Choose…'), 2, '--cache-dir'), gr('Runtime directory:', field('$TMPDIR/clankerd-501', 300, 'placeholder') + ' ' + btn('Choose…'), 3, '--runtime-dir. Keep it short: Unix socket paths are length-limited.')), w=720),
        N('Placeholders are the defaults. Changing it reopens the engine and shows that directory’s machines; running machines in the old one keep running. The app does not inherit CLANKERD_* variables from a shell.', 'beyond:settings UI'),
        N('Cache of images and base disks.'),
        N('Unset default: $XDG_RUNTIME_DIR/clankerd, else $TMPDIR/clankerd-UID.')),
      S('Registries', settings('Registries', help_('Insecure registries (plain HTTP)') + table(['Host:Port'], [['localhost:5001']], sel=(0,), n=1)),
        N('--insecure-registry, one row each. Needed for localhost:5001/clankerd-dind.', 'image_pull')),
      S('Advanced', settings('Advanced', grid(gr('vmspawn path:', field('Bundled: …/clankerd.app/Contents/MacOS/clankerd-vmspawn', 340, 'placeholder'), 1, '--vmspawn. Needs the hypervisor entitlement.'), gr('Guest management environment:', field('Bundled with the app', 340, 'placeholder'), 2, '--guest-management-environment-source')) + help_('The --dev-guestd test backend is Linux-only and has no setting.'), w=720),
        N('Override only for development builds.'),
        N('Directory with the guest management environment.'),),
      S('Network helper: installed', helper('<span class="dot running"></span>Installed and loaded', btn('Uninstall…', 'destructive') + SPACER + btn('Reinstall / Update…') + btn('Restart…', '', 3), dict(st=2, tab=1)),
        N('This pane has no counterpart in CLI or MCP.', 'beyond:helper management'),
        N('As reported by launchd. No version or health query exists, so no version is shown.', 'beyond:helper status'),
        N('Each button asks for an administrator password.', 'beyond:helper restart')),
      S('Restart warning', helper('<span class="dot running"></span>Installed and loaded', '', {}).replace('<div class="buttons"></div>', '')[:-6] + sheet(alert('Restart the network helper?', '1 running machine (clankerd) loses its network until you stop and start it.', [btn('Cancel', 'default'), btn('Restart', 'destructive', 1)])) + '</div>',
        N('Lists affected running machines. Uninstall uses the same pattern.', 'beyond:helper restart')),
      S('Not installed', helper('<span class="dot"></span>Not installed', SPACER + btn('Install…', 'default', 1), {}),
        N('Same flow as first launch (S01). Without it, only machines with network none start.', 'beyond:helper install')),
    ])

# ------------------------------------------------------------------ S17
def s17():
    return ('Stay in sync', 'A machine started or killed from the CLI or by an agent over MCP changes state; the app shows it.', [
      S('Before', mainw('sandbox', machine_form('sandbox', 'Stopped (exited 0)', dict(head=1), v=dict(mem='4 GB')), 'sandbox', 'Stopped (exited 0)', 'Stopped', footer=apply_footer(True, 2, '1 change'), h=520),
        N('The user is editing sandbox.', 'machine_ls'),
        N('Unapplied memory change.')),
      S('An agent starts it elsewhere', terminal('ssh mac-host — clankerd-mcp', m(1, 'tools/call machine_start {"machines":["sandbox"]}') + '\n<span class="dim">{"result":[{"target":"sandbox","success":true}]}</span>'),
        N('Outside the app. Machines outlive the process that started them.', 'machine_start')),
      S('Picked up on refresh', mainw('sandbox', machine_form('sandbox', 'Running', dict(banner=1, head=2), v=dict(mem='4 GB'), lock=True, banner=('Started outside the app. Your unsaved change (Memory 4 GB) is kept and can be applied after stopping.', btn('Discard'))), 'sandbox', 'Running', 'Running', mset(sandbox=RUN), footer=apply_footer(False, 3), h=520),
        N('The form locks instead of silently dropping edits.', 'machine_inspect'),
        N('Status and sidebar group update within the refresh interval. The CLI and MCP publish no events across processes, so the app polls; each refresh must reread live state (reopen the engine or check liveness), or an exit recorded by no one would still read as running.', 'machine_ls'),
        N('Apply would fail with conflict, so it is disabled.', 'machine_update')),
      S('Killed from the CLI; View ▸ Reload', withmenu(mainw('sandbox', machine_form('sandbox', 'Stopped (exited 137)', v=dict(mem='4 GB')), 'sandbox', 'Stopped (exited 137)', 'Stopped', mset(sandbox=('', 'Stopped (exited 137)')), footer=apply_footer(True, None, '1 change'), h=520),
              menu([('Show Sidebar','⌃⌘S'), ('Show Inspector','⌥⌘I','is-disabled'), ('Reload','⌘R','is-selected'), '-', ('Show All Machines','','is-checked'), ('Running Only','')], 1), right=250, top=4),
        N('⌘R refreshes at once. vmctl machine kill recorded exit 137; the form unlocks and the pending change can be applied.', 'machine_ls', 'machine_kill')),
      S('Removed elsewhere', mainw('', '<div class="NSTableView-empty" style="min-height:400px"><h3>“sandbox” was removed</h3><p>It no longer exists. Your unsaved change was discarded.</p>' + btn('OK', '', 1) + '</div>', 'Machines', '4 machines', machines=mset(sandbox=None), h=520),
        N('A vanished selection is stated, not silently replaced by another machine.', 'machine_ls')),
    ])

ALL = [s01, s02, s03, s04, s05, s06, s07, s08, s09, s10, s11, s12, s13, s14, s15, s16, s17]
