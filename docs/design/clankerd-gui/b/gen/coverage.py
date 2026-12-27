"""Coverage rows: (item, story, step, needle that must occur in that step, how the GUI handles it)."""

TOOLS = [
    ('machine_create', 2, 6, 'machine_create', 'New Machine assistant'),
    ('machine_run', 5, 1, 'machine_run', 'File ▸ Run Command…'),
    ('machine_start', 4, 1, 'machine_start', 'Start'),
    ('machine_update', 8, 3, 'machine_update', 'Settings tab, Apply'),
    ('machine_reimage', 9, 4, 'machine_reimage', 'Machine ▸ Reimage…'),
    ('machine_stop', 4, 6, 'machine_stop', 'Stop'),
    ('machine_kill', 4, 8, 'machine_kill', 'Kill'),
    ('machine_ls', 17, 1, 'machine_ls', 'Source list, auto refresh'),
    ('machine_inspect', 7, 1, 'machine_inspect', 'Overview tab'),
    ('machine_logs', 7, 2, 'machine_logs', 'Console ▸ Log'),
    ('machine_exec', 6, 2, 'machine_exec', 'Console exec bar; Shell'),
    ('machine_exec_result', 6, 3, 'machine_exec_result', 'MCP-only job model. The app streams its own execs; running state and Stop stand in for poll and cancel. Agents’ jobs are not visible.'),
    ('machine_rm', 15, 2, 'machine_rm', 'Remove'),
    ('volume_ls', 11, 1, 'volume_ls', 'Volumes table'),
    ('volume_create', 11, 3, 'volume_create', 'New Volume assistant'),
    ('volume_inspect', 11, 4, 'volume_inspect', 'Volume detail'),
    ('volume_rm', 11, 5, 'volume_rm', 'Delete'),
    ('network_ls', 10, 1, 'network_ls', 'Networks table'),
    ('network_create', 10, 6, 'network_create', 'New Network assistant'),
    ('network_inspect', 10, 7, 'network_inspect', 'Network detail'),
    ('network_rm', 10, 10, 'network_rm', 'Delete'),
    ('image_pull', 12, 3, 'image_pull', 'Pull Image…'),
    ('image_ls', 12, 1, 'image_ls', 'Images table (full IDs on copy; CLI’s --no-trunc)'),
    ('image_rm', 12, 7, 'image_rm', 'Remove / Force Remove'),
]
GLOBALS = [
    ('--state-dir', 16, 2, '--state-dir', 'Settings ▸ Storage'),
    ('--insecure-registry', 16, 3, '--insecure-registry', 'Settings ▸ Registries'),
    ('--runtime-dir', 16, 2, '--runtime-dir', 'Settings ▸ Storage'),
    ('--cache-dir', 16, 2, '--cache-dir', 'Settings ▸ Storage'),
    ('--vmspawn', 16, 1, '--vmspawn', 'Settings ▸ General'),
    ('--guest-management-environment-source', 16, 1, '--guest-management-environment-source', 'Settings ▸ General'),
    ('--dev-guestd (hidden, Linux)', 16, 1, '--dev-guestd', 'Not exposed: a Linux test backend, meaningless in a Mac app'),
]
PARAMS = [
    ('IMAGE / image', 2, 2, 'Image:', 'Image combo box'),
    ('--name / name', 2, 2, 'Name:', 'Name field; generated default'),
    ('CMD / cmd[]', 2, 6, 'Command:', 'Advanced'),
    ('--entrypoint', 2, 6, 'Entrypoint:', 'Advanced: From image / Custom / None'),
    ('-e, --env', 2, 6, 'Environment:', 'Advanced, token field'),
    ('-u, --user', 2, 6, 'User:', 'Advanced'),
    ('-w, --workdir', 2, 6, 'Working directory:', 'Advanced'),
    ('-i, --interactive', 2, 6, 'interactive', 'Advanced; CLI-only, absent from MCP. App sets it through the library.'),
    ('-t, --tty', 2, 6, 'tty', 'Advanced; CLI-only, absent from MCP. App sets it through the library.'),
    ('--stop-signal / stop_signal', 2, 6, 'Stop signal:', 'Advanced pop-up'),
    ('--cpus', 2, 2, 'CPUs:', 'Basic, stepper'),
    ('-m, --memory', 2, 2, 'Memory:', 'Basic, stepper'),
    ('--pull', 2, 6, 'Pull policy:', 'Advanced pop-up'),
    ('--network', 2, 2, 'Network:', 'Basic pop-up, includes None'),
    ('--mount / mount[] (type, source, target)', 2, 5, 'Guest path', 'Mounts table'),
    ('mount readonly', 2, 5, 'Read-only', 'Per-folder checkbox'),
    ('mount semantics=simplified|complete', 2, 6, 'Semantics', 'Advanced column'),
    ('-v, --volume (SOURCE:/GUEST[:ro|rw])', 2, 8, '-v clankerd-home:/home/agent', 'Same mounts table; Review shows the -v form'),
    ('--socket / socket[]', 2, 6, 'Host sockets:', 'Advanced table'),
]
OTHER = [
    ('run -d / detach', 5, 5, 'background', 'Radio “In the background”'),
    ('run timeout_seconds (MCP only)', 5, 2, 'no time limit', 'Not offered: the app streams without a limit, like the CLI'),
    ('exec -u, -w, -e', 6, 2, 'Environment:', 'Exec bar ▸ Options'),
    ('exec -i, -t', 4, 5, 'tty', 'Shell tab. CLI-only; MCP has no tty or stdin'),
    ('exec wait_seconds / cancel (MCP only)', 6, 3, 'cancel', 'Not needed: live stream and Stop'),
    ('stop -t, --time', 4, 7, 'seconds', 'Option-Stop ▸ Stop with Timeout…'),
    ('rm -f, --force', 15, 2, 'force', 'Force checkbox'),
    ('update --mount-add / --mount-remove / --socket-add / --socket-remove', 8, 3, 'socket', 'Rows added or removed in Settings'),
    ('update --network none', 8, 7, 'none', 'Network pop-up'),
    ('ls -a, --all', 7, 7, '--all', 'View ▸ Show All Machines / Running Only'),
    ('volume create --size', 11, 2, 'Capacity:', 'Stepper with unit'),
    ('network create --mode, --subnet', 10, 4, 'IPv6 subnet:', 'Radio buttons and subnet fields'),
    ('network create --bridge-interface', 10, 5, 'Interface:', 'Pop-up, Bridged only'),
    ('image rm -f', 12, 7, 'Force Remove', 'Offered after the conflict'),
    ('--output table|json, root shortcuts, --describe-contract', 16, 1, '--describe-contract', 'CLI presentation only; the app has no equivalent'),
]
SECTIONS = [('MCP tools (24)', TOOLS), ('Global options (7)', GLOBALS), ('Create parameters', PARAMS), ('Other operation parameters and CLI/MCP differences', OTHER)]

def coverage_page():
    out = '<header class="wf-header"><h1>Coverage</h1><p>Where each contract item appears. “gen/check.py” verifies that every link resolves and that the step mentions the item.</p></header>'
    for title, rows in SECTIONS:
        out += f'<section class="wf-story"><header><h2>{title}</h2></header><div class="NSScrollView" style="width:1100px"><table class="NSTableView" style="white-space:normal"><tr><th>Item</th><th>Where</th><th>How the GUI handles it</th></tr>'
        for item, s, n, _needle, how in rows:
            out += f'<tr><td class="mono">{item}</td><td style="white-space:nowrap"><a href="s{s:02}.html#step-{n}">S{s:02} step {n}</a></td><td>{how}</td></tr>'
        out += '</table></div></section>'
    return out
