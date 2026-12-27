"""Stories S12-S17."""
import re
from lib import *
from menus import menu, menubar, machine_items, VIEW, D
from s_a import CL_OVERVIEW, dot, mounts, basics, ADV_CLOSED
from s_b import net_content, net_detail, netform, vol_content, VOLS, NETS

# ---------------- S12 ----------------
IMGS = [['ghcr.io/monai/sandbox:full', '7a3b0f19c2d4', '2.1 GB'], ['localhost:5001/clankerd-dind', 'e05c9a7716bb', '640 MB'],
        ['debian:trixie', '9c1e44a07b2f', '49 MB'], ['debian:latest', '9c1e44a07b2f', '49 MB'], ['alpine:3.20', '31d8e0c4aa57', '4 MB']]

def img_content(sel=(), banner='', rows=IMGS):
    return f'<div class="body">{banner}{table(["Reference", "Image ID", "Size (compressed)"], rows, sel)}{plusminus(bool(sel))}<div class="help" style="margin-top:8px">One row per reference. Removing an image doesn’t affect existing machines.</div></div>'

def s12():
    steps = []
    rows = [IMGS[0], IMGS[1], IMGS[3], IMGS[4]]
    steps.append(('Images', rwin('Images', img_content(rows=IMGS), '4 images', marks={'Images': M(1)}), [
        'Same ID on two rows = one image with two references (debian:latest is extra sample data for this story). Size is the sum of compressed layers, not disk use. ' + op('image_ls')], None))
    sh = sheet('<h3>Pull Image</h3>' + grid([('Reference:', tf('debian:trixie', 280, 'is-focused') + M(1) + helptext('linux/arm64. Public images only: no registry login.'))], 90) + buttons(btn('Cancel'), btn('Pull', 'default') + M(2)), 460)
    steps.append(('File ▸ Pull Image…', rwin('Images', img_content(rows=rows), overlay=sh), [
        'Plain-HTTP registries are listed in Settings (S16).', 'Pull always contacts the registry, so it also updates a moving tag. A one-field sheet, not the assistant: nothing to configure or review.'], None))
    pend = [['debian:trixie <span class="secondary">pulling…</span>', '—', '—']]
    banner = f'<div class="banner">{M(1)}<div style="flex:1">Pulling debian:trixie… No progress available; can’t be cancelled.<div class="NSProgressIndicator indeterminate" style="width:100%;margin-top:6px"></div></div></div>'
    steps.append(('Pull in progress', rwin('Images', img_content(banner=banner, rows=pend + rows), 'Pulling…'), ['Non-modal: the rest of the app stays usable. ' + op('image_pull')], None))
    conf_wait = sheet(f'<h3>Waiting to remove alpine:3.20</h3><div class="row"><div class="NSProgressIndicator spinner"></div>Waiting for the pull of debian:trixie to finish.{M(1)}</div>' + helptext('clankerd locks the image cache during a pull. Listing, removing, pulling and creating machines wait.') + buttons(btn('OK', 'default')), 440)
    steps.append(('Other image operations wait', rwin('Images', img_content((3,), banner, pend + rows), 'Pulling…', overlay=conf_wait, h=660), [
        'The call blocks and does not fail. The app queues it and says why; refresh of this table pauses and shows the last listing. ' + op('image_rm', 'image_ls')], None))
    c = alert_sheet('Remove “debian:latest”?', 'Only this reference is removed. The image stays, also named debian:trixie. Existing machines are not affected.', [btn('Cancel', 'default'), btn('Remove', 'destructive') + M(1)])
    steps.append(('Remove one reference', rwin('Images', img_content((3,)), overlay=c), ['Select a row, ⌘⌫. ' + op('image_rm')], None))
    f = sheet('<h3>Remove by image ID</h3>' + grid([('Image ID:', tf('9c1e44a07b2f', 200) + M(1)), ('', '<span class="secondary">debian:trixie, debian:latest</span>')], 90) + buttons(btn('Cancel'), btn('Remove', 'destructive')), 420)
    steps.append(('Remove the whole image', rwin('Images', img_content((2, 3)), overlay=f), ['Selecting both rows (or one row ▸ context menu ▸ Remove Image and All References) targets the ID.'], None))
    a = alert_sheet('Couldn’t remove image 9c1e44a07b2f', 'It has several references: debian:trixie, debian:latest.', [btn('Cancel', 'default'), btn('Force Remove', 'destructive') + M(1)], critical=True)
    steps.append(('Conflict, then force', rwin('Images', img_content((2, 3)), overlay=a), ['<b>conflict</b> without force; Force Remove repeats the call with <span class="mono">force</span>. An unknown reference is <b>not_found</b> and just refreshes the list. ' + op('image_rm')], None))
    return ('Manage images', 'Pull, list, remove a reference, force-remove an ID with several references.', steps)

# ---------------- S13 ----------------
def tpl_gallery(sel=None, items=None, marks=None):
    marks = marks or {}
    items = items or [('Machines', [('Agent sandbox', 'sandbox:full · 8 GB', 'tpl'), ('Debian scratch', 'debian:trixie', 'tpl')]),
                      ('Networks', [('Isolated lab', 'host-only', 'net')]), ('Volumes', [('Workspace 32 GB', '32 GB', 'vol')])]
    out = '<div class="body">'
    for title, tiles in items:
        out += f'<div class="sheet-h">{title}</div>' + (gallery(*[tile(n, k, n == sel, i, marks.get(n, '')) for n, k, i in tiles]) if tiles else '<span class="secondary">None yet</span>')
    return out + '</div>'

def newkind(kind):
    return sheet('<h3>New Template ' + M(1) + '</h3>' + gallery(tile('Machine', 'preset for create', kind == 'm', 'tpl'), tile('Network', 'mode, subnets', kind == 'n', 'net'), tile('Volume', 'size', kind == 'v', 'vol')) + buttons(btn('Cancel'), btn('Continue', 'default')), 520)

def editor(title, form, dirty=False, mark=''):
    head = f'<div class="row" style="margin-bottom:10px">{btn("‹ All Templates")}<b>{title}</b></div>'
    bar = f'<div class="bar"><span class="secondary">Unsaved changes to template</span>{SPACER}{btn("Revert")}{btn("Apply", "default")}{mark}</div>' if dirty else ''
    return f'<div class="body">{head}{form}</div>{bar}'

def s13():
    steps = []
    none = [('Machines', [('Agent sandbox', 'sandbox:full · 8 GB', 'tpl')]), ('Networks', []), ('Volumes', [])]
    steps.append(('All Templates', rwin('All Templates', tpl_gallery(items=none), '1 template', marks={'All Templates': M(1)}), ['A gallery (NSCollectionView) grouped by kind. The + pull-down has New Template…. Nothing here touches clankerd. ' + beyond('templates')], None))
    steps.append(('New template: choose kind', rwin('All Templates', tpl_gallery(items=none), overlay=newkind('v')), ['The assistant’s first step, choosing a kind. ' + beyond('templates')], None))
    vf = grid([('Template name:', tf('Workspace 32 GB', 260, 'is-focused')), ('Name pattern:', tf('workspace-{n}', 200) + M(1)), ('Capacity:', tf('32', 70) + ' <span class="NSStepper"></span> ' + pop('GB'))], 120)
    steps.append(('Volume template', rwin('All Templates', tpl_gallery(items=none), overlay=assistant(2, 'Volume template', vf, 'Save', w=620)), ['The volume form plus a name pattern; {n} is the only variable. ' + beyond('volume template')], None))
    nf = netform('lab-{n}', 'host', v4='192.168.120.0/24', marks=False).replace('Name:</span>', 'Name pattern:</span>')
    steps.append(('Network template', rwin('All Templates', tpl_gallery(items=none), overlay=assistant(2, 'Network template “Isolated lab”', grid([('Template name:', tf('Isolated lab', 260))], 100) + '<div style="height:8px"></div>' + nf + M(1), 'Save', w=640), h=660), [
        'Same controls as New Network, so nothing new to learn. A fixed subnet means only one network from this template can run at a time. ' + beyond('network template')], None))
    rows = [('Volume', 'template: Workspace 32 GB', '/work')]
    mf = grid([('Template name:', tf('Debian scratch', 260, 'is-focused'))], 140) + '<div style="height:8px"></div>' + basics(name='sandbox-{n}', image='debian:trixie', mem='1', after=True, net='template: Isolated lab', marks=(M(1), '', '')).replace('Name:', 'Name pattern:') + '<div class="sheet-h">Volumes and folders</div>' + mounts(rows) + M(2) + ADV_CLOSED
    steps.append(('Machine template referencing both', rwin('All Templates', tpl_gallery(), overlay=assistant(2, 'Machine template', mf, 'Save', w=740), h=760), [
        'The create form, with Name replaced by a pattern. Network points at a network template.',
        'The mount points at a volume template. Each is created on use only if a resource with the expanded name is missing. ' + beyond('machine template')], None))
    steps.append(('Result', rwin('All Templates', tpl_gallery('Debian scratch', marks={'Debian scratch': M(1)}), '4 templates'), ['Four templates. Double-click edits; the context menu offers Create from Template, Edit, Duplicate, Rename, Delete. ' + beyond('templates')], None))
    ef = basics(name='sandbox-{n}', image='debian:trixie', mem='2', after=True, net='template: Isolated lab').replace('Name:', 'Name pattern:') + '<div class="sheet-h">Volumes and folders</div>' + mounts(rows) + ADV_CLOSED
    steps.append(('Edit in place', rwin('All Templates', editor('Debian scratch', ef, True, M(1)), h=700), [
        'Editing replaces the gallery with the same form, edited in place with the same Apply / Revert bar as a machine’s Settings tab. Machines already made from it don’t change. ' + beyond('templates')], None))
    ctx = f'<div style="position:absolute;left:470px;top:200px">{menu([("Create from Template",), ("Edit",), ("Duplicate", "", "is-selected"), ("Rename",), "-", ("Delete",)])}{M(1)}</div>'
    steps.append(('Context menu', rwin('All Templates', tpl_gallery('Debian scratch'), overlay=ctx), ['Right-click a tile. Delete is also Edit ▸ Delete (⌘⌫). ' + beyond('templates')], None))
    dup = [('Machines', [('Agent sandbox', 'sandbox:full · 8 GB', 'tpl'), ('Debian scratch', 'debian:trixie', 'tpl'), ('Debian scratch copy', 'debian:trixie', 'tpl')]), ('Networks', [('Isolated lab', 'host-only', 'net')]), ('Volumes', [('Workspace 32 GB', '32 GB', 'vol')])]
    steps.append(('Duplicate and rename', rwin('All Templates', tpl_gallery('Debian scratch copy', dup, {'Debian scratch copy': M(1)})), ['Duplicate adds “… copy” with its name selected for renaming inline (Return, as in Finder). ' + beyond('templates')], None))
    d = alert_sheet('Delete template “Debian scratch copy”?', 'Machines, volumes and networks made from it are not affected.', [btn('Cancel', 'default'), btn('Delete', 'destructive') + M(1)])
    steps.append(('Delete', rwin('All Templates', tpl_gallery('Debian scratch copy', dup), overlay=d), ['Deleting a volume or network template that a machine template references is refused with the referrer’s name. ' + beyond('templates')], None))
    det = net_detail('lab', 'Host-only', '192.168.120.0/24', 'fd42:1::/64', [])
    s = sheet('<h3>Save “lab” as a Template</h3>' + grid([('Template name:', tf('Isolated lab 2', 240, 'is-focused')), ('Name pattern:', tf('lab-{n}', 180) + M(1))], 110) + helptext('Saves mode and subnets.') + buttons(btn('Cancel'), btn('Save', 'default') + M(2)), 460)
    steps.append(('Save as Template from a network', rwin('Networks', net_content(1, det), overlay=s, h=660), [
        'Network row ▸ context menu ▸ Save as Template…. Reads the network. ' + op('network_inspect') + ' ' + beyond('templates'), 'Volumes and machines offer the same command.'], None))
    return ('Manage templates', 'Create a volume, a network and a machine template referencing both; edit, duplicate, delete; save one from a network.', steps)

# ---------------- S14 ----------------
def multi(ms, sel, body, overlay='', title='3 machines', h=620, marks=None):
    return window(toolbar(title, 'selected', None, None, extra='<span class="NSToolbarItem">▶ Start</span><span class="NSToolbarItem">■ Stop</span>'), sidebar(ms, sel, marks), body, overlay, h)

def result_sheet(title, rows, btns):
    return sheet(f'<h3>{title}</h3>' + table(['Machine', 'Result'], rows) + buttons(*btns), 520)

def summary(names):
    rows = [[n, s] for n, s in names]
    return f'<div class="body"><div class="NSTableView-empty" style="min-height:90px"><h3>{len(names)} Machines Selected</h3></div>{table(["Name", "Status"], rows)}</div>'

def s14():
    steps = []
    sel = ('clankerd', 'dind', 'worker')
    ms = machines(worker='running')
    body = summary([('clankerd', dot('running', 'Running')), ('dind', dot('exited', 'Running — workload exited')), ('worker', dot('running', 'Running'))])
    steps.append(('Select three machines', multi(ms, sel, body, marks={'worker': M(1)}), ['⌘-click or ⇧-click in the source list. The tabs give way to a selection summary.'], None))
    ctx = f'<div style="position:absolute;left:190px;top:110px">{menu([("Start", "⌘↩", D), ("Stop", "⌘.", "is-selected"), ("Kill",), "-", ("Open Shell", "⌃⌘T", D), ("Run Command in Machine…", "⌘E", D), ("Show Logs", "⌘L", D), "-", ("Edit…", "⌘I", D), ("Reimage…", "", D), ("Save as Template…", "", D), "-", ("Remove", "⌘⌫")])}{M(1)}</div>'
    steps.append(('Stop the selection', multi(ms, sel, body, ctx), ['Context menu = Machine menu; single-target items are disabled. ' + op('machine_stop')], None))
    rs = result_sheet('Stopped 2 of 3 machines', [['clankerd', '✓ Stopped'], ['dind', '✓ Stopped'], ['worker', '<span class="error-message">✗ No such machine. It was removed elsewhere.</span>' + M(1)]], [btn('Copy'), SPACER, btn('Done', 'default') + M(2)])
    steps.append(('Per-target results', multi(machines(clankerd='stopped', dind='stopped', worker=None), ('clankerd', 'dind'), summary([('clankerd', dot('', 'Stopped (exited 0)')), ('dind', dot('', 'Stopped (exited 0)'))]), rs, '2 machines'), [
        'An agent removed worker over MCP after it was selected: <b>not_found</b> for that target only. Batches try every target and don’t roll back.',
        'The sheet appears only when something failed. ' + op('machine_stop')], None))
    sel = ('clankerd', 'sandbox', 'builder')
    ms = machines()
    body = summary([('clankerd', dot('running', 'Running')), ('sandbox', dot('', 'Stopped (exited 0)')), ('builder', dot('dead', 'Dead'))])
    c = alert_sheet('Remove 3 machines?', 'Their root disks are deleted. Named volumes are kept. 1 is running and will not be removed unless you force it.', [btn('Cancel', 'default'), btn('Remove', 'destructive') + M(1)], critical=True, extra=check('Force: stop running machines and remove them') + M(2))
    steps.append(('Remove several', multi(ms, sel, body, c), ['⌘⌫. ' + op('machine_rm'), 'Off by default.'], None))
    rs = result_sheet('Removed 2 of 3 machines', [['sandbox', '✓ Removed'], ['builder', '✓ Removed'], ['clankerd', '<span class="error-message">✗ It is running.</span>']], [btn('Force Remove “clankerd”', 'destructive') + M(1), SPACER, btn('Done', 'default')])
    after = machines(sandbox=None, builder=None)
    steps.append(('Partial failure', multi(after, ('clankerd',), summary([('clankerd', dot('running', 'Running'))]), rs, '1 machine'), ['<b>conflict</b> for the running one. The failed targets stay selected; Force Remove retries just those. ' + op('machine_rm')], None))
    return ('Act on many at once', 'Select three machines and stop them, one fails; then remove several.', steps)

# ---------------- S15 ----------------
def s15():
    steps = []
    ms = machines(worker='running')
    ov = '<div class="body">' + overview([('State', [('Status', dot('running', 'Running'))]), ('Image', [('Reference', '<span class="mono">debian:trixie</span>')]), ('Network', [('Name', 'team')]), ('Mounts', [('/data', '<span class="mono">data</span>')])]) + '</div>'
    c = lambda on: alert_sheet('Remove “worker”?', 'It is running. Its root disk is deleted. The volume “data” is kept.', [btn('Cancel', 'default'), btn('Remove', 'destructive' if on else 'is-disabled') + M(2)], critical=True, extra=check('Force: kill the running machine', on) + M(1))
    steps.append(('Remove a running machine', mwin('worker', 'running', 'Overview', ov, ms=ms, overlay=c(False)), ['Remove (⌘⌫). Without force, clankerd answers <b>conflict</b>, so Remove stays disabled until Force is ticked.', 'Disabled until then.'], None))
    steps.append(('Force', mwin('worker', 'running', 'Overview', ov, ms=ms, overlay=c(True)), ['Ticking Force is the explicit second decision. A machine that is still starting can’t be removed even with force. ' + op('machine_rm'), 'Remove with <span class="mono">force</span>.'], None))
    rows = VOLS[:2] + [['data', '32 GB', '—'], VOLS[3]]
    ban = f'<div class="banner" style="margin:12px 20px 0">{M(1)}Removed “worker”. Kept volume “data”. {btn("Show Volume")}</div>'
    steps.append(('The named volume is still there', rwin('Volumes', ban + vol_content(2, rows), ms=machines(worker=None), h=680), ['The reminder links to what was kept. Named volumes are never removed with a machine. ' + op('volume_ls')], None))
    a = alert_sheet('Delete volume “data”?', 'All files in this volume are deleted. You can’t undo this.', [btn('Cancel', 'default'), btn('Delete', 'destructive') + M(1)], critical=True)
    steps.append(('Delete the volume', rwin('Volumes', vol_content(2, rows), ms=machines(worker=None), overlay=a, h=660), ['Now unused. ' + op('volume_rm')], None))
    det = net_detail('team', 'Shared', '192.168.65.0/24', 'fd9a:13::/64', [])
    a = alert_sheet('Delete network “team”?', 'No machines use it.', [btn('Cancel', 'default'), btn('Delete', 'destructive') + M(1)])
    steps.append(('Delete the network', rwin('Networks', net_content(3, det, NETS[:3] + [['team', 'shared', '192.168.65.0/24', 'fd9a:13::/64', '—']]), ms=machines(worker=None), overlay=a, h=660), ['Now unused. ' + op('network_rm')], None))
    a = alert_sheet('Remove image “debian:trixie”?', 'The machine “sandbox” was made from it and keeps working. Creating from debian:trixie will download it again.', [btn('Cancel', 'default'), btn('Remove', 'destructive') + M(1)])
    steps.append(('Remove the image', rwin('Images', img_content((2,), rows=IMGS[:3] + IMGS[4:]), ms=machines(worker=None), overlay=a), ['Allowed although a machine was made from it. ' + op('image_rm')], None))
    return ('Clean up', 'Force-remove a running machine, then its volume, network and image.', steps)

# ---------------- S16 ----------------
def settings(pane, body, overlay='', h=420):
    tabs = ''.join(f'<span class="NSToolbarItem {"is-selected" if p == pane else ""}">{p}</span>' for p in ('General', 'Storage', 'Registries', 'Network Helper'))
    return f'<div class="NSWindow" style="width:700px;height:{h}px"><div class="NSToolbar"><span class="traffic-lights"><i></i><i></i><i></i></span>{tabs}</div><div class="content">{body}</div>{overlay}</div>'

def s16():
    steps = []
    g = grid([('Refresh every:', pop('2 seconds') + M(1) + helptext('Also on window focus and ⌘R.')),
              ('vmspawn:', tf('Bundled with the app', 320, 'placeholder') + ' ' + btn('Choose…') + M(2) + helptext('<span class="mono">--vmspawn</span> · CLANKERD_VMSPAWN')),
              ('Guest environment:', tf('Bundled with the app', 320, 'placeholder') + ' ' + btn('Choose…') + M(3) + helptext('<span class="mono">--guest-management-environment-source</span>'))], 130)
    steps.append(('Settings ▸ General (⌘,)', settings('General', g), [
        'How often the app re-lists. ' + beyond('refresh interval'),
        'Leave empty to use the copy inside the app bundle. Needed for the hypervisor entitlement. ' + beyond('app setting for a global option'),
        'Folder with the guest management environment. The Linux-only test backend (<span class="mono">--dev-guestd</span>) has no setting; version, help and --describe-contract are CLI concerns, with the version in About.'], None))
    s = grid([('State:', tf('~/Library/Application Support/clankerd', 360, 'placeholder') + ' ' + btn('Choose…') + M(1) + helptext('<span class="mono">--state-dir</span>. Use the same folder as your CLI and MCP server, or the app won’t see their machines.')),
              ('Cache:', tf('~/Library/Caches/clankerd', 360, 'placeholder') + ' ' + btn('Choose…') + M(2) + helptext('<span class="mono">--cache-dir</span>')),
              ('Runtime:', tf('$TMPDIR/clankerd-501', 360, 'placeholder') + ' ' + btn('Choose…') + M(3) + helptext('<span class="mono">--runtime-dir</span>. Keep it short: it holds Unix sockets.'))], 80)
    steps.append(('Settings ▸ Storage', settings('Storage', s), [
        'Empty means the default shown. Changing it reopens the engine and reloads the sidebar; machines in the old folder keep running.',
        'With a custom state folder, cache and runtime default to subfolders of it.',
        'The app doesn’t see variables set in your shell (CLANKERD_*), so they are set here.'], None))
    r = table(['Registry (plain HTTP)'], [['<span class="mono">localhost:5001</span>']], (0,)) + plusminus() + M(1) + helptext('<span class="mono">--insecure-registry HOST:PORT</span>. Needed for localhost:5001/clankerd-dind. Pulls are anonymous.')
    steps.append(('Settings ▸ Registries', settings('Registries', r), ['Settings take effect immediately: no OK button (macOS Settings pattern). The CLI and MCP server need their own flag.'], None))
    def helper(status, btns, note):
        return grid([('Status:', status), ('Service:', '<span class="mono">io.clankerd.network</span>'), ('Log:', '<span class="mono">/var/log/clankerd-network.log</span> ' + btn('Open in Console')), ('', btns + helptext(note))], 80)
    steps.append(('Settings ▸ Network Helper: not installed', settings('Network Helper', helper(dot('error', 'Not installed') + M(1), btn('Install…', 'default') + M(2), 'Asks for an administrator password. Without it, only machines with network “none” start.')), [
        'This whole pane is outside the contract; today it is done with CMake targets. ' + beyond('helper management'), 'Same flow as S01.'], None))
    inst = helper(dot('running', 'Running') + M(1), btn('Update…') + ' ' + btn('Restart…') + M(2) + ' ' + btn('Uninstall…', 'destructive') + M(3), 'Stop machines before updating. Restart or removal cuts networking of running machines until they are stopped and started.')
    steps.append(('Installed', settings('Network Helper', inst), ['Status from launchd. There is no version or health query, so “Running” is all the app can promise. ' + beyond('helper status'), 'Admin prompt. ' + beyond('helper restart'), 'Admin prompt. ' + beyond('helper uninstall')], None))
    a = alert_sheet('Restart the network helper?', 'clankerd and dind are running. They lose networking until you stop and start them.', [btn('Cancel', 'default'), btn('Restart', 'destructive') + M(1)], critical=True)
    steps.append(('Restart warning', settings('Network Helper', re.sub(r'<span class="wf-mark inline">\d</span>', '', inst), a), ['Names the affected machines. ' + op('machine_ls') + ' ' + beyond('helper restart')], None))
    a = alert_sheet('Uninstall the network helper?', 'Running machines lose networking. Machines with a network won’t start until it is installed again.', [btn('Cancel', 'default'), btn('Uninstall', 'destructive') + M(1)], critical=True)
    steps.append(('Uninstall warning', settings('Network Helper', re.sub(r'<span class="wf-mark inline">\d</span>', '', inst), a), ['Followed by the system password prompt. ' + beyond('helper uninstall')], None))
    return ('Settings', 'Directories, insecure registries, helper binaries, the network helper and refresh interval.', steps)

# ---------------- S17 ----------------
def s17():
    steps = []
    ov = lambda st: f'<div class="body">{CL_OVERVIEW(st)}</div>'
    steps.append(('Before', mwin('clankerd', 'running', 'Overview', ov(dot('running', 'Running')), h=660, marks={'sandbox': M(1)}), ['sandbox is stopped. The app re-lists every 2 s and when the window becomes key. ' + op('machine_ls')], None))
    steps.append(('An agent starts and another is killed', mwin('clankerd', 'running', 'Overview', ov(dot('running', 'Running')), ms=machines(sandbox='running', dind='stopped'), h=660, marks={'sandbox': M(1), 'dind': M(2)}), [
        '<span class="mono">vmctl machine start sandbox</span> in a terminal: the row moves to Running without stealing selection or scrolling.',
        'MCP <span class="mono">machine_kill</span> on dind: it moves to Stopped (exited 137). No notification or animation beyond the move. ' + op('machine_ls', 'machine_inspect')], None))
    a = alert_sheet('Couldn’t start “sandbox”', 'It is already running. The list has been refreshed.', [btn('OK', 'default') + M(1)])
    steps.append(('Edge: acting on stale state', mwin('sandbox', 'running', 'Overview', '', overlay=a), ['Start pressed just before the refresh: <b>conflict</b>, mapped to plain words, then an immediate reload. ' + op('machine_start', 'machine_ls')], None))
    mb = f'<div class="NSScreen" style="min-height:260px">{menubar("View")}<div style="padding-left:140px">{menu([(x[0], x[1], 'is-selected') if x[0] == 'Reload' else x for x in VIEW])}{M(1)}</div></div>'
    steps.append(('View ▸ Reload (⌘R)', mb, ['Forces a re-list, a liveness check and, on a Log, a new snapshot. ' + op('machine_ls')], None))
    ms = machines(clankerd='dead')
    b = f'<div class="body"><div class="banner is-error">{M(1)}<div style="flex:1"><b>Dead.</b> The machine’s process is gone.</div>{btn("Show Log")}{btn("Start")}</div>{CL_OVERVIEW(dot("dead", "Dead"), None)}</div>'
    steps.append(('Edge: a crash clankerd didn’t record', mwin('clankerd', 'dead', 'Overview', b, ms=ms, h=660), [
        'A long-lived process keeps reading “running” for a machine someone else started and that then died. Refresh therefore has to re-check liveness (reopen the engine), or the app would show a ghost as Running. An implementation requirement, not a new operation. ' + op('machine_ls')], None))
    s = f'<div class="body"><div class="banner">{M(1)}<div class="NSProgressIndicator spinner"></div>Last updated 40 s ago. Waiting for another clankerd process…</div>{CL_OVERVIEW(dot("running", "Running"))}</div>'
    steps.append(('Edge: refresh is blocked', mwin('clankerd', 'running', 'Overview', s, h=660), [
        'Calls can block on another process’s file lock instead of failing. The app keeps the last state, says how old it is, and never freezes the UI. ' + op('machine_ls')], None))
    return ('Stay in sync', 'Machines started or killed by the CLI or an agent show up in the app.', steps)
