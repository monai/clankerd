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

def general(f, mode, mk):
    fixed = "is-disabled" if mode == "edit" else ""
    m = lambda k: M(mk[k]) if k in mk else ""
    name = m("name") + tf(f.get("name", "machine-&lt;8 hex&gt;"), f"{fixed} {f.get('name_cls','')}", ph="name" not in f)
    if f.get("name_err"): name += f'<br><span class="error-message">{f["name_err"]}</span>'
    image = m("image") + f'<span class="NSComboBox {"is-disabled" if mode=="edit" else ""}" style="width:260px">{f.get("image","")}</span>'
    if mode == "edit": image += " " + btn("Reimage…")
    mem = m("memory") + tf(f.get("memory", "1"), "s") + ' <span class="NSStepper"></span> ' + pop("GB", "pull-down")
    cpus = m("cpus") + tf(f.get("cpus", "2"), "s") + ' <span class="NSStepper"></span>'
    env = f'<span class="NSTokenField {fixed}" style="width:260px">{"".join(f"<span class=token>{v}</span>" for v in f.get("env", []))}<span class="tertiary">{"" if f.get("env") else "KEY=value"}</span></span>'
    rows = [
        ("Template name:", m("tname") + tf(f.get("tname", ""))) if mode == "template" else None,
        ("Name pattern:" if mode == "template" else "Name:", name),
        ("Image:", image),
        ("Command:", m("cmd") + tf(f.get("cmd", "image default"), fixed, ph="cmd" not in f)),
        ("CPUs:", cpus), ("Memory:", mem),
        ("Environment:", env),
        ("User:", tf(f.get("user", "image default"), fixed, ph="user" not in f)),
        ("Working directory:", tf(f.get("workdir", "image default, else /"), fixed, ph="workdir" not in f)),
    ]
    if mode in ("create", "template"):
        rows.append(("", m("start") + check("Start after creating", f.get("start", False))))
    if mode == "run":
        how = f.get("how", "output")
        rows.append(("Run:", m("how") + "<br>".join(f'<span class="NSButton radio {"is-on" if how==k else ""}">{v}</span>' for k, v in
                    [("output", "Show output here, then remove the machine"), ("detach", "Detached (keep the machine)"), ("tty", "Interactive in Terminal (-it)")])))
    return grid(*rows)

def storage(f, mode, mk):
    m = lambda k: M(mk[k]) if k in mk else ""
    out = m("mounts") + mounts_table(f.get("mounts", []), f.get("sel"), f.get("drop", False))
    ed = f.get("editor")
    if ed: out += f'<div class="NSBox-content" style="margin-top:8px">{ed}</div>'
    out += f'<p class="help" style="margin-top:8px">{m("hint")}{f.get("hint", "A folder is shared live from this Mac; it must exist at create and at every start. A volume that does not exist is created with 16 GB. Each volume once per machine.")}</p>'
    return out

def network(f, mode, mk):
    m = lambda k: M(mk[k]) if k in mk else ""
    menu = f.get("netmenu", "")
    return grid(("Network:", m("net") + pop(f.get("net", "default (shared)"), "") + menu),
                ("help", f.get("nethelp", "A machine joins one network or none. default is created when first needed."))) + \
        '<p class="help" style="margin-top:18px">clankerd does not publish ports. Reach a running machine at its own address.</p>'

def advanced(f, mode, mk):
    m = lambda k: M(mk[k]) if k in mk else ""
    fixed = "is-disabled" if mode == "edit" else ""
    socks = f.get("sockets", [])
    st = (table(["Mac socket (host)", "Path in machine (guest)"], socks, sel={0} if f.get("socksel") else ()) if socks
          else '<div class="secondary" style="padding:8px">No socket bindings</div>')
    return grid(
        ("Entrypoint:", m("entry") + tf(f.get("entrypoint", "image default"), fixed, ph="entrypoint" not in f) + " " + check("Clear", False, fixed)),
        ("help", "Setting an entrypoint also drops the image command."),
        ("Stop signal:", pop(f.get("signal", "Image default (SIGTERM)"), fixed)),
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

def network_form(name, mode="Shared", v4="", v6="", iface=None, warn="", template=False, mk=None, tname="", primary="Create", title="New Network", err=""):
    mk = mk or {}
    m = lambda k: M(mk[k]) if k in mk else ""
    bridged = mode == "Bridged"
    rows = [("Template name:", tf(tname)) if template else None,
            ("Name pattern:" if template else "Name:", m("name") + tf(name)),
            ("Mode:", m("mode") + "".join(f'<span class="NSButton radio {"is-on" if mode==x else ""}" style="margin-right:12px">{x}</span>' for x in ["Shared", "Host-only", "Bridged"]))]
    if bridged:
        rows += [("Bridge interface:", m("iface") + f'<span class="NSComboBox" style="width:260px">{iface or ""}</span>'),
                 ("help", "Required. The interface must be active when a machine starts.")]
    else:
        rows += [("IPv4 subnet:", m("v4") + tf(v4 or "automatic", "", ph=not v4)), ("help", "Aligned private range, /8 to /30."),
                 ("IPv6 subnet:", m("v6") + tf(v6 or "automatic", "", ph=not v6)), ("help", "Aligned /64 inside fd00::/8.")]
    w = f'<div class="banner" style="margin-top:12px">{m("warn")}<span>{warn}</span></div>' if warn else ""
    return f'<h3>{title}</h3>{grid(*rows)}{err}{w}{buttons(btn("Cancel"), btn(primary, "default"))}'

def volume_form(name, size="16", unit="GB", template=False, mk=None, tname="", primary="Create", title="New Volume", err=""):
    mk = mk or {}
    m = lambda k: M(mk[k]) if k in mk else ""
    return (f'<h3>{title}</h3>' + grid(("Template name:", tf(tname)) if template else None,
            ("Name pattern:" if template else "Name:", m("name") + tf(name) + err),
            ("Size:", m("size") + tf(size, "s") + ' <span class="NSStepper"></span> ' + pop(unit, "pull-down")),
            ("help", "1 MB minimum, 16 GB default (binary units). Sparse: space is used as it fills. Size cannot be changed later."))
            + buttons(btn("Cancel"), btn(primary, "default")))
