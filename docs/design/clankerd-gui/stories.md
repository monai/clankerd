# Roger Roger — shared story catalogue (the Mac app for clankerd)

All three prototype versions walk through **the same stories with the same IDs**, so the user can compare them side by side. Facts about the contract live in `surface.md`; use its terms verbatim (machine, volume, virtual network, OCI image, workload, bind mount, socket binding, pull policy). Naming: **Roger Roger** = the Mac app; **clankerd** (always lowercase) = the framework and every non-GUI component.

## Template (the one GUI-only feature)

A **template** is a machine template: a saved preset of machine create parameters, stored by the app (not by clankerd). There are no other kinds.

It holds every `machine create` parameter except a fixed name: image, CMD, entrypoint, env, user, workdir, tty/interactive, stop signal, CPUs, memory, pull policy, network (none, or a name plus mode, bridge interface when bridged, and at most one IPv4 and one IPv6 subnet, the New Network fields), bind mounts, volume mounts (each volume with a size), socket bindings, plus a *name pattern* (e.g. `sandbox-{n}`) and an option "Start after creating".

- **Create from Template** opens the normal New Machine sheet prefilled; the user may change any field, then Create.
- A volume or network that does not exist shows an info line on its tab (`ⓘ "team" doesn't exist. It will be created as Shared, automatic subnet.`, `ⓘ "clankerd-home" doesn't exist. It will be created with 32 GiB.`). On Create the app calls `network_create` and `volume_create` with the saved settings, then `machine_create`.
- An existing network or volume with that name is used as is, with no line.

Template actions: New, Edit, Duplicate, Delete, Rename, **Save as Template** from an existing machine (reads `machine_inspect`, plus `network_inspect` for the network settings and `volume_inspect` for volume sizes), Create from Template. Nothing more (no import/export, no sharing, no variables beyond `{n}` in names).

## Settings that override the image

A setting that can override the image shows the image's value, never a bare modifier checkbox. Entrypoint is a pop-up with its three saved states: **Image default (value)**, **Custom** (text field; drops the image command), **None** (empty string; the command runs directly). Command, user, working directory and stop signal show the image value as placeholder or pop-up item. Read-only contexts show the resolved state as text.

## Byte sizes

Every byte size is one text field: plain bytes, or a number (decimals allowed) with `k`, `m`, `g`, `t` in any case and an optional `B`/`iB`. Units are binary, so `1k` equals `1024`. The app converts to whole bytes, shows the parsed value under the field, and displays sizes as GiB/MiB.

## Stories

Each story is a sequence of steps (screens). Each step shows the exact window state, the user's action, and the contract op(s) it triggers. Include error/edge steps where listed.

| ID | Story (user intent) | Must show | Ops |
|---|---|---|---|
| S01 | **First launch.** "I just installed the app; is everything ready?" | empty state; network helper status (not installed → explanation + Install/instructions, admin prompt); default network auto-created on first networked machine | `machine_ls`, `network_ls` (helper is beyond contract) |
| S02 | **Set up my long-lived agent sandbox.** Create `clankerd` from `ghcr.io/monai/sandbox:full`, 8 GiB memory, volumes `clankerd-home:/home/agent`, `clankerd-storage:/storage`, five host-directory bind mounts (one read-only), then **Save as Template**. | full create UI with every create parameter reachable (basic visible, advanced disclosed); picking a host folder with NSOpenPanel; drag a Finder folder onto mounts; new-volume-on-demand hint (16 GiB); the size field with valid, equivalent and invalid input; the three entrypoint states; image pull in progress (indeterminate, blocking, no cancel — explain); validation error (name conflict / bind source not a directory); result | `machine_create`, `image_pull` (implicit) |
| S03 | **Spin up another one from a template.** "Give me a fresh sandbox like the last one, but called sandbox-2 and with a different workspace folder." | template picker; prefilled create UI; override; info lines for a missing volume or network, created by the app first; "Start after creating" | `network_create`, `volume_create` (if missing), `machine_create`, `machine_start` |
| S04 | **Daily loop.** Start `clankerd`, open a shell, later stop it. | start (blocks up to 30 s: spinner in row), status change, Open Shell (interactive `exec -it` → per-version: Terminal.app with `vmctl machine exec -it …` or embedded terminal), Stop with timeout, Kill when stop hangs | `machine_start`, `machine_exec` (tty), `machine_stop`, `machine_kill` |
| S05 | **Run a one-off command.** `run debian:trixie uname -a`, see output, machine auto-removed; variant: run detached; variant: interactive one-off (`-it bash`). | Run dialog (image, command, key options), live output, exit code, "removed after run" note, Ctrl-C/Stop (1st SIGINT, 2nd force) | `machine_run` |
| S06 | **Run a command in a running machine.** e.g. `docker run --rm hello-world` in `dind` as user/workdir/env. | exec panel/sheet with user, workdir, env, output streams (stdout/stderr), exit code, Stop (cancel) | `machine_exec` (+ `machine_exec_result` semantics: running job, cancel) |
| S07 | **Why did it stop?** Machine is `running` but workload exited; another is `dead`; another failed to start (saved `state.error`). | status that distinguishes workload-exited from running; inspect details; logs (console text, snapshot, Reload); error text; next action (Stop+Start) | `machine_inspect`, `machine_logs`, `machine_ls --all` |
| S08 | **Change a stopped machine.** More memory/CPUs, add a bind mount, remove a mount, add a socket binding, change pull policy, move to another network or `none`. | editable vs fixed-at-creation fields (fixed ones read-only with explanation); "Stop to edit" when running; apply → Ops result | `machine_update` |
| S09 | **Upgrade the image, keep my data.** Stop, pull newer `debian:trixie`, reimage, start. | reimage UI explaining what is kept (volumes, mounts, overrides) vs replaced (root disk) | `image_pull`, `machine_reimage` |
| S10 | **Connect machines on a network.** Create `team` (shared), `lab` with chosen IPv4+IPv6 subnets, `lan` bridged on en0; see members; copy a machine's IPv4; delete a network in use (conflict). | network create with mode-dependent fields; network detail with member machines (derived from machine host_config); machine network_status (addresses, routes, DNS); in-use error | `network_create`, `network_ls`, `network_inspect`, `network_rm`, `machine_inspect` |
| S11 | **Manage volumes.** Create `data` 32 GiB, see which machines use it, delete (data-loss confirm; in-use conflict). | size entry, users (derived), destructive confirm | `volume_create`, `volume_ls`, `volume_inspect`, `volume_rm` |
| S12 | **Manage images.** Pull, list (references, size, digest), remove a reference, force-remove an ID with several references. | pull progress (indeterminate), other image ops waiting on the cache lock, remove confirm | `image_pull`, `image_ls`, `image_rm` |
| S13 | **Manage templates.** Create a machine template; edit; rename; duplicate; delete; Save as Template from a machine. | template list; template editor = same sheet as New Machine (consistency) | beyond contract (Save as Template: `machine_inspect`, `network_inspect`, `volume_inspect`) |
| S14 | **Act on many at once.** Select 3 machines → Stop; one fails → per-target result. Remove several. | multi-selection, batch result sheet listing each target's success/error (Ops) | batch `machine_stop`, `machine_rm` |
| S15 | **Clean up.** Force-remove a running machine, then its volume, network and image. | rm confirm with Force; reminder that named volumes are kept; walk to volume/network/image removal | `machine_rm` (force), `volume_rm`, `network_rm`, `image_rm` |
| S16 | **Settings.** State dir, cache dir, runtime dir, insecure registries, vmspawn path, guest management environment source; network helper status/install/restart/uninstall; refresh interval. | Settings window (macOS Settings pattern, toolbar panes); helper section flagged beyond contract | global options |
| S17 | **Stay in sync.** A machine started/killed from the CLI or an agent over MCP changes state; app shows it (auto refresh + View ▸ Reload ⌘R). | stale-state handling | `machine_ls` |

## Coverage requirement

Each version has a **Coverage** page: a table of all 24 MCP tools + the 7 global options + every create parameter, each linked to the story step where it appears. No blank rows. Mark CLI/MCP-only differences (tty is CLI-only; exec jobs are MCP-only) with how the GUI handles them.

## Shared app skeleton (identical in all versions)

- One main window: `NSSplitViewController`, unified toolbar, source-list sidebar with sections **Machines** (ending in one **Templates** item), then **Resources** (Volumes, Networks, Images). Versions may differ in how the sidebar lists machines (see version briefs).
- Main menu: Roger Roger (About, Settings… ⌘,, Hide, Quit) · File (New Machine… ⌘N, New from Template ▸, Run Command… ⇧⌘R, New Template…, New Volume…, New Network…, Pull Image…, Close) · Edit (standard items, Find ⌘F, and Edit Template…, Rename, Duplicate ⌘D, Delete ⌘⌫) · View (Show Sidebar, Show Inspector, Customize Toolbar…, Reload ⌘R, Show All Machines/Running Only) · Machine (Start ⌘↩, Stop ⌘., Kill, Open Shell ⌃⌘T, Run Command in Machine… ⌘E, Show Logs ⌘L, Edit… ⌘I, Reimage…, Save as Template…, Remove ⌘⌫) · Window · Help.
- **Toolbar layout.** Symbol-only, borderless items in group capsules, one style for every item; tooltips and menus carry the words. Disabled items are grey. At most three action groups, besides the sidebar toggle. Leading: sidebar toggle, sidebar tracking separator, title and subtitle (not customizable). Center (customizable, overflows): Start · Stop · Open Shell. The item set is stable across pages: an inapplicable item is disabled, never removed or hidden. Start needs a selected stopped, created or dead machine; Stop a selected running one; Open Shell exactly one selected running machine whose workload runs. Trailing: the "+" group, search, inspector toggle (past the inspector separator when it is open). Every item has a menu bar command.
- **No destructive items in the default toolbar.** Remove/Delete is rare and destructive: it stays in the Machine or Edit menu, the context menu and the Delete key on a selected row, always confirmed. View ▸ Customize Toolbar… may add Remove, to the center area only.
- **The toolbar "+" is the page’s primary add action.** A click performs it: New Machine… (Machines, Running), New Template…, New Volume…, New Network…, Pull Image…. Its tooltip and accessibility label name it. Its menu holds only other ways to add the same kind (New from Template ▸ for machines, New Template from Machine ▸ for templates, which is Save as Template); a page with none has no menu indicator. No pull-downs in the toolbar. Run Command is not an add action and has no toolbar control.
- **File ▸ New works from any page, then reveals the result.** Every File ▸ New item (and Run Command…, Pull Image…) opens its sheet over the current page. After Create the sidebar switches to the new item's page and selects it. A foreground run removes its machine, so nothing is revealed; a failed create stays on the sheet with the error.
- **One control per action.** For each action there is at most one main-menu item, one context-menu item and one on-screen control. In the main window the toolbar owns create (no +/− bars under tables, no buttons repeating create or delete in empty states or content); the inspector holds only actions specific to a field (e.g. Copy address). +/− bars appear only under lists edited inside a sheet or the Settings window, where they are the only control.
- Every op is reachable from the menu bar (HIG), and right-click context menus mirror the Machine menu.
- Destructive actions use NSAlert with the destructive button not default. Errors use NSAlert with the clankerd error kind mapped to plain language.
- Machine status words: Running, Running — workload exited, Stopped (exited n), Created, Dead, Starting… (UI-only, during the blocking start call), Stopping… (UI-only).
