from stories2 import *

def res(sel, content, title, sub='', back=False, overlay='', h=480, footer='', machines=None, **kw):
    return window(sidebar(sel, machines, **kw), content, title, sub, '', overlay, back=back, h=h, footer=footer)

def vtable(rows, sel=()):
    return table(['Name','Size','Used by','Created'], rows, sel=sel)
def vols(data_users='—', sel=(), extra=True):
    r = [['clankerd-home','16 GB','clankerd','20 Dec 2026'], ['clankerd-storage','16 GB','clankerd','20 Dec 2026']]
    if extra: r.append(['data','32 GB',data_users,'26 Dec 2026'])
    r.append(['dind-data','16 GB','dind','21 Dec 2026'])
    return vtable(r, sel)

NETS = [['default','Shared','192.168.64.0/24','automatic','clankerd, dind, sandbox, builder'], ['team','Shared','automatic','automatic','worker'],
        ['lab','Host-only','192.168.120.0/24','fd42:1::/64','—'], ['lan','Bridged (en0)','—','—','—']]
def nets(rows=NETS, sel=()):
    return table(['Name','Mode','IPv4','IPv6','Machines'], rows, sel=sel)

IMGS = [['ghcr.io/monai/sandbox:full', mono('7b1e90c4a2f1'), '2.3 GB'], ['debian:trixie', mono('d4a8c01b77e9'), '49 MB'],
        ['alpine:3.20', mono('1c0f3ea9b845'), '3.6 MB'], ['localhost:5001/clankerd-dind', mono('a93d2f6105cc'), '412 MB']]
def imgs(rows=IMGS, sel=()):
    return table(['Reference','Image ID (digest)','Size (compressed)'], rows, sel=sel)

# ------------------------------------------------------------------ S09
def s09():
    keep = '<div class="col"><span><b>Replaced:</b> the root disk. Anything written outside volumes and shared folders is lost.</span><span><b>Kept:</b> volumes, shared folders, socket bindings, network, resources, and your command, environment and user settings. New image defaults apply where you set nothing.</span></div>'
    def reim(phase, marks):
        g = marks.get
        ctl = btn('Cancel') + ' ' + btn('Reimage', 'destructive', g('go'))
        if phase == 'busy':
            ctl = f'{bar(160)} <span class="help">Rebuilding root disk…</span>'
        grp = f'<div class="expansion">' + group('', [row('New image', combo('debian:trixie', 260), g('img')), block(keep, g('keep')), row('', ctl)]) + '</div>'
        body = machine_form('sandbox', 'Stopped (exited 0)')
        i = body.index('<h4>Resources')
        return body[:i] + grp + body[i:]
    win = lambda body, sub='Stopped (exited 0)', status='Stopped', **kw: mainw('sandbox', body, 'sandbox', sub, status, h=560, **kw)
    pull = panel('Pull Image', form(group('', [row('OCI image', combo('debian:trixie', 300), 1)], 'Always contacts the registry, even if the reference is already local.')) + f'<div class="row" style="margin-top:12px">{m(2, bar(200))}<span class="help">Pulling and building the base disk…</span></div>', SPACER + btn('Cancel', 'is-disabled') + btn('Pull', 'is-disabled'), w=520)
    return ('Upgrade the image, keep my data', 'Stop, pull a newer debian:trixie, reimage sandbox, start it again.', [
      S('Stopped machine', win(machine_form('sandbox', 'Stopped (exited 0)', dict(image=1, head=2)), footer=apply_footer(False)),
        N('“Reimage…” sits on the Image row; also Machine ▸ Reimage…. While running it is disabled.', 'machine_reimage'),
        N('sandbox is already stopped. A running one needs Stop first (conflict otherwise).', 'machine_stop')),
      S('Pull the newer image', pull,
        N('File ▸ Pull Image…. Needed to move the tag: with pull policy Missing, reimage would reuse the local copy.', 'image_pull'),
        N('Blocking, no progress, no cancel. On success the window closes with the new digest posted as a notification.', 'image_pull')),
      S('Reimage expands inline', win(reim('edit', dict(img=1, keep=2, go=3)), footer=apply_footer(False)),
        N('The row unfolds in the form itself. The image combo defaults to the current reference; the saved pull policy is honoured.', 'machine_reimage'),
        N('States plainly what is replaced and what is kept.'),
        N('Destructive style, not default: Return does nothing here.', 'machine_reimage')),
      S('Reimaging', win(reim('busy', dict(img=1)), footer=apply_footer(False)),
        N('Synchronous; holds the image-cache lock. The controls for this machine are disabled until it returns.', 'machine_reimage')),
      S('Done: start', win(machine_form('sandbox', 'Stopped (exited 0)', dict(head=2)), footer=f'<span class="help">✓ Reimaged from debian:trixie.</span>{SPACER}', tn=1),
        N('Start runs the workload from the new root disk; /data and /old are as before.', 'machine_start'),
        N('Root disk size is derived from the image and cannot be set.')),
    ])

# ------------------------------------------------------------------ S10
def netwin(name, mode, marks, v4='', v6='', iface=None, warn=None, err4=None):
    g = marks.get
    rows = [row('Name', field(name, 260), g('name')), row('Mode', pop(mode), g('mode'))]
    if iface:
        rows.append(row('Bridge interface', pop(iface), g('iface')))
    else:
        rows += [row('IPv4 subnet', field(v4 or 'Automatic', 260, 'is-error' if err4 else ('' if v4 else 'placeholder')) + (err(err4) if err4 else ''), g('v4')), row('IPv6 subnet', field(v6 or 'Automatic', 260, '' if v6 else 'placeholder'), g('v6'))]
    helptext = 'Bridged machines join your LAN and get addresses from it; no subnets.' if iface else 'IPv4: private range, /8–/30, aligned. IPv6: a /64 in fd00::/8, aligned. A subnet already in use is only detected when a machine starts.'
    w = f'<div class="group banner"><div class="row mk"><span>{warn}</span>{mark(g("warn"))}</div></div>' if warn else ''
    return panel('New Network', form(w, group('', rows, helptext)), SPACER + btn('Cancel') + btn('Create', 'default', g('go')), w=560)

def netdetail(name, mode, v4, v6, members, marks={}, iface=None, addresses=''):
    g = marks.get
    rows = [row('Mode', mode, g('mode')), row('IPv4 subnet', mono(v4)), row('IPv6 subnet', mono(v6))] + ([row('Bridge interface', iface)] if iface else []) + [row('ID', mono('2a6f0d9b51c4'))]
    mt = table(['Machine','Status','IPv4','IPv6'], members, bar_=False, n=g('members'), empty=None if members else '<span>No machines on this network</span>')
    return form(f'<h2 style="padding:0 10px">{name}</h2>', group('', rows), group('Machines', [block(mt)]), buttons(btn('Save as Template…', '', g('tmpl')), SPACER, btn('Delete Network…', 'destructive', g('rm'))))

def s10():
    mem = [['worker','Running', mono('192.168.65.2') + ' ' + btn('Copy'), mono('fd9b:…:2')]]
    return ('Connect machines on a network', 'Create team, lab with chosen subnets and a bridged lan; see members; copy an address; delete a network in use.', [
      S('Networks table', res('Networks', nets([NETS[0]], ()) , 'Networks', '1 network'),
        N('A resource section is an NSTableView; double-click or Return drills into the grouped form, ‹ goes back.', 'network_ls'),
      ),
      S('New shared network: team', netwin('team', 'Shared', dict(name=1, mode=2, v4=3, go=4)),
        N('File ▸ New Network… or +. Name up to 128 characters; “none” is reserved.', 'network_create'),
        N('Mode: Shared (default), Host-only, Bridged. Fields below depend on it.', 'network_create'),
        N('Empty subnets are assigned automatically.'),
        N('The new network appears in the table.', 'network_create')),
      S('lab with chosen IPv4 and IPv6 subnets', netwin('lab', 'Host-only', dict(warn=1, v4=2, v6=3), '192.168.120.0/24', 'fd42:1::/64', warn='An IPv6 subnet on a host-only network is accepted now but every start on it fails. Clear IPv6 or choose Shared.'),
        N('The contract defers this failure to start time, so the form warns. It does not block: the network itself can be created.', 'network_create'),
        N('At most one subnet per IP family.'),
        N('Sample data keeps lab host-only with fd42:1::/64, so the warning applies to it.')),
      S('lan, bridged on en0', netwin('lan', 'Bridged', dict(mode=1, iface=2), iface='en0 — Wi-Fi'),
        N('Choosing Bridged swaps the subnet fields for the interface pop-up.', 'network_create'),
        N('Required. Listing supported interfaces is a helper request with no CLI or MCP command; without it this is a combo box and a wrong interface fails at start with the supported list.', 'network_create', 'beyond:interface list')),
      S('Error: invalid subnet', netwin('lab2', 'Host-only', dict(v4=1), '192.168.120.5/24', err4='Not aligned: use 192.168.120.0/24.'),
        N('Rejected on Create with invalid_parameter; the message sits beside the field.', 'network_create'),
        N('Name conflicts are shown the same way at Name.', 'network_create')),
      S('Network detail: members', res('Networks', netdetail('default', 'Shared', '192.168.64.0/24', 'automatic',
              [['clankerd','Running', mono('192.168.64.5') + ' ' + btn('Copy'), '—'], ['dind','Running — workload exited', mono('192.168.64.6') + ' ' + btn('Copy'), '—'], ['sandbox','Stopped (exited 0)','—','—'], ['builder','Dead','—','—']],
              dict(mode=1, members=2)), 'default', 'Virtual network', back=True, h=560),
        N('From network inspect.', 'network_inspect'),
        N('Members are derived from every machine’s host_config.virtual_network; clankerd does not report them. Addresses exist only for running machines. Copy puts the IPv4 on the pasteboard (there is no port publishing: this address is how the host reaches the guest).', 'machine_ls', 'machine_inspect')),
      S('Machine addresses, routes, DNS', mainw('clankerd', machine_form('clankerd', 'Running', dict(net=1, ip=2)), 'clankerd', 'Running', 'Running', h=600),
        N('Membership is shown on the machine’s Network group; change it when stopped (S08).', 'machine_inspect', 'machine_update'),
        N('network_status: addresses, routes, nameservers. A diagnostic, if reported, appears as a row here.', 'machine_inspect')),
      S('A second machine on team', res('Networks', netdetail('team', 'Shared', '192.168.65.0/24', 'fd9b:5a0e::/64', mem, dict(members=1)), 'team', 'Virtual network', back=True, h=420, machines=mset(worker=RUN)),
        N('Once worker runs, the automatic subnets and its addresses are filled in. Peers on one network reach each other directly.', 'network_inspect', 'machine_inspect')),
      S('Error: delete a network in use', res('Networks', nets(sel=(1,)), 'Networks', '4 networks', h=420,
              overlay=sheet(alert('Couldn’t delete “team”', 'The virtual network is in use by worker. Move that machine to another network or remove it first.<br><span class="secondary">conflict</span>', [btn('Show Machine', '', 1), btn('OK', 'default')]))),
        N('In use in any state, running or not. Delete (− button, Edit ▸ Delete, context menu) confirms first, then reports the conflict.', 'network_rm')),
    ])

# ------------------------------------------------------------------ S11
def voldetail(users, marks={}):
    g = marks.get
    t = table(['Machine','Guest Path','Status'], users, bar_=False, n=g('users'), empty=None if users else '<span>No machine mounts this volume</span>')
    return form('<h2 style="padding:0 10px">data</h2>', group('', [row('Size', '32 GB (sparse)', g('size')), row('Created', '26 Dec 2026 at 09:12'), row('Disk', mono('~/Library/Application Support/clankerd/volumes/data/disk.img'))], 'A volume cannot be resized, renamed, cloned or exported.'),
                group('Used by', [block(t)]), buttons(btn('Delete Volume…', 'destructive', g('rm'))))

def s11():
    newv = lambda size, errn=None, marks={}: panel('New Volume', form(group('', [row('Name', field('data', 240, 'is-error' if errn else '') + (err(errn) if errn else ''), marks.get('name')), row('Size', stepper(size, 100), marks.get('size'))], 'Default 16 GiB, at least 1 MiB. Space is used only as data is written.')), SPACER + btn('Cancel') + btn('Create', 'default', marks.get('go')), w=480)
    return ('Manage volumes', 'Create data (32 GB), see which machines use it, delete it.', [
      S('Volumes table', res('Volumes', vols(extra=False), 'Volumes', '3 volumes', h=360),
        N('Name and size come from volume ls; “Used by” is derived from machines’ mounts.', 'volume_ls', 'machine_ls')),
      S('New Volume', newv('32 GB', marks=dict(name=1, size=2, go=3)),
        N('File ▸ New Volume…. Same name rule as machines.', 'volume_create'),
        N('Accepts 512M, 32G …; whole numbers only.'), N('Creates and selects it.', 'volume_create')),
      S('Error: already exists', newv('32 GB', 'A volume named “data” already exists.', dict(name=1)),
        N('conflict, shown at the field.', 'volume_create')),
      S('Volume form: users', res('Volumes', voldetail([['sandbox','/data','Stopped (exited 0)']], dict(size=1, users=2, rm=3)), 'data', 'Volume', back=True, h=480),
        N('From volume inspect. Used space is not reported.', 'volume_inspect'),
        N('Derived users. Several machines may mount one volume, but only one can run with it.', 'machine_inspect'),
        N('Delete Volume… also: Edit ▸ Delete (⌘⌫ equivalent in this table) and the context menu.', 'volume_rm')),
      S('Error: in use', res('Volumes', voldetail([['sandbox','/data','Stopped (exited 0)']]), 'data', 'Volume', back=True, h=480,
              overlay=sheet(alert('Couldn’t delete “data”', 'Volume “data” is in use by machine sandbox. Remove the mount or the machine first. There is no force option.<br><span class="secondary">conflict</span>', [btn('Show Machine', '', 1), btn('OK', 'default')]))),
        N('Any state counts, including stopped.', 'volume_rm')),
      S('Delete: data-loss confirm', res('Volumes', vols(sel=(2,)), 'Volumes', '4 volumes', h=420,
              overlay=sheet(alert('Delete volume “data”?', 'All data in this volume is permanently deleted. You can’t undo this.', [btn('Cancel', 'default', 1), btn('Delete', 'destructive', 2)], critical=True))),
        N('Possible after sandbox’s /data mount is removed (stopped form, − button, Apply). Cancel is default.'),
        N('Deletes the disk.', 'volume_rm')),
    ])

# ------------------------------------------------------------------ S12
def s12():
    pull = lambda ref, busy, errn=None, marks={}: panel('Pull Image', form(group('', [row('OCI image', combo(ref, 300) + (err(errn) if errn else ''), marks.get('ref'))], 'linux/arm64 images from registries that allow anonymous pulls.')) +
        (f'<div class="row" style="margin-top:12px">{m(marks.get("bar"), bar(200))}<span class="help">Pulling… size and time unknown.</span></div>' if busy else ''),
        SPACER + btn('Cancel', 'is-disabled' if busy else '') + btn('Pull', 'is-disabled' if busy else 'default', marks.get('go')), w=520)
    two = [IMGS[0], ['debian:trixie', mono('d4a8c01b77e9'), '49 MB'], ['debian:13', mono('d4a8c01b77e9'), '49 MB'], IMGS[2], IMGS[3]]
    imgd = form('<h2 style="padding:0 10px">d4a8c01b77e9</h2>', group('', [row('Digest', mono('sha256:d4a8c01b77e95f0c…9e21'), 1), row('Compressed size', '49 MB'), row('Pulled', '26 Dec 2026 at 09:20')]),
                group('References', [block(table(['Reference'], [['debian:trixie'], ['debian:13']], sel=(1,), n=2))]), buttons(btn('Remove Image…', 'destructive', 3)))
    return ('Manage images', 'Pull, list, remove a reference, force-remove an ID with several references.', [
      S('Images table', res('Images', imgs(), 'Images', '4 images', h=360),
        N('One row per reference; untagged shows <none>. The GUI shows 12 hex and copies the full digest (⌘C); --no-trunc is only a CLI table option.', 'image_ls')),
      S('Pull Image', pull('debian:13', False, marks=dict(ref=1, go=2)),
        N('File ▸ Pull Image… or +.', 'image_pull'), N('Return pulls.', 'image_pull')),
      S('Pull in progress', pull('debian:13', True, marks=dict(bar=1)),
        N('Indeterminate; no cancel exists. Closing the window does not stop it.', 'image_pull')),
      S('Other image operations wait', res('Images', f'<div class="row" style="margin-bottom:8px">{spin()}<span class="help">Waiting for the pull of debian:13 to finish…</span></div>' + imgs(sel=(2,)), 'Images', '4 images', h=360,
              overlay=sheet(alert('Removing alpine:3.20…', 'Another operation is using the image cache. This continues automatically when it finishes.', [btn('OK', 'default')], extra=m(1, bar(240))))),
        N('image ls, rm, pull and creates all take the cache lock, so calls block rather than fail. The table keeps its last contents and says why it is not updating.', 'image_ls', 'image_rm')),
      S('Error: pull failed', panel('Pull Image', form(group('', [row('OCI image', combo('debian:trixi', 300), 1)])), SPACER + btn('Cancel') + btn('Pull', 'default'), w=520, h=260, overlay=sheet(alert('Couldn’t pull “debian:trixi”', 'The registry has no such image, or it can’t be reached.<br><span class="secondary">unavailable</span>', [btn('OK', 'default')]), 440)),
        N('Registry, authentication and network failures are unavailable; a malformed reference is invalid_parameter. (Which of these an unknown tag yields is not stated in the contract.)', 'image_pull')),
      S('Remove a reference', res('Images', imgs(two, sel=(2,)), 'Images', '4 images, 5 references', h=420,
              overlay=sheet(alert('Remove “debian:13”?', 'Only this reference is removed; the image stays as debian:trixie. Existing machines are not affected.', [btn('Cancel', 'default'), btn('Remove', 'destructive', 1)]))),
        N('Removing a reference never affects other references.', 'image_rm')),
      S('Image form: all references', res('Images', imgd, 'debian', 'Image', back=True, h=500),
        N('Drill into a row for the image. No list of machines using an image is reported.', 'image_ls'),
        N('− removes one reference.', 'image_rm'),
        N('Remove Image… removes by ID.', 'image_rm')),
      S('Error then force: ID with several references', res('Images', imgd.replace('<i class="wf-mark">1</i>','').replace('<i class="wf-mark">2</i>','').replace('<i class="wf-mark">3</i>',''), 'debian', 'Image', back=True, h=500,
              overlay=sheet(alert('Remove image d4a8c01b77e9?', 'It has 2 references: debian:trixie and debian:13. All of them will be removed.', [btn('Cancel', 'default'), btn('Remove All', 'destructive', 1)], critical=True))),
        N('The app knows the reference count, asks up front and sends force=true. Without force the call would fail with conflict.', 'image_rm')),
    ])
