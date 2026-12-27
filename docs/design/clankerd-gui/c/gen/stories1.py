from ui import *
from screens import *

def S(title, frame, *notes):
    return (title, frame, list(notes))
def N(text, *ops):
    return (text, list(ops))

NONE = []
STOPPED_ALL = [(n, '', 'Stopped (exited 0)' if n != 'worker' else 'Created') for n in ('clankerd', 'sandbox')]

def plusmenu(sel=None, n=None, sub=None, subn=None):
    items = [('New Machine…', '⌘N'), ('New from Template', '', 'has-submenu'), '-', ('New Volume…', ''), ('New Network…', ''), ('Pull Image…', ''), '-',
             ('New Template', '', 'has-submenu')]
    items = [(i[0], i[1], (i[2] + ' is-selected') if len(i) > 2 and i[0] == sel else ('is-selected' if i[0] == sel else (i[2] if len(i) > 2 else ''))) if i != '-' else i for i in items]
    s = menu(items, n)
    if sub:
        s += menu(sub, subn)
    return s

TEMPLATE_SUB = [('#', 'Machines'), ('Agent sandbox', ''), ('Debian scratch', ''), ('#', 'Networks'), ('Isolated lab', ''), ('#', 'Volumes'), ('Workspace 32 GB', '')]

def withmenu(win, menus, right=16, top=46):
    return f'<div class="stack">{win}<div class="float" style="right:{right}px;top:{top}px">{menus}</div></div>'

def mainw(sel, content, title, subtitle='', status=None, machines=None, templates=None, **kw):
    items = machine_tools(status, kw.pop('tn', None), kw.pop('killn', None)) if status else kw.pop('items', '')
    return window(sidebar(sel, machines, templates, n=kw.pop('sn', None)), content, title, subtitle, items, **kw)

def mset(**states):
    """Sample machines with status overrides: name=(dot,status) or None to drop."""
    out = []
    for name, dot, st in MACHINES:
        if name in states:
            if states[name] is None:
                continue
            dot, st = states[name]
        out.append((name, dot, st))
    return out

RUN = ('running', 'Running'); STOP = ('', 'Stopped (exited 0)')

# ------------------------------------------------------------------ S01
def s01():
    empty_side = dict(machines=[], templates=[])
    empty = lambda extra='': (f'<div class="NSTableView-empty" style="min-height:420px"><span class="NSImageView">vm</span><h3>No Machines</h3>'
        f'<p>A machine is a Linux VM created from an OCI image.</p>{extra}</div>')
    banner = lambda n: f'<div class="Form grouped"><div class="group banner"><div class="row mk"><span><b>Network helper not installed.</b><br><span class="secondary">Machines with a network cannot start without it.</span></span><span class="val">{btn("Set Up…", "default")}</span>{mark(n)}</div></div></div>'
    return ('First launch', 'I just installed the app; is everything ready?', [
      S('Empty library, helper missing', mainw('', banner(1) + empty(m(2, btn('New Machine…'))), 'clankerd', 'No machines', **empty_side, n_plus=3, h=600),
        N('On launch the app lists machines, volumes, networks and images. Nothing exists yet, so the detail area is an empty state instead of a blank form. A persistent in-content banner (not a modal alert) reports the one thing that is missing. How the app detects the helper is its own check (launchctl state); no contract op reports it.', 'machine_ls', 'beyond:helper status'),
        N('The empty state offers the single next action. It is not the default button: the banner’s Set Up… is, until the helper is installed.', 'machine_ls'),
        N('The + pull-down is the same control in every state. No default network is listed yet: network_ls returns an empty list.', 'network_ls')),
      S('Helper explanation and install', mainw('', empty(), 'clankerd', 'No machines', **empty_side, h=600,
            overlay=sheet(alert('Install the network helper?', 'clankerd uses a small system service (io.clankerd.network) that runs as root to create virtual network interfaces. macOS will ask for an administrator password. Machine operations never do.',
              [btn('Use Without Network'), SPACER, btn('Cancel'), btn('Install…', 'default', 1)],
              extra=help_('Or install from the source checkout:') + m(2, textview('cmake --build --preset homebrew \\\n      --target install-network-helper', 44), 'display:block')))),
        N('Install… runs the privileged install and shows the macOS authorization dialog. The contract has no install command (only CMake targets), so this button is a GUI feature the app must implement itself.', 'beyond:helper install'),
        N('Fallback when the app cannot install it (development builds): the documented command, selectable for copying. “Use Without Network” closes the sheet; machines then need Network set to none.', 'beyond:helper instructions')),
      S('macOS authorization, then ready', panel('clankerd wants to make changes', m(1, '<div class="row"><span class="NSImageView app-icon">lock</span><div class="col"><span>Enter an administrator password to install the network helper.</span>' + field('me', 220) + field('••••••••', 220, 'secure') + '</div></div>', 'display:block') + buttons(btn('Cancel'), btn('Install Helper', 'default')), w=520),
        N('System authorization dialog, drawn by macOS. Cancel returns to the banner; nothing else changes. After success the banner disappears and Settings ▸ Network Helper shows Installed (S16).', 'beyond:helper install')),
      S('First networked machine creates the default network', mainw('Networks', table(['Name','Mode','IPv4','IPv6'], [['default','Shared','automatic','automatic']], n=1), 'Networks', '1 network', machines=[('clankerd','','Created')], templates=[], h=420),
        N('After the first machine that uses a network is created (S02), “default” (shared) exists. The app never creates it itself. IPv4 and IPv6 show “automatic” until a subnet is assigned.', 'network_ls', 'machine_create')),
    ])

# ------------------------------------------------------------------ S02
REAL = MACH['clankerd']['mounts']
REALV = dict(name='clankerd', image='ghcr.io/monai/sandbox:full', mem='8 GB', mounts=REAL)
def s02():
    opn = ('<div class="NSSplitView"><div class="sidebar NSSourceList" style="width:170px"><h4>Favorites</h4><div class="item">me</div><div class="item is-selected">projects</div></div><div class="content"><div class="pad">' +
           table(['Name','Kind'], [['clankerd','Folder'],['pi','Folder'],['root','Folder'],['skills','Folder'],['<span class="tertiary">notes.txt</span>','<span class="tertiary">Text</span>']], sel=(0,), bar_=False, n=1) +
           '</div></div></div>')
    openpanel = f'<div class="NSWindow" style="width:640px"><div class="NSTitlebar"><span class="title">Choose a folder to share — ~/projects/agent</span></div>{opn}<div class="pad">{buttons(m(2, check("Read only")), SPACER, btn("New Folder"), btn("Cancel"), btn("Choose", "default", 3))}</div></div>'
    finder = ('<div class="NSWindow panel" style="width:220px;min-height:200px"><div class="NSTitlebar"><span class="traffic-lights"><i></i><i></i><i></i></span><span class="title">root</span></div><div class="content">' +
              m(1, '<div class="col"><span><span class="sym">dir</span> ssh</span><span><span class="sym">dir</span> .config</span></div>') + '</div></div>')
    filled = dict(REALV, msel=(4,))
    win = lambda v, adv=False, marks={}, foot=None, **kw: panel('New Machine', create_form(marks, v, adv), foot if foot is not None else new_footer(False), w=720, **kw)
    return ('Set up my long-lived agent sandbox', 'Create clankerd from ghcr.io/monai/sandbox:full with 8 GB, two volumes and five host folders; save it as a template.', [
      S('New Machine window, defaults', win({}, marks=dict(tmpl=1, name=2, image=3, cmd=4, cpus=5, mem=6, mounts=7, env=8, net=9, adv=10), foot=new_footer(True, 'Create', True, n=11)),
        N('File ▸ New Machine… (⌘N) or + ▸ New Machine… opens a separate window, so the machine list stays usable while filling it in (and during the pull). The grouped form is SwiftUI Form(.grouped) hosted in an NSHostingView; this is the only non-AppKit container, used for this window, the machine detail and resource forms.', 'machine_create'),
        N('Name. Left empty, clankerd generates machine-⟨8 hex⟩. Rule: letters, digits, _ . - ; must start with a letter or digit; unique; fixed at creation.'),
        N('Image: NSComboBox listing local references; any linux/arm64 OCI reference may be typed. Anonymous registries only.', 'image_ls'),
        N('Command replaces the image CMD and keeps ENTRYPOINT. Typed as shell-style words.'),
        N('CPUs: default 2.'), N('Memory: default 1 GB (1 GiB).'),
        N('Storage: one table for bind mounts and volume mounts. Accepts Finder drops.'),
        N('Environment, user, working directory. Overrides image values by key.'),
        N('Network: default, any existing network, or none.'),
        N('Entrypoint, stop signal, TTY, stdin, pull policy and socket bindings are behind Show Advanced.'),
        N('Create stays disabled until OCI image is filled in. Return triggers it.')),
      S('Pick a host folder', openpanel,
        N('+ ▸ Add Folder… under the Storage table opens NSOpenPanel: directories only, so a single file cannot be chosen. + ▸ Add Volume… adds a row instead.', 'machine_create'),
        N('Accessory checkbox sets readonly=true; it can also be changed in the table’s Access column.'),
        N('Choose adds the row with a suggested guest path (/mnt/clankerd) selected for editing. Here it is changed to /workspace.')),
      S('Drag a folder from Finder onto mounts', '<div class="row" style="align-items:flex-start;flex-wrap:nowrap">' + finder + win(dict(REALV, mounts=REAL[:5], mounts_drop=True, msel=()), marks=dict(mounts=2), foot=new_footer(False)) + '</div>',
        N('The user drags ssh from Finder. Only folders are accepted; files get no drop highlight.'),
        N('Drop ring on the table; releasing adds a bind mount and selects its Guest Path cell (/run/sandbox/ssh). Guest paths must be absolute, not /, without . or .., and unique.', 'machine_create')),
      S('All options filled in: the real sandbox', win(filled, marks=dict(mem=1, mounts=2, adv=4), foot=new_footer(False, 'Create', n=3)),
        N('8 GB. Equivalent command: vmctl machine create --memory 8G --name clankerd -v clankerd-home:/home/agent -v clankerd-storage:/storage -v ~/projects/agent/clankerd:/workspace -v ~/projects/agent/pi:/mnt/pi -v ~/projects/agent/root/:/mnt/root -v ~/projects/agent/root/ssh/:/run/sandbox/ssh -v ~/projects/agent/skills:/mnt/skills ghcr.io/monai/sandbox:full', 'machine_create'),
        N('Two volume mounts (created on demand) and five folders, matching that command row for row: all Read &amp; Write. The Access pop-up on a folder row is where read-only is set (S08 does so).', 'machine_create'),
        N('“Start after creating” is off, matching machine create; the machine will be Created.'),
        N('Next: look at what Advanced holds.')),
      S('Advanced disclosed', win(filled, adv=True, marks=dict(entry=1, sig=2, tty=3, stdin=4, pull=5, sockets=6, mounts=7), foot=new_footer(False)),
        N('Entrypoint: one string; setting it drops the image CMD; an explicitly empty value clears it (a “Clear image entrypoint” item is in the field’s context menu).', 'machine_create'),
        N('Stop signal: image StopSignal, else SIGTERM; names HUP INT QUIT KILL USR1 USR2 TERM CONT STOP WINCH ALRM PIPE or a number 1–64.'),
        N('TTY for the main process. CLI-only (machine_create over MCP cannot set it); the GUI links the library, so it offers it. The app cannot attach to the main process afterwards.'),
        N('Keep stdin open (-i). Also CLI-only.'),
        N('Pull policy: Missing (default), Always, Never.'),
        N('Socket bindings: absolute non-root host Unix socket exposed at a guest path.'),
        N('With Advanced shown the mounts table gains Semantics: Simplified (default; files appear owned by the guest user, chown not persisted) or Complete (ownership and mode kept in host xattrs).')),
      S('Creating: the pull blocks', win(filled, foot=new_footer(False, 'Create', True, busy=m(1, f'<span class="row">{bar(130)}<span class="help">Pulling image…</span></span>')), marks={}),
        N('The call is synchronous: indeterminate bar, no percentage, no Cancel, because the contract has no progress or cancel. The window can be left open in the background; closing it does not stop the pull (the close button asks “Creation will continue”). Other creates and image operations wait on the image-cache lock. The machine is not listed until the image is ready. A notification is posted when done.', 'machine_create', 'image_pull')),
      S('Error: name already in use', win(dict(filled, nameerr='A machine named “clankerd” already exists.'), marks=dict(name=1), foot=new_footer(False)),
        N('A conflict comes back as a per-target error. The window keeps every value and puts the message at the field (field-level errors need no alert). Editing the name clears it.', 'machine_create')),
      S('Error: folder missing', panel('New Machine', create_form(dict(mounts=1), dict(filled, msel=(3,))), new_footer(False), w=720, overlay=sheet(alert('Couldn’t create “clankerd”', 'A shared folder is not a directory on this Mac: ~/projects/agent/pi. Choose an existing folder and try again.<br><span class="secondary">invalid_parameter</span>', [btn('OK', 'default', 2)]))),
        N('The offending row is selected behind the alert (presented as a sheet on the New Machine window).', 'machine_create'),
        N('Alert text: plain-language summary plus clankerd’s message and kind. Folder sources are checked at create and again at every start.')),
      S('Created', mainw('clankerd', machine_form('clankerd', 'Created', dict(head=1, mounts=3)), 'clankerd', 'Created', 'Created', mset(clankerd=('', 'Created')), [], footer=apply_footer(False), tn=2),
        N('The window closes and the new machine is selected. Its detail is the same grouped form, now editable in place because it is not running.', 'machine_ls', 'machine_inspect'),
        N('Start is in the toolbar (⌘↩).', 'machine_start'),
        N('Seven mounts, as entered.', 'machine_inspect')),
      S('Choose Save as Template', withmenu(mainw('clankerd', machine_form('clankerd', 'Created'), 'clankerd', 'Created', 'Created', mset(clankerd=('', 'Created')), [], footer=apply_footer(False)), machine_menu(False, 1, 'Save as Template…'), right=140),
        N('Machine ▸ Save as Template…, or the context menu on the sidebar item.', 'beyond:templates')),
      S('Name the template', mainw('clankerd', machine_form('clankerd', 'Created'), 'clankerd', 'Created', 'Created', mset(clankerd=('', 'Created')), [], footer=apply_footer(False), h=560,
            overlay=sheet(alert('Save “clankerd” as a template', 'Stores the machine’s create settings in the app. Data in volumes is not copied.', [btn('Cancel'), btn('Save', 'default', 2)], extra='<div class="col">' + m(1, '<span class="row"><span>Name:</span>' + field('Agent sandbox', 220, 'is-focused') + '</span>') + '<span class="row"><span>Name pattern:</span>' + field('sandbox-{n}', 180) + '</span></div>'))),
        N('Values come from inspect. The fixed name is replaced by a pattern.', 'machine_inspect'),
        N('The template appears under Templates in the sidebar (S13).', 'beyond:templates')),
    ])

# ------------------------------------------------------------------ S03
def s03():
    base = dict(tmpl='Agent sandbox', name='sandbox-1', image='ghcr.io/monai/sandbox:full', mem='8 GB', mounts=REAL)
    vt = [('Volume', 'workspace-1 <span class="badge-new">new · 32 GB</span>', '/home/agent', ''), ('Volume', 'workspace-2 <span class="badge-new">new · 32 GB</span>', '/storage', ''),
          ('Folder', '~/projects/other', '/workspace', 'Read &amp; Write')] + REAL[3:]
    done = dict(base, name='sandbox-2', mounts=vt, msel=(2,))
    win = lambda v, marks, foot: panel('New Machine', create_form(marks, v), foot, w=720)
    return ('Spin up another one from a template', 'Give me a fresh sandbox like the last one, called sandbox-2 and with a different workspace folder.', [
      S('Template picker', withmenu(mainw('clankerd', machine_form('clankerd', 'Running'), 'clankerd', 'Running', 'Running', plus_open=True, h=600), plusmenu('New from Template', 2, TEMPLATE_SUB, 1)),
        N('+ pull-down (or File ▸ New from Template ▸) lists templates by kind. Choosing a machine template opens New Machine prefilled.', 'beyond:templates'),
        N('The same pull-down creates volumes, networks and images, and new templates.')),
      S('Prefilled, with a warning about shared volumes', win(dict(base, warn='clankerd-home and clankerd-storage are used by “clankerd”, which is running. Two machines can share a volume but only one can run with it.'), dict(tmpl=1, name=2, warn=3, mounts=4), new_footer(True)),
        N('Every field stays editable; the Template pop-up can be switched back to None.', 'beyond:templates'),
        N('Name is the pattern expanded to the first unused number.'),
        N('Derived by the app from all machines’ mounts, because clankerd only reports this at start (volume "clankerd-home" is in use). It warns and does not block Create.', 'machine_inspect'),
        N('The two volume rows are the ones to change.')),
      S('Override: new workspace folder, volumes from a volume template', win(done, dict(name=1, mounts=2), new_footer(True, n=3)),
        N('Name changed to sandbox-2.'),
        N('Each volume row’s Source pop-up offers existing volumes and “New from template ▸ Workspace 32 GB” (pattern workspace-{n}). The new badge marks volumes that do not exist and will be created first. /workspace now points at ~/projects/other.', 'beyond:templates'),
        N('Start after creating is on, from the template.')),
      S('Creates volumes, then the machine, then starts', win(done, {}, new_footer(True, 'Create', True, busy=m(1, f'<span class="row">{spin()}<span class="help">Starting sandbox-2… (step 4 of 4, up to 30 s)</span></span>'))),
        N('The app runs the calls in order: volume_create workspace-1, volume_create workspace-2, machine_create, machine_start. There is no rollback: if a later call fails, what was already created is kept and the alert lists it.', 'volume_create', 'machine_create', 'machine_start')),
      S('Error: the start fails after a successful create', mainw('sandbox-2', machine_form('sandbox', 'Created', v=dict(mounts=vt, mem='8 GB', image='ghcr.io/monai/sandbox:full', id='77aa01fe93c4'), err_='machine did not become ready within 30 s').replace('<h2>sandbox</h2>', '<h2>sandbox-2</h2>'), 'sandbox-2', 'Created', 'Created', MACHINES + [('sandbox-2', '', 'Created')], tn=1, footer=apply_footer(False),
            overlay=sheet(alert('“sandbox-2” was created but didn’t start', 'The guest was not ready within 30 seconds. Volumes workspace-1 and workspace-2 and the machine were kept.<br><span class="secondary">unavailable</span>', [btn('Show Logs', '', 2), btn('OK', 'default')]))),
        N('The partial result is stated, so nothing is created twice by retrying: the next action is Start (▶ in the toolbar), not Create. (Error wording is illustrative.)', 'machine_start'),
        N('Logs help diagnose (S07).', 'machine_logs')),
      S('Variant: the template names a network template', win(dict(done, net='New from template ▸ Isolated lab (lab-1)', warn='“lab-1” will be created: host-only, 192.168.121.0/24. A host-only network has no internet access.'), dict(net=1), new_footer(True, n=2)),
        N('The Network pop-up also offers network templates. A network is created only if no resource has the expanded name.', 'beyond:templates'),
        N('Order: network_create, volume_create, machine_create, machine_start.', 'network_create', 'volume_create', 'machine_create', 'machine_start')),
      S('Result: running', mainw('sandbox-2', machine_form('clankerd', 'Running', v=dict(mounts=vt, id='77aa01fe93c4', ip='192.168.64.8')).replace('<h2>clankerd</h2>', '<h2>sandbox-2</h2>'), 'sandbox-2', 'Running', 'Running', MACHINES + [('sandbox-2', 'running', 'Running')], tn=1, footer='<span class="help">Settings can be edited when the machine is stopped.</span>'),
        N('sandbox-2 is selected and running next to clankerd. The form is read-only while running.', 'machine_inspect')),
    ])
