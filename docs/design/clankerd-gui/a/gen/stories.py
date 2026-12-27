"""S01-S17 for version A. Each step: (title, frame html, [(mark, note, [ops])]). An op starting with '*' is beyond contract."""
from kit import *
from forms import *

STORIES = []
def story(sid, title, intent, *steps): STORIES.append((sid, title, intent, list(steps)))
def S(title, frame, *notes): return (title, frame, list(notes))
def N(mark, text, *ops): return (mark, text, list(ops))

def empty(title, text):
    return f'<div class="NSTableView-empty"><h3>{title}</h3><p>{text}</p></div>'

def main(sel=("clankerd",), insp="clankerd", over="", note="", title=None, side="Machines", over_t=None, drop=(), extra=None, actions=None, insp_html=None, mark_new="", mark_menu="", **kw):
    data = machine_data(over_t, drop, extra)
    count = lambda *s: sum(v[0] in s for v in data.values())
    sub = f"{count('run', 'wx')} running" + "".join(f", {count(x)} {x}" for x in ("starting", "stopping") if count(x)) + note
    badges = {"Machines": str(len(data)), "Running": str(count("run", "wx"))}
    content = machines_table(sel, over_t, drop, extra, running_only=side == "Running")
    if insp_html is None and insp: insp_html = insp_machine(insp, **kw)
    if actions is None:
        st = data[sel[0]][0] if sel else None
        actions = () if not sel else ("stop", "shell") if st == "run" else ("stop",) if st == "wx" else ("start",)
    return window(content, side, title, sub, insp_html, over, actions, badges, mark_new, mark_menu)

def side_by(*frames): return f'<div style="display:flex;flex-direction:column;gap:20px">{"".join(frames)}</div>'

# ------------------------------------------------------------------ S01
nothing = dict(badges={"Machines": "0", "Running": "0"})
helper_banner = f'<div class="banner" style="margin:10px">{M(2)}<span><b>Network helper not installed.</b> Machines with a network cannot start.</span>{btn("Install Helper…")}</div>'
def no_machines(mark=""): return empty("No Machines", f"{mark}Create a Linux machine from an OCI image with <b>+</b> in the toolbar or File ▸ New Machine… (⌘N).")
empty_machines = no_machines()
story("S01", "First launch", "I just installed the app; is everything ready?",
 S("Empty library", window(helper_banner + no_machines(M(1)), sub="no machines", badges=nothing["badges"], insp=None),
   N(1, "The app opens on an empty Machines table. It lists all machines, including stopped ones.", "machine_ls"),
   N(2, "A banner shows only while the helper is missing. The app reads launchctl state; neither CLI nor MCP reports helper status.", "*helper status")),
 S("Networks list is empty too", window(empty("No Virtual Networks", f"{M(1)}clankerd creates <b>default</b> (shared) when the first networked machine is created."), "Networks", sub="none", badges=nothing["badges"]),
   N(1, "Nothing to set up: the default network appears by itself. Machines with network None need neither a network nor the helper.", "network_ls")),
 S("Install the helper", window(empty_machines, sub="no machines", badges=nothing["badges"], over=alert("Install the clankerd network helper?",
   f"{M(1)}It runs as a root service (io.clankerd.network) and connects machines to virtual networks. macOS asks for an administrator password. Machine operations never do.",
   [btn("Not Now"), btn("Install…", "default")], extra=f'<p class="help">{M(2)}From a source checkout: <span class="mono">cmake --build --preset homebrew --target install-network-helper</span></p>')),
   N(1, "Standard NSAlert as a sheet, then the system authorization dialog.", "*helper install"),
   N(2, "The only install route that exists today is the CMake target. An in-app installer is new work.", "*helper install")),
 S("Administrator prompt (system dialog)", window(empty_machines, sub="no machines", badges=nothing["badges"], over=alert("clankerd wants to make changes.",
   f"Enter an administrator password to allow this.",
   [btn("Cancel"), btn("OK", "default")], extra=grid(("User Name:", tf("juozas", "m2")), (f"{M(1)}Password:", '<span class="NSTextField secure m2">••••••••</span>')))),
   N(1, "Drawn by macOS, not the app. Cancel returns to the banner; creating stays possible, starting a networked machine then fails with “unavailable”.", "*helper install")),
 S("Ready", window(empty_machines, sub="no machines", badges=nothing["badges"]),
   N(None, "Banner gone. Status is also in Settings ▸ Network Helper (S16).", "*helper status"),
   N(None, "First New Machine with the default popup value creates <b>default</b> as part of machine create.", "machine_create")))

# ------------------------------------------------------------------ S02
F = dict(name="clankerd", image="ghcr.io/monai/sandbox:full", memory="8G", mounts=S02_MOUNTS, local=False)
behind = dict(sel=(), insp=None, drop=("clankerd",))
def create(tab, f, **kw): return main(over=machine_sheet(tab, f, **kw), **behind)
path_editor = lambda src, tgt, m1=None: grid(("Type:", pop("Folder")), ("Source:", f'<span class="NSPathControl"><span>juozas</span><span>projects</span><span>agent</span><span>{src}</span></span> ' + btn("Choose…")),
    ("Guest path:", (M(m1) if m1 else "") + tf(tgt)), ("", '<span class="show-advanced"><span class="disclosure open"></span>Advanced</span>'),
    ("Ownership:", pop("Simplified") + ' <span class="help">or Complete</span>'))
open_panel = sheet('<h3>Choose a folder to share</h3><div class="row" style="margin-bottom:8px">' + pop("agent") + '<span class="NSSearchField">Search</span></div>'
    + '<div class="NSScrollView">' + table(["Name", "Date Modified"], [["clankerd", "Today"], ["pi", "Today"], ["root", "Yesterday"], ["skills", "12 Dec"], ['<span class="tertiary">notes.txt</span>', '<span class="tertiary">Today</span>']], sel={0}) + '</div>'
    + buttons(btn("Cancel"), M(1) + btn("Choose", "default"), left=btn("New Folder")), w=460, top=110)
finder = ('<div class="NSWindow panel" style="position:absolute;left:-6px;top:250px;width:200px;z-index:20"><div class="NSTitlebar"><span class="traffic-lights"><i></i><i></i><i></i></span><span class="title">agent</span></div>'
    f'<div class="NSSourceList"><div class="item"><span class="sym">dir</span>pi</div><div class="item is-selected is-focused">{M(1)}<span class="sym">dir</span>skills</div><div class="item"><span class="sym">dir</span>root</div></div></div>')
SANDBOX_COPIED = "clankerd-home (16 GiB), clankerd-storage (16 GiB), 5 folders<br>Network default: Shared, 192.168.64.0/24"
def examples(title, *rows, mark=""):
    return f'<div style="width:560px"><div class="NSBox-title">{mark}{title}</div><div class="NSBox-content">{grid(*rows)}</div></div>'
size_examples = examples("What the one size field accepts, and what appears under it",
    ("Suffix:", size_field("8G")), ("Any case, B or iB:", size_field("8gib")), ("Plain bytes:", size_field("1073741824")),
    ("Decimal:", size_field("1.5G")), ("1024 is bytes:", size_field("1024")), ("1k is the same:", size_field("1k")),
    ("Unparseable:", size_field("8 gigs")), ("Volume, too small:", size_field("512k", "volume")), mark=M(1))
ep_local = dict(image="ghcr.io/monai/sandbox:full")
entry_examples = examples("Entrypoint once the image is local: the three saved states",
    *[row for state in ("default", "custom", "none") for ctl, text in [entrypoint(dict(ep_local, entry=state, **({"entry_path": "/opt/agent/run"} if state == "custom" else {})), "create")]
      for row in (("Entrypoint:", ctl), ("help", text))],
    ("Inspector:", "<br>".join(resolved(ep_local["image"], "entrypoint", v) for v in (None, "/opt/agent/run", ""))), mark=M(5))
story("S02", "Set up the long-lived agent sandbox", "Create clankerd from ghcr.io/monai/sandbox:full with 8 GiB, two volumes and five host folders, then save it as a template.",
 S("New Machine: General", side_by(main(**behind, mark_new=M(1)), create("General", F, mk={"name": 2, "image": 3, "memory": 4, "start": 5})),
   N(1, "A click on the toolbar + opens the New Machine sheet directly; no menu appears. Same as ⌘N (File ▸ New Machine…).", "machine_create"),
   N(2, "Default name is machine-&lt;8 hex&gt;; the user types <b>clankerd</b>."),
   N(3, "Combo box lists local references; any OCI reference can be typed. linux/arm64, anonymous registry access only."),
   N(4, "Memory is one text field: 8G (binary units, default 1 GiB). CPUs is a count, default 2. Command, User, Working directory and Environment keep image values."),
   N(5, "Off here, matching the real command, which only creates.")),
 S("Memory: one field, any spelling", side_by(create("General", dict(F, memory="1.5G")), size_examples),
   N(1, "An NSTextField with a formatter: bytes, or a number with k, m, g or t in any case, optional B or iB. Units are binary. The app converts to whole bytes (rounding down) before calling clankerd. Every byte size in the app uses this field. An unparseable value disables Create.", "machine_create")),
 S("Storage: volumes created on demand", create("Storage", dict(F, mounts=S02_MOUNTS[:2], sel=0, editor=grid(("Type:", pop("Volume")), ("Volume:", M(1) + '<span class="NSComboBox">clankerd-home</span>'), ("Guest path:", tf("/home/agent"))),
     hint="<b>clankerd-home</b> and <b>clankerd-storage</b> do not exist yet: each is created with 16 GiB. For another size, create the volume first (S11)."), mk={"hint": 2}),
   N(1, "+ adds a row; choose Volume and type a name. Volume mounts have no Read Only and no size.", "machine_create"),
   N(2, "The app compares names with volume ls and says what will be created.", "volume_ls")),
 S("Storage: pick a host folder", main(over=machine_sheet("Storage", dict(F, mounts=S02_MOUNTS[:2])) + open_panel, **behind),
   N(1, "+ ▸ Folder… opens NSOpenPanel limited to directories (single files cannot be bound). The app passes the absolute path.", "machine_create")),
 S("Storage: drag a folder from Finder", f'<div style="padding-left:6px">{create("Storage", dict(F, mounts=S02_MOUNTS, sel=6, drop=True, editor=path_editor("skills", "/mnt/skills", 3)), mk={"mounts": 2})}{finder}</div>',
   N(1, "Drag folders from Finder onto the mounts table. Files are refused (no drop highlight)."),
   N(2, "All seven mounts, in the order of the real command. The guest path is suggested as /mnt/&lt;folder&gt; and edited in the row editor below the table.", "machine_create"),
   N(3, "Nested sources (root/ and root/ssh/) are allowed; only guest paths must be unique. None of the five folders is read-only in the real command; the Read Only column is where to set it.")),
 S("Network tab", create("Network", F, mk={"net": 1}),
   N(1, "Popup of existing networks plus None. The real command omits --network, so default is kept; clankerd creates it if missing.", "network_ls", "machine_create")),
 S("Advanced tab", side_by(create("Advanced", F, mk={"entry": 1, "tty": 2, "pull": 3, "sock": 4}), entry_examples),
   N(1, "Rare fields live here. Entrypoint is a pop-up with three saved states. The image is not pulled yet, so its value is not known.", "machine_create"),
   N(2, "tty and interactive are CLI-only (MCP cannot set them)."),
   N(3, "Pull policy default is Missing."),
   N(4, "Socket bindings and, in each folder mount, Ownership: Complete complete the create parameters. Save-as-template is offered after creation."),
   N(5, "Image default sends nothing, Custom sends the string (one executable), None sends an empty string. The inspector derives the state by comparing the machine’s entrypoint with its image’s.", "machine_create", "machine_inspect")),
 S("Create: image pull in progress", main(over=sheet(f'{M(1)}' + progress("Creating “clankerd”…", "Downloading ghcr.io/monai/sandbox:full and building its base disk. clankerd reports no progress and this cannot be cancelled.", extra=f'<p class="help">{M(2)}Other image actions and machine creations wait until this finishes.</p>'), w=420, top=90), **behind),
   N(1, "Create blocks until the image is ready. Indeterminate bar; Cancel is disabled and says why. The machine is not listed until then.", "machine_create", "image_pull"),
   N(2, "The image cache lock is held, also against the CLI and agents.", "image_pull")),
 S("Variant: the name is taken", main(sel=(), insp=None, over=machine_sheet("General", dict(F, name_cls="is-error", name_err="Another machine is named “clankerd”."), mk={"name": 2}) + alert("The machine could not be created.", f'{M(1)}A machine named “clankerd” already exists. Choose another name.', [btn("OK", "default")])),
   N(1, "Error kind <b>conflict</b> in plain words. OK returns to the sheet with every value kept; the page behind does not change.", "machine_create"),
   N(2, "The app also checks the name while typing against machine ls.", "machine_ls")),
 S("Variant: a source folder is missing", create("Storage", dict(F, mounts=S02_MOUNTS, sel=3, editor=path_editor("pi", "/mnt/pi") + f'<span class="error-message">{M(1)}“~/projects/agent/pi” is not a folder. It must exist at create and at every start.</span>')),
   N(1, "Kind <b>invalid_parameter</b>. The app selects the offending row. The same check fails a later start if the folder disappears (S07 handles start errors).", "machine_create")),
 S("Result", main(state="created", over_t={"clankerd": {0: "created", 5: "—"}}, process=True, mounts=[("Volumes", "clankerd-home → /home/agent<br>clankerd-storage → /storage"), ("Folders", "5 shared")]),
   N(None, f"The sheet closes; the new machine is selected on Machines and the inspector shows it as Created. Name, image, command, env, user and workdir are now fixed (S08).", "machine_ls", "machine_inspect")),
 S("Save as Template…", main(state="created", over_t={"clankerd": {0: "created", 5: "—"}}, over=sheet(save_template_form("clankerd", "Agent sandbox", "sandbox-{n}",
       SANDBOX_COPIED, mk={"tname": 1, "pattern": 2, "copied": 3}), w=520, top=90)),
   N(1, "Machine ▸ Save as Template… reads the machine’s configuration. A value equal to the image’s is stored as Image default.", "machine_inspect", "*templates"),
   N(2, "{n} is filled with the lowest number that gives an unused name.", "*templates"),
   N(3, "The template keeps each volume’s size and the network’s mode, interface and subnets, so it can recreate them. “Edit All Settings…” opens the full tabbed sheet.", "volume_inspect", "network_inspect", "*templates")))

# ------------------------------------------------------------------ S03
tpl_cols = ["Name", "Image", "Name Pattern", "CPUs", "Memory", "Network", "Mounts", "Start"]
tpl_rows = [["Agent sandbox", "ghcr.io/monai/sandbox:full", "sandbox-{n}", "2", "8 GiB", "default", "7", "Yes"], ["Debian scratch", "debian:trixie", "scratch-{n}", "2", "1 GiB", "scratch-net", "1", "No"]]
def tpl_window(sel=0, over="", rows=tpl_rows, sub="2 templates"):
    return window(table(tpl_cols, rows, sel={sel} if sel is not None else ()), "Templates", sub=sub, over=over)
newmenu = create_menu(["Agent sandbox", "Debian scratch"], mark=M(2))
ws = [(k, s, t, r) for k, s, t, r in S02_MOUNTS]
new_mounts = [("Volume", "sandbox-2-home", "/home/agent", False), ("Folder", HOME + "/clankerd-2", "/workspace", False)] + ws[3:]
T = dict(name="sandbox-2", image="ghcr.io/monai/sandbox:full", memory="8G", start=True)
D = dict(name="scratch-1", image="debian:trixie", memory="1G")
banner_t = '<span>From template <b>Agent sandbox</b>. Change anything, then Create.</span>'
banner_d = '<span>From template <b>Debian scratch</b>. Change anything, then Create.</span>'
D_new = dict(D, mounts=[("Volume", "scratch-data", "/data", False)], sel=0, net_new=("scratch-net", "Shared, automatic subnet"), new_volumes=[("scratch-data", "32 GiB")])
story("S03", "Another sandbox from a template", "Give me a fresh sandbox like the last one, called sandbox-2, with a different workspace folder.",
 S("Pick the template", main(over=newmenu, mark_menu=M(1)),
   N(1, "The ▾ beside + (or press and hold +) opens the menu of other ways to add a machine. A click on + itself would open a blank New Machine sheet."),
   N(2, "New from Template ▸ lists the templates. Also: File ▸ New from Template from any page, or double-click a row in Templates. Wherever the sheet was opened, Create ends on Machines with the new machine selected.", "*templates")),
 S("Prefilled sheet, override the name", main(over=machine_sheet("General", T, banner=banner_t, mk={"name": 1, "start": 2})),
   N(1, "The normal New Machine sheet. The pattern prefills sandbox-1; the user types <b>sandbox-2</b>.", "*templates"),
   N(2, "Start after creating comes from the template.", "*templates")),
 S("Volumes: clankerd-home is busy", main(over=machine_sheet("Storage", dict(T, mounts=ws, sel=0, editor=grid(("Type:", pop("Volume")), ("Volume:", M(1) + '<span class="NSComboBox">clankerd-home</span><span class="warn-message">⚠ In use by clankerd (running).</span>'), ("Guest path:", tf("/home/agent")))), banner=banner_t)),
   N(1, "Two machines may reference a volume, but only one can run with it. The app warns before Create, since start would fail with “volume is in use”.", "volume_ls", "machine_inspect")),
 S("A new volume name and a new folder", main(over=machine_sheet("Storage", dict(T, mounts=new_mounts, sel=0, editor=grid(("Type:", pop("Volume")), ("Volume:", M(1) + '<span class="NSComboBox">sandbox-2-home</span>'), ("Guest path:", tf("/home/agent"))),
     new_volumes=[("sandbox-2-home", "16 GiB")]), banner=banner_t, mk={"mounts": 2, "info": 3})),
   N(1, "The user types a new name over clankerd-home.", "volume_ls"),
   N(2, "/workspace now points at ~/projects/agent/clankerd-2, picked with Choose….", "machine_create"),
   N(3, "The size comes from the template’s row. On Create the app calls volume create, then machine create. clankerd-storage was removed with −, which only changes this new machine.", "volume_create", "machine_create")),
 S("Variant: the template’s network does not exist", main(over=machine_sheet("Network", D_new, banner=banner_d, mk={"info": 1})),
   N(1, "Debian scratch names scratch-net. No network has that name, so the app will create it from the template’s settings. If one existed, it would be used as is and no line would show.", "network_ls", "network_create", "*templates")),
 S("Variant: its volume does not exist either", main(over=machine_sheet("Storage", dict(D_new, editor=grid(("Type:", pop("Volume")), ("Volume:", '<span class="NSComboBox">scratch-data</span>'), ("Guest path:", tf("/data")))), banner=banner_d, mk={"info": 1})),
   N(1, "Create calls network create and volume create first, then machine create. An existing volume of that name would be used as is.", "volume_ls", "network_create", "volume_create", "machine_create")),
 S("Create, then start", main(sel=("sandbox-2",), insp=None, extra={"sandbox-2": ["starting", "ghcr.io/monai/sandbox:full", "2", "8 GiB", "default", "—"]}, insp_html=insp_machine("sandbox-2", state="starting"), actions=()) ,
   N(None, "Back in the Agent sandbox sheet: the app creates sandbox-2-home, then the machine. The sheet closes; the new row is selected on Machines and shows Starting… for the blocking start (30 s limit).", "volume_create", "machine_create", "machine_start"),
   N(None, "If a later step fails, what was already created (network, volume, Created machine) stays. The alert names it; nothing is rolled back. If the machine was not created the sheet stays open; if it was, it is selected on Machines.")))

# ------------------------------------------------------------------ S04
stopped = {"clankerd": {0: "stop", 5: "—"}}
shell_cmd = "/Applications/clankerd.app/…/vmctl machine exec -it clankerd /bin/bash"
alt = {"Stop": ("Stop with Timeout…", "⌥⌘.")}
ctx_stop = floating(machine_menu("Stop", rename=alt, marks={"Stop": 1}), 330, 120)
story("S04", "Daily loop: start, shell, stop", "Start clankerd, work in a shell, stop it later.",
 S("Stopped, select and start", main(over_t=stopped, state="stop"),
   N(None, "Select clankerd; ▶ (Start) in the toolbar, Machine ▸ Start (⌘↩) or the context menu.", "machine_start")),
 S("Starting…", main(over_t={"clankerd": {0: "starting", 5: "—"}}, state="starting", actions=()),
   N(None, "Start blocks until the guest is ready, at most 30 s, with no progress. The spinner sits in the row; the rest of the window stays usable. Starting… exists only in the app.", "machine_start")),
 S("Running, address follows", main(),
   N(None, "Addresses may arrive after start returns, so the app re-inspects until they do.", "machine_inspect", "machine_ls")),
 S("Open Shell in Terminal", side_by(terminal("juozas — vmctl machine exec -it clankerd /bin/bash — 80×24", f'    {M(1)}<span class="dim">$ {shell_cmd}</span>\nagent@clankerd:/workspace$ <span class="prompt"></span>')),
   N(1, "Machine ▸ Open Shell (⌃⌘T) opens Terminal.app with a generated command file, so no automation permission is needed. The app adds its global options. Closing the window ends this exec session only; the machine keeps running.", "machine_exec")),
 S("Stop", main(over=ctx_stop),
   N(1, "■ (Stop) in the toolbar or ⌘. uses the 10 s default, then SIGKILL. Holding ⌥ in the menu swaps in the alternate item with a timeout.", "machine_stop")),
 S("Stop with a timeout", main(over=alert("Stop “clankerd”?", "The workload gets SIGTERM, then is killed after the timeout.", [btn("Cancel"), btn("Stop", "default")], extra=grid(("Timeout:", M(1) + tf("60", "s") + ' <span class="NSStepper"></span> seconds')))),
   N(1, "Maps to --time.", "machine_stop")),
 S("Stopping… takes too long", main(over_t={"clankerd": {0: "stopping"}}, state="stopping", actions=("stop",), over=floating(machine_menu("Kill", ("Start", "Open Shell", "Reimage…"), alt, {"Kill": 2}), 330, 120)),
   N(2, "Machine ▸ Kill sends SIGKILL now. Both calls take the machine’s lock, so Kill may wait for Stop (not verified on macOS). If Stop already won, Kill returns conflict “not running” and the app ignores it.", "machine_kill", "machine_stop")),
 S("Stopped", main(over_t={"clankerd": {0: "k137", 5: "—"}}, state="k137"),
   N(None, "A killed machine reads Stopped (exited 137). A clean stop shows the workload’s code. Stopping a stopped machine succeeds silently.", "machine_ls")))

# ------------------------------------------------------------------ S05
def runform(f, tab="General", mk=None): return main(over=machine_sheet(tab, f, mode="run", mk=mk))
R = dict(image="debian:trixie", cmd="uname -a")
def output(body, status, btns, title="Run: debian:trixie uname -a", top=60):
    return sheet(f'<h3>{title}</h3><div class="NSTextView" style="height:260px">{body}</div><p class="help" style="margin-top:8px">{status}</p>{btns}', w=640, top=top)
story("S05", "Run a one-off command", "Run uname -a in debian:trixie, read the output, leave nothing behind.",
 S("Run Command…", runform(R, mk={"image": 1, "cmd": 2, "how": 3, "ok": 4}),
   N(1, "⇧⌘R (File ▸ Run Command…) opens the same tabbed sheet as New Machine, so every create parameter is available. It adds nothing to keep, so it has no toolbar control.", "machine_run"),
   N(2, "Arguments after the image. Empty keeps the image command."),
   N(3, "Show output (default), Detached, or Interactive."),
   N(4, "Run (Return).", "machine_run")),
 S("Live output", main(over=output(f'{M(1)}<span class="dim">stdout and stderr, as they arrive</span>\nLinux machine-4b1d90ce 6.12.0 #1 SMP aarch64 GNU/Linux\n', f'{M(2)}{SPIN}Running. The machine is removed when the command ends; volumes are kept.', buttons(M(3) + btn("Stop")))),
   N(1, "Output streams live (the GUI follows CLI behaviour; MCP captures 64 KiB after completion and times out at 1–300 s). No GUI timeout.", "machine_run"),
   N(2, "A missing image is pulled first, with the same blocking indeterminate state as S02.", "image_pull"),
   N(3, "Stop = first Ctrl-C: SIGINT to the workload. ⌘. does the same.", "machine_run")),
 S("Stop pressed once", main(over=output("^C\n", f'{SPIN}SIGINT sent. Waiting for the workload.', buttons(M(1) + btn("Force Stop", "destructive")), title="Run: debian:trixie sleep 600")),
   N(1, "Second press force-removes the machine; exit status 130.", "machine_run", "machine_rm")),
 S("Finished", main(over=output("Linux machine-4b1d90ce 6.12.0 #1 SMP aarch64 GNU/Linux\n", f'{M(1)}Exit code <b>0</b>. Machine removed after the run.', buttons(btn("Copy Output"), btn("Done", "default")))),
   N(1, "A non-zero code is shown the same way, not as an alert: it is the command’s result. The machine is gone, so Done returns to the page the user was on; nothing is revealed.", "machine_run")),
 S("Variant: detached", main(over=machine_sheet("General", dict(image="debian:trixie", cmd="sleep infinity", name="dev", how="detach"), mode="run", mk={"how": 1})),
   N(1, "Creates and starts, then switches to Machines and selects <b>dev</b>. No output sheet. If the start fails, the machine remains as Created, is selected there, and the alert says so.", "machine_run")),
 S("Variant: interactive one-off", side_by(main(over=machine_sheet("General", dict(image="debian:trixie", cmd="bash", how="tty"), mode="run", mk={"how": 1})),
     terminal("vmctl machine run -it debian:trixie bash", f'root@machine-9f02c1aa:/# {M(2)}<span class="prompt"></span>')),
   N(1, "Interactive needs a real TTY, so Run hands off to Terminal.app.", "machine_run"),
   N(2, "Exit the shell and the machine is removed, so the app reveals nothing and stays on the current page.", "machine_run")))

# ------------------------------------------------------------------ S06
def execsheet(body, status, btns, running=False, mk=True):
    m = (lambda n: M(n)) if mk else (lambda n: "")
    form = grid(("Command:", m(1) + tf("docker run --rm hello-world", "")), ("User:", m(2) + tf("Machine default: root", "", True)), ("Working directory:", tf("Machine default: /", "", True)),
                ("Environment:", '<span class="NSTokenField" style="width:260px"><span class="token">DOCKER_CLI_HINTS=false</span></span>'))
    seg = '<span class="NSSegmentedControl"><span class="is-selected">All</span><span>stdout</span><span>stderr</span></span>'
    return sheet(f'<h3>Run Command in “dind”</h3>{form}<div style="margin:10px 0 4px">{m(3)}{seg}</div><div class="NSTextView" style="height:200px">{body}</div><p class="help" style="margin-top:8px">{status}</p>{btns}', w=640, top=52)
dindrun = {"dind": {0: "run"}}
story("S06", "Run a command in a running machine", "Run docker run --rm hello-world inside dind.",
 S("dind cannot take commands yet", main(sel=("dind",), insp="dind", workload="exited (1)", actions=("stop",)),
   N(None, "In the sample state dind’s workload has exited: exec would fail. Run Command in Machine… and Open Shell are disabled, and the inspector says why. Stop, then Start, for a fresh workload.", "machine_inspect", "machine_stop", "machine_start")),
 S("Exec sheet", main(sel=("dind",), insp="dind", over_t=dindrun, state="run", over=execsheet("", "Runs as a separate session. The machine’s user and working directory apply when left empty.", buttons(btn("Close"), M(4) + btn("Run", "default")))),
   N(1, "Machine ▸ Run Command in Machine… (⌘E). Split into arguments like a shell; no shell is invoked.", "machine_exec"),
   N(2, "User, working directory and environment map to exec options.", "machine_exec"),
   N(3, "stdout and stderr are kept apart and can be viewed alone."),
   N(4, "No stdin or tty here; use Open Shell for that.")),
 S("Running, can be stopped", main(sel=("dind",), insp="dind", over_t=dindrun, state="run", over=execsheet("Unable to find image 'hello-world:latest' locally\nlatest: Pulling from library/hello-world\n", f'{SPIN}Running', buttons(M(1) + btn("Stop")), mk=False)),
   N(1, "Stop cancels the job, matching machine_exec_result with cancel: the job ends “cancelled”. Job IDs exist only over MCP and stay hidden.", "machine_exec", "machine_exec_result")),
 S("Exit code", main(sel=("dind",), insp="dind", over_t=dindrun, state="run", over=execsheet("Hello from Docker!\nThis message shows that your installation appears to be working correctly.\n…", f'{M(1)}Exited with code <b>0</b>.', buttons(btn("Close"), btn("Run Again", "default")), mk=False)),
   N(1, "Final state is one of exited, cancelled, timed_out, failed. The GUI streams live and sets no timeout; MCP limits (64 KiB per stream, 3600 s, 32 jobs) do not apply.", "machine_exec_result")),
 S("Error: not running", main(sel=("dind",), insp="dind", over_t={"dind": {0: "stop", 5: "—"}}, state="stop", over=alert("The command could not run.", f"{M(1)}“dind” is not running. Start it, then try again.", [btn("Cancel"), btn("Start Machine", "default")])),
   N(1, "Kind <b>conflict</b>, for instance when an agent stopped dind while the sheet was open.", "machine_exec", "machine_start")))

# ------------------------------------------------------------------ S07
def logsheet(name, text, note):
    return sheet(f'<h3>Logs — {name}</h3><div class="NSTextView" style="height:340px">{text}</div><p class="help" style="margin-top:8px">{M(1)}{note}</p>'
        + buttons(btn("Done", "default"), left=M(2) + btn("Reload") + " " + btn("Save…")), w=680)
conerr = {"builder": {}}
story("S07", "Why did it stop?", "Tell apart an exited workload, a dead machine and a failed start, and act.",
 S("Table tells them apart", main(sel=("dind",), insp="dind", workload=f"{M(2)}exited (1)", actions=("stop",)),
   N(None, "Status column: <b>Running — workload exited</b>, <b>Dead</b>, <b>Stopped (exited 0)</b>. ls includes all machines.", "machine_ls"),
   N(2, "Only inspect knows the workload state, so the app inspects each running machine. The VM still runs; exec fails.", "machine_inspect")),
 S("Read the console", main(sel=("dind",), insp="dind", over=logsheet("dind", "[    0.000000] Booting Linux on physical CPU 0x0\n[    0.412] guestd: ready\ndockerd-entrypoint: starting\nfailed to start daemon: Error initializing network controller\n[    3.104] guestd: workload exited with status 1\n",
     "Snapshot of the console: kernel, guestd and workload since creation. No follow. The app reads the whole log like the CLI (MCP returns only the first 64 KiB).")),
   N(1, "Machine ▸ Show Logs (⌘L).", "machine_logs"),
   N(2, "Reload re-reads; Save… writes the bytes to a file.", "machine_logs")),
 S("A dead machine with a saved error", main(sel=("builder",), insp="builder", error=f"{M(1)}virtual network helper unavailable", actions=("start",), extra={}),
   N(1, "Dead means the VM ended without a request (crash, host reboot; exit −1). builder also carries the text saved by its failed start in state.error.", "machine_inspect")),
 S("Try again: start fails", main(sel=("builder",), insp="builder", error="virtual network helper unavailable", over=alert("“builder” did not start.", f"{M(1)}The virtual network helper is unavailable.", [btn("Show Logs"), btn("Helper Settings…"), M(2) + btn("OK", "default")])),
   N(1, "Kind <b>unavailable</b>. A start that is not ready within 30 s, a vanished folder, a busy volume or an inactive bridge interface fail here too, each with its own text.", "machine_start"),
   N(2, "Next action: fix the cause, then Start. The log is empty if the machine never booted.", "machine_logs")),
 S("Next action for an exited workload", main(sel=("dind",), insp="dind", workload="exited (1)", actions=("stop",), over=floating(machine_menu("Stop", ("Start", "Open Shell", "Run Command in Machine…", "Reimage…"), marks={"Stop": 1}), 300, 140)),
   N(1, "There is no restart operation or policy: Stop, then Start.", "machine_stop", "machine_start")))

# ------------------------------------------------------------------ S08
E = dict(name="sandbox", image="debian:trixie")
def edit(tab, f, mk=None, banner=None, footer=None, over=""):
    return main(sel=("sandbox",), insp="sandbox", over=machine_sheet(tab, f, mode="edit", title="Edit “sandbox”", mk=mk, banner=banner or "Grey fields were fixed when the machine was created.", footer=footer) + over)
emounts = [("Folder", HOME + "/clankerd", "/workspace", False), ("Volume", "data", "/data", False)]
story("S08", "Change a stopped machine", "Give sandbox more memory and CPUs, change its mounts, sockets, pull policy and network.",
 S("Running machines are read-only", main(over=machine_sheet("General", dict(name="clankerd", image="ghcr.io/monai/sandbox:full", memory="8G", running=True), mode="edit", title="Edit “clankerd”", banner=f'<span>{M(1)}<b>clankerd is running.</b> Stop it to edit.</span>{btn("Stop")}', footer=buttons(btn("Close", "default"))).replace("NSStepper", "NSStepper is-disabled").replace('class="NSTextField s"', 'class="NSTextField s is-disabled"')),
   N(1, "Machine ▸ Edit… (⌘I) on a running machine: all fields disabled, no Apply. update would return conflict.", "machine_inspect", "machine_stop")),
 S("CPUs and memory", edit("General", dict(E, cpus="4", memory="4G"), mk={"name": 1, "cpus": 2, "memory": 3}),
   N(1, "Fixed: name, image, command, entrypoint, environment, user, working directory, tty, interactive, stop signal. Settings that can override the image read as their resolved state. Image has its own Reimage… button.", "machine_inspect"),
   N(2, "CPUs above 255 are capped by clankerd.", "machine_update"),
   N(3, "The same size field as New Machine (S02).", "machine_update")),
 S("Mounts: add and remove", edit("Storage", dict(E, mounts=emounts, sel=1, editor=grid(("Type:", pop("Volume")), ("Volume:", '<span class="NSComboBox">data</span>'), ("Guest path:", tf("/data")))), mk={"mounts": 1}),
   N(1, "+ adds /data, − removes the old /old-cache row. Changing a row is sent as remove plus add; removes apply first.", "machine_update")),
 S("Network: move or none", edit("Network", dict(net="team (shared)"), mk={"net": 1}),
   N(1, "Another network or None. At most one.", "machine_update", "network_ls")),
 S("Advanced: pull policy and socket binding", edit("Advanced", dict(E, pull="Never", sockets=[["/Users/juozas/.ssh/agent.sock", "/run/host/ssh-agent.sock"]], socksel=True), mk={"pull": 1, "sock": 2, "ok": 3}),
   N(1, "Pull policy stays editable and applies at the next reimage.", "machine_update"),
   N(2, "Add or remove bindings; removal is by guest path.", "machine_update"),
   N(3, "Apply sends one update with only the changed fields. It is disabled until something changes.", "machine_update")),
 S("Error: duplicate target", edit("Storage", dict(E, mounts=emounts + [("Folder", HOME + "/pi", "/data", False)], sel=2), over=alert("The changes could not be applied.", f"{M(1)}Two mounts use the guest path /data. Each path can be mounted once.", [btn("OK", "default")])),
   N(1, "Kind <b>invalid_parameter</b>; nothing changes. The same alert shape reports <b>conflict</b> if the machine was started elsewhere meanwhile.", "machine_update")),
 S("Applied", main(sel=("sandbox",), over_t={"sandbox": {2: "4", 3: "4 GiB", 4: "team"}}, insp="sandbox", process=True, cpus="4", mem="4 GiB", network="team", mounts=[("/workspace", "~/projects/agent/clankerd"), ("/data", "volume data")]),
   N(None, "Sheet closes; table and inspector reload. The result of update is success or one error per target.", "machine_update", "machine_inspect")))

# ------------------------------------------------------------------ S09
def reimage(extra="", pull=True):
    box = lambda t, items: f'<div style="flex:1"><div class="NSBox-title">{t}</div><div class="NSBox-content" style="min-height:96px">{items}</div></div>'
    return sheet('<h3>Reimage “sandbox”</h3>' + grid(("New image:", M(1) + '<span class="NSComboBox" style="width:260px">debian:trixie</span>'), ("", M(2) + check("Pull the newest version first", pull)), ("help", "For this reimage only; the saved pull policy does not change."))
        + f'<div style="display:flex;gap:10px;margin-top:14px">{box(M(3) + "Kept", "Volumes and their contents<br>Folder mounts, socket bindings<br>Your command, environment, user and other overrides<br>CPUs, memory, network, name, ID")}{box("Replaced", "The root disk: everything installed or written outside a volume or folder is lost.<br>Image defaults are merged again.")}</div>{extra}'
        + buttons(btn("Cancel"), M(4) + btn("Reimage", "destructive")), w=560, top=70)
sb = dict(sel=("sandbox",), insp="sandbox")
story("S09", "Upgrade the image, keep my data", "Move sandbox to a newer debian:trixie.",
 S("Stop first", main(over=alert("Reimage needs a stopped machine.", f"{M(1)}“clankerd” is running. Stop it, then reimage.", [btn("Cancel"), btn("Stop Machine", "default")])),
   N(1, "Shown if Machine ▸ Reimage… targets a running machine. sandbox itself is already stopped, so the story continues with it.", "machine_stop", "machine_reimage")),
 S("Reimage sheet", main(over=reimage(), **sb),
   N(1, "Same or another image.", "machine_reimage"),
   N(2, "Needed because the saved pull policy Missing would reuse the cached image.", "image_pull"),
   N(3, "Kept and replaced are stated before the action."),
   N(4, "Destructive, so not the default button. Return does nothing destructive.", "machine_reimage")),
 S("Pull, then reimage", main(over=sheet(M(1) + progress("Pulling debian:trixie…", "No progress or cancel. Then the root disk of “sandbox” is replaced."), w=420, top=100), **sb),
   N(1, "Two blocking calls in one sheet. If the pull fails (unavailable), the machine is untouched.", "image_pull", "machine_reimage")),
 S("Start", main(over_t={"sandbox": {0: "starting"}}, state="starting", actions=(), **sb),
   N(None, "Success closes the sheet. The user starts the machine; folders and volumes mount as before.", "machine_start")))

# ------------------------------------------------------------------ S10
net_rows = [["default", "Shared", "192.168.64.0/24", "automatic", "4"], ["lab", "Host-only", "192.168.120.0/24", "fd42:1::/64", "0"], ["lan", "Bridged (en0)", "—", "—", "0"], ["team", "Shared", "automatic", "automatic", "1"]]
def nets(sel=None, over="", insp=None, rows=net_rows):
    t = table(["Name", "Mode", "IPv4", "IPv6", "Machines"], rows, sel={sel} if sel is not None else ())
    return window(t, "Networks", sub=f"{len(rows)} network{'s' if len(rows) != 1 else ''}", insp=insp, over=over)
def netinsp(name, members, ipv4="automatic"):
    return f'<section><b>{name}</b><br><span class="secondary mono">c81f02d7a9e4</span></section>' + section("Virtual Network", [("Mode", "Shared"), ("IPv4", ipv4), ("IPv6", "automatic"), ("Created", "Today 10:12")]) + section("Machines", [(m, s) for m, s in members])
story("S10", "Connect machines on a network", "Create team, lab and lan, see who is on them, copy an address.",
 S("Create a shared network", nets(over=sheet(network_form("team", mk={"name": 1, "mode": 2, "v4": 3}), w=500, top=70), rows=net_rows[:1]),
   N(1, "+ on Networks, or File ▸ New Network… from any page. After Create the new network is selected on Networks. Up to 128 characters; “none” is reserved.", "network_create"),
   N(2, "Shared is the default."),
   N(3, "Empty subnets are chosen automatically. At most one per family.", "network_create")),
 S("Create lab with chosen subnets", nets(over=sheet(network_form("lab", "Host-only", "192.168.120.0/24", "fd42:1::/64", warn="clankerd accepts this, but a host-only network with an IPv6 subnet always fails when a machine starts. Clear the IPv6 subnet or choose Shared.", mk={"v4": 1, "warn": 2}), w=500, top=60), rows=net_rows[:1] + net_rows[3:]),
   N(1, "Format and private-range errors are reported at create; a subnet already in use only at start.", "network_create"),
   N(2, "The app warns but does not block: the contract allows the create. The sample lab has this setting; the README example with these subnets is a shared network.", "network_create")),
 S("Create lan, bridged", nets(over=sheet(network_form("lan", "Bridged", iface="en0", mk={"iface": 1}), w=500, top=80), rows=net_rows[:2] + net_rows[3:]),
   N(1, "Interface field appears only for Bridged and subnet fields disappear. The helper knows the supported interfaces but CLI and MCP do not expose the list, so the combo box suggestions are GUI-only; any name can be typed.", "network_create", "*interface list")),
 S("List and members", nets(3, insp=netinsp("team", [("worker", "Created")])),
   N(None, "Subnet shows “automatic” until assigned. Members are derived from each machine’s host_config; the network record has none. View ▸ Show Inspector (⌥⌘I).", "network_ls", "network_inspect", "machine_inspect")),
 S("A running member’s addresses", main(sel=("worker",), insp=None, over_t={"worker": {0: "run", 5: "192.168.65.2"}},
     insp_html='<section><b>worker</b></section>' + section("Network", [("Network", "team"), ("IPv4", M(1) + "192.168.65.2 " + btn("Copy")), ("IPv6", "fd9a:2b::2/64"), ("Route", "0.0.0.0/0 via 192.168.65.1 eth0"), ("Route", "192.168.65.0/24 eth0"), ("DNS", "192.168.65.1"), ("Search", "—"), ("Default route", "IPv4 yes, IPv6 no")])),
   N(1, "network_status exists only for running, networked machines. Copy puts the bare IPv4 on the pasteboard.", "machine_inspect", "machine_start")),
 S("Delete a network in use", nets(3, rows=net_rows[:3] + [["team", "Shared", "192.168.65.0/24", "automatic", "1"]], insp=netinsp("team", [("worker", "Running")], "192.168.65.0/24"), over=alert("“team” cannot be deleted.", f"{M(1)}It is in use by the machine worker. Move or remove that machine first.", [btn("OK", "default")])),
   N(1, "Edit ▸ Delete (⌘⌫), the context menu or the Delete key on the selected row. Kind <b>conflict</b>; members in any state count. default can be deleted when unused.", "network_rm")))

# ------------------------------------------------------------------ S11
vol_rows = [["clankerd-home", "16 GiB", "clankerd", "Today 09:02"], ["clankerd-storage", "16 GiB", "clankerd", "Today 09:02"], ["data", "32 GiB", "—", "Today 11:40"], ["dind-data", "16 GiB", "dind", "12 Dec"]]
def vols(sel=None, over="", insp=None, rows=vol_rows):
    t = table(["Name", "Size", "Used By", "Created"], rows, sel={sel} if sel is not None else ())
    return window(t, "Volumes", sub=f"{len(rows)} volumes", insp=insp, over=over)
def volinsp(name, size, users, mark=""):
    return f'<section>{mark}<b>{name}</b></section>' + section("Volume", [("Size", size), ("Disk", "…/clankerd/volumes/" + name), ("Created", "Today")]) + section("Used By", [(u, s) for u, s in users] or [("", "No machines")])
story("S11", "Manage volumes", "Create data (32 GiB), see who uses volumes, delete one; create a machine without leaving Volumes first.",
 S("Create", vols(over=sheet(volume_form("data", "32G", mk={"name": 1, "size": 2}), w=480, top=80), rows=[r for r in vol_rows if r[0] != "data"]),
   N(1, "+ on Volumes, or File ▸ New Volume… from any page. Same name rules as machines.", "volume_create"),
   N(2, "One size field, as in S02: 32G. An existing name returns conflict “already exists”.", "volume_create")),
 S("Created: data is selected", vols(2, insp=volinsp("data", "32 GiB", [], M(2))),
   N(None, "After Create the new volume is selected on Volumes. Used By is derived from machines’ mounts; nothing uses data yet. Used space is not reported.", "volume_ls", "machine_inspect"),
   N(2, "Inspector shows path, size, created.", "volume_inspect")),
 S("Delete data", vols(2, over=alert("Delete the volume “data”?", f"{M(1)}All data on it is permanently deleted. You can’t undo this.", [btn("Cancel", "default"), M(2) + btn("Delete", "destructive")], critical=True)),
   N(1, "Asked from Edit ▸ Delete (⌘⌫), the context menu or the Delete key on the row. Critical NSAlert; Cancel is the default.", "volume_rm"),
   N(2, "No force option exists.", "volume_rm")),
 S("Delete a volume in use", vols(0, over=alert("“clankerd-home” cannot be deleted.", f"{M(1)}It is in use by machine clankerd. Remove that machine first (stopping is not enough).", [btn("OK", "default")])),
   N(1, "Kind <b>conflict</b>, whatever the machine’s state. The app does not disable Edit ▸ Delete for it, so the reason is visible.", "volume_rm")),
 S("⌘N while on Volumes", vols(None, over=machine_sheet("General", dict(name="web", image="ghcr.io/monai/sandbox:full", memory="8G"), mk={"name": 1}), rows=[r for r in vol_rows if r[0] != "data"]),
   N(1, "File ▸ New Machine… (⌘N) opens its sheet over the current page; the sidebar stays on Volumes while the sheet is open. A click on the toolbar + here would create a volume.", "machine_create"),
   N(None, "The same holds for every File ▸ New item (New Machine…, New from Template, New Template…, New Volume…, New Network…), for Run Command… and for Pull Image….")),
 S("Create reveals the machine", main(sel=("web",), insp="web", state="created", extra={"web": ["created", "ghcr.io/monai/sandbox:full", "2", "8 GiB", "default", "—"]}),
   N(None, "After Create the app switches the sidebar to the new item’s page, here Machines, and selects it. Every File ▸ New item does this with its own page.", "machine_create"),
   N(None, "A foreground Run Command removes its machine after the run, so nothing is revealed. A failed create stays on the sheet with the error.")))

# ------------------------------------------------------------------ S12
img_rows = [["ghcr.io/monai/sandbox:full", "a81c4f09d2b7", "1.9 GiB", "Today"], ["debian:trixie", "5d2e77b1c0aa", "49 MiB", "Today"], ["alpine:3.20", "9b0f3c21e8d4", "4 MiB", "2 Dec"], ["localhost:5001/clankerd-dind", "c4471de09f13", "412 MiB", "12 Dec"]]
two = img_rows + [["localhost:5001/clankerd-dind:2026-12", "c4471de09f13", "412 MiB", "12 Dec"]]
def imgs(sel=(), over="", insp=None, rows=img_rows, status=""):
    t = table(["Reference", "Image ID", "Size", "Pulled"], [[r[0], f'<span class="mono">{r[1]}</span>', r[2], r[3]] for r in rows], sel=sel) + (f'<div class="spacer"></div><div class="statusline">{status}</div>' if status else "")
    return window(t, "Images", sub=f"{len(rows)} references", insp=insp, over=over)
story("S12", "Manage images", "Pull, list, remove a reference, force-remove an ID with several references.",
 S("Pull Image…", imgs(over=sheet('<h3>Pull Image</h3>' + grid(("Reference:", M(1) + tf("debian:trixie"))) + '<p class="help" style="margin-top:8px">linux/arm64, anonymous registries. Always contacts the registry.</p>' + buttons(btn("Cancel"), btn("Pull", "default")), w=460, top=90)),
   N(1, "A click on + on Images, or File ▸ Pull Image… from any page.", "image_pull")),
 S("Pulling", imgs(over=sheet(M(1) + progress("Pulling debian:trixie…", "No progress or cancel. The window stays modal until the registry answers and the base disk is built."), w=440, top=90)),
   N(1, "Ends on Images with the pulled reference selected; errors are unavailable (network, auth) or invalid_parameter (reference).", "image_pull")),
 S("Someone else holds the cache lock", imgs(rows=[], status=f"{SPIN}{M(1)}Waiting for another image operation to finish (an agent or the CLI may be pulling)…"),
   N(1, "image ls, rm, pull and creates wait on one lock. The table loads late instead of failing.", "image_ls", "image_pull")),
 S("List", imgs({0}, insp='<section><b>sandbox:full</b></section>' + section("Image", [("ID", "sha256:a81c4f09d2b7…"), ("References", "ghcr.io/monai/sandbox:full"), ("Size", "1.9 GiB compressed"), ("Layers", "14"), ("Pulled", "Today 08:55")])),
   N(None, "One row per reference, newest first; untagged images read &lt;none&gt;. Size is the compressed sum.", "image_ls")),
 S("Remove a reference", imgs({4}, rows=two, over=alert("Remove “localhost:5001/clankerd-dind:2026-12”?", f"{M(1)}Only this reference is removed; the image stays under its other reference. Existing machines are not affected.", [btn("Cancel", "default"), btn("Remove", "destructive")])),
   N(1, "Edit ▸ Delete (⌘⌫), the context menu or the Delete key on a row removes that reference.", "image_rm")),
 S("Remove by ID: refused", imgs({3, 4}, rows=two, over=alert("The image has several references.", f"{M(1)}c4471de09f13 is tagged twice. Force removes the image with both references.", [btn("Cancel", "default"), M(2) + btn("Force Remove", "destructive")], critical=True)),
   N(1, "Selecting all rows of one ID and pressing the Delete key (or Edit ▸ Delete) removes by ID; without force clankerd returns <b>conflict</b>.", "image_rm"),
   N(2, "Repeats the call with force.", "image_rm")))

# ------------------------------------------------------------------ S13
ttpl = dict(tname="Agent sandbox", name="sandbox-{n}", image="ghcr.io/monai/sandbox:full", memory="8G", start=True, v4="192.168.64.0/24")
def tplsheet(tab, f, mk=None, sel=None, rows=(), sub="none", **kw):
    return tpl_window(sel, machine_sheet(tab, f, mode="template", mk=mk, **kw), rows=list(rows), sub=sub)
def ctx_t(selected, mk=""):
    items = [("Create from Template…", ""), None, ("Edit Template…", ""), ("Duplicate", "⌘D"), ("Rename", ""), None, ("Delete", "⌘⌫")]
    out = "".join("<hr>" if i is None else f'<div class="NSMenuItem {"is-selected" if i[0] == selected else ""}">{M(1) if i[0] == selected and mk else ""}{i[0]}{f"<kbd>{i[1]}</kbd>" if i[1] else ""}</div>' for i in items)
    return f'<div class="NSMenu" style="position:absolute;left:300px;top:110px;z-index:20">{out}</div>'
story("S13", "Manage templates", "Create a machine template; edit, rename, duplicate, delete; save one from a machine.",
 S("New Template…", window(table(tpl_cols, []), "Templates", sub="none", mark_new=M(1)),
   N(1, "A click on + on Templates, or File ▸ New Template… from any page. A template is a saved set of machine create parameters.", "*templates")),
 S("The editor is the New Machine sheet", tplsheet("General", ttpl, mk={"tname": 1, "name": 2, "ok": 3}),
   N(1, "Template name is the only extra field, besides the name pattern and Start after creating.", "*templates"),
   N(2, "{n} is the only variable.", "*templates"),
   N(3, "Save calls nothing in clankerd; the new template is selected on Templates.", "*templates")),
 S("Storage and Network are saved too", side_by(tplsheet("Storage", dict(ttpl, mounts=S02_MOUNTS, sel=0, editor=grid(("Type:", pop("Volume")), ("Volume:", M(1) + '<span class="NSComboBox">clankerd-home</span>'), ("Size:", size_field("16G", "volume")), ("help", "Used only if the volume does not exist."), ("Guest path:", tf("/home/agent")))), mk={}),
     tplsheet("Network", ttpl, mk={"net": 2})),
   N(1, "A volume row also saves a size. If the volume is missing at create time, the app creates it with that size.", "*templates"),
   N(2, "Network name plus mode, bridge interface (Bridged only) and at most one IPv4 and one IPv6 subnet, the New Network fields. None hides them. A missing network is created from these (S03).", "network_ls", "*templates")),
 S("Edit", side_by(tpl_window(0, ctx_t("Edit Template…", True)), tpl_window(0, machine_sheet("General", dict(ttpl, memory="12G"), mode="template", title="Edit Template"))),
   N(1, "Edit ▸ Edit Template… or the context menu. Save changes the template only; machines already created from it keep their settings.", "*templates")),
 S("Rename", tpl_window(1, rows=tpl_rows[:1] + [[tf(M(1) + "Debian throwaway", "is-focused m2")] + tpl_rows[1][1:]]),
   N(1, "Return, Edit ▸ Rename or the context menu edits the name in the row.", "*templates")),
 S("Duplicate", tpl_window(1, rows=tpl_rows[:1] + [[tf(M(1) + "Agent sandbox copy", "is-focused m2")] + tpl_rows[0][1:]] + tpl_rows[1:], sub="3 templates"),
   N(1, "⌘D on Agent sandbox: the copy appears below with its name editable.", "*templates")),
 S("Delete", tpl_window(1, alert("Delete the template “Debian scratch”?", f"{M(1)}Machines created from it are not affected.", [btn("Cancel", "default"), btn("Delete", "destructive")])),
   N(1, "Edit ▸ Delete (⌘⌫), the context menu or the Delete key on the selected row.", "*templates")),
 S("Save as Template from a machine", side_by(tpl_window(None, create_menu(sorted(MACHINES), "Templates", M(1))), main(sel=("dind",), insp="dind", workload="exited (1)", actions=("stop",), over=sheet(save_template_form("dind", "Docker host", "dind-{n}", "dind-data (16 GiB)<br>Network default: Shared, 192.168.64.0/24", mk={"tname": 2}, start=False), w=520, top=90))),
   N(1, "On Templates, the ▾ beside + offers New Template from Machine ▸. It is Save as Template for the machine picked: the same sheet opens over Templates, and after Save the new template is selected there. Disabled when there are no machines.", "machine_inspect", "*templates"),
   N(2, "From a machine: Machine ▸ Save as Template… or the context menu, in any state. Volume sizes and network settings are read and saved with the template.", "machine_inspect", "volume_inspect", "network_inspect", "*templates")))

# ------------------------------------------------------------------ S14
def batch(title, rows):
    return sheet(f'<h3>{title}</h3><div class="NSScrollView">{table(["Target", "Result", "Error"], rows)}</div><p class="help" style="margin-top:8px">{M(1)}Every target is tried, in order. Nothing is rolled back.</p>' + buttons(btn("Copy"), btn("Done", "default")), w=600, top=90)
three = ("clankerd", "dind", "worker")
run3 = {"worker": {0: "run", 5: "192.168.65.2"}}
story("S14", "Act on many at once", "Stop three machines, then remove several; see each result.",
 S("Select three", main(sel=three, insp=None, over_t=run3, actions=("stop",), insp_html=f'<section>{M(1)}<b>3 machines selected</b><br><span class="secondary">Select one to inspect it.</span></section>'),
   N(1, "Shift or Command click. Machine menu items that need one machine (Shell, Edit, Logs, Reimage) are disabled."),
   N(None, "■ (Stop) sends one batch stop.", "machine_stop")),
 S("One fails", main(sel=three, insp=None, drop=("worker",), over_t={"clankerd": {0: "stop", 5: "—"}, "dind": {0: "stop", 5: "—"}}, over=batch("Stopped 2 of 3 machines", [["clankerd", "Stopped", ""], ["dind", "Stopped", ""], ["worker", "Failed", "No machine named worker (removed elsewhere)."]])),
   N(1, "The result sheet appears only when a target fails. Here an agent removed worker meanwhile: <b>not_found</b>. An already stopped machine counts as success.", "machine_stop")),
 S("Remove several", main(sel=("builder", "clankerd", "sandbox"), insp=None, actions=("stop",), over=alert("Remove 3 machines?", f"{M(1)}Their root disks are deleted. Named volumes and host folders are kept. clankerd is running.", [btn("Cancel", "default"), btn("Remove", "destructive")], critical=True, extra=check("Force: stop running machines first"))),
   N(1, "Machine ▸ Remove (⌘⌫), the context menu or the Delete key on the selection. Force is unchecked by default.", "machine_rm")),
 S("Partial result", main(sel=("clankerd",), insp=None, drop=("builder", "sandbox"), over=batch("Removed 2 of 3 machines", [["builder", "Removed", ""], ["clankerd", "Failed", "It is running. Stop it, or remove with Force."], ["sandbox", "Removed", ""]])),
   N(1, "clankerd returns <b>conflict</b>; the other two are gone. Failed targets stay selected.", "machine_rm")))

# ------------------------------------------------------------------ S15
def customize_sheet(M):
    def pal(label, body): return f'<span class="pal">{body}<span>{label}</span></span>'
    glyph = lambda g: f'<span class="tbg">{sym(g)}</span>'
    items = (pal("Start", glyph("play.fill")) + pal("Stop", glyph("stop.fill")) + pal("Open Shell", glyph("terminal")) + pal(M(1) + "Remove", glyph("trash"))
             + pal("Space", '<span class="tbg"></span>') + pal("Flexible Space", '<span class="tbg">↔</span>'))
    cap = lambda *g: f'<span class="tbg">{"".join(map(sym, g))}</span>'
    default = (cap("sidebar.left") + '<b>Title</b><span class="spacer"></span>' + cap("play.fill", "stop.fill", "terminal") + '<span class="spacer"></span>'
               + cap("plus") + cap("magnifyingglass") + cap("sidebar.right"))
    return sheet(f'<div class="customize"><p>Drag your favorite items into the toolbar…</p><div class="palette">{items}</div>'
                 f'<p>{M(2)}… or drag the default set into the toolbar.</p><div class="default-set">{default}</div></div>' + buttons(btn("Done", "default")), w=520, top=52)

wk = dict(sel=("worker",), insp="worker", over_t={"worker": {0: "run", 5: "192.168.65.2"}}, state="run")
story("S15", "Clean up", "Force-remove the running worker, then its volume, network and image.",
 S("Remove the running machine", main(over=alert("“worker” is running. Force stop and remove it?", f"{M(1)}The root disk is deleted. The volume <b>data</b> is kept.", [btn("Cancel", "default"), M(2) + btn("Force Remove", "destructive")], critical=True), mounts=[("/data", "volume data")], **wk),
   N(1, "Asked from Machine ▸ Remove (⌘⌫), the context menu or the Delete key on the row. Named volumes survive removal; the alert lists them."),
   N(2, "Remove with Force, no separate stop.", "machine_rm")),
 S("Then the volume", vols(2, over=alert("Delete the volume “data”?", f"{M(1)}All data on it is permanently deleted. You can’t undo this.", [btn("Cancel", "default"), btn("Delete", "destructive")], critical=True)),
   N(1, "Sidebar ▸ Volumes, select data, press Delete (or Edit ▸ Delete). Used By now shows —.", "volume_rm")),
 S("Then the network", nets(3, over=alert("Delete the network “team”?", f"{M(1)}No machine uses it.", [btn("Cancel", "default"), btn("Delete", "destructive")]), rows=net_rows[:3] + [["team", "Shared", "192.168.65.0/24", "automatic", "0"]]),
   N(1, "Sidebar ▸ Networks, then Delete on the team row or Edit ▸ Delete.", "network_rm")),
 S("Then the image", imgs({1}, over=alert("Remove “debian:trixie”?", f"{M(1)}The machine sandbox was created from it and keeps working.", [btn("Cancel", "default"), btn("Remove", "destructive")])),
   N(1, "Edit ▸ Delete or the Delete key on the row. Removing an image never affects existing machines.", "image_rm")),
 S("Optional: put Remove in the toolbar", main(sel=("sandbox",), insp="sandbox", over=customize_sheet(M)),
   N(1, "View ▸ Customize Toolbar… (also in the toolbar’s context menu) opens the standard AppKit sheet. Remove is in the palette only. Dragged in, it gets its own capsule in the center area, never next to +: the delegate refuses other positions. It does what Machine ▸ Remove or Edit ▸ Delete does, alert included.", "*toolbar"),
   N(2, "The default set has no Remove. Items stay symbol-only: display mode customization is off.")))

# ------------------------------------------------------------------ S16
def settings(pane, body):
    tabs_ = "".join(f'<span class="NSToolbarItem {"is-selected" if p == pane else ""}" style="flex-direction:column;height:44px;font-size:11px;gap:2px"><span class="sym">{s}</span>{p}</span>' for p, s in [("General", "gear"), ("Registries", "reg"), ("Advanced", "adv"), ("Network Helper", "net")])
    return (f'<div class="NSWindow" style="width:640px;min-height:380px"><div class="NSTitlebar"><span class="traffic-lights"><i></i><i></i><i></i></span><span class="title">{pane}</span></div>'
            f'<div style="display:flex;justify-content:center;gap:8px;padding:4px;background:var(--chrome);border-bottom:1px solid var(--line)">{tabs_}</div><div class="content">{body}</div></div>')
path = lambda ph, mk: M(mk) + tf(ph, "", True) + " " + btn("Choose…")
story("S16", "Settings", "Point the app at the right directories, registries and helpers.",
 S("General", settings("General", grid(("State directory:", path("~/Library/Application Support/clankerd", 1)), ("Cache directory:", path("~/Library/Caches/clankerd", 2)), ("Runtime directory:", path("$TMPDIR/clankerd-UID", 3)),
       ("help", "Empty fields use the default. Setting only the state directory moves runtime and cache inside it. Keep the runtime path short (Unix socket limit)."), ("Refresh every:", M(4) + pop("2 seconds")), ("help", "Also View ▸ Reload (⌘R).")) + buttons(btn("Restore Defaults"))),
   N(1, "clankerd ▸ Settings… (⌘,). --state-dir. Changing a directory reopens the engine; the list then shows that directory’s resources.", "--state-dir"),
   N(2, "--cache-dir.", "--cache-dir"),
   N(3, "--runtime-dir.", "--runtime-dir"),
   N(4, "An app setting.", "*refresh interval", "machine_ls")),
 S("Registries", settings("Registries", f'{M(1)}<p style="margin-bottom:6px">Use plain HTTP for these registries:</p><div class="NSScrollView">{table(["Host:Port"], [["localhost:5001"]], sel={0})}</div>{bar()}'),
   N(1, "--insecure-registry, repeatable. Needed to pull the dind image.", "--insecure-registry")),
 S("Advanced", settings("Advanced", grid(("vmspawn:", path("Built in (clankerd.app)", 1)), ("Guest environment:", path("Built in (clankerd.app)", 2)))
       + f'<p class="help" style="margin-top:16px">{M(3)}The CLI and MCP server have their own settings. To see the same machines, use the same state directory.</p>'),
   N(1, "--vmspawn. The app ships clankerd-vmspawn with the hypervisor entitlement.", "--vmspawn"),
   N(2, "--guest-management-environment-source.", "--guest-management-environment-source"),
   N(3, "The hidden test backend --dev-guestd is Linux only and has no setting.", "--dev-guestd")),
 S("Network helper", settings("Network Helper", grid(("Status:", M(1) + '<span class="dot running"></span>Installed, running'), ("Service:", '<span class="mono">io.clankerd.network</span>'), ("Log:", '<span class="mono">/var/log/clankerd-network.log</span> ' + btn("Open")))
       + buttons(M(2) + btn("Install or Update…"), btn("Restart…"), btn("Uninstall…", "destructive"))),
   N(1, "Entire pane is beyond the contract. Status only says loaded or not: there is no version or health query.", "*helper status"),
   N(2, "Each needs an administrator password.", "*helper install")),
 S("Restart confirmation", settings("Network Helper", f'<div class="NSAlert critical" style="margin:0 auto"><span class="NSImageView app-icon">clankerd</span><div class="body"><h3>Restart the network helper?</h3><p>{M(1)}Running machines lose networking until each is stopped and started.</p>{buttons(btn("Cancel", "default"), btn("Restart", "destructive"))}</div></div>'),
   N(1, "Same warning for Update and Uninstall.", "*helper restart")))

# ------------------------------------------------------------------ S17
gone = {"clankerd": {0: "stop", 5: "—"}}
story("S17", "Stay in sync", "The CLI and agents change machines behind the app’s back.",
 S("Before", main(),
   N(None, "The app polls on the Settings interval and when it becomes active.", "machine_ls")),
 S("An agent stopped clankerd and created a machine", main(over_t=gone, state="stop", note=" · updated just now", extra={"agent-7f3a": ["run", "debian:trixie", "2", "1 GiB", "default", "192.168.64.9"]}),
   N(None, "Rows update in place; the selection is kept. No notification or animation. Events are only visible to the process that made the change, so polling is the only way.", "machine_ls", "machine_inspect")),
 S("Reload, and a slow refresh", window(machines_table(("clankerd",)) + f'<div class="spacer"></div><div class="statusline">{SPIN}{M(1)}Updating… another clankerd process holds a lock. Showing data from 40 s ago.</div>', sub="2 running", insp=insp_machine("clankerd"), actions=("stop", "shell")),
   N(1, "View ▸ Reload (⌘R). Calls can block while another process works, so the old list stays, marked with its age. A crashed VM can read Running until the engine is reopened; the app reopens it on each refresh (needs verification on macOS).", "machine_ls")),
 S("Acting on stale state", main(over_t=gone, state="stop", over=alert("“clankerd” is already stopped.", f"{M(1)}It was stopped outside the app. The list has been updated.", [btn("OK", "default")])),
   N(1, "An action that lands on changed state shows the plain error (here from kill: conflict) and reloads. Stop on a stopped machine just succeeds.", "machine_kill", "machine_ls")),
 S("Removed elsewhere", main(sel=(), insp=None, drop=("sandbox",), insp_html=f'<section>{M(1)}<b>No Selection</b></section>'),
   N(1, "A selected machine removed elsewhere leaves the table; the inspector empties and an open sheet for it closes with a not_found alert.", "machine_ls")))
