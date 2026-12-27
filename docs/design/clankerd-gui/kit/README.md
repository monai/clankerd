# clankerd wireframe kit

Rules:

1. Link `wireframe.css` and start from a snippet below or in `kit.html`; no JavaScript.
2. Change `wireframe.css` only through the kit owner; inline `style` is for position and size.
3. State goes in modifier classes: `is-selected`, `is-focused`, `is-on`, `is-disabled`, `is-error`, `is-inactive`, `is-drop-target`.
4. Put sheets directly inside `.NSWindow`, and popovers, menus and `.wf-mark` inside `.NSWindow`, `.NSScreen` or `.wf-frame` (positioned parents that do not clip).
5. Classes starting `wf-` are annotation, not app UI; tag notes `wf-op` for contract operations and `wf-op beyond` for GUI-only features.

Gallery: `kit.html`. Both files are generated: edit `gen.py`, then run `python3 gen.py`.

| Class | AppKit / SwiftUI control | Snippet |
|---|---|---|
| `.NSWindow .w-980x620 / .w-720x480` | NSWindow (fixed size) | `<div class="NSWindow w-980x620">…</div>` |
| `.NSToolbar` | NSToolbar, unified style | `<div class="NSToolbar">…</div>` |
| `.traffic-lights` | Window buttons | `<span class="traffic-lights"><i></i><i></i><i></i></span>` |
| `.title .subtitle` | NSWindow.title / subtitle | `<span class="title">Machines<span class="subtitle">3 running</span></span>` |
| `.NSToolbarItem` | NSToolbarItem (sidebar toggle, button, inspector toggle) | `<span class="NSToolbarItem"><span class="sym">side</span></span>` |
| `.NSWindow.is-inactive` | Background (not key) window | `<div class="NSWindow panel is-inactive">…</div>` |
| `.NSWindow.panel` | NSPanel / small fixed window | `<div class="NSWindow panel">…</div>` |
| `.NSTitlebar` | Plain title bar (no toolbar) | `<div class="NSTitlebar"><span class="traffic-lights"><i></i><i></i><i></i></span><span class="title">Info</span></div>` |
| `.NSWindow > .content` | contentView with padding | `<div class="content">…</div>` |
| `.NSSplitView > .sidebar + .content` | NSSplitViewController: sidebar, content | `<div class="NSSplitView"><div class="sidebar">…</div><div class="content">…</div></div>` |
| `.NSSplitView > .inspector` | Sidebar, content, inspector | `<div class="inspector">…</div>` |
| `.NSSplitView > .list + .detail` | Three-pane: sidebar, list, detail | `<div class="list">…</div><div class="detail">…</div>` |
| `.pad` | Pane padding | `<div class="pad">…</div>` |
| `.NSSourceList` | NSOutlineView, source list style | `<div class="NSSourceList">…</div>` |
| `.NSSourceList h4` | Section header (group row) | `<h4>Library</h4>` |
| `.item .is-selected .is-focused .level-1` | Row; grey selection, blue when focused; child row | `<div class="item is-selected"><span class="sym">m</span>Machines</div>` |
| `.badge` | Trailing count | `<span class="badge">3</span>` |
| `.disclosure / .disclosure.open` | Disclosure triangle | `<span class="disclosure open"></span>` |
| `.sym` | SF Symbol placeholder | `<span class="sym">net</span>` |
| `.NSScrollView` | NSScrollView border | `<div class="NSScrollView">…</div>` |
| `.NSTableView` | NSTableView (no alternating rows) | `<table class="NSTableView">…</table>` |
| `th.sorted / .sorted.descending` | Header with sort indicator | `<th class="sorted">Name</th>` |
| `tr.is-selected` | Selected row; adjacent ones read as multi-selection | `<tr class="is-selected">…</tr>` |
| `.dot .running / (none) / .error` | Status cell: running, stopped, dead | `<span class="dot running"></span>Up` |
| `.secondary .tertiary .mono` | Secondary label, tertiary label, monospaced text | `<span class="secondary mono">3f9a1c2b77e0</span>` |
| `.NSTableView-bar` | +/− gradient buttons under a table | `<div class="NSTableView-bar"><span>+</span><span class="is-disabled">−</span></div>` |
| `.NSTableView-empty` | Empty-state overlay on a table | `<div class="NSTableView-empty"><h3>No Machines</h3><span class="NSButton default">New Machine…</span></div>` |
| `.NSTableView.NSOutlineView` | NSOutlineView | `<table class="NSTableView NSOutlineView">…</table>` |
| `td.level-1 / .level-2` | Row indentation | `<td class="level-1">child</td>` |
| `.NSInspector` | Inspector pane (inside .inspector) | `<div class="inspector NSInspector">…</div>` |
| `.NSInspector section > h4` | Collapsible section header | `<section><h4><span class="disclosure open"></span>General</h4></section>` |
| `.NSInspector dl` | Label / value rows | `<dl><dt>CPUs</dt><dd>2</dd></dl>` |
| `.NSGridView` | NSGridView form: labels right, controls left | `<div class="NSGridView"><span class="label">Name:</span><span class="NSTextField">dev</span></div>` |
| `.label / .label.top` | Label cell; .top for tall controls | `<span class="label top">Network:</span>` |
| `.help` | Footer / help text | `<span class="help">Shown under the control.</span>` |
| `.col .row .spacer` | Vertical / horizontal stack (NSStackView) | `<div class="col">…</div>` |
| `.Form.grouped` | SwiftUI Form .formStyle(.grouped) / System Settings | `<div class="Form grouped">…</div>` |
| `.Form.grouped h4` | Section header | `<h4>Resources</h4>` |
| `.group > .row` | Section box and its rows | `<div class="group"><div class="row"><span>CPUs</span><span>2</span></div></div>` |
| `.Form.grouped > .help` | Section footer | `<div class="help">Applies at next start.</div>` |
| `.NSButton` | NSButton (push) | `<span class="NSButton">Cancel</span>` |
| `.NSButton.default` | Default button (Return) | `<span class="NSButton default">Create</span>` |
| `.NSButton.destructive` | hasDestructiveAction | `<span class="NSButton destructive">Delete</span>` |
| `.NSButton.help-button` | Help button | `<span class="NSButton help-button">?</span>` |
| `.NSButton.link` | Link button | `<a class="NSButton link">Learn more</a>` |
| `.is-disabled .is-focused` | Disabled state; focus ring | `<span class="NSButton is-disabled">Start</span>` |
| `.NSTextField` | NSTextField | `<span class="NSTextField">dev</span>` |
| `.NSTextField.placeholder` | placeholderString | `<span class="NSTextField placeholder">machine name</span>` |
| `.NSTextField.is-error + .error-message` | Validation error | `<span class="NSTextField is-error">a b</span><span class="error-message">No spaces.</span>` |
| `.NSTextField.secure` | NSSecureTextField | `<span class="NSTextField secure">••••••</span>` |
| `.NSSearchField` | NSSearchField | `<span class="NSSearchField">Search</span>` |
| `.NSTokenField .token` | NSTokenField | `<span class="NSTokenField"><span class="token">HOME=/root</span></span>` |
| `.NSPopUpButton` | NSPopUpButton | `<span class="NSPopUpButton">Shared</span>` |
| `.NSPopUpButton.pull-down` | Pull-down button | `<span class="NSPopUpButton pull-down">Actions</span>` |
| `.NSComboBox` | NSComboBox | `<span class="NSComboBox">debian:trixie</span>` |
| `.NSStepper` | NSStepper beside NSTextField | `<span class="NSTextField" style="width:48px">4</span> <span class="NSStepper"></span>` |
| `.NSSlider` | NSSlider with tick marks; set --value | `<div class="NSSlider" style="--value:25%"><div class="track"></div></div>` |
| `.ticks .labels` | Tick marks and end labels | `<div class="ticks"><i></i><i></i></div><div class="labels"><span>1</span><span>8</span></div>` |
| `.NSButton.checkbox .is-on` | Checkbox | `<span class="NSButton checkbox is-on">Keep volumes</span>` |
| `.NSButton.radio .is-on` | Radio button group | `<span class="NSButton radio is-on">Shared</span>` |
| `.NSSwitch .is-on` | NSSwitch | `<span class="NSSwitch is-on"></span>` |
| `.NSSegmentedControl` | NSSegmentedControl | `<span class="NSSegmentedControl"><span class="is-selected">Info</span><span>Logs</span></span>` |
| `.NSPathControl` | NSPathControl | `<span class="NSPathControl"><span>Users</span><span>me</span></span>` |
| `.show-advanced` | Disclosure button + “Show Advanced” | `<span class="show-advanced"><span class="disclosure"></span>Show Advanced</span>` |
| `.NSTabView > .tabs + .pane` | NSTabView, top tabs | `<div class="NSTabView"><div class="tabs"><span class="NSSegmentedControl">…</span></div><div class="pane">…</div></div>` |
| `.NSBox-title + .NSBox-content` | NSBox with title | `<div><div class="NSBox-title">Sockets</div><div class="NSBox-content">…</div></div>` |
| `.NSLevelIndicator i.is-on` | NSLevelIndicator | `<span class="NSLevelIndicator"><i class="is-on"></i><i></i></span>` |
| `.NSProgressIndicator` | NSProgressIndicator, determinate bar; set --value | `<div class="NSProgressIndicator" style="--value:60%"></div>` |
| `.NSProgressIndicator.indeterminate` | Indeterminate bar | `<div class="NSProgressIndicator indeterminate"></div>` |
| `.NSProgressIndicator.spinner` | Spinner | `<div class="NSProgressIndicator spinner"></div>` |
| `.NSImageView / .app-icon` | Image well / placeholder; app icon | `<span class="NSImageView">image</span>` |
| `.NSTextView` | NSTextView log / console (scrolls) | `<div class="NSTextView">[    0.000] Booting</div>` |
| `.NSTextView .prompt` | stdin prompt line with cursor | `<span class="prompt">root@dev:/# </span>` |
| `.NSTextView.dark` | Terminal window placeholder | `<div class="NSTextView dark">…</div>` |
| `.NSTextView .dim` | Dimmed output | `<span class="dim">kernel</span>` |
| `.NSSheet-dim + .NSSheet` | Window-modal sheet (beginSheet) with dimmed parent | `<div class="NSSheet-dim"></div><div class="NSSheet">…</div>` |
| `.buttons` | Button row, right-aligned; .spacer pushes one left | `<div class="buttons"><span class="NSButton">Cancel</span><span class="NSButton default">OK</span></div>` |
| `.NSSheet .step-indicator` | Multi-step assistant sheet | `<div class="step-indicator">Step 2 of 3</div>` |
| `.NSAlert > .NSImageView + .body` | NSAlert (put inside .NSSheet for sheet style) | `<div class="NSAlert"><span class="NSImageView app-icon">app</span><div class="body"><h3>…</h3><p>…</p></div></div>` |
| `.NSAlert.critical` | alertStyle = .critical | `<div class="NSAlert critical">…</div>` |
| `.NSPopover / .arrow-left` | NSPopover; arrow on top or left | `<div class="NSPopover">…</div>` |
| `.NSToolTip` | toolTip | `<span class="NSToolTip">Start machine</span>` |
| `.NSMenu` | NSMenu (pull-down or contextual) | `<div class="NSMenu">…</div>` |
| `.NSMenuItem > kbd` | NSMenuItem with key equivalent | `<div class="NSMenuItem">Start<kbd>⌘R</kbd></div>` |
| `.is-selected .is-disabled .is-checked .has-submenu` | Highlighted, disabled, state on, submenu | `<div class="NSMenuItem has-submenu">Move to Network</div>` |
| `.NSMenuItem.header` | Section header | `<div class="NSMenuItem header">Machines</div>` |
| `hr` | Separator item | `<hr>` |
| `.NSScreen` | Screen / desktop backdrop | `<div class="NSScreen">…</div>` |
| `.NSMainMenu > .app-name` | Main menu bar (NSApp.mainMenu) | `<div class="NSMainMenu"><span><span class="sym">apl</span></span><span class="app-name">clankerd</span><span>File</span></div>` |
| `.NSStatusItem` | NSStatusItem (menu bar extra) with its NSMenu | `<span class="NSStatusItem is-selected"><span class="sym">ck</span></span>` |
| `.UNNotification` | UNUserNotification banner | `<div class="UNNotification"><span class="NSImageView app-icon"></span><div><b>Title</b><div>Body</div></div><span class="time">now</span></div>` |
| `.is-drop-target` | Drag-and-drop highlight ring | `<div class="NSScrollView is-drop-target">…</div>` |
| `.NSCollectionView` | NSCollectionView grid | `<div class="NSCollectionView">…</div>` |
| `.NSCollectionViewItem .is-selected` | NSCollectionViewItem tile | `<div class="NSCollectionViewItem is-selected"><span class="NSImageView">icon</span><b>Debian</b><small>trixie</small></div>` |
| `.wf-story > header` | Story step: number, title, user intent | `<section class="wf-story"><header><span class="wf-step">1</span><h2>…</h2><p>…</p></header></section>` |
| `.wf-step` | Step number | `<span class="wf-step">1</span>` |
| `.wf-body > .wf-frame + .wf-notes` | Frame with notes column on the right | `<div class="wf-body"><div class="wf-frame">…</div><ol class="wf-notes">…</ol></div>` |
| `.wf-mark` | Numbered callout; top/left relative to .wf-frame | `<span class="wf-mark" style="top:10px;left:20px">1</span>` |
| `.wf-op` | Contract operation tag | `<span class="wf-op">machine_start</span>` |
| `.wf-op.beyond` | GUI-only feature tag | `<span class="wf-op beyond">templates</span>` |
| `.wf-nav` | Top bar: version name, links | `<nav class="wf-nav"><b>Version A</b><a class="is-selected">Stories</a><a>Coverage</a><span class="spacer"></span><a>Version B</a></nav>` |
| `.wf-header` | Story header | `<header class="wf-header"><h1>Story</h1><p>…</p></header>` |
| `.wf-pager` | Previous / next story links | `<div class="wf-pager"><a href="#">← Previous</a><a href="#">Next →</a></div>` |
