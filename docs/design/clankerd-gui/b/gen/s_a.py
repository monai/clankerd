"""Stories S01-S05."""
from lib import *
from menus import menu, menubar, FILE, TEMPLATES

# ---------------- common pieces ----------------
AGENT = '~/projects/agent/'
REAL_CMD = """vmctl machine create \\
  --memory 8G \\
  --name clankerd \\
  -v clankerd-home:/home/agent \\
  -v clankerd-storage:/storage \\
  -v ~/projects/agent/clankerd:/workspace \\
  -v ~/projects/agent/pi:/mnt/pi \\
  -v ~/projects/agent/root/:/mnt/root \\
  -v ~/projects/agent/root/ssh/:/run/sandbox/ssh \\
  -v ~/projects/agent/skills:/mnt/skills \\
  ghcr.io/monai/sandbox:full"""

VOLS = [('Volume', 'clankerd-home', '/home/agent'), ('Volume', 'clankerd-storage', '/storage')]
BINDS = [('Folder', AGENT + 'clankerd', '/workspace'), ('Folder', AGENT + 'pi', '/mnt/pi'), ('Folder', AGENT + 'root/', '/mnt/root'),
         ('Folder', AGENT + 'root/ssh/', '/run/sandbox/ssh'), ('Folder', AGENT + 'skills', '/mnt/skills')]

def mounts(rows, sel=(), advanced=False, cls='', notes=None, ro=()):
    notes = notes or {}
    head = ['Type', 'Source (volume name or host folder)', 'Guest path', 'Read-only'] + (['Semantics'] if advanced else [])
    out = []
    for i, (t, s, g) in enumerate(rows):
        r = [pop(t), f'<span class="mono">{s}</span>{notes.get(i, "")}', f'<span class="mono">{g}</span>',
             '<span class="tertiary">—</span>' if t == 'Volume' else check('', i in ro)]
        if advanced:
            r.append('<span class="tertiary">—</span>' if t == 'Volume' else pop('simplified'))
        out.append(r)
    return table(head, out, sel, cls) + plusminus(bool(rows))

NEWVOL = ' <span class="secondary">new, 16 GB</span>'

def basics(name='clankerd', image='ghcr.io/monai/sandbox:full', mem='8', name_cls='', name_err='', after=False, net='default (shared)', marks=('', '', '')):
    return grid([
        ('Name:', tf(name, 260, name_cls) + marks[0] + (err(name_err) if name_err else '')),
        ('Image:', f'<span class="NSComboBox" style="width:320px">{image}</span>{marks[1]}' + helptext('linux/arm64, anonymous pull. Changed later only by Reimage.')),
        ('Memory:', tf(mem, 60) + ' <span class="NSStepper"></span> GB' + marks[2]),
        ('CPUs:', tf('Default (2)', 100, 'placeholder') + ' <span class="NSStepper"></span>'),
        ('Network:', pop(net)),
        ('', check('Start after creating', after)),
    ])

ADV_CLOSED = '<div style="margin-top:12px"><span class="show-advanced"><span class="disclosure"></span>Show Advanced</span> <span class="secondary">command, environment, user, pull policy, sockets…</span></div>'

def advanced():
    return ('<div style="margin-top:12px"><span class="show-advanced"><span class="disclosure open"></span>Hide Advanced</span></div>'
            '<div class="sheet-h">Workload (fixed once the machine exists)</div>'
            + grid([
                ('Command:', tf('From image', 420, 'placeholder') + helptext('Arguments replace the image CMD and keep its ENTRYPOINT.')),
                ('Entrypoint:', pop('From image') + ' ' + tf('From image', 300, 'placeholder') + helptext('From image · Custom (one program; drops image CMD) · None (clears it).')),
                ('Environment:', '<span class="NSTokenField" style="width:420px"><span class="tertiary">KEY=value, overrides image by key</span></span>'),
                ('User:', tf('From image', 200, 'placeholder')),
                ('Working directory:', tf('From image, else /', 300, 'placeholder')),
                ('', check('Keep standard input open (interactive)')),
                ('', check('Allocate a terminal (tty)')),
                ('Stop signal:', pop('From image, else SIGTERM')),
            ])
            + '<div class="sheet-h">Image and sockets</div>'
            + grid([
                ('Pull policy:', pop('Missing (default)') + helptext('Missing · Always · Never. Used at create and reimage. Editable later.')),
                ('Host sockets:', table(['Host socket', 'Guest path'], [['<span class="tertiary">None</span>', '']], cls='') + plusminus(False)
                 + helptext('Exposes a Unix socket on this Mac inside the guest. Absolute paths.')),
                ('Ports:', '<span class="secondary">clankerd has no port publishing. Reach the guest by its IP address.</span>'),
            ]))

def configure(body, title='Configure “Blank” machine', default='Continue', h=None):
    return assistant(2, title, body, default, w=740)

EMPTY_MACHINE = '<div class="NSTableView-empty" style="flex:1"><h3>No Machines</h3><span>Create a Linux machine from an OCI image.</span>' + btn('New Machine…', 'default') + '</div>'

def empty_window(content, overlay='', h=620):
    return window(toolbar('clankerd', 'No machines'), sidebar([]), content, overlay, h)

CL_OVERVIEW = lambda state='Running', ip='192.168.64.5', extra_state=(): overview([
    ('State', [('Status', state)] + list(extra_state) + [('ID', '<span class="mono">3f9a1c2b77e0</span>'), ('Created', 'Today, 09:14')]),
    ('Resources', [('CPUs', 'Default (2)'), ('Memory', '8 GB'), ('Network', 'default (shared)'), ('Pull policy', 'Missing')]),
    ('Network', [('IPv4', f'<span class="mono">{ip}</span> ' + btn('Copy')), ('Gateway', '<span class="mono">192.168.64.1</span>'), ('DNS', '<span class="mono">192.168.64.1</span>')] if ip else [('Addresses', '<span class="secondary">Shown while running</span>')]),
    ('Workload', [('Image', '<span class="mono">ghcr.io/monai/sandbox:full</span>'), ('Command', 'From image'), ('Workload', 'running' if state.startswith('<span class="dot running">') else '<span class="secondary">—</span>')]),
    ('Mounts', [(g, f'<span class="mono">{s}</span>') for _, s, g in VOLS + BINDS]),
])

def dot(cls, text):
    return f'<span class="dot {cls}"></span>{text}'

# ---------------- S01 ----------------
def s01():
    banner = (f'<div class="banner">{M(1)}<div style="flex:1"><b>Network helper is not installed.</b><br><span class="secondary">Machines on a network will fail to start. Machines with network “none” work.</span></div>'
              + btn('Learn More…') + btn('Install…') + M(2) + '</div>')
    steps = []
    steps.append(('First launch', empty_window(f'<div class="body">{banner}</div>' + EMPTY_MACHINE.replace('</h3>', '</h3>' + M(3))), [
        f'The app checks the privileged network helper at launch and states the consequence before anything fails. The contract has no helper query, so the app asks launchd itself. {beyond("helper status")}',
        'Install… is the only path in the app that needs an administrator password. Machine operations never do.',
        f'Empty source list and an empty state with one default action (HIG: tell people how to get started). The app lists machines and networks and finds none. {op("machine_ls", "network_ls")}'], None))
    expl = sheet('<h3>Install the clankerd network helper?</h3><p class="secondary">A small system service (io.clankerd.network) connects machines to shared, host-only and bridged networks. macOS asks for an administrator password. Updating or restarting it later cuts networking for running machines until they are stopped and started.</p>'
                 '<div class="cap" style="margin-top:10px">Or install it from a clankerd source checkout:</div>'
                 f'<div class="NSTextView cmd" style="height:52px">cmake --build --preset homebrew --target install-network-helper</div>'
                 + buttons(btn('?', 'help-button'), SPACER, btn('Copy Command') + M(2), btn('Not Now'), btn('Install…', 'default') + M(1)), 520)
    steps.append(('What the helper is', empty_window(EMPTY_MACHINE, expl), [
        f'Default button leads to the system authorization prompt. In-app install is not in the contract; today only CMake targets install the helper, so the app would have to bundle and register it (SMAppService). {beyond("helper install")}',
        'The terminal command stays available for people who build clankerd themselves.'], None))
    auth = ('<div class="NSSheet-dim"></div><div class="NSSheet" style="width:380px"><div class="NSAlert"><span class="NSImageView">lock</span><div class="body"><h3>clankerd is trying to install a helper tool.</h3><p>Enter an administrator’s name and password to allow this.</p>'
            + grid([('User name:', tf('admin', 180)), ('Password:', tf('••••••', 180, 'secure is-focused'))], 80)
            + buttons(btn('Cancel'), btn('Install Helper', 'default') + M(1)) + '</div></div></div>')
    steps.append(('Administrator authorization', empty_window(EMPTY_MACHINE, auth), [
        f'Drawn by macOS, not by the app. Cancelling returns to the previous sheet and nothing changes. {beyond("helper install")}'], None))
    ready = ('<div class="body"><div class="banner">' + M(1) + '<b>Network helper is running.</b>' + SPACER + btn('Dismiss') + '</div></div>' + EMPTY_MACHINE.replace('</h3>', '</h3>' + M(2)))
    steps.append(('Ready', empty_window(ready), [
        f'Confirmation is inline and dismissible, not an alert. Status is also in Settings ▸ Network Helper (S16). {beyond("helper status")}',
        f'There is no network yet. clankerd creates the shared network “default” by itself with the first networked machine, so the app does not ask the user to make one. {op("network_ls")}'], None))
    nets = window(toolbar('Networks', 'None yet'), sidebar([], ('Networks',)), '<div class="body">' + table(['Name', 'Mode', 'IPv4', 'IPv6'], [], empty='<h3>No Networks</h3>' + M(1) + '<span>“default” (shared) is created automatically with your first networked machine.</span>' + btn('New Network…')) + '</div>')
    steps.append(('Networks before the first machine', nets, [
        f'Selecting Networks shows the same fact where someone would look for it. {op("network_ls")}'], None))
    return ('First launch', '“I just installed the app; is everything ready?”', steps)

# ---------------- S02 ----------------
def s02():
    steps = []
    a1 = assistant(1, 'Choose a starting point', gallery(tile('Blank', 'Any OCI image', True, '+', M(1))) + helptext('Templates you save appear here.'), back=False, w=740)
    steps.append(('New Machine (⌘N)', empty_window(EMPTY_MACHINE, a1), [
        f'⌘N, File ▸ New Machine…, the toolbar + and the empty-state button all open this assistant sheet. On a fresh install there are no templates yet. {beyond("template gallery")}'], None))

    a2 = configure(basics(marks=(M(1), M(2), M(3))) + '<div class="sheet-h">Volumes and folders</div>' + mounts([]) + M(4) + ADV_CLOSED + M(5))
    steps.append(('Configure: the common fields', empty_window('', a2, 700), [
        'Name is prefilled with a generated name (machine-xxxxxxxx) and replaced here. Fixed after creation: clankerd has no rename.',
        'Image accepts any OCI reference; the pop-down lists local images. ' + op('image_ls'),
        'Memory defaults to 1 GB; the stepper field is set to 8. Sizes are integers and binary (8 GB = 8 GiB); values under 128 MB are raised to 128 MB.',
        'One table for both volume and folder mounts, because clankerd treats them as one mount list per machine.',
        'Progressive disclosure: everything rarely used is one click away.'], None))

    panel = sheet('<h3>Choose a folder to mount</h3><div class="row">' + tf('agent', 160) + SPACER + '<span class="NSSearchField">Search</span></div>'
                  + table(['Name', 'Date Modified'], [['clankerd', 'Today'], ['pi', 'Yesterday'], ['root', 'Yesterday'], ['skills', '12 Dec'], ['<span class="tertiary">notes.md</span>', '<span class="tertiary">2 Dec</span>']], (0,))
                  + helptext('Folders only. Everything your account can read in the folder is visible to the machine.') + M(2)
                  + buttons(btn('New Folder'), SPACER, btn('Cancel'), btn('Choose', 'default') + M(1)), 520)
    steps.append(('Pick a host folder', empty_window('', panel, 700), [
        'NSOpenPanel (canChooseDirectories only), opened from + ▸ Folder…. It replaces the assistant sheet visually and returns to it.',
        'Files are greyed: a bind mount source must be an existing directory, at creation and at every start.'], None))

    a4 = configure(basics() + '<div class="sheet-h">Volumes and folders</div>' + mounts([BINDS[0]], cls='is-drop-target') + M(1)
                   + '<div style="margin:6px 0 0 260px"><span class="NSToolTip">folder “skills” from Finder</span>' + M(2) + '</div>' + ADV_CLOSED)
    steps.append(('Drag a folder from Finder', empty_window('', a4, 740), [
        'The table accepts folder drops and shows the standard drop ring.',
        'Each dropped folder adds a row with Guest path preset to /mnt/&lt;folder name&gt; and selected for editing. Dropped files are refused (the drag snaps back).'], None))

    a5 = configure(basics() + '<div class="sheet-h">Volumes and folders</div>' + mounts(VOLS + BINDS, sel=(1,), notes={0: NEWVOL + M(1), 1: NEWVOL}) + M(2)
                   + helptext('Volumes that do not exist are created at 16 GB (sparse). For another size, create the volume first (File ▸ New Volume…). On first start an empty volume is filled with the image’s content at that path.') + M(3) + ADV_CLOSED)
    steps.append(('All seven mounts', empty_window('', a5, 780), [
        'Typing a volume name that does not exist is allowed; the row says what will happen. ' + op('volume_ls'),
        'Two volumes and five folders, exactly the real sandbox. Read-only is a per-folder checkbox. The real command mounts none of them read-only, so all are left off; ticking it on a row appends <span class="mono">:ro</span> in Review. Volumes have no read-only option.',
        'The one-time copy and the fixed 16 GB are contract behaviour that would otherwise surprise.'], None))

    a6 = configure(basics(marks=('', '', '')) + '<div class="sheet-h">Volumes and folders</div>' + mounts(VOLS + BINDS, advanced=True, ro=(6,)) + M(1) + advanced() + M(2))
    steps.append(('Advanced disclosed (every create parameter)', empty_window('', a6, 1330), [
        'Advanced adds the Semantics column: simplified (default; files appear owned by the guest user, chown is not kept) or complete (ownership and mode stored in Mac extended attributes). Shown here with Read-only ticked on /mnt/skills to illustrate the control; it is switched off again for the real machine.',
        'The sheet is drawn unrolled; in the app the form scrolls between a fixed header and fixed buttons. Workload fields are grouped under a header that says they are permanent. '
        + 'Parameters: IMAGE, name, CMD, entrypoint, env, user, workdir, interactive, tty, stop_signal, cpus, memory, pull, network, mount, volume, socket. ' + op('machine_create')], None))

    a7 = configure(basics(name_cls='is-error', name_err='A machine named “clankerd” already exists.', marks=(M(1), '', ''))
                   + '<div class="sheet-h">Volumes and folders</div>' + mounts(VOLS + BINDS, sel=(5,), notes={5: ' <span class="error-message">not a folder</span>' + M(2)})
                   + err('~/projects/agent/root/ssh/ does not exist or is not a folder.') + ADV_CLOSED, default='Continue' )
    a7 = a7.replace('<span class="NSButton default">Continue</span>', '<span class="NSButton is-disabled">Continue</span>' + M(3))
    steps.append(('Validation errors', window(toolbar('clankerd', 'Running', 'Overview', 'running'), sidebar([('clankerd', 'running')], ('clankerd',)), '', a7, 780), [
        'Variant: a machine called clankerd already exists (say an agent created it over MCP). Names are checked live against the list; the server would answer <b>conflict</b>. ' + op('machine_ls'),
        'Folder sources are checked while editing; clankerd would answer <b>invalid_parameter</b>. Picking or dragging avoids this; typed paths and templates can hit it.',
        'Continue stays disabled while a field is invalid. No alert: the error sits next to its field (HIG, validate in place).'], None))

    review = (f'<div class="kv"><span>Machine</span><span>clankerd · ghcr.io/monai/sandbox:full</span><span>Resources</span><span>8 GB, 2 CPUs, network default</span><span>New volumes</span><span>clankerd-home, clankerd-storage (16 GB each)</span><span>Host folders</span><span>5, all writable</span></div>'
              f'<div class="sheet-h">Equivalent command {M(1)}</div><pre class="NSTextView cmd" id="real-cmd" style="height:200px;margin:0">{REAL_CMD}</pre>'
              f'<div style="margin-top:6px">{btn("Copy")}{M(2)}</div>' + helptext('The image is not on this Mac yet. Creating downloads it first; that cannot be cancelled.') + M(3))
    steps.append(('Review', empty_window('', assistant(3, 'Review', review, 'Create', w=740), 660), [
        'The command is the documented real-world one, character for character (with <span class="mono">vmctl</span> on PATH). Teaches the CLI and makes the GUI auditable.',
        'Copy puts it on the pasteboard for scripts or an agent.',
        'Pull is implicit in create, so the warning is here, before the point of no return.'], None))

    prog = sheet(f'<h3>Creating “clankerd”</h3><p class="secondary">Downloading ghcr.io/monai/sandbox:full and building its base disk…</p><div class="NSProgressIndicator indeterminate" style="width:100%"></div>{M(1)}'
                 '<p class="help" style="margin-top:8px">clankerd reports no progress and this cannot be cancelled. Until it finishes, other image operations and machine creation wait.</p>'
                 + buttons(btn('Run in Background') + M(2)), 500)
    steps.append(('Pull in progress', empty_window(EMPTY_MACHINE, prog), [
        'Indeterminate bar, because there is no byte count to show. No Cancel button, because a Cancel that cannot cancel would lie. ' + op('machine_create', 'image_pull'),
        'Closes the sheet and leaves a spinner item in the toolbar until the call returns. The machine does not appear in the sidebar before the image is ready. Errors arrive as an alert: <b>unavailable</b> = “Can’t reach the registry”.'], None))

    ov = f'<div class="body">{CL_OVERVIEW(dot("", "Created"), None)}</div>'
    res = mwin('clankerd', 'created', 'Overview', ov, ms=[('clankerd', 'created')], mark_btn=M(2), marks={'clankerd': M(1)}, h=660)
    steps.append(('Result', res, [
        'The new machine is selected, status Created. ' + op('machine_ls', 'machine_inspect'),
        'Start is the next action; “Start after creating” was off, matching <span class="mono">create</span>. Default CPUs are not stored by clankerd, so Overview says “Default (2)”.'], None))

    save = sheet('<h3>Save “clankerd” as a Template</h3>' + grid([
        ('Template name:', tf('Agent sandbox', 260, 'is-focused') + M(1)),
        ('Name pattern:', tf('sandbox-{n}', 180) + helptext('{n} = first free number.')),
        ('clankerd-home:', pop('Use this volume') + M(2)),
        ('clankerd-storage:', pop('Use this volume')),
        ('', check('Start after creating', True)),
    ], 120) + helptext('Saves image, resources, network, 7 mounts and sockets. Stored by this app; clankerd does not see templates.')
        + buttons(btn('Cancel'), btn('Save', 'default') + M(3)), 480)
    steps.append(('Save as Template', mwin('clankerd', 'created', 'Overview', ov, ms=[('clankerd', 'created')], overlay=save, h=660), [
        'Machine ▸ Save as Template…. The name is the only required input. ' + op('machine_inspect') + ' ' + beyond('templates'),
        'Each volume can stay shared or point at a volume template (“new volume each time”). Sharing is allowed, but only one machine using a volume can run at once.',
        'The template appears under All Templates and in File ▸ New from Template ▸.'], None))
    return ('Set up my long-lived agent sandbox', 'Create clankerd from my sandbox image with 8 GB, two volumes and five host folders, then keep it as a template.', steps)

# ---------------- S03 ----------------
def s03():
    steps = []
    ms = machines()
    over = f'<div class="body">{CL_OVERVIEW(dot("running", "Running"))}</div>'
    base = mwin('clankerd', 'running', 'Overview', over, h=660)
    mb = ('<div>' + menubar('File') + '<div class="row" style="align-items:flex-start;gap:0;padding-left:70px">' + menu(FILE[:1] + [('New from Template', '', 'has-submenu is-selected')] + FILE[2:])
          + menu([('Agent sandbox', '', 'is-selected'), 'Debian scratch']) + M(1) + '</div></div>')
    steps.append(('File ▸ New from Template', f'<div class="NSScreen" style="min-height:260px">{mb}</div>', [
        'Shortest path: the submenu opens the assistant at step 2 with the template applied. ⌘N followed by picking a tile does the same. ' + beyond('templates')], None))
    g = gallery(tile('Blank', 'Any OCI image', False, '+'), tile('Agent sandbox', 'sandbox:full · 8 GB', True, 'tpl', M(1)), tile('Debian scratch', 'debian:trixie', False))
    steps.append(('The gallery route', mwin('clankerd', 'running', 'Overview', over, overlay=assistant(1, 'Choose a starting point', g, back=False, w=740), h=660), [
        'Only machine templates appear here. Double-click or Continue moves on.'], None))
    rows = VOLS + [('Folder', AGENT + 'clankerd-2', '/workspace')] + BINDS[1:]
    inuse = ' <span class="error-message">in use by clankerd</span>'
    body = basics(name='sandbox-2', after=True, marks=(M(1), '', '')) + '<div class="sheet-h">Volumes and folders</div>' + mounts(rows, sel=(2,), notes={0: inuse + M(3), 1: inuse, 2: M(2)}) + \
        f'<div class="banner" style="margin-top:8px">{M(4)}<div style="flex:1">Only one running machine can use a volume. Starting sandbox-2 would fail while clankerd runs.</div>{btn("Use New Volumes")}</div>' + ADV_CLOSED
    steps.append(('Prefilled, with two overrides', mwin('clankerd', 'running', 'Overview', over, overlay=configure(body, 'Configure from “Agent sandbox”'), h=860), [
        'Name pattern gave sandbox-1; the user types sandbox-2. Fields are ordinary and editable; the template itself is not changed.',
        'The workspace folder is re-picked with the row’s folder button (NSOpenPanel).',
        'The app derives volume users from every machine’s mounts and warns before clankerd would. ' + op('machine_ls', 'machine_inspect'),
        'A warning, not an error: creating is legal, only starting conflicts. “Use New Volumes” swaps both to the volume template.'], None))
    rows2 = [('Volume', 'workspace-1', '/home/agent'), ('Volume', 'workspace-2', '/storage')] + rows[2:]
    frm = ' <span class="secondary">new, 32 GB · from “Workspace 32 GB”</span>'
    body = basics(name='sandbox-2', after=True) + '<div class="sheet-h">Volumes and folders</div>' + mounts(rows2, notes={0: frm + M(1), 1: frm}) + helptext('New volumes start empty and receive the image’s content on first start.') + M(2) + ADV_CLOSED
    steps.append(('Volumes from a volume template', mwin('clankerd', 'running', 'Overview', over, overlay=configure(body, 'Configure from “Agent sandbox”'), h=820), [
        'The source pop-up offers existing volumes and volume templates. A template shows the name it will create ({n} = first free number). ' + beyond('volume template'),
        'Honest: this is a fresh home directory, not a copy of clankerd-home. clankerd cannot clone volumes.'], None))
    cmd = """vmctl volume create --size 32G workspace-1
vmctl volume create --size 32G workspace-2
vmctl machine create --memory 8G --name sandbox-2 \\
  -v workspace-1:/home/agent -v workspace-2:/storage \\
  -v ~/projects/agent/clankerd-2:/workspace -v ~/projects/agent/pi:/mnt/pi \\
  -v ~/projects/agent/root/:/mnt/root -v ~/projects/agent/root/ssh/:/run/sandbox/ssh \\
  -v ~/projects/agent/skills:/mnt/skills ghcr.io/monai/sandbox:full
vmctl machine start sandbox-2"""
    body = f'<div class="sheet-h">Equivalent commands {M(1)}</div><div class="NSTextView cmd" style="height:190px">{cmd}</div><div style="margin-top:6px">{btn("Copy")}</div>'
    steps.append(('Review shows every call', mwin('clankerd', 'running', 'Overview', over, overlay=assistant(3, 'Review', body, 'Create', w=740), h=660), [
        'Templates expand into plain clankerd calls, in order. Nothing hidden. ' + op('volume_create', 'machine_create', 'machine_start')], None))
    done = f'<div class="body"><div class="banner">{M(2)}Created volumes workspace-1, workspace-2 and machine sandbox-2; started it.</div>' + overview([
        ('State', [('Status', dot('running', 'Running')), ('ID', '<span class="mono">a41d0c9be213</span>')]),
        ('Network', [('IPv4', '<span class="mono">192.168.64.6</span> ' + btn('Copy'))]),
        ('Mounts', [(g_, f'<span class="mono">{s}</span>') for _, s, g_ in rows2])]) + '</div>'
    steps.append(('Created and started', mwin('sandbox-2', 'running', 'Overview', done, marks={'sandbox-2': M(1)}), [
        'sandbox-2 appears under Running and is selected.',
        'Summary of what was made, since volumes were created on the side.'], None))
    a = alert_sheet('“sandbox-2” was created but didn’t start', 'Another running machine is using volume “clankerd-home”. The machine and its volumes were kept.',
                    [btn('OK'), btn('Edit Mounts…', 'default') + M(1)])
    steps.append(('Edge: created, but start fails', mwin('sandbox-2', 'created', 'Overview', '', overlay=a), [
        'If the user kept the shared volumes: create succeeds and start answers <b>conflict</b> (volume “clankerd-home” is in use). No rollback; the button leads to Settings. ' + op('machine_start')], None))
    cmd2 = """vmctl network create --mode host-only --subnet 192.168.120.0/24 lab-1
vmctl machine create --network lab-1 --name sandbox-3 … ghcr.io/monai/sandbox:full
vmctl machine start sandbox-3"""
    body = f'<div class="banner">{M(1)}Network “lab-1” does not exist. It will be created from template “Isolated lab”.</div><div class="NSTextView cmd" style="height:80px">{cmd2}</div>'
    steps.append(('Variant: a network template', mwin('clankerd', 'running', 'Overview', over, overlay=assistant(3, 'Review', body, 'Create', w=740), h=660), [
        'When the template (or the user, in the Network pop-up) points at a network template, the network is created first. If lab-1 already exists it is reused. ' + op('network_create', 'machine_create') + ' ' + beyond('network template')], None))
    return ('Spin up another one from a template', '“Give me a fresh sandbox like the last one, but called sandbox-2 and with a different workspace folder.”', steps)

# ---------------- S04 ----------------
def s04():
    steps = []
    stopped_ov = f'<div class="body">{CL_OVERVIEW(dot("", "Stopped (exited 0)"), None)}</div>'
    run_ov = f'<div class="body">{CL_OVERVIEW(dot("running", "Running"))}</div>'
    steps.append(('Start', mwin('clankerd', 'stopped', 'Overview', stopped_ov, sub='Stopped (exited 0)', mark_btn=M(1), h=660), [
        'Toolbar ▶, Machine ▸ Start (⌘↩) or the context menu. ' + op('machine_start')], None))
    steps.append(('Starting…', mwin('clankerd', 'starting', 'Overview', f'<div class="body"><div class="banner">{M(2)}<div class="NSProgressIndicator spinner"></div>Starting… waiting for the guest (up to 30 seconds).</div>{CL_OVERVIEW("Starting…", None)}</div>', marks={'clankerd': M(1)}, h=660), [
        'Spinner in the sidebar row. The window stays usable; only this machine’s actions are disabled.',
        'The call blocks; “Starting…” is a UI-only status. There is no cancel. Addresses can appear a little after Running, so the app keeps polling inspect. ' + op('machine_start', 'machine_inspect')], None))
    a = alert_sheet('“clankerd” didn’t start', 'The guest was not ready within 30 seconds. The machine was shut down again.', [btn('Show Logs') + M(1), btn('OK', 'default')])
    steps.append(('Edge: start timeout', mwin('clankerd', 'stopped', 'Overview', stopped_ov, overlay=a, sub='Stopped (exited 0)', h=660), [
        '<b>unavailable</b> mapped to plain words; the same text is saved in state.error and stays on Overview (S07). The status stays what it was before the attempt. ' + op('machine_start', 'machine_logs')], None))
    steps.append(('Running', mwin('clankerd', 'running', 'Overview', run_ov, mark_btn=M(1), h=660), [
        'Status Running; Stop and Shell become available. Open Shell is ⌃⌘T.'], None))
    shell = 'agent@3f9a1c2b77e0:/home/agent$ uname -m\naarch64\nagent@3f9a1c2b77e0:/home/agent$ ls /workspace\nAGENTS.md  Cargo.toml  crates  docs\n'
    steps.append(('Open Shell: embedded terminal', mwin('clankerd', 'running', 'Console', console('Shell', term(shell, prompt='agent@3f9a1c2b77e0:/home/agent$ '), mark_sub=M(1)), mark_tab=M(2)), [
        'The terminal view is the <b>only non-standard control</b> in the app (for example SwiftTerm), since AppKit has none. It runs the equivalent of <span class="mono">vmctl machine exec -it clankerd /bin/bash</span> with the machine’s user and working directory; the shell pop-up offers /bin/sh. ' + op('machine_exec') + ' Terminal (tty) is CLI-level in the contract; the MCP tool has no tty.',
        'Console is a toolbar tab, so the shell stays attached while you switch tabs or machines. Closing the window ends the session, not the machine.'], None))
    steps.append(('Stop', mwin('clankerd', 'stopping', 'Overview', f'<div class="body"><div class="banner">{M(1)}<div class="NSProgressIndicator spinner"></div><div style="flex:1">Stopping… SIGTERM sent. Force-killed after 10 seconds.</div>{btn("Kill")}{M(2)}</div>{CL_OVERVIEW("Stopping…")}</div>', h=660), [
        'Stop (⌘.) needs no confirmation: nothing is lost and it is reversible. Default timeout 10 s. ' + op('machine_stop'),
        'Kill is offered while Stopping…: SIGKILL now, recorded as exit 137. clankerd does not lock the machine during stop, so Kill takes effect immediately. ' + op('machine_kill')], None))
    opt = sheet('<h3>Stop “clankerd”</h3>' + grid([('Wait up to:', tf('60', 60, 'is-focused') + ' <span class="NSStepper"></span> seconds' + M(1) + helptext('Then the machine is killed.'))], 100) + buttons(btn('Cancel'), btn('Stop', 'default')), 380)
    steps.append(('Stop with a longer timeout', mwin('clankerd', 'running', 'Overview', run_ov, overlay=opt, h=660), [
        'Holding Option turns Machine ▸ Stop into “Stop with Timeout…” (NSMenuItem alternate). Added to the shared menu as an alternate only. ' + op('machine_stop')], None))
    hang = f'<div class="body"><div class="banner">{M(1)}<div class="NSProgressIndicator spinner"></div><div style="flex:1">Stopping… 41 s of 60 s. The workload has not exited.</div>{btn("Kill Now", "destructive")}{M(2)}</div>{CL_OVERVIEW("Stopping…")}</div>'
    steps.append(('Edge: stop hangs, Kill', mwin('clankerd', 'stopping', 'Overview', hang, h=660), [
        'The elapsed time is the app’s own clock.',
        'Machine ▸ Kill does the same. Killing a machine that just stopped answers <b>conflict</b> (not running), which the app ignores. ' + op('machine_kill')], None))
    done = f'<div class="body">{CL_OVERVIEW(dot("", "Stopped (exited 137)"), None)}</div>'
    steps.append(('Stopped', mwin('clankerd', 'stopped', 'Overview', done, sub='Stopped (exited 137)', marks={'clankerd': M(1)}, h=660), [
        'The row moves to the Stopped group; exit code 137 records the kill. Stopping an already stopped machine succeeds silently. ' + op('machine_ls')], None))
    return ('Daily loop', 'Start clankerd, open a shell, later stop it.', steps)

# ---------------- S05 ----------------
def s05():
    steps = []
    base = lambda ov, h=620: mwin('clankerd', 'running', 'Overview', f'<div class="body">{CL_OVERVIEW(dot("running", "Running"))}</div>', overlay=ov, h=660)
    def run_sheet(cmd, detach=False, tty=False, m=True):
        return sheet('<h3>Run Command</h3>' + grid([
            ('Image:', f'<span class="NSComboBox" style="width:300px">debian:trixie</span>' + (M(1) if m else '')),
            ('Command:', tf(cmd, 300, 'is-focused') + (M(2) if m else '')),
            ('Run:', radio('Show output, then remove the machine', not detach and not tty) + '<br>' + radio('In the background, keep the machine', detach) + '<br>' + radio('In a terminal, then remove the machine', tty) + M(3 if m else 1)),
            ('Name:', tf('Generated', 200, 'placeholder')),
        ], 90) + ADV_CLOSED_RUN + buttons(btn('Cancel'), btn('Run', 'default')), 500)
    steps.append(('Run Command (⇧⌘R)', base(run_sheet('uname -a')), [
        'File ▸ Run Command…. A single sheet rather than the three-step assistant: this is a one-shot, not something to keep. ' + op('machine_run'),
        'Empty command means the image’s default.',
        'Three radio buttons cover foreground, detach and -it. Advanced reveals the same fields as New Machine (volumes, env, user, memory…).'], None))
    out = lambda body, ms, state, sub, bar, **k: window(toolbar('machine-8c1f20aa', sub, 'Console', state), sidebar(ms, ('machine-8c1f20aa',), k.get('marks')), console('Output', body, bar))
    tmp = machines(machine_8c1f20aa='running')
    bar = f'<div class="bar"><div class="NSProgressIndicator spinner"></div>Running · 3 s{SPACER}{btn("Stop")}{M(2)}</div>'
    steps.append(('Live output (a slower command, to show Stop)', out(term('$ sh -c "sleep 60; uname -a"\n', dark=False), tmp, 'running', 'Running · one-off', bar, marks={'machine-8c1f20aa': M(1)}), [
        'The temporary machine is a real machine, so it shows under Running while it lives. Output is shown live on the Console tab; stderr lines are tinted. ' + op('machine_run') + ' There is no time limit in the CLI form the app follows.',
        'First Stop (or ⌃C) sends SIGINT to the workload.'], None))
    bar = f'<div class="bar"><div class="NSProgressIndicator spinner"></div>Interrupt sent; waiting…{SPACER}{btn("Force Remove", "destructive")}{M(1)}</div>'
    steps.append(('Second Stop forces removal', out(term('$ sh -c "sleep 60; uname -a"\n<span class="dim">^C</span>\n', dark=False), tmp, 'running', 'Running · one-off', bar), [
        'The button changes to say what the second press does: kill and remove, exit code 130. ' + op('machine_run')], None))
    bar = f'<div class="bar"><b>Exit code 0</b>{M(1)}<span class="secondary">· machine removed after run; volumes are kept</span>{M(2)}{SPACER}{btn("Run Again")}{btn("Close")}</div>'
    steps.append(('Finished', out(term('$ uname -a\nLinux 8c1f20aa 6.12.0 #1 SMP aarch64 GNU/Linux\n', dark=False), machines(), None, 'Removed', bar), [
        'Exit status of the guest command. Non-zero is shown the same way, not as an app error.',
        'The sidebar row is gone; the output stays in the detail view until you select something else, so nothing vanishes while being read.'], None))
    steps.append(('Variant: in the background', base(run_sheet('sleep 600', detach=True, m=False)), [
        'Detached: the sheet closes, the new machine is selected under Running and is never removed automatically. The app does not attach to its main process (the contract has no attach); use Log or a shell. ' + op('machine_run')], None))
    a = alert_sheet('“machine-41be07c2” didn’t start', 'Network helper unavailable. The machine was created and kept.', [btn('Remove Machine') + M(1), btn('Keep', 'default')])
    steps.append(('Edge: background start fails', base(a), [
        'A failed detached start leaves the machine in Created. The alert offers to remove it. ' + op('machine_run', 'machine_rm')], None))
    steps.append(('Variant: interactive one-off', window(toolbar('machine-d02e9b11', 'Running · one-off', 'Console', 'running'), sidebar(machines(machine_d02e9b11='running'), ('machine-d02e9b11',)),
        console('Shell', term('root@d02e9b11:/# cat /etc/debian_version\n13.2\n', prompt='root@d02e9b11:/# '), f'<div class="bar">{M(1)}<span class="secondary">One-off: the machine is removed when bash exits.</span></div>')), [
        '“In a terminal” = <span class="mono">vmctl machine run -it debian:trixie bash</span>, hosted in the embedded terminal. Exiting the shell removes the machine. ' + op('machine_run') + ' Terminal mode is CLI-only (no tty over MCP).'], None))
    return ('Run a one-off command', 'Run debian:trixie uname -a, see the output, leave nothing behind. Or run it detached, or interactively.', steps)

ADV_CLOSED_RUN = '<div style="margin-top:12px"><span class="show-advanced"><span class="disclosure"></span>Show Advanced</span></div>'
