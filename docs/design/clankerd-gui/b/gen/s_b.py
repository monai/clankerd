"""Stories S06-S11."""
from lib import *
from s_a import CL_OVERVIEW, dot, mounts, AGENT

DIND = [('Volume', 'dind-data', '/storage')]

def dind_overview(status, workload, extra_banner=''):
    return f'<div class="body">{extra_banner}' + overview([
        ('State', [('Status', status), ('Workload', workload), ('ID', '<span class="mono">b7702e51c9d4</span>'), ('Started', 'Today, 08:02')]),
        ('Resources', [('CPUs', 'Default (2)'), ('Memory', '2 GB'), ('Network', 'default')]),
        ('Network', [('IPv4', '<span class="mono">192.168.64.4</span> ' + btn('Copy'))]),
        ('Image', [('Reference', '<span class="mono">localhost:5001/clankerd-dind</span>')]),
        ('Mounts', [('/storage', '<span class="mono">dind-data</span>')])]) + '</div>'

# ---------------- S06 ----------------
def s06():
    steps = []
    off = console('Output', f'<div class="NSTableView-empty" style="flex:1"><h3>Can’t run commands</h3><span>The workload of “dind” has exited, so clankerd refuses new processes.</span>{btn("Stop and Start", "default")}{M(1)}</div>',
                  execbar(disabled='Unavailable while the workload has exited') + '')
    steps.append(('First: dind’s workload has exited', mwin('dind', 'exited-workload', 'Console', off), [
        'dind as it appears in the sample data: exec would answer <b>conflict</b>. The exec bar is disabled and the fix is one button (stop, then start: there is no restart operation). ' + op('machine_stop', 'machine_start', 'machine_inspect')], None))
    opts = ('<div class="bar" style="display:block">' + grid([
        ('Command:', tf('docker run --rm hello-world', 460, 'is-focused') + M(1)),
        ('User:', tf('Machine’s user', 200, 'placeholder') + M(2)),
        ('Working directory:', tf('/storage', 300)),
        ('Environment:', '<span class="NSTokenField" style="width:460px"><span class="token">DOCKER_CLI_HINTS=false</span></span>'),
    ]) + buttons(f'<span class="show-advanced"><span class="disclosure open"></span>Options</span>', SPACER, btn('Run', 'default') + M(3)) + '</div>')
    ov = console('Output', '<div style="flex:1"></div>', opts)
    steps.append(('Command with user, directory and environment', mwin('dind', 'running', 'Console', ov, mark_tab=M(4)), [
        'The command line is parsed into arguments like a shell would quote them; use sh -c for pipes. ' + op('machine_exec'),
        'Empty fields mean the machine’s configured user and working directory.',
        'Return runs. ⌘E (Machine ▸ Run Command in Machine…) focuses this field from anywhere.',
        'The exec bar lives at the bottom of the Console tab, so history and input stay together.'], None))
    out = ('$ docker run --rm hello-world\n<span class="dim">stderr │ Unable to find image \'hello-world:latest\' locally\nstderr │ latest: Pulling from library/hello-world</span>\n'
           'stderr │ Status: Downloaded newer image for hello-world:latest\n')
    bar = f'<div class="bar"><div class="NSProgressIndicator spinner"></div>Running · 4 s{SPACER}{check("Show stderr", True)}{M(2)}{btn("Stop")}{M(3)}</div>'
    steps.append(('Running, streaming', mwin('dind', 'running', 'Console', console('Output', term(out, dark=False), bar, mark_sub=M(1))), [
        'Output is one transcript per command, newest at the bottom. ' + op('machine_exec'),
        'stdout and stderr are interleaved as they arrive; stderr is marked, and can be hidden.',
        'Stop cancels this process only; the machine keeps running. The MCP equivalent is polling a job with <span class="mono">machine_exec_result</span> and <span class="mono">cancel</span>; the app streams directly and has no job IDs. ' + op('machine_exec_result')], None))
    out2 = out + '\nHello from Docker!\nThis message shows that your installation appears to be working correctly.\n'
    bar = execbar() .replace('<span class="secondary">Run:</span>', f'<b>Exit code 0</b>{M(1)}<span class="secondary">Run:</span>')
    steps.append(('Finished', mwin('dind', 'running', 'Console', console('Output', term(out2, dark=False), bar)), [
        'Exit code stays next to the field until the next run. A signal shows as “Killed by SIGTERM”.'], None))
    bar = execbar('docker ps').replace('<span class="secondary">Run:</span>', f'<b>Cancelled</b>{M(1)}<span class="secondary">Run:</span>')
    steps.append(('Cancelled', mwin('dind', 'running', 'Console', console('Output', term('$ docker logs -f web\nGET / 200\n<span class="dim">— stopped by you —</span>\n', dark=False), bar)), [
        'After Stop. MCP jobs report state “cancelled”; their output is capped at 64 KiB per stream and expires 300 s after completion, limits the app’s own streaming does not have. Jobs started by an agent are not visible here. ' + op('machine_exec_result')], None))
    a = alert_sheet('Couldn’t run the command', '“dind” is not running.', [btn('OK'), btn('Start', 'default') + M(1)])
    steps.append(('Edge: machine stopped meanwhile', mwin('dind', 'stopped', 'Console', console('Output', term('', dark=False), execbar('docker ps')), overlay=a), [
        'Stopped from the CLI between refreshes: clankerd answers <b>conflict</b>; the alert offers the fix. ' + op('machine_exec')], None))
    return ('Run a command in a running machine', 'docker run --rm hello-world inside dind, with a chosen user, directory and environment.', steps)

# ---------------- S07 ----------------
LOG = ('<span class="dim">[    0.000000] Booting Linux on physical CPU 0x0\n[    0.214113] virtiofs: discovered device\n[    0.381220] guestd: ready</span>\n'
       'dockerd: starting\ndockerd: failed to mount overlay: no space left on device\ndockerd: exiting with status 1\n<span class="dim">guestd: workload exited (1)</span>\n')

def s07():
    steps = []
    banner = f'<div class="banner">{M(2)}<div style="flex:1"><b>The workload exited with code 1.</b> The machine is still running, but can’t run commands.</div>{btn("Show Log")}{btn("Stop and Start")}{M(3)}</div>'
    steps.append(('Running, but the workload exited', mwin('dind', 'exited-workload', 'Overview', dind_overview(dot('exited', 'Running — workload exited'), 'Exited (1)', banner), marks={'dind': M(1)}), [
        'Hollow green dot and the words “workload exited” in the sidebar, distinct from plain Running. ' + op('machine_ls'),
        'Only inspect.workload reveals this, so the app inspects every running machine on each refresh. ' + op('machine_inspect'),
        'Next action is offered where the problem is. There is no restart operation; the button runs stop then start. ' + op('machine_stop', 'machine_start')], None))
    steps.append(('Log (⌘L)', mwin('dind', 'exited-workload', 'Console', console('Log', term(LOG, dark=False), execbar(disabled='Unavailable while the workload has exited'), mark_sub=M(1))), [
        'Console ▸ Log: kernel, guestd and workload output since creation, as a snapshot. Reload (⌘R) fetches again; there is no follow or tail, so the app does not pretend to have one. Scrolled to the end on open. ' + op('machine_logs') + ' Over MCP only the first 64 KiB are returned; the app reads the whole file.'], None))
    dead = '<div class="body">' + f'<div class="banner is-error">{M(1)}<div style="flex:1"><b>Dead.</b> The machine ended without a stop request (crash or Mac restart).<br><span class="mono">virtual network helper unavailable</span>{M(2)}</div>{btn("Network Helper…")}{btn("Start")}{M(3)}</div>' + overview([
        ('State', [('Status', dot('dead', 'Dead')), ('Exit code', '-1'), ('Error', 'virtual network helper unavailable'), ('Finished', 'Today, 07:58')]),
        ('Image', [('Reference', '<span class="mono">alpine:3.20</span>')])]) + '</div>'
    steps.append(('Dead', mwin('builder', 'dead', 'Overview', dead), [
        'Red dot. clankerd has no restart policy, so it stays dead until someone starts it. ' + op('machine_inspect'),
        'state.error verbatim, selectable and copyable.',
        'Opens Settings ▸ Network Helper (S16); Start is allowed from Dead.'], None))
    a = alert_sheet('“worker” didn’t start', 'The guest was not ready within 30 seconds.', [btn('Show Log') + M(1), btn('OK', 'default')])
    created = lambda extra: '<div class="body">' + extra + overview([('State', [('Status', dot('', 'Created')), ('Network', 'team')]), ('Image', [('Reference', '<span class="mono">debian:trixie</span>')])]) + '</div>'
    steps.append(('A start fails', mwin('worker', 'created', 'Overview', created(''), overlay=a), [
        'Failure of the start call. <b>unavailable</b> covers timeout, helper and bridge failures; the alert uses the message. ' + op('machine_start')], None))
    saved = f'<div class="banner is-error">{M(1)}<div style="flex:1"><b>The last start failed.</b><br><span class="mono">guest was not ready within 30 s</span></div>{btn("Show Log")}{btn("Start")}</div>'
    steps.append(('The error is still there later', mwin('worker', 'created', 'Overview', created(saved)), [
        'Saved in state.error, so it shows even if the CLI or an agent ran the failed start. The status is still Created. It clears on the next successful start. Some refusals (volume in use, missing folder) are returned but not saved; the app shows those only in the alert. ' + op('machine_inspect', 'machine_logs')], None))
    empty = console('Log', f'<div class="NSTableView-empty" style="flex:1"><h3>No Log Yet</h3>{M(1)}<span>“worker” has never reached boot.</span></div>', execbar(disabled='Start the machine to run commands'))
    steps.append(('Edge: empty log', mwin('worker', 'created', 'Console', empty), ['Logs are empty before the first start. ' + op('machine_logs')], None))
    t = table(['Name', 'Status', 'Image'], [['clankerd', dot('running', 'Running'), 'sandbox:full'], ['dind', dot('exited', 'Running — workload exited'), 'clankerd-dind'], ['sandbox', dot('', 'Stopped (exited 0)'), 'debian:trixie'], ['worker', dot('', 'Created'), 'debian:trixie'], ['builder', dot('dead', 'Dead'), 'alpine:3.20']])
    from menus import menu, menubar, VIEW
    mb = f'<div class="NSScreen" style="min-height:250px">{menubar("View")}<div style="padding-left:140px">{menu(VIEW)}{M(1)}</div></div>'
    steps.append(('Show all machines, not only running ones', mb, [
        'The sidebar lists all machines by default (<span class="mono">ls --all</span>), so stopped and dead ones are never hidden by surprise. “Show Running Only” matches plain <span class="mono">ps</span>. ' + op('machine_ls')], None))
    return ('Why did it stop?', 'One machine is running with an exited workload, one is dead, one failed to start.', steps)

# ---------------- S08 ----------------
def settings_form(state='clean', disabled=False, m=True, err_target=False, net='default (shared)', none=False, running_name=None):
    d = 'is-disabled' if disabled else ''
    dirty = state == 'dirty'
    mk = lambda n: M(n) if m else ''
    if dirty:
        rows = [('Folder', '~/projects/scratch', '/workspace'), ('Folder', '~/datasets', '/data-ro')]
        socks = [['<span class="mono">/var/run/docker.sock</span>', '<span class="mono">/run/host-docker.sock</span>']]
    else:
        rows = [('Folder', '~/projects/scratch', '/workspace'), ('Folder', '~/Downloads/cache', '/cache')]
        socks = [['<span class="tertiary">None</span>', '']]
    if err_target:
        rows = rows + [('Folder', '~/other', '/workspace')]
    if disabled:
        rows = [(a, b, c) for a, b, c in [('Volume', 'clankerd-home', '/home/agent'), ('Volume', 'clankerd-storage', '/storage'), ('Folder', AGENT + 'clankerd', '/workspace'), ('Folder', AGENT + 'pi', '/mnt/pi'), ('Folder', AGENT + 'root/', '/mnt/root'), ('Folder', AGENT + 'root/ssh/', '/run/sandbox/ssh'), ('Folder', AGENT + 'skills', '/mnt/skills')]]
    mt = mounts(rows, ro=(1,) if dirty else (), sel=(2,) if err_target else ())
    if disabled:
        mt = mt.replace('NSTableView-bar', 'NSTableView-bar tertiary')
    top = grid([
        ('Memory:', tf('4' if dirty else ('8' if disabled else '1'), 60, d) + ' <span class="NSStepper"></span> GB' + mk(2)),
        ('CPUs:', tf('4' if dirty else 'Default (2)', 100, d if dirty or disabled else 'placeholder') + ' <span class="NSStepper"></span>'),
        ('Network:', pop('None' if none else ('team (shared)' if dirty else net), d) + mk(3)),
        ('Pull policy:', pop('Always' if dirty else 'Missing', d)),
    ])
    fixed = overview([('Fixed at creation ' + mk(1), [('Name', running_name or 'sandbox'), ('Image', '<span class="mono">' + ('ghcr.io/monai/sandbox:full' if disabled else 'debian:trixie') + '</span> ' + btn('Reimage…', d))]),
                      ('', [('Command', 'From image'), ('Environment', 'From image'), ('User · Directory', 'From image'), ('Terminal · stdin', 'Off · Off'), ('Stop signal', 'SIGTERM')])])
    return (f'{fixed}<div class="sheet-h">Editable while stopped</div>{top}<div class="sheet-h">Volumes and folders {mk(4)}</div>{mt}'
            f'<div class="sheet-h">Host sockets {mk(5)}</div>' + table(['Host socket', 'Guest path'], socks) + (plusminus(dirty).replace('NSTableView-bar', 'NSTableView-bar tertiary').replace('<span class="">+</span>', '<span class="is-disabled">+</span>').replace('<span>+</span>', '<span class="is-disabled">+</span>') if disabled else plusminus(dirty)))

def applybar(msg, mark='', apply_cls='default'):
    return f'<div class="bar"><span class="secondary">{msg}</span>{SPACER}{btn("Revert")}{btn("Apply", apply_cls)}{mark}</div>'

def s08():
    steps = []
    lock = f'<div class="body"><div class="banner">{M(6)}<div style="flex:1">Stop “clankerd” to edit it.</div>{btn("Stop")}</div>{settings_form(disabled=True, running_name="clankerd")}</div>'
    steps.append(('Running: read-only', mwin('clankerd', 'running', 'Settings', lock, h=1010), [
        'Fixed fields are plain text, never enabled. To change them you create a new machine; only the image has its own operation (Reimage).',
        'Resources are disabled while running.', 'Network likewise.', 'Mounts likewise.', 'Sockets likewise.',
        'One banner explains the whole tab and offers the way out. Update of a running machine answers <b>conflict</b>.'], None))
    body = f'<div class="body">{settings_form()}</div>'
    steps.append(('Stopped: edit in place', mwin('sandbox', 'stopped', 'Settings', body, h=880), [
        'Fixed fields, stated as such.', 'Memory: the default is 1 GB.', 'At most one network per machine.', 'Add with +, remove with − or ⌫.', 'No Apply/Revert until something changes.'], None))
    body = f'<div class="body">{settings_form("dirty", m=False)}</div>' + applybar('Memory, CPUs, network, pull policy, mounts and sockets changed.' + M(2), M(3))
    body = body.replace('<span class="mono">~/datasets</span>', '<span class="mono">~/datasets</span>' + M(1))
    steps.append(('Dirty: Apply / Revert bar', mwin('sandbox', 'stopped', 'Settings', body, h=920), [
        '/cache removed, /data-ro added read-only, a socket binding added. To change a mount, remove it and add it: removals are applied first. ' + op('machine_update'),
        'Memory 4 GB, 4 CPUs, network team, pull Always. Only changed values are sent; a CPU count once set cannot be reset to “default”.',
        'Apply is the default button. Switching machine or tab with unsaved changes asks: Apply, Discard, Cancel.'], None))
    body = f'<div class="body"><div class="banner">{M(1)}<b>Changes applied.</b> They take effect at the next start.{SPACER}{btn("Start")}</div>{settings_form("dirty", m=False)}</div>'
    steps.append(('Applied', mwin('sandbox', 'stopped', 'Settings', body, h=940), [
        'The call returns an Ops result for this one target; success is shown inline and the bar disappears. ' + op('machine_update', 'machine_inspect')], None))
    body = f'<div class="body">{settings_form("dirty", m=False, err_target=True)}</div>' + applybar('<span class="error-message">Two mounts use the guest path /workspace.</span>' + M(1), apply_cls='is-disabled')
    steps.append(('Edge: duplicate guest path', mwin('sandbox', 'stopped', 'Settings', body, h=940), [
        'Caught before sending (<b>invalid_parameter</b> otherwise). The same check covers a volume mounted twice and a guest path of “/”.'], None))
    a = alert_sheet('Couldn’t save changes to “sandbox”', 'The machine is running. Stop it, then apply again. Your edits are kept.', [btn('Cancel'), btn('Stop and Apply', 'default') + M(1)])
    steps.append(('Edge: started elsewhere while editing', mwin('sandbox', 'running', 'Settings', f'<div class="body">{settings_form("dirty", m=False)}</div>', overlay=a, h=940), [
        '<b>conflict</b> because an agent started it. The dirty form is preserved. ' + op('machine_stop', 'machine_update')], None))
    body = f'<div class="body">{settings_form(m=False, none=True)}<div class="help">No network: no addresses, works without the network helper.{M(1)}</div></div>' + applybar('Network changed.', M(2))
    steps.append(('Variant: no network', mwin('sandbox', 'stopped', 'Settings', body, h=900), [
        '“None” in the network pop-up is <span class="mono">--network none</span>.', 'Apply. ' + op('machine_update')], None))
    return ('Change a stopped machine', 'More memory and CPUs, different mounts, a socket, another pull policy or network.', steps)

# ---------------- S09 ----------------
def s09():
    steps = []
    ov = lambda st, extra='': '<div class="body">' + extra + overview([('State', [('Status', st)]), ('Image', [('Reference', '<span class="mono">debian:trixie</span>'), ('Image ID', '<span class="mono">9c1e44a07b2f</span>')]), ('Mounts', [('/workspace', '<span class="mono">~/projects/scratch</span>'), ('/data-ro', '<span class="mono">~/datasets</span>')])]) + '</div>'
    steps.append(('Stop first', mwin('sandbox', 'running', 'Overview', ov(dot('running', 'Running')), mark_btn=M(1)), [
        'Reimage is disabled while running (it would answer <b>conflict</b>), so stop first. ' + op('machine_stop')], None))
    def reimg(prog=False):
        inner = '<h3>Reimage “sandbox”</h3>' + grid([('New image:', f'<span class="NSComboBox" style="width:280px">debian:trixie</span>' + M(1)), ('', check('Pull the newest version first', True) + ('' if prog else M(2)))], 90)
        inner += table(['Kept', 'Replaced'], [['Volumes and their contents', 'Root disk: packages, files outside mounts'], ['Folder mounts and sockets', 'Image defaults, re-read from the new image'], ['CPUs, memory, network, pull policy', ''], ['Your command, env, user overrides', '']]) + ('' if prog else M(3))
        if prog:
            inner += '<p class="secondary" style="margin-top:10px">Pulling debian:trixie…</p><div class="NSProgressIndicator indeterminate" style="width:100%"></div>' + M(2) + helptext('No progress is reported and this can’t be cancelled.') + buttons(btn('Run in Background'))
        else:
            inner += buttons(btn('Cancel'), btn('Reimage', 'destructive') + M(4))
        return sheet(inner, 520)
    steps.append(('Machine ▸ Reimage…', mwin('sandbox', 'stopped', 'Overview', ov(dot('', 'Stopped (exited 0)')), overlay=reimg()), [
        'Defaults to the current reference: the usual upgrade.',
        'On by default. Reimage follows the saved pull policy, and “missing” would reuse the cached image, so the app pulls explicitly. ' + op('image_pull'),
        'The two columns say exactly what survives. Root disk size is not configurable; keep data in volumes.',
        'Destructive (root disk is discarded), so it is not the default button; Return does nothing here and Esc cancels.'], None))
    steps.append(('Pulling', mwin('sandbox', 'stopped', 'Overview', ov(dot('', 'Stopped (exited 0)')), overlay=reimg(True)), [
        'Same sheet, controls replaced by progress. ' + op('image_pull'), 'Indeterminate; other image operations wait.'], None))
    done = f'<div class="banner">{M(1)}<b>Reimaged.</b> Volumes and mounts were kept.{SPACER}{btn("Start", "default")}{M(2)}</div>'
    steps.append(('Reimaged', mwin('sandbox', 'stopped', 'Overview', ov(dot('', 'Stopped (exited 0)'), done)), [
        'New image ID. ' + op('machine_reimage', 'machine_inspect'), 'Start is offered, not automatic.'], None))
    steps.append(('Start', mwin('sandbox', 'running', 'Overview', ov(dot('running', 'Running')), marks={'sandbox': M(1)}), ['Running on the new image with the old data. ' + op('machine_start')], None))
    a = alert_sheet('Couldn’t pull debian:trixie', 'The registry can’t be reached. “sandbox” was not changed.', [btn('OK'), btn('Try Again', 'default') + M(1)])
    steps.append(('Edge: pull fails', mwin('sandbox', 'stopped', 'Overview', ov(dot('', 'Stopped (exited 0)')), overlay=a), ['<b>unavailable</b>. Nothing is replaced until the image is present. ' + op('image_pull')], None))
    return ('Upgrade the image, keep my data', 'Stop, pull a newer debian:trixie, reimage, start.', steps)

# ---------------- S10 ----------------
NETS = [['default', 'shared', '192.168.64.0/24', 'automatic', 'clankerd, dind, sandbox, builder'], ['lab', 'host-only', '192.168.120.0/24', 'fd42:1::/64', '—'], ['lan', 'bridged (en0)', '—', '—', '—'], ['team', 'shared', 'automatic', 'automatic', 'worker']]

def net_content(sel=None, detail='', rows=None):
    rows = NETS if rows is None else rows
    t = table(['Name', 'Mode', 'IPv4', 'IPv6', 'Members'], rows, () if sel is None else (sel,))
    return f'<div class="body">{t}{plusminus(sel is not None)}<div style="margin-top:14px">{detail}</div></div>'

def net_detail(name, mode, v4, v6, members, extra=''):
    mem = table(['Machine', 'Status', 'IPv4'], members) if members else '<span class="secondary">No machines use this network.</span>'
    return f'<div class="NSBox-title">{name}</div><div class="NSBox-content">{grid([("Mode:", mode), ("IPv4 subnet:", v4), ("IPv6 subnet:", v6)], 100)}<div class="sheet-h">Members</div>{mem}{extra}</div>'

def netform(name, mode, bridged=False, v4='', v6='', marks=True, warn=False):
    m = lambda n: M(n) if marks else ''
    rows = [('Name:', tf(name, 240, 'is-focused') + m(1)),
            ('Mode:', radio('Shared — machines reach each other and the internet (NAT)', mode == 'shared') + '<br>' + radio('Host-only — machines and this Mac only', mode == 'host') + '<br>' + radio('Bridged — machines join your LAN', bridged) + m(2))]
    if bridged:
        rows.append(('Interface:', pop('en0 (Wi-Fi)') + m(3) + helptext('Subnets come from your LAN’s router.')))
    else:
        rows.append(('IPv4 subnet:', tf(v4 or 'Automatic', 220, '' if v4 else 'placeholder') + m(3) + helptext('Private range, /8 to /30.')))
        rows.append(('IPv6 subnet:', tf(v6 or 'Automatic', 220, '' if v6 else 'placeholder') + helptext('A /64 in fd00::/8.') + ('<div class="banner" style="margin-top:6px">' + M(4) + 'A chosen IPv6 subnet on a host-only network can be saved, but machines on it fail to start.</div>' if warn else '')))
    return grid(rows, 100)

def s10():
    NOWORKER = machines(worker=None)
    steps = []
    content = net_content(None, '', NETS[:1]).replace('</table>', '</table>', 1)
    steps.append(('Networks', rwin('Networks', ms=NOWORKER, content=content, sub='1 network', marks={'Networks': M(1)}), ['Resource sections show a table; + or File ▸ New Network… opens the assistant. ' + op('network_ls') + ' Members are derived from each machine’s configuration. ' + op('machine_ls', 'machine_inspect')], None))
    g = gallery(tile('Blank', 'Choose a mode', True, '+', M(1)), tile('Isolated lab', 'host-only template', False, 'net'))
    steps.append(('New Network: choose', rwin('Networks', ms=NOWORKER, content=content, overlay=assistant(1, 'New network', g, back=False, w=640)), ['Same three steps as for machines. Network templates appear in step 1. ' + beyond('templates')], None))
    steps.append(('Configure “team” (shared)', rwin('Networks', ms=NOWORKER, content=content, overlay=assistant(2, 'Configure network', netform('team', 'shared'), w=640)), [
        'Letters, digits, _ . - ; “none” is reserved.', 'Shared is the default mode. Networks can’t be edited later.', 'Automatic subnets are picked at first start.'], None))
    steps.append(('Configure “lab” with chosen subnets', rwin('Networks', ms=NOWORKER, content=content, overlay=assistant(2, 'Configure network', netform('lab', 'host', v4='192.168.120.0/24', v6='fd42:1::/64', warn=True), w=640)), [
        'The sample lab network.', 'Host-only.', 'Alignment and RFC 1918 are validated as you type (<b>invalid_parameter</b> otherwise). Whether the subnet is free is only checked at start, and the error then names the user.',
        'Contract limit shown before saving: a chosen IPv6 subnet on host-only fails at start. Use Shared, or leave IPv6 Automatic.'], None))
    steps.append(('Configure “lan” (bridged)', rwin('Networks', ms=NOWORKER, content=content, overlay=assistant(2, 'Configure network', netform('lan', 'bridged', bridged=True), w=640)), [
        'Fields depend on the mode: subnet fields disappear for Bridged.', 'Bridged appears only as a mode, never as “shared”.',
        'Interface list comes from the helper’s XPC List request, which neither CLI nor MCP exposes. An inactive interface fails at start with <b>unavailable</b>. ' + beyond('interface list')], None))
    rv = f'<div class="NSTextView cmd" style="height:90px">vmctl network create --mode host-only --subnet 192.168.120.0/24 --subnet fd42:1::/64 lab</div>{M(1)}'
    steps.append(('Review and create', rwin('Networks', ms=NOWORKER, content=content, overlay=assistant(3, 'Review', rv, 'Create', w=640)), ['One call. “Name already exists” comes back as <b>conflict</b> and returns to step 2. ' + op('network_create')], None))
    det = net_detail('team', 'Shared', 'automatic', 'automatic', [['worker', dot('', 'Created'), '—']])
    steps.append(('Network detail with members', rwin('Networks', net_content(3, det + M(1)), '4 networks', h=660), ['worker was then created with network team. Selecting a row shows its detail below the table; double-click a member to open the machine. ' + op('network_inspect', 'machine_inspect')], None))
    ov = '<div class="body">' + overview([
        ('State', [('Status', dot('running', 'Running'))]),
        ('Addresses', [('IPv4 (eth0)', f'<span class="mono">192.168.64.5/24</span> {btn("Copy")}{M(1)}'), ('IPv6 (eth0)', '<span class="mono">fd9a:12::5/64</span> ' + btn('Copy')), ('IPv4 / IPv6', 'default route · local')]),
        ('Routes', [('default', '<span class="mono">via 192.168.64.1 dev eth0</span>'), ('192.168.64.0/24', '<span class="mono">dev eth0</span>'), ('', M(2))]),
        ('DNS', [('Servers', '<span class="mono">192.168.64.1</span>'), ('Search', '—')])]) + '</div>'
    steps.append(('A machine’s addresses', mwin('clankerd', 'running', 'Overview', ov), [
        'Copy puts the bare address on the pasteboard (no /24), the usual need for host tools.',
        'network_status exists only while running with a network; addresses can lag a few seconds after start. No port publishing: connect to this address. ' + op('machine_inspect')], None))
    conf = alert_sheet('Delete network “team”?', 'Machines can no longer be attached to it.', [btn('Cancel', 'default'), btn('Delete', 'destructive') + M(1)], critical=True)
    steps.append(('Delete a network', rwin('Networks', net_content(3, det), overlay=conf, h=660), ['⌘⌫ or Edit ▸ Delete. Cancel is default.'], None))
    a = alert_sheet('Couldn’t delete “team”', 'The virtual network is in use by worker. Move or remove that machine first.', [btn('Show worker') + M(1), btn('OK', 'default')])
    steps.append(('In use', rwin('Networks', net_content(3, det), overlay=a, h=660), ['<b>conflict</b>, whether worker is running or not. “default” can be deleted when unused and is recreated on demand. ' + op('network_rm')], None))
    return ('Connect machines on a network', 'Create team, lab and lan; see members; copy a machine’s IPv4; try deleting a network in use.', steps)

# ---------------- S11 ----------------
VOLS = [['clankerd-home', '16 GB', 'clankerd'], ['clankerd-storage', '16 GB', 'clankerd'], ['data', '32 GB', 'worker'], ['dind-data', '16 GB', 'dind']]

def vol_content(sel=None, rows=VOLS):
    det = ''
    if sel is not None:
        n, s, u = rows[sel]
        um = table(['Machine', 'Status', 'Mounted at'], [[u, dot('', 'Created'), '/data']]) if u != '—' else '<span class="secondary">Not used by any machine.</span>'
        det = f'<div class="NSBox-title">{n}</div><div class="NSBox-content">{grid([("Capacity:", s), ("Disk file:", "<span class=mono>~/Library/Application Support/clankerd/volumes/" + n + "</span>"), ("Created:", "12 Dec 2026")], 90)}<div class="sheet-h">Used by</div>{um}</div>'
    return f'<div class="body">{table(["Name", "Capacity", "Used by"], rows, () if sel is None else (sel,))}{plusminus(sel is not None)}<div style="margin-top:14px">{det}</div></div>'

def s11():
    steps = []
    rows = [VOLS[0], VOLS[1], VOLS[3]]
    steps.append(('Volumes', rwin('Volumes', vol_content(None, rows), '3 volumes', marks={'Volumes': M(1)}), ['Capacity is the sparse disk’s maximum; clankerd reports no used space. “Used by” is derived from all machines’ mounts. ' + op('volume_ls', 'machine_ls', 'machine_inspect')], None))
    body = grid([('Name:', tf('data', 240, 'is-focused') + M(1)), ('Capacity:', tf('32', 70) + ' <span class="NSStepper"></span> ' + pop('GB') + M(2) + helptext('Default 16 GB, minimum 1 MB. Sparse: uses disk space as it fills. Can’t be resized. 1 GB = 1024³ bytes.'))], 90)
    steps.append(('New Volume: configure', rwin('Volumes', vol_content(None, rows), overlay=assistant(2, 'Configure volume', body, w=600)), [
        'Assistant step 2 (step 1 offers Blank or a volume template such as “Workspace 32 GB”). Same name rule as machines.', 'Integer plus unit; fractions are not accepted by clankerd.'], None))
    rv = f'<div class="NSTextView cmd" style="height:50px">vmctl volume create --size 32G data</div>{M(1)}'
    steps.append(('Review', rwin('Volumes', vol_content(None, rows), overlay=assistant(3, 'Review', rv, 'Create', w=600)), ['A name that exists is <b>conflict</b> (“volume already exists”). ' + op('volume_create')], None))
    steps.append(('Detail and users', rwin('Volumes', vol_content(2).replace('Used by</div>', 'Used by ' + M(1) + '</div>'), '4 volumes', h=660), ['Later, after data:/data was added to worker: capacity, disk file and users. ' + op('volume_inspect')], None))
    conf = alert_sheet('Delete volume “data”?', 'All files in this volume are deleted. You can’t undo this.', [btn('Cancel', 'default') + M(1), btn('Delete', 'destructive') + M(2)], critical=True)
    steps.append(('Confirm data loss', rwin('Volumes', vol_content(2), overlay=conf, h=660), ['Cancel is the default.', 'There is no force and no trash. ' + op('volume_rm')], None))
    a = alert_sheet('Couldn’t delete “data”', 'Volume “data” is in use by machine worker. Remove the machine first; a stopped machine counts too.', [btn('Show worker') + M(1), btn('OK', 'default')])
    steps.append(('In use', rwin('Volumes', vol_content(2), overlay=a, h=660), ['<b>conflict</b>. The app could grey Delete instead, but the list may be stale, so it asks clankerd and explains. ' + op('volume_rm')], None))
    return ('Manage volumes', 'Create data (32 GB), see who uses it, delete it.', steps)
