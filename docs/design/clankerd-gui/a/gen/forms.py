"""The one tabbed machine sheet (create, run, edit, template) and the small resource forms."""
from kit import *

HOME = "~/projects/agent"
S02_MOUNTS = [  # (kind, source, target, read_only), order of notes.txt
    ("Volume", "clankerd-home", "/home/agent", False),
    ("Volume", "clankerd-storage", "/storage", False),
    ("Folder", HOME + "/clankerd", "/workspace", False),
    ("Folder", HOME + "/pi", "/mnt/pi", False),
    ("Folder", HOME + "/root/", "/mnt/root", False),
    ("Folder", HOME + "/root/ssh/", "/run/sandbox/ssh", False),
    ("Folder", HOME + "/skills", "/mnt/skills", False),
]

def mounts_table(mounts, sel=None, drop=False, mark=None):
    rows = [[k, s, t, check("", ro)] for k, s, t, ro in mounts]
    if not rows:
        inner = '<div class="NSTableView-empty" style="min-height:90px">Drag folders here, or click +</div>'
    else:
        inner = table(["Type", "Source (Mac folder or volume)", "Guest path", "Read Only"], rows, sel={sel} if sel is not None else ())
    return f'<div class="NSScrollView {"is-drop-target" if drop else ""}">{inner}</div>{bar(bool(rows))}'

INFO = '<i class="info-i">i</i> '  # NSImage info symbol

def defaults(f):
    """The image's declared values, or {} while the image is not local."""
    return IMAGE_DEFAULTS.get(f.get("image"), {}) if f.get("local", True) else {}

def general(f, mode, mk):
    fixed = "is-disabled" if mode == "edit" else ""
    m = lambda k: M(mk[k]) if k in mk else ""
    d = defaults(f)
    entry = f.get("entry", "default")
    def override(key, fallback="image default"):
        if mode == "edit": return f'<span class="secondary">{resolved(f.get("image"), key, f.get(key + "_own"))}</span>'
        if key in f: return tf(f[key])
        return tf(f"Image default: {d[key]}" if d.get(key) else fallback, "", ph=True)
    name = m("name") + tf(f.get("name", "machine-&lt;8 hex&gt;"), f"{fixed} {f.get('name_cls','')}", ph="name" not in f)
    if f.get("name_err"): name += f'<br><span class="error-message">{f["name_err"]}</span>'
    image = m("image") + f'<span class="NSComboBox {"is-disabled" if mode=="edit" else ""}" style="width:260px">{f.get("image","")}</span>'
    if mode == "edit": image += " " + btn("Reimage…")
    mem = m("memory") + size_field(f.get("memory", "1G"), disabled=f.get("running", False))
    cpus = m("cpus") + tf(f.get("cpus", "2"), "s") + ' <span class="NSStepper"></span>'
    env = f'<span class="NSTokenField {fixed}" style="width:260px">{"".join(f"<span class=token>{v}</span>" for v in f.get("env", []))}<span class="tertiary">{"" if f.get("env") else "KEY=value"}</span></span>'
    if entry == "custom" and mode != "edit" and "cmd" not in f: command = tf("none: the image command is not used", "", ph=True)
    elif entry == "none" and mode != "edit" and "cmd" not in f: command = tf("required: nothing else to run", "", ph=True)
    else: command = override("cmd")
    rows = [
        ("Template name:", m("tname") + tf(f.get("tname", ""))) if mode == "template" else None,
        ("Name pattern:" if mode == "template" else "Name:", name),
        ("Image:", image),
        ("Command:", m("cmd") + command),
        ("CPUs:", cpus), ("Memory:", mem),
        ("Environment:", env),
        ("User:", override("user")),
        ("Working directory:", override("workdir", "image default, else /")),
    ]
    if mode in ("create", "template"):
        rows.append(("", m("start") + check("Start after creating", f.get("start", False))))
    if mode == "run":
        how = f.get("how", "output")
        rows.append(("Run:", m("how") + "<br>".join(f'<span class="NSButton radio {"is-on" if how==k else ""}">{v}</span>' for k, v in
                    [("output", "Show output here, then remove the machine"), ("detach", "Detached (keep the machine)"), ("tty", "Interactive in Terminal (-it)")])))
    return grid(*rows)

SAVED = "saved with the machine and fixed at creation."

def entrypoint(f, mode):
    """Tri-state: unset (image default), custom string, empty string (none)."""
    state, image = f.get("entry", "default"), f.get("image")
    if mode == "edit":
        value = {"default": None, "custom": f.get("entry_path"), "none": ""}[state]
        return f'<span class="secondary">{resolved(image, "entrypoint", value)}</span>', "Fixed when the machine was created."
    d = defaults(f)
    default = "Image default" + (f" ({d['entrypoint'] or 'none'})" if d else "")
    ctl = pop({"default": default, "custom": "Custom", "none": "None"}[state])
    if state == "custom": ctl += "<br>" + tf(f.get("entry_path", "/path/to/executable"), "", ph="entry_path" not in f)
    text = {"default": "Runs the image’s entrypoint" + ("" if d else " (shown once the image is pulled)") + f" with the command; {SAVED}",
            "custom": f"Runs this executable instead and drops the image command; {SAVED}",
            "none": f"Runs the command directly, so Command is required; {SAVED}"}[state]
    return ctl, text

TEMPLATE_HINT = "A folder is shared live from this Mac; it must exist at create and at every start. A missing volume is created with the size in its row. Each volume once per machine."

def storage(f, mode, mk):
    m = lambda k: M(mk[k]) if k in mk else ""
    out = m("mounts") + mounts_table(f.get("mounts", []), f.get("sel"), f.get("drop", False))
    ed = f.get("editor")
    if ed: out += f'<div class="NSBox-content" style="margin-top:8px">{ed}</div>'
    for name, size in f.get("new_volumes", []):
        out += f'<p class="help" style="margin-top:8px">{m("info")}{INFO}“{name}” doesn’t exist. It will be created with {size}.</p>'
    if f.get("new_volumes"): return out
    out += f'<p class="help" style="margin-top:8px">{m("hint")}{TEMPLATE_HINT if mode == "template" else f.get("hint", "A folder is shared live from this Mac; it must exist at create and at every start. A volume that does not exist is created with 16 GiB. Each volume once per machine.")}</p>'
    return out

def network(f, mode, mk):
    m = lambda k: M(mk[k]) if k in mk else ""
    ports = '<p class="help" style="margin-top:18px">clankerd does not publish ports. Reach a running machine at its own address.</p>'
    if mode == "template":
        name = f.get("net_name", "default")
        rows = [("Network:", m("net") + f'<span class="NSComboBox" style="width:260px">{name}</span>'),
                ("help", "A name or None. These settings are used only if no network has this name; an existing one is used as is.")]
        if name != "None": rows += network_fields(f.get("net_mode", "Shared"), f.get("v4", ""), f.get("v6", ""), f.get("iface"))
        return grid(*rows) + ports
    new = f.get("net_new")  # (name, what network_create will make) from a template
    if new:
        ctl = m("net") + pop(f"{new[0]} (new)") + f'<span class="help under">{m("info")}{INFO}“{new[0]}” doesn’t exist. It will be created as {new[1]}.</span>'
    else:
        ctl = m("net") + pop(f.get("net", "default (shared)"), "") + f.get("netmenu", "")
    return grid(("Network:", ctl),
                ("help", "A machine joins one network or none. default is created when first needed.")) + ports

def advanced(f, mode, mk):
    m = lambda k: M(mk[k]) if k in mk else ""
    fixed = "is-disabled" if mode == "edit" else ""
    socks = f.get("sockets", [])
    st = (table(["Mac socket (host)", "Path in machine (guest)"], socks, sel={0} if f.get("socksel") else ()) if socks
          else '<div class="secondary" style="padding:8px">No socket bindings</div>')
    ep, ep_help = entrypoint(f, mode)
    d = defaults(f)
    signal = (f'<span class="secondary">{resolved(f.get("image"), "signal")}</span>' if fixed
              else pop(f.get("signal", "Image default" + (f" ({d['signal']})" if d else ""))))
    return grid(
        ("Entrypoint:", m("entry") + ep),
        ("help", ep_help),
        ("Stop signal:", signal),
        ("Terminal:", m("tty") + check("Allocate a terminal (tty)", f.get("tty", False), fixed)),
        ("", check("Keep standard input open (interactive)", f.get("interactive", False), fixed)),
        ("Pull policy:", m("pull") + pop(f.get("pull", "Missing"))),
        ("help", "Missing, Always or Never. Used at create and reimage."),
        ("Socket bindings:", m("sock") + f'<div class="NSScrollView">{st}</div>{bar(bool(socks))}<span class="help">A Unix socket on this Mac, exposed inside the machine. Absolute paths.</span>'),
    )

TABS = {"General": general, "Storage": storage, "Network": network, "Advanced": advanced}

def machine_sheet(tab, f, mode="create", title=None, banner="", mk=None, footer=None, w=640, top=26):
    mk = mk or {}
    title = title or {"create": "New Machine", "edit": "Edit Machine", "template": "Machine Template", "run": "Run Command"}[mode]
    primary = {"create": "Create", "edit": "Apply", "template": "Save", "run": "Run"}[mode]
    foot = footer or buttons(btn("Cancel"), M(mk["ok"]) + btn(primary, "default") if "ok" in mk else btn(primary, "default"))
    b = f'<div class="banner">{banner}</div>' if banner else ""
    return sheet(f'<h3>{title}</h3>{b}{tabs(tab, TABS[tab](f, mode, mk))}{foot}', w=w, top=top)

def network_fields(mode="Shared", v4="", v6="", iface=None, mk=None):
    """Grid rows for a network's settings: New Network and the template's Network tab."""
    mk = mk or {}
    m = lambda k: M(mk[k]) if k in mk else ""
    rows = [("Mode:", m("mode") + "".join(f'<span class="NSButton radio {"is-on" if mode==x else ""}" style="margin-right:12px">{x}</span>' for x in ["Shared", "Host-only", "Bridged"]))]
    if mode == "Bridged":
        return rows + [("Bridge interface:", m("iface") + f'<span class="NSComboBox" style="width:260px">{iface or ""}</span>'),
                       ("help", "Required. The interface must be active when a machine starts.")]
    return rows + [("IPv4 subnet:", m("v4") + tf(v4 or "automatic", "", ph=not v4)), ("help", "Aligned private range, /8 to /30."),
                   ("IPv6 subnet:", m("v6") + tf(v6 or "automatic", "", ph=not v6)), ("help", "Aligned /64 inside fd00::/8.")]

def network_form(name, mode="Shared", v4="", v6="", iface=None, warn="", mk=None):
    mk = mk or {}
    m = lambda k: M(mk[k]) if k in mk else ""
    rows = [("Name:", m("name") + tf(name))] + network_fields(mode, v4, v6, iface, mk)
    w = f'<div class="banner" style="margin-top:12px">{m("warn")}<span>{warn}</span></div>' if warn else ""
    return f'<h3>New Network</h3>{grid(*rows)}{w}{buttons(btn("Cancel"), btn("Create", "default"))}'

def volume_form(name, size="16G", mk=None):
    mk = mk or {}
    m = lambda k: M(mk[k]) if k in mk else ""
    return ('<h3>New Volume</h3>' + grid(("Name:", m("name") + tf(name)),
            ("Size:", m("size") + size_field(size, "volume")),
            ("help", "1 MiB minimum, 16 GiB default (binary units). Sparse: space is used as it fills. Size cannot be changed later."))
            + buttons(btn("Cancel"), btn("Create", "default")))

def save_template_form(source, tname, pattern, copied, mk=None, start=True):
    mk = mk or {}
    m = lambda k: M(mk[k]) if k in mk else ""
    return ('<h3>Save as Template</h3>' + grid(("Template name:", m("tname") + tf(tname)), ("Name pattern:", m("pattern") + tf(pattern)),
            ("Copied:", m("copied") + copied), ("", check("Start after creating", start)))
            + f'<p class="help" style="margin-top:10px">All settings except the name are copied from {source}.</p>'
            + buttons(btn("Edit All Settings…"), btn("Save", "default")))
