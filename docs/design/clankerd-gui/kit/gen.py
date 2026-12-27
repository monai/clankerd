#!/usr/bin/env python3
"""Writes kit.html and README.md from COMPONENTS, then checks every class they use exists in wireframe.css."""
import html, pathlib, re, sys

ROOT = pathlib.Path(__file__).resolve().parent
LIGHTS = '<span class="traffic-lights"><i></i><i></i><i></i></span>'
COMPONENTS = []  # (title, [(classes, control, one-line snippet)], demo snippet)

def C(title, rows, demo):
    COMPONENTS.append((title, rows, demo.strip()))

# ---- windows
C("Window with unified toolbar", [
    (".NSWindow .w-980x620 / .w-720x480", "NSWindow (fixed size)", '<div class="NSWindow w-980x620">…</div>'),
    (".NSToolbar", "NSToolbar, unified style", '<div class="NSToolbar">…</div>'),
    (".traffic-lights", "Window buttons", LIGHTS),
    (".title .subtitle", "NSWindow.title / subtitle", '<span class="title">Machines<span class="subtitle">3 running</span></span>'),
    (".NSToolbarItem", "NSToolbarItem (sidebar toggle, button, inspector toggle)", '<span class="NSToolbarItem"><span class="sym">side</span></span>'),
], f'''<div class="NSWindow w-720x480">
  <div class="NSToolbar">
    {LIGHTS}
    <span class="NSToolbarItem"><span class="sym">side</span></span>
    <span class="title">Machines<span class="subtitle">3 running</span></span>
    <span class="spacer"></span>
    <span class="NSToolbarItem">▶</span><span class="NSToolbarItem">■</span>
    <span class="NSSegmentedControl"><span class="is-selected">All</span><span>Running</span></span>
    <span class="NSPopUpButton pull-down">⋯</span>
    <span class="NSSearchField" style="width:120px">Search</span>
    <span class="NSToolbarItem is-selected"><span class="sym">insp</span></span>
  </div>
  <div class="content">Window content</div>
</div>''')

C("Inactive window and small panel", [
    (".NSWindow.is-inactive", "Background (not key) window", '<div class="NSWindow panel is-inactive">…</div>'),
    (".NSWindow.panel", "NSPanel / small fixed window", '<div class="NSWindow panel">…</div>'),
    (".NSTitlebar", "Plain title bar (no toolbar)", f'<div class="NSTitlebar">{LIGHTS}<span class="title">Info</span></div>'),
    (".NSWindow > .content", "contentView with padding", '<div class="content">…</div>'),
], f'''<div class="row">
  <div class="NSWindow panel">
    <div class="NSTitlebar">{LIGHTS}<span class="title">Get Info</span></div>
    <div class="content">Key window</div>
  </div>
  <div class="NSWindow panel is-inactive">
    <div class="NSTitlebar">{LIGHTS}<span class="title">Get Info</span></div>
    <div class="content">Background window</div>
  </div>
</div>''')

# ---- split views
def split(*panes):
    return f'<div class="NSWindow" style="width:720px;height:170px">\n  <div class="NSTitlebar">{LIGHTS}<span class="title">Split</span></div>\n  <div class="NSSplitView">\n' + "".join(f'    <div class="{c}"><div class="pad">{c}</div></div>\n' for c in panes) + '  </div>\n</div>'

C("NSSplitView layouts", [
    (".NSSplitView > .sidebar + .content", "NSSplitViewController: sidebar, content", '<div class="NSSplitView"><div class="sidebar">…</div><div class="content">…</div></div>'),
    (".NSSplitView > .inspector", "Sidebar, content, inspector", '<div class="inspector">…</div>'),
    (".NSSplitView > .list + .detail", "Three-pane: sidebar, list, detail", '<div class="list">…</div><div class="detail">…</div>'),
    (".pad", "Pane padding", '<div class="pad">…</div>'),
], '<div class="col">\n' + "\n".join([split("sidebar", "content"), split("sidebar", "content", "inspector"), split("sidebar", "list", "detail")]) + "\n</div>")

C("Source list sidebar", [
    (".NSSourceList", "NSOutlineView, source list style", '<div class="NSSourceList">…</div>'),
    (".NSSourceList h4", "Section header (group row)", '<h4>Library</h4>'),
    (".item .is-selected .is-focused .level-1", "Row; grey selection, blue when focused; child row", '<div class="item is-selected"><span class="sym">m</span>Machines</div>'),
    (".badge", "Trailing count", '<span class="badge">3</span>'),
    (".disclosure / .disclosure.open", "Disclosure triangle", '<span class="disclosure open"></span>'),
    (".sym", "SF Symbol placeholder", '<span class="sym">net</span>'),
], '''<div class="NSSplitView" style="height:230px;width:220px">
  <div class="sidebar NSSourceList">
    <h4>Library</h4>
    <div class="item is-selected is-focused"><span class="sym">m</span>Machines<span class="badge">3</span></div>
    <div class="item"><span class="sym">img</span>Images</div>
    <div class="item"><span class="sym">vol</span>Volumes</div>
    <div class="item"><span class="disclosure open"></span>Networks</div>
    <div class="item level-1 is-selected"><span class="sym">net</span>default</div>
    <div class="item level-1"><span class="sym">net</span>lab</div>
  </div>
</div>''')

# ---- tables
C("NSTableView", [
    (".NSScrollView", "NSScrollView border", '<div class="NSScrollView">…</div>'),
    (".NSTableView", "NSTableView (no alternating rows)", '<table class="NSTableView">…</table>'),
    ("th.sorted / .sorted.descending", "Header with sort indicator", '<th class="sorted">Name</th>'),
    ("tr.is-selected", "Selected row; adjacent ones read as multi-selection", '<tr class="is-selected">…</tr>'),
    (".dot .running / (none) / .error", "Status cell: running, stopped, dead", '<span class="dot running"></span>Up'),
    (".secondary .tertiary .mono", "Secondary label, tertiary label, monospaced text", '<span class="secondary mono">3f9a1c2b77e0</span>'),
    (".NSTableView-bar", "+/− gradient buttons under a table", '<div class="NSTableView-bar"><span>+</span><span class="is-disabled">−</span></div>'),
], '''<div style="width:520px">
  <div class="NSScrollView">
    <table class="NSTableView">
      <tr><th class="sorted">Name</th><th>Status</th><th>Image</th></tr>
      <tr><td>clankerd <span class="secondary mono">3f9a1c2b77e0</span></td><td><span class="dot running"></span>Up</td><td>sandbox:full</td></tr>
      <tr class="is-selected"><td>dev</td><td><span class="dot running"></span>Up</td><td>debian:trixie</td></tr>
      <tr class="is-selected"><td>dind</td><td><span class="dot"></span>Exited (0)</td><td>clankerd-dind</td></tr>
      <tr><td>worker</td><td><span class="dot error"></span>Dead</td><td>debian:trixie</td></tr>
    </table>
  </div>
  <div class="NSTableView-bar"><span>+</span><span>−</span></div>
</div>''')

C("Table empty state", [
    (".NSTableView-empty", "Empty-state overlay on a table", '<div class="NSTableView-empty"><h3>No Machines</h3><span class="NSButton default">New Machine…</span></div>'),
], '''<div class="NSScrollView" style="width:520px">
  <table class="NSTableView"><tr><th>Name</th><th>Status</th><th>Image</th></tr></table>
  <div class="NSTableView-empty">
    <h3>No Machines</h3>
    <span>Create a machine from an OCI image.</span>
    <span class="NSButton default">New Machine…</span>
  </div>
</div>''')

C("NSOutlineView", [
    (".NSTableView.NSOutlineView", "NSOutlineView", '<table class="NSTableView NSOutlineView">…</table>'),
    ("td.level-1 / .level-2", "Row indentation", '<td class="level-1">child</td>'),
], '''<div class="NSScrollView" style="width:420px">
  <table class="NSTableView NSOutlineView">
    <tr><th>Name</th><th>Size</th></tr>
    <tr><td><span class="disclosure open"></span> debian</td><td></td></tr>
    <tr class="is-selected"><td class="level-1"><span class="disclosure open"></span> debian:trixie</td><td>49 MB</td></tr>
    <tr><td class="level-2">layer sha256:9c1e</td><td>49 MB</td></tr>
    <tr><td><span class="disclosure"></span> ghcr.io/monai/sandbox</td><td></td></tr>
  </table>
</div>''')

C("Inspector", [
    (".NSInspector", "Inspector pane (inside .inspector)", '<div class="inspector NSInspector">…</div>'),
    (".NSInspector section > h4", "Collapsible section header", '<section><h4><span class="disclosure open"></span>General</h4></section>'),
    (".NSInspector dl", "Label / value rows", '<dl><dt>CPUs</dt><dd>2</dd></dl>'),
], '''<div class="NSScrollView NSInspector" style="width:260px">
  <section>
    <h4><span class="disclosure open"></span>General</h4>
    <dl><dt>Name</dt><dd>dev</dd><dt>ID</dt><dd class="mono">3f9a1c2b77e0</dd><dt>Status</dt><dd><span class="dot running"></span>Up</dd></dl>
  </section>
  <section>
    <h4><span class="disclosure open"></span>Resources</h4>
    <dl><dt>CPUs</dt><dd>2</dd><dt>Memory</dt><dd>2 GiB</dd></dl>
  </section>
  <section><h4><span class="disclosure"></span>Mounts</h4></section>
</div>''')

# ---- forms
C("Classic form", [
    (".NSGridView", "NSGridView form: labels right, controls left", '<div class="NSGridView"><span class="label">Name:</span><span class="NSTextField">dev</span></div>'),
    (".label / .label.top", "Label cell; .top for tall controls", '<span class="label top">Network:</span>'),
    (".help", "Footer / help text", '<span class="help">Shown under the control.</span>'),
    (".col .row .spacer", "Vertical / horizontal stack (NSStackView)", '<div class="col">…</div>'),
], '''<div class="NSGridView" style="width:460px">
  <span class="label">Name:</span><div><span class="NSTextField is-focused">dev</span></div>
  <span class="help">Letters, digits, “_”, “.” and “-”.</span>
  <span class="label">CPUs:</span><div class="row"><span class="NSTextField" style="width:48px">2</span><span class="NSStepper"></span></div>
  <span class="label top">Network mode:</span>
  <div class="col"><span class="NSButton radio is-on">Shared</span><span class="NSButton radio">Host-only</span></div>
</div>''')

C("Grouped inset form", [
    (".Form.grouped", "SwiftUI Form .formStyle(.grouped) / System Settings", '<div class="Form grouped">…</div>'),
    (".Form.grouped h4", "Section header", '<h4>Resources</h4>'),
    (".group > .row", "Section box and its rows", '<div class="group"><div class="row"><span>CPUs</span><span>2</span></div></div>'),
    (".Form.grouped > .help", "Section footer", '<div class="help">Applies at next start.</div>'),
], '''<div class="Form grouped" style="width:460px">
  <h4>Resources</h4>
  <div class="group">
    <div class="row"><span>CPUs</span><span class="NSPopUpButton">2</span></div>
    <div class="row"><span>Memory</span><span class="NSTextField" style="width:80px">1 GiB</span></div>
    <div class="row"><span>Read-only</span><span class="NSSwitch is-on"></span></div>
  </div>
  <div class="help">Changes apply the next time the machine starts.</div>
</div>''')

# ---- controls
C("Push buttons", [
    (".NSButton", "NSButton (push)", '<span class="NSButton">Cancel</span>'),
    (".NSButton.default", "Default button (Return)", '<span class="NSButton default">Create</span>'),
    (".NSButton.destructive", "hasDestructiveAction", '<span class="NSButton destructive">Delete</span>'),
    (".NSButton.help-button", "Help button", '<span class="NSButton help-button">?</span>'),
    (".NSButton.link", "Link button", '<a class="NSButton link">Learn more</a>'),
    (".is-disabled .is-focused", "Disabled state; focus ring", '<span class="NSButton is-disabled">Start</span>'),
], '''<div class="row">
  <span class="NSButton">Cancel</span><span class="NSButton default">Create</span>
  <span class="NSButton destructive">Delete</span><span class="NSButton is-disabled">Start</span>
  <span class="NSButton is-focused">Focused</span><span class="NSButton help-button">?</span>
  <a class="NSButton link">Learn more</a>
</div>''')

C("Text fields", [
    (".NSTextField", "NSTextField", '<span class="NSTextField">dev</span>'),
    (".NSTextField.placeholder", "placeholderString", '<span class="NSTextField placeholder">machine name</span>'),
    (".NSTextField.is-error + .error-message", "Validation error", '<span class="NSTextField is-error">a b</span><span class="error-message">No spaces.</span>'),
    (".NSTextField.secure", "NSSecureTextField", '<span class="NSTextField secure">••••••</span>'),
    (".NSSearchField", "NSSearchField", '<span class="NSSearchField">Search</span>'),
    (".NSTokenField .token", "NSTokenField", '<span class="NSTokenField"><span class="token">HOME=/root</span></span>'),
], '''<div class="col">
  <span class="NSTextField">dev</span>
  <span class="NSTextField placeholder">machine name</span>
  <span class="NSTextField is-error">my machine</span>
  <span class="error-message">Names cannot contain spaces.</span>
  <span class="NSTextField secure">••••••••</span>
  <span class="NSSearchField">Search</span>
  <span class="NSTokenField"><span class="token">HOME=/root</span><span class="token">LANG=C.UTF-8</span></span>
</div>''')

C("Pop-up, pull-down, combo, stepper", [
    (".NSPopUpButton", "NSPopUpButton", '<span class="NSPopUpButton">Shared</span>'),
    (".NSPopUpButton.pull-down", "Pull-down button", '<span class="NSPopUpButton pull-down">Actions</span>'),
    (".NSComboBox", "NSComboBox", '<span class="NSComboBox">debian:trixie</span>'),
    (".NSStepper", "NSStepper beside NSTextField", '<span class="NSTextField" style="width:48px">4</span> <span class="NSStepper"></span>'),
], '''<div class="row">
  <span class="NSPopUpButton">Shared</span><span class="NSPopUpButton pull-down">Actions</span>
  <span class="NSComboBox">debian:trixie</span>
  <span class="NSTextField" style="width:48px">4</span><span class="NSStepper"></span>
</div>''')

C("NSSlider", [
    (".NSSlider", "NSSlider with tick marks; set --value", '<div class="NSSlider" style="--value:25%"><div class="track"></div></div>'),
    (".ticks .labels", "Tick marks and end labels", '<div class="ticks"><i></i><i></i></div><div class="labels"><span>1</span><span>8</span></div>'),
], '''<div class="NSSlider" style="--value:25%">
  <div class="track"></div>
  <div class="ticks"><i></i><i></i><i></i><i></i><i></i></div>
  <div class="labels"><span>1 GiB</span><span>8 GiB</span><span>16 GiB</span></div>
</div>''')

C("Checkbox, radio, switch, segmented, path", [
    (".NSButton.checkbox .is-on", "Checkbox", '<span class="NSButton checkbox is-on">Keep volumes</span>'),
    (".NSButton.radio .is-on", "Radio button group", '<span class="NSButton radio is-on">Shared</span>'),
    (".NSSwitch .is-on", "NSSwitch", '<span class="NSSwitch is-on"></span>'),
    (".NSSegmentedControl", "NSSegmentedControl", '<span class="NSSegmentedControl"><span class="is-selected">Info</span><span>Logs</span></span>'),
    (".NSPathControl", "NSPathControl", '<span class="NSPathControl"><span>Users</span><span>me</span></span>'),
    (".show-advanced", "Disclosure button + “Show Advanced”", '<span class="show-advanced"><span class="disclosure"></span>Show Advanced</span>'),
], '''<div class="col">
  <span class="NSButton checkbox is-on">Read-only</span><span class="NSButton checkbox">Force</span>
  <span class="NSButton radio is-on">Shared</span><span class="NSButton radio">Bridged</span>
  <div class="row"><span class="NSSwitch is-on"></span><span class="NSSwitch"></span></div>
  <span class="NSSegmentedControl"><span class="is-selected">Info</span><span>Logs</span><span>Terminal</span></span>
  <span class="NSPathControl"><span><span class="sym">hd</span> Macintosh HD</span><span>Users</span><span>me</span><span>projects</span></span>
  <span class="show-advanced"><span class="disclosure"></span>Show Advanced</span>
</div>''')

C("NSTabView and NSBox", [
    (".NSTabView > .tabs + .pane", "NSTabView, top tabs", '<div class="NSTabView"><div class="tabs"><span class="NSSegmentedControl">…</span></div><div class="pane">…</div></div>'),
    (".NSBox-title + .NSBox-content", "NSBox with title", '<div><div class="NSBox-title">Sockets</div><div class="NSBox-content">…</div></div>'),
], '''<div class="col" style="width:420px">
  <div class="NSTabView" style="width:100%">
    <div class="tabs"><span class="NSSegmentedControl"><span class="is-selected">General</span><span>Mounts</span><span>Network</span></span></div>
    <div class="pane">Tab content</div>
  </div>
  <div style="width:100%"><div class="NSBox-title">Sockets</div><div class="NSBox-content">Titled group content</div></div>
</div>''')

C("Indicators and image well", [
    (".NSLevelIndicator i.is-on", "NSLevelIndicator", '<span class="NSLevelIndicator"><i class="is-on"></i><i></i></span>'),
    (".NSProgressIndicator", "NSProgressIndicator, determinate bar; set --value", '<div class="NSProgressIndicator" style="--value:60%"></div>'),
    (".NSProgressIndicator.indeterminate", "Indeterminate bar", '<div class="NSProgressIndicator indeterminate"></div>'),
    (".NSProgressIndicator.spinner", "Spinner", '<div class="NSProgressIndicator spinner"></div>'),
    (".NSImageView / .app-icon", "Image well / placeholder; app icon", '<span class="NSImageView">image</span>'),
], '''<div class="col">
  <span class="NSLevelIndicator"><i class="is-on"></i><i class="is-on"></i><i class="is-on"></i><i></i><i></i></span>
  <div class="NSProgressIndicator" style="--value:60%"></div>
  <div class="NSProgressIndicator indeterminate"></div>
  <div class="NSProgressIndicator spinner"></div>
  <div class="row"><span class="NSImageView">image</span><span class="NSImageView app-icon">app icon</span></div>
</div>''')

C("Console and terminal", [
    (".NSTextView", "NSTextView log / console (scrolls)", '<div class="NSTextView">[    0.000] Booting</div>'),
    (".NSTextView .prompt", "stdin prompt line with cursor", '<span class="prompt">root@dev:/# </span>'),
    (".NSTextView.dark", "Terminal window placeholder", '<div class="NSTextView dark">…</div>'),
    (".NSTextView .dim", "Dimmed output", '<span class="dim">kernel</span>'),
], '''<div class="col" style="width:460px">
  <div class="NSTextView" style="width:100%;height:80px"><span class="dim">[    0.000000]</span> Booting Linux
<span class="dim">[    0.412000]</span> guestd: ready
workload started
listening on :8080
request 200 GET /</div>
  <div class="NSTextView dark" style="width:100%">$ uname -m
aarch64
<span class="prompt">root@dev:/# </span></div>
</div>''')

# ---- overlays
C("Sheet", [
    (".NSSheet-dim + .NSSheet", "Window-modal sheet (beginSheet) with dimmed parent", '<div class="NSSheet-dim"></div><div class="NSSheet">…</div>'),
    (".buttons", "Button row, right-aligned; .spacer pushes one left", '<div class="buttons"><span class="NSButton">Cancel</span><span class="NSButton default">OK</span></div>'),
], f'''<div class="NSWindow" style="width:720px;height:300px">
  <div class="NSToolbar">{LIGHTS}<span class="title">Volumes</span></div>
  <div class="content">Parent window content</div>
  <div class="NSSheet-dim"></div>
  <div class="NSSheet">
    <h3>New Volume</h3>
    <div class="NSGridView"><span class="label">Name:</span><div><span class="NSTextField is-focused">data</span></div>
      <span class="label">Size:</span><div><span class="NSPopUpButton">16 GiB</span></div></div>
    <div class="buttons"><span class="NSButton">Cancel</span><span class="NSButton default">Create</span></div>
  </div>
</div>''')

C("Assistant step sheet", [
    (".NSSheet .step-indicator", "Multi-step assistant sheet", '<div class="step-indicator">Step 2 of 3</div>'),
], f'''<div class="NSWindow" style="width:720px;height:280px">
  <div class="NSTitlebar">{LIGHTS}<span class="title">clankerd</span></div>
  <div class="NSSheet-dim"></div>
  <div class="NSSheet">
    <div class="step-indicator">Step 2 of 3</div>
    <h3>Choose resources</h3>
    <div class="NSGridView"><span class="label">Memory:</span><div><span class="NSPopUpButton">2 GiB</span></div></div>
    <div class="buttons"><span class="NSButton">Cancel</span><span class="spacer"></span><span class="NSButton">Back</span><span class="NSButton default">Continue</span></div>
  </div>
</div>''')

C("NSAlert", [
    (".NSAlert > .NSImageView + .body", "NSAlert (put inside .NSSheet for sheet style)", '<div class="NSAlert"><span class="NSImageView app-icon">app</span><div class="body"><h3>…</h3><p>…</p></div></div>'),
    (".NSAlert.critical", "alertStyle = .critical", '<div class="NSAlert critical">…</div>'),
], '''<div class="col">
  <div class="NSAlert">
    <span class="NSImageView app-icon">app</span>
    <div class="body">
      <h3>Stop “dev”?</h3><p>The workload receives SIGTERM.</p>
      <span class="NSButton checkbox">Do not ask again</span>
      <div class="buttons"><span class="NSButton">Cancel</span><span class="NSButton default">Stop</span></div>
    </div>
  </div>
  <div class="NSAlert critical">
    <span class="NSImageView app-icon">app</span>
    <div class="body">
      <h3>Delete volume “data”?</h3><p>Its contents are deleted. You can’t undo this.</p>
      <div class="buttons"><span class="NSButton default">Cancel</span><span class="NSButton destructive">Delete</span></div>
    </div>
  </div>
</div>''')

C("NSPopover and tooltip", [
    (".NSPopover / .arrow-left", "NSPopover; arrow on top or left", '<div class="NSPopover">…</div>'),
    (".NSToolTip", "toolTip", '<span class="NSToolTip">Start machine</span>'),
], '''<div class="row" style="align-items:flex-start;gap:24px;padding-top:8px">
  <div class="NSPopover"><b>Addresses</b><div class="mono">192.168.64.3</div></div>
  <div class="NSPopover arrow-left">Arrow on the left</div>
  <span class="NSToolTip">Start machine</span>
</div>''')

C("NSMenu", [
    (".NSMenu", "NSMenu (pull-down or contextual)", '<div class="NSMenu">…</div>'),
    (".NSMenuItem > kbd", "NSMenuItem with key equivalent", '<div class="NSMenuItem">Start<kbd>⌘R</kbd></div>'),
    (".is-selected .is-disabled .is-checked .has-submenu", "Highlighted, disabled, state on, submenu", '<div class="NSMenuItem has-submenu">Move to Network</div>'),
    (".NSMenuItem.header", "Section header", '<div class="NSMenuItem header">Machines</div>'),
    ("hr", "Separator item", '<hr>'),
], '''<div class="row" style="align-items:flex-start">
  <div class="NSMenu">
    <div class="NSMenuItem is-selected">Start<kbd>⌘R</kbd></div>
    <div class="NSMenuItem is-disabled">Stop<kbd>⌘.</kbd></div>
    <hr>
    <div class="NSMenuItem is-checked">Show Stopped</div>
    <div class="NSMenuItem has-submenu">Network</div>
    <hr>
    <div class="NSMenuItem">Delete…<kbd>⌘⌫</kbd></div>
  </div>
  <div class="NSMenu"><div class="NSMenuItem header">Network</div><div class="NSMenuItem is-checked">default</div><div class="NSMenuItem">lab</div></div>
</div>''')

C("Menu bar and menu bar extra", [
    (".NSScreen", "Screen / desktop backdrop", '<div class="NSScreen">…</div>'),
    (".NSMainMenu > .app-name", "Main menu bar (NSApp.mainMenu)", '<div class="NSMainMenu"><span><span class="sym">apl</span></span><span class="app-name">clankerd</span><span>File</span></div>'),
    (".NSStatusItem", "NSStatusItem (menu bar extra) with its NSMenu", '<span class="NSStatusItem is-selected"><span class="sym">ck</span></span>'),
], '''<div class="NSScreen" style="width:720px;min-height:220px">
  <div class="NSMainMenu">
    <span><span class="sym">apl</span></span><span class="app-name">clankerd</span><span class="is-selected">File</span><span>Edit</span><span>View</span><span>Machine</span><span>Window</span><span>Help</span>
    <span class="spacer"></span>
    <span class="NSStatusItem is-selected"><span class="sym">ck</span></span><span>Sat 09:41</span>
  </div>
  <div class="NSMenu" style="position:absolute;top:24px;left:105px"><div class="NSMenuItem">New Machine…<kbd>⌘N</kbd></div><div class="NSMenuItem">Pull Image…</div></div>
  <div class="NSMenu" style="position:absolute;top:24px;right:8px">
    <div class="NSMenuItem header">Running</div>
    <div class="NSMenuItem has-submenu"><span class="dot running"></span>clankerd</div>
    <hr>
    <div class="NSMenuItem">Open clankerd</div><div class="NSMenuItem">Quit<kbd>⌘Q</kbd></div>
  </div>
</div>''')

C("Notification and drop target", [
    (".UNNotification", "UNUserNotification banner", '<div class="UNNotification"><span class="NSImageView app-icon"></span><div><b>Title</b><div>Body</div></div><span class="time">now</span></div>'),
    (".is-drop-target", "Drag-and-drop highlight ring", '<div class="NSScrollView is-drop-target">…</div>'),
], '''<div class="col">
  <div class="UNNotification"><span class="NSImageView app-icon">app</span><div><b>Image pulled</b><div>debian:trixie is ready.</div></div><span class="time">now</span></div>
  <div class="NSScrollView NSTableView-empty is-drop-target" style="width:340px">Drop a folder to mount it</div>
</div>''')

C("Template gallery", [
    (".NSCollectionView", "NSCollectionView grid", '<div class="NSCollectionView">…</div>'),
    (".NSCollectionViewItem .is-selected", "NSCollectionViewItem tile", '<div class="NSCollectionViewItem is-selected"><span class="NSImageView">icon</span><b>Debian</b><small>trixie</small></div>'),
], '''<div class="NSCollectionView" style="width:450px">
  <div class="NSCollectionViewItem is-selected"><span class="NSImageView">icon</span><b>Debian</b><small>Plain sandbox</small></div>
  <div class="NSCollectionViewItem"><span class="NSImageView">icon</span><b>Docker</b><small>Docker-in-clankerd</small></div>
  <div class="NSCollectionViewItem"><span class="NSImageView">icon</span><b>Custom</b><small>Any OCI image</small></div>
</div>''')

# ---- walkthrough layer
C("Annotations and story step (not macOS)", [
    (".wf-story > header", "Story step: number, title, user intent", '<section class="wf-story"><header><span class="wf-step">1</span><h2>…</h2><p>…</p></header></section>'),
    (".wf-step", "Step number", '<span class="wf-step">1</span>'),
    (".wf-body > .wf-frame + .wf-notes", "Frame with notes column on the right", '<div class="wf-body"><div class="wf-frame">…</div><ol class="wf-notes">…</ol></div>'),
    (".wf-mark", "Numbered callout; top/left relative to .wf-frame", '<span class="wf-mark" style="top:10px;left:20px">1</span>'),
    (".wf-op", "Contract operation tag", '<span class="wf-op">machine_start</span>'),
    (".wf-op.beyond", "GUI-only feature tag", '<span class="wf-op beyond">templates</span>'),
], f'''<section class="wf-story">
  <header><span class="wf-step">1</span><h2>Start a machine</h2><p>“I want my sandbox running.”</p></header>
  <div class="wf-body">
    <div class="wf-frame">
      <div class="NSWindow panel"><div class="NSTitlebar">{LIGHTS}<span class="title">dev</span></div>
        <div class="content"><span class="NSButton default">Start</span></div></div>
      <span class="wf-mark" style="top:38px;left:80px">1</span>
    </div>
    <ol class="wf-notes">
      <li><span class="wf-mark">1</span><span>Starts the machine. <span class="wf-op">machine_start</span></span></li>
      <li><span class="wf-mark">2</span><span>Saved presets. <span class="wf-op beyond">templates</span></span></li>
    </ol>
  </div>
</section>''')

C("Walkthrough page shell (not macOS)", [
    (".wf-nav", "Top bar: version name, links", '<nav class="wf-nav"><b>Version A</b><a class="is-selected">Stories</a><a>Coverage</a><span class="spacer"></span><a>Version B</a></nav>'),
    (".wf-header", "Story header", '<header class="wf-header"><h1>Story</h1><p>…</p></header>'),
    (".wf-pager", "Previous / next story links", '<div class="wf-pager"><a href="#">← Previous</a><a href="#">Next →</a></div>'),
], '''<div style="width:720px;border:1px solid #d2d2d7">
  <nav class="wf-nav"><b>Version A</b><a href="#" class="is-selected">Stories</a><a href="#">Coverage</a><span class="spacer"></span><a href="#">Version B</a><a href="#">Version C</a></nav>
  <header class="wf-header"><h1>Story 1: First machine</h1><p>A new user creates and starts a machine.</p></header>
  <div class="wf-pager"><a href="#">← Previous story</a><a href="#">Next story →</a></div>
</div>''')

RULES = """1. Link `wireframe.css` and start from a snippet below or in `kit.html`; no JavaScript.
2. Change `wireframe.css` only through the kit owner; inline `style` is for position and size.
3. State goes in modifier classes: `is-selected`, `is-focused`, `is-on`, `is-disabled`, `is-error`, `is-inactive`, `is-drop-target`.
4. Put sheets directly inside `.NSWindow`, and popovers, menus and `.wf-mark` inside `.NSWindow`, `.NSScreen` or `.wf-frame` (positioned parents that do not clip).
5. Classes starting `wf-` are annotation, not app UI; tag notes `wf-op` for contract operations and `wf-op beyond` for GUI-only features."""

def build():
    css = (ROOT / "wireframe.css").read_text()
    body = "".join(
        f'<section class="kit-item" id="c{i}"><h2>{html.escape(t)}</h2><div class="kit-pair"><div class="kit-demo">{d}</div>'
        f'<pre>{html.escape(d)}</pre></div></section>\n' for i, (t, _, d) in enumerate(COMPONENTS))
    toc = " · ".join(f'<a href="#c{i}">{html.escape(t)}</a>' for i, (t, _, _) in enumerate(COMPONENTS))
    (ROOT / "kit.html").write_text(f'''<!doctype html>
<meta charset="utf-8">
<title>clankerd wireframe kit</title>
<link rel="stylesheet" href="wireframe.css">
<style>
.kit-item {{ padding: 20px 24px; border-bottom: 1px solid var(--line); }}
.kit-item > h2 {{ font-size: 15px; margin-bottom: 12px; }}
.kit-pair {{ display: flex; flex-wrap: wrap; gap: 24px; align-items: flex-start; }}
.kit-demo {{ min-width: 460px; max-width: 100%; }}
.kit-pair > pre {{ flex: 1; min-width: 420px; max-height: 420px; overflow: auto; padding: 10px; background: #fff; border: 1px dashed var(--line2); font: 11px/1.45 var(--mono); }}
</style>
<header class="wf-header"><h1>clankerd wireframe kit</h1><p>{toc}</p></header>
{body}''')
    cell = lambda s: s.replace("|", "\\|")
    rows = "".join(f"| `{cell(c)}` | {cell(n)} | `{cell(s)}` |\n" for _, rs, _ in COMPONENTS for c, n, s in rs)
    (ROOT / "README.md").write_text(
        "# clankerd wireframe kit\n\nRules:\n\n" + RULES +
        "\n\nGallery: `kit.html`. Both files are generated: edit `gen.py`, then run `python3 gen.py`.\n\n"
        "| Class | AppKit / SwiftUI control | Snippet |\n|---|---|---|\n" + rows)

    defined = set(re.findall(r"\.([A-Za-z][\w-]*)", re.sub(r"/\*.*?\*/", "", css, flags=re.S)))
    snippets = [d for _, _, d in COMPONENTS] + [s for _, rs, _ in COMPONENTS for _, _, s in rs]
    used = {c for s in snippets for a in re.findall(r'class="([^"]*)"', s) for c in a.split()}
    # Pane names that the split layouts style, plus .body, need no other rule.
    missing = sorted(used - defined - {"body"})
    if missing:
        sys.exit(f"classes used in snippets but not defined in wireframe.css: {missing}")

build()
