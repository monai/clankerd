# Roger Roger — three AppKit versions for clankerd: what differs

All versions share `stories.md` (stories, skeleton, menus, status words) and the `kit/` visual language. They differ only on the axes below. Each version applies its column **everywhere** (internal consistency): if a version edits machines in a sheet, it edits volumes, networks and templates in a sheet too.

| Axis | A — Library | B — Machine Detail | C — Inline Forms |
|---|---|---|---|
| Model app | Finder / Music / Xcode Organizer | UTM / Mail / Xcode navigator | System Settings / Disk Utility |
| Sidebar under Machines | "Machines", a "Running" smart item and "Templates" | each machine is its own sidebar item with status dot, grouped Running / Stopped | each machine its own item (like B) |
| Content area | `NSTableView` of the selected section (all columns), multi-select | per-machine detail with `NSSegmentedControl` tabs in toolbar: Overview · Console · Settings; resource sections show a table | grouped `Form` detail of the selected item; resource sections show a table (selection drills into a form) |
| Toolbar | symbol-only capsules; lifecycle centred on every page, disabled by selection; delete only via Customize Toolbar… (S15) | not yet revised to the skeleton toolbar rule | not yet revised to the skeleton toolbar rule |
| Details | trailing **inspector** pane (⌥⌘I) with collapsible sections | the Overview tab | the form itself |
| Create machine | **sheet** with `NSTabView` tabs: General · Storage · Network · Advanced | **assistant sheet**: 1 Choose (template gallery or Blank) → 2 Configure (one scrolling form, advanced disclosed) → 3 Review (summary = equivalent CLI command, copyable) | **separate window** "New Machine" (grouped form, sections; Create button bottom-right) |
| Edit machine (update) | same tabbed sheet, fixed fields disabled | Settings tab, edit in place, Apply/Revert bar appears when dirty | the detail form itself; fields enabled only when stopped; Apply/Revert in form footer |
| Templates | one sidebar item "Templates" with a table; toolbar + button with New from Template ▸ in its attached menu | template **gallery** in step 1 of the assistant; sidebar "Templates" shows gallery tiles | toolbar pull-down "＋" menu: New Machine / from template list; Templates section in sidebar shows forms |
| Interactive shell (`exec -it`) | opens **Terminal.app** running `vmctl machine exec -it NAME $SHELL` | **embedded terminal** in Console tab (note: needs a terminal view such as SwiftTerm — call it out as the only non-standard control) | opens Terminal.app; Console tab-less: logs open in a separate Log window |
| Non-interactive exec / run output | sheet with output text view | Console tab (exec bar at bottom of the console) | separate Output window per command |
| Batch results | sheet listing per-target results | same | same |
| Menu bar extra (`NSStatusItem`) | no | no | yes: machines with Start/Stop/Open Shell, Open Roger Roger |

Things that must stay the same across versions: story IDs and order, main menu, context menu contents, status words, alert wording, sample data (below), template rules.

## Sample data (use in all versions)

- Machines: `clankerd` (ghcr.io/monai/sandbox:full, Running, 8 GiB, 2 CPUs, network default, 192.168.64.5), `dind` (localhost:5001/clankerd-dind, Running — workload exited), `sandbox` (debian:trixie, Stopped exited 0), `worker` (debian:trixie, network team, Created), `builder` (alpine:3.20, Dead, error "virtual network helper unavailable").
- Volumes: clankerd-home 16 GiB, clankerd-storage 16 GiB, dind-data 16 GiB, data 32 GiB.
- Networks: default (shared, 192.168.64.0/24, automatic), team (shared, automatic), lab (host-only, 192.168.120.0/24, fd42:1::/64), lan (bridged, en0).
- Images: ghcr.io/monai/sandbox:full, debian:trixie, alpine:3.20, localhost:5001/clankerd-dind.
- Templates: "Agent sandbox" (from S02), "Debian scratch".
