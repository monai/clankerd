from stories1 import *

def outwin(title, head, out, footer='', w=720, h=220):
    return panel(title, head + out, footer, w=w)

def stoprow(t='10 s', n=None, stopping=False):
    ctl = (f'{spin()}<span class="secondary">Stopping…</span> {btn("Kill…", "destructive")}' if stopping
           else f'<span class="secondary">wait</span> {stepper(t, 56)} <span class="secondary">before SIGKILL</span> {btn("Stop")}')
    return group('', [row('Stop', ctl, n)])

# ------------------------------------------------------------------ S04
def s04():
    stopped = mset(clankerd=('', 'Stopped (exited 0)'))
    status_menu = menu([('#', 'Machines'), ('<span class="dot running"></span>clankerd', '', 'has-submenu is-selected'), ('<span class="dot running"></span>dind — workload exited', '', 'has-submenu'),
                        ('<span class="dot"></span>sandbox', '', 'has-submenu'), ('<span class="dot"></span>worker', '', 'has-submenu'), ('<span class="dot error"></span>builder', '', 'has-submenu'), '-', ('Open clankerd', ''), ('Quit clankerd', '⌘Q')], 1)
    sub = menu([('Start', '', 'is-disabled'), ('Stop', ''), ('Open Shell', '')], 2)
    return ('Daily loop', 'Start clankerd, open a shell, later stop it.', [
      S('Stopped machine', mainw('clankerd', machine_form('clankerd', 'Stopped (exited 0)'), 'clankerd', 'Stopped (exited 0)', 'Stopped', stopped, footer=apply_footer(False), tn=1, h=560),
        N('▶ Start in the toolbar, Machine ▸ Start (⌘↩), the context menu, or the menu bar extra.', 'machine_start')),
      S('Starting…', mainw('clankerd', machine_form('clankerd', 'Starting…', dict(head=1), lock=True), 'clankerd', 'Starting…', 'Starting…', mset(clankerd=('', 'Starting…')), footer='<span class="help">Waiting for the guest (30 s limit).</span>', sn=2, h=560),
        N('Start blocks until the guest is ready. “Starting…” is a UI-only state shown while the call is in flight; there is no cancel.', 'machine_start'),
        N('A spinner replaces the status dot in the sidebar row. The rest of the app stays usable.')),
      S('Error: no ready in 30 s', mainw('clankerd', machine_form('clankerd', 'Stopped (exited 0)', err_='machine did not become ready within 30 s'), 'clankerd', 'Stopped (exited 0)', 'Stopped', stopped, footer=apply_footer(False),
            overlay=sheet(alert('Couldn’t start “clankerd”', 'The guest was not ready within 30 seconds, so clankerd shut it down.<br><span class="secondary">unavailable</span>', [btn('Show Logs', '', 1), btn('OK', 'default', 2)]))),
        N('Opens the Log window (S07).', 'machine_logs'),
        N('The failure text is also saved on the machine (Last error) until a start succeeds.', 'machine_start', 'machine_inspect')),
      S('Running', mainw('clankerd', machine_form('clankerd', 'Running', dict(head=1, ip=2), extra=stoprow('10 s', 3)), 'clankerd', 'Running', 'Running', footer='<span class="help">Settings can be edited when the machine is stopped.</span>', tn=4),
        N('Status changes to Running; fields become read-only.', 'machine_ls'),
        N('Addresses may arrive a moment after start; the row shows “Waiting for address…” until inspect reports one.', 'machine_inspect'),
        N('Stop with a timeout lives at the end of the form. Toolbar Stop and ⌘. use the default 10 s.', 'machine_stop'),
        N('■ Stop and Shell appear in the toolbar.', 'machine_stop', 'machine_exec')),
      S('Open Shell in Terminal', terminal('clankerd — vmctl machine exec -it clankerd /bin/bash', m(1, '$ vmctl machine exec -it clankerd /bin/bash') + '\n' + m(2, '<span>agent@3f9a1c2b77e0:/workspace$ <span class="prompt"></span></span>')),
        N('Machine ▸ Open Shell (⌃⌘T) asks Terminal.app to run the command, using the bundled vmctl path and the same state directory. The user’s Terminal settings, tabs and scrollback apply; the app embeds no terminal.', 'machine_exec'),
        N('Runs as the machine’s user in its working directory, with a TTY (CLI-only; MCP exec has none). The shell is a separate session: closing it leaves the machine running. $SHELL is taken from the guest (/bin/sh -c ’exec ${SHELL:-/bin/sh}’).', 'machine_exec')),
      S('Menu bar extra', '<div class="NSScreen" style="min-height:300px">' + menubar('', True) + '<div class="float" style="right:60px;top:26px;display:flex;gap:2px;align-items:flex-start">' + sub + status_menu + '</div></div>',
        N('The daily loop without the main window: every machine with its status.', 'machine_ls'),
        N('Start, Stop, Open Shell per machine, enabled by state. “Open clankerd” shows the main window.', 'machine_start', 'machine_stop', 'machine_exec')),
      S('Stopping…', mainw('clankerd', machine_form('clankerd', 'Stopping…', dict(head=1), lock=True, extra=stoprow(stopping=True, n=2)), 'clankerd', 'Stopping…', 'Stopping…', mset(clankerd=('running', 'Stopping…')), killn=3, footer='<span class="help">Waiting up to 10 s, then SIGKILL.</span>'),
        N('UI-only state while the blocking stop runs: the stop signal is sent, then SIGKILL after the timeout.', 'machine_stop'),
        N('If it hangs (long timeout), Kill is available without waiting; stop takes no per-machine lock, so kill is not queued behind it.', 'machine_kill'),
        N('Toolbar offers Kill only while Stopping….')),
      S('Kill confirmation', mainw('clankerd', machine_form('clankerd', 'Stopping…', lock=True), 'clankerd', 'Stopping…', 'Stopping…', mset(clankerd=('running', 'Stopping…')), h=520,
            overlay=sheet(alert('Kill “clankerd”?', 'The machine is powered off immediately with SIGKILL. Unsaved data in the guest can be lost.', [btn('Cancel', 'default', 1), btn('Kill', 'destructive', 2)], critical=True))),
        N('Cancel is the default; the destructive button is never default.'),
        N('Records exit code 137: the machine shows Stopped (exited 137). If it already stopped, the conflict “not running” is ignored silently.', 'machine_kill')),
    ])

# ------------------------------------------------------------------ S05
def runform(v, marks, foot):
    g = marks.get
    d = dict(image='debian:trixie', cmd='uname -a', it=False, detach=False, adv=False, mem='1 GB', name='')
    d.update(v)
    return panel('Run Command', form(
        group('', [row('OCI image', combo(d['image'], 330), g('image')), row('Command', field(d['cmd'], 330), g('cmd'))]),
        group('Options', [row('Interactive shell (-it), in Terminal', check('', d['it']), g('it')), row('Run detached', check('', d['detach']), g('detach')),
                          row('Memory', stepper(d['mem'], 80)), row('CPUs', stepper('2')), row('Network', pop('default (shared)'), g('net'))]),
        advanced(False, g('adv'), 'All Machine Options'),
        help_('A foreground run creates a temporary machine and removes it when the command ends. Named volumes are kept.') if not d['detach'] else help_('The machine keeps running after the command starts and is not removed.')),
        foot, w=600)

def s05():
    foot = lambda label='Run', n=None: SPACER + btn('Cancel') + btn(label, 'default', n)
    out = lambda title, body, footer: panel(title, m(1, textview(body, 180), 'display:block'), footer, w=640)
    return ('Run a one-off command', 'run debian:trixie uname -a, see the output, and have the machine removed. Also detached and interactive.', [
      S('Run Command window', runform({}, dict(image=1, cmd=2, adv=3, net=4), foot(n=5)),
        N('File ▸ Run Command… (⇧⌘R). A separate window, like New Machine.', 'machine_run'),
        N('Replaces the image CMD, keeps ENTRYPOINT.'),
        N('Discloses the rest of the create parameters (name, mounts, env, user, …): the same form sections as New Machine.', 'machine_run'),
        N('Network none avoids the helper.'),
        N('Run is default.', 'machine_run')),
      S('Live output', out('Output — debian:trixie uname -a', 'Linux 5be8d2901c7f 6.12.0 #1 SMP PREEMPT aarch64 GNU/Linux\n', f'{spin()}<span class="help">Running in temporary machine machine-4c1d9e02</span>{SPACER}' + m(2, btn('Stop'))),
        N('A new Output window per command. stdout and stderr stream as they arrive (stderr lines are marked “err”). The app streams like vmctl; MCP’s machine_run returns only after completion, limited to 64 KiB per stream and a 1–300 s timeout (default 30).', 'machine_run'),
        N('Stop (or ⌃C) sends SIGINT to the workload.', 'machine_run')),
      S('Finished', out('Output — debian:trixie uname -a', 'Linux 5be8d2901c7f 6.12.0 #1 SMP PREEMPT aarch64 GNU/Linux\n', m(2, '<span>Exit code <b>0</b> · temporary machine removed</span>') + SPACER + btn('Copy Output') + btn('Run Again', '', None)),
        N('Output stays until the window is closed; it is not stored by clankerd.', 'machine_run'),
        N('Exit status is the guest’s. The temporary machine is gone from the sidebar; volumes are kept.', 'machine_run')),
      S('Ctrl-C twice: force', out('Output — debian:trixie sleep 600', '^C  (SIGINT sent; the process has not exited)\n', m(2, '<span class="help">Still running.</span>') + SPACER + btn('Force Stop', 'destructive', 3)),
        N('The workload ignored the first interrupt.'),
        N('After the first Stop the button becomes Force Stop.'),
        N('Second interrupt force-removes the temporary machine; the window shows “Exit code 130 · removed”. Closing the window while running asks the same question.', 'machine_run')),
      S('Variant: run detached', runform(dict(detach=True, cmd='sleep infinity'), dict(detach=1), foot(n=2)),
        N('Checking Run detached changes the explanation: the machine stays.', 'machine_run'),
        N('The window closes and the new machine is selected in the sidebar as Running. No output window; use Show Logs.', 'machine_run', 'machine_logs')),
      S('Variant: detached start failed', mainw('machine-4c1d9e02', machine_form('sandbox', 'Created', err_='virtual network helper unavailable', v=dict(mounts=[])).replace('<h2>sandbox</h2>', '<h2>machine-4c1d9e02</h2>'), 'machine-4c1d9e02', 'Created', 'Created', MACHINES + [('machine-4c1d9e02', '', 'Created')], footer=apply_footer(False),
            overlay=sheet(alert('Couldn’t start “machine-4c1d9e02”', 'The network helper is unavailable. The machine was created and is left in place.<br><span class="secondary">unavailable</span>', [btn('Remove Machine'), btn('OK', 'default', 1)]))),
        N('A failed detached start leaves the machine created; the alert says so and offers to remove it.', 'machine_run', 'machine_rm')),
      S('Variant: interactive one-off', runform(dict(it=True, cmd='bash'), dict(it=1), foot('Open in Terminal', 2)),
        N('With -it the command needs a TTY, so it runs in Terminal.app.'),
        N('Terminal runs vmctl machine run -it debian:trixie bash. The temporary machine appears in the sidebar while it runs and disappears on exit.', 'machine_run')),
      S('Terminal session', terminal('vmctl machine run -it debian:trixie bash', m(1, '$ vmctl machine run -it debian:trixie bash') + '\nroot@8d01aa9c55f2:/# <span class="prompt"></span>'),
        N('exit ends the session and removes the machine.', 'machine_run')),
    ])

# ------------------------------------------------------------------ S06
def execwin(state, marks, out='', foot='', cmd='docker run --rm hello-world', err_=''):
    g = marks.get
    head = form(group('', [row('Command', field(cmd, 420), g('cmd')), row('User', field('Machine default (root)', 200, 'placeholder'), g('user')),
                           row('Working directory', field('Machine default (/)', 200, 'placeholder')), row('Environment', tokens(['DOCKER_CLI_HINTS=false'], 260), g('env')),
                           row('Stop after', stepper('30 s', 70), g('timeout'))]))
    body = head + (m(g('out'), textview(out, 190), 'display:block;margin-top:10px') if out else '')
    return panel('Run in dind', body, foot, w=640)

HELLO = '<span class="dim">stderr</span> Unable to find image \'hello-world:latest\' locally\n<span class="dim">stderr</span> latest: Pulling from library/hello-world\nHello from Docker!\nThis message shows that your installation appears to be working correctly.\n'
def s06():
    running = mset(dind=RUN)
    return ('Run a command in a running machine', 'Run docker run --rm hello-world in dind, with a chosen user, working directory and environment.', [
      S('Precondition: the workload must be alive', mainw('dind', machine_form('dind', 'Running — workload exited', workload='Exited (1)'), 'dind', 'Running — workload exited', 'Running — workload exited',
            overlay=sheet(alert('Can’t run commands in “dind”', 'Its main process has exited, so the machine accepts no commands. Stop and start it to run a fresh workload.<br><span class="secondary">conflict</span>', [btn('Cancel'), btn('Stop and Start', 'default', 1)]))),
        N('In the sample data dind is “Running — workload exited”, where exec fails. The story therefore starts with this error and one restart (two calls; clankerd has no restart).', 'machine_exec', 'machine_stop', 'machine_start')),
      S('Command window', execwin('new', dict(cmd=1, user=2, env=3, timeout=4), foot=SPACER + btn('Cancel') + btn('Run', 'default', 5)),
        N('Machine ▸ Run Command in Machine… (⌘E). The field splits shell-style words; no shell is involved unless the command is sh -c.', 'machine_exec'),
        N('User and working directory default to the machine’s configured values (shown as placeholders).'),
        N('env[] entries, KEY=value.'),
        N('timeout_seconds 1–3600, default 30. Exec jobs are an MCP concept; the GUI follows their semantics.', 'machine_exec'),
        N('No TTY and no stdin here; for those use Open Shell.')),
      S('Running job', execwin('run', dict(out=1), HELLO.split('Hello')[0], f'{spin()}<span class="help">Running · 4 s of 30 s</span>{SPACER}' + m(2, btn('Stop'))),
        N('Both streams in one view, stderr lines tagged. The window polls for new output (stdout_offset, stderr_offset, wait_seconds).', 'machine_exec', 'machine_exec_result'),
        N('Stop cancels the job (cancel=true).', 'machine_exec_result')),
      S('Exited', execwin('done', dict(out=1), HELLO, m(2, '<span>State <b>exited</b> · exit code <b>0</b></span>') + SPACER + btn('Copy Output') + btn('Run Again', 'default')),
        N('Each stream retains the first 64 KiB; a longer stream ends with “output truncated”.', 'machine_exec_result'),
        N('Final state is exited, cancelled, timed_out or failed, with exit code or signal. MCP keeps finished jobs 300 s; the window keeps what it received until closed.', 'machine_exec_result')),
      S('Cancelled or timed out', execwin('to', dict(out=1), HELLO.split('Hello')[0], m(2, '<span>State <b>timed_out</b> after 30 s</span>') + SPACER + btn('Run Again', 'default'), cmd='docker pull debian:trixie'),
        N('Partial output is kept.', 'machine_exec_result'),
        N('timed_out and cancelled are stated in words; raise “Stop after” and run again. More than 32 concurrent jobs fails with “too many active exec jobs”.', 'machine_exec')),
    ])

# ------------------------------------------------------------------ S07
def logwin(name, text, n=None, note=''):
    return panel(f'Log — {name}', m(1, textview(text, 260), 'display:block'), f'<span class="help">{note}</span>{SPACER}' + m(2, btn('Reload')) + btn('Save As…'), w=680)

def s07():
    return ('Why did it stop?', 'One machine is Running but its workload exited, another is Dead, a third failed to start.', [
      S('Running — workload exited', mainw('dind', machine_form('dind', 'Running — workload exited', dict(head=1, workload=2), workload='Exited (1) — the machine itself is still up', banner=('The main process has ended. Commands cannot run until you stop and start the machine.', btn('Stop and Start'))), 'dind', 'Running — workload exited', 'Running — workload exited', sn=3, h=600),
        N('The status word differs from Running and the sidebar row says “exited”. Status is still running in clankerd; only inspect’s workload field shows the exit.', 'machine_inspect'),
        N('Workload exit code from inspect.', 'machine_inspect'),
        N('machine ls alone cannot show this, so the app inspects every running machine at each refresh.', 'machine_ls', 'machine_inspect')),
      S('Read the log', logwin('dind', '[    0.000000] Booting Linux on physical CPU 0x0\n[    0.412000] clankerd-guestd: ready\ndockerd: failed to start daemon: error initializing graphdriver\n', note='Snapshot taken 09:41 · console since creation'),
        N('Machine ▸ Show Logs (⌘L) opens a Log window: kernel, guestd and workload console text.', 'machine_logs'),
        N('A snapshot: no follow or tail exists, hence an explicit Reload (⌘R in this window). The app reads the complete log; over MCP only the first 64 KiB is returned.', 'machine_logs')),
      S('Stop and Start', mainw('dind', machine_form('dind', 'Running', dict(head=1)), 'dind', 'Running', 'Running', mset(dind=RUN), h=520),
        N('One button, two calls: stop, then start. A fresh workload runs; volumes are untouched.', 'machine_stop', 'machine_start')),
      S('Dead', mainw('builder', machine_form('builder', 'Dead', dict(head=1, error=2), err_='virtual network helper unavailable', banner=('The machine ended without a stop request (crash or host restart). Exit code −1.', btn('Start', 'default'))), 'builder', 'Dead', 'Dead', footer=apply_footer(False), sn=3),
        N('Dead is a red dot plus the word; colour is not the only cue.', 'machine_ls', 'machine_inspect'),
        N('The saved state.error, verbatim.', 'machine_inspect'),
        N('Listed because the app always lists all machines (all=true); plain machine ls shows running ones only.', 'machine_ls')),
      S('Failed to start: saved error', mainw('sandbox', machine_form('sandbox', 'Stopped (exited 0)', dict(error=1, head=2), err_='machine did not become ready within 30 s', banner=('The last start failed.', f'{btn("Show Logs")} {btn("Start", "default")}')), 'sandbox', 'Stopped (exited 0)', 'Stopped', footer=apply_footer(False)),
        N('The status does not change on a failed start; the saved error is what tells the user. It is cleared by the next successful start. Errors raised before boot (volume in use, missing folder) are shown in the alert only, not saved.', 'machine_inspect'),
        N('Next actions beside the error.', 'machine_start', 'machine_logs')),
      S('Error: start still failing', mainw('builder', machine_form('builder', 'Dead', err_='virtual network helper unavailable'), 'builder', 'Dead', 'Dead', footer=apply_footer(False),
            overlay=sheet(alert('Couldn’t start “builder”', 'The network helper is unavailable.<br><span class="secondary">unavailable</span>', [btn('Network Helper Settings…', '', 1), btn('OK', 'default')]))),
        N('Where the app can offer a fix it links to it (S16). Alternative: set the network to none in the form, Apply, Start.', 'machine_start', 'beyond:helper status')),
    ])

# ------------------------------------------------------------------ S08
def s08():
    adds = [('Volume','data','/data',''), ('Folder','~/projects/site','/src','Read Only')]
    changed = dict(cpus='4', mem='4 GB', mounts=adds, msel=(1,), pull='Always', sockets=[('/Users/me/.ssh/agent.sock', '/run/host-agent.sock')], net='team')
    mk = lambda status, marks, v={}, **kw: machine_form('sandbox', status, marks, v=v, **kw)
    win = lambda body, foot, sub='Stopped (exited 0)', **kw: mainw('sandbox', body, 'sandbox', sub, 'Stopped', footer=foot, h=600, **kw)
    return ('Change a stopped machine', 'More memory and CPUs, add and remove mounts, add a socket binding, change pull policy, move networks.', [
      S('Running: read-only, stop first', mainw('clankerd', machine_form('clankerd', 'Running', dict(banner=1, cpus=2, cmd=3), banner=('Stop this machine to edit its settings.', btn('Stop to Edit'))), 'clankerd', 'Running', 'Running'),
        N('While running every control is plain text. “Stop to Edit” stops (10 s) and unlocks the same form; Machine ▸ Edit… (⌘I) on a running machine shows the same prompt.', 'machine_stop'),
        N('Editable when stopped: CPUs, memory, pull policy, network, mounts, socket bindings. Image changes go through Reimage (S09).', 'machine_update'),
        N('Fixed at creation: always plain text with the reason in the section footer.', 'machine_inspect')),
      S('Stopped: the form is the editor', win(mk('Stopped (exited 0)', dict(cpus=1, mem=2, mounts=3, net=4, adv=5), adv=True), apply_footer(False, 6)),
        N('No Edit button or sheet: fields are live.', 'machine_update'),
        N('“Default (1 GiB)” means unset; inspect reports null. Once set, it cannot be returned to default.'),
        N('+ adds a folder or volume; − removes the selected row.'),
        N('Virtual network pop-up: each network, or none.'),
        N('Advanced holds pull policy and socket bindings (editable) beside the fixed entrypoint, stop signal, TTY, stdin.'),
        N('Apply and Revert sit in a footer pinned to the form, disabled until something changes.')),
      S('Edited, not yet applied', win(mk('Stopped (exited 0)', dict(cpus=1, mem=2, mounts=3, sockets=4, pull=5, net=6), changed, adv=True), apply_footer(True, 7, '6 changes · − removed /old')),
        N('2 → 4 CPUs.', 'machine_update'), N('1 → 4 GB.'),
        N('/old removed (− button) and a read-only folder added at /src. Removals apply before additions, so one Apply can replace a mount at the same path.'),
        N('Socket binding added.'), N('Pull policy Always.'), N('Network default → team.'),
        N('Return = Apply. Switching to another sidebar item with changes asks “Apply, Discard or Cancel”.', 'machine_update')),
      S('Applied', win(mk('Stopped (exited 0)', dict(head=1), changed, adv=True), m(2, '<span class="help">✓ Saved. Takes effect at the next start.</span>') + SPACER + btn('Revert', 'is-disabled') + btn('Apply', 'is-disabled')),
        N('The form re-reads the machine.', 'machine_inspect'),
        N('One machine_update call with mount_add, mount_remove, socket_add, cpus, memory, pull and network. Success needs no alert.', 'machine_update')),
      S('Error: nothing applied', mainw('sandbox', mk('Stopped (exited 0)', {}, dict(changed, mounts=adds + [('Folder','~/projects/notes','/src','Read &amp; Write')], msel=(2,))), 'sandbox', 'Stopped (exited 0)', 'Stopped', footer=apply_footer(True),
            overlay=sheet(alert('Couldn’t save changes to “sandbox”', 'Two mounts use the guest path /src. No change was applied.<br><span class="secondary">invalid_parameter</span>', [btn('OK', 'default', 1)]))),
        N('An update is all or nothing; edits stay in the form to fix. The same path handles “it is running; stop it first” if someone else started it (S17).', 'machine_update')),
      S('Isolate: network none', win(mk('Stopped (exited 0)', dict(net=1), dict(changed, net='none')), apply_footer(True, 2, '1 change')),
        N('none removes all networking and works without the helper.', 'machine_update'),
        N('Apply.', 'machine_update')),
      S('Remove a socket binding', win(mk('Stopped (exited 0)', dict(sockets=1), dict(changed, sockets=[]), adv=True), apply_footer(True, 2, '1 change')),
        N('Select the binding, press −. Removal is by guest path; removing an absent one succeeds.', 'machine_update'),
        N('Apply.', 'machine_update')),
    ])
