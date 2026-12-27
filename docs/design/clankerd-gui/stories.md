# clankerd for Mac — shared story catalogue

All three prototype versions walk through **the same stories with the same IDs**, so the user can compare them side by side. Facts about the contract live in `surface.md`; use its terms verbatim (machine, volume, virtual network, OCI image, workload, bind mount, socket binding, pull policy). Product name is always lowercase **clankerd**; the app is "clankerd" too.

## Template (the one GUI-only feature)

A **template** is a saved preset of create parameters, stored by the app (not by clankerd). Three kinds:

- **Machine template** — every `machine create` parameter except a fixed name: image, CMD, entrypoint, env, user, workdir, tty/interactive, stop signal, CPUs, memory, pull policy, network, mounts (bind + volume), socket bindings, plus a *name pattern* (e.g. `sandbox-{n}`) and an option "Start after creating". Volume mounts and the network may point at an existing resource **or** at a volume/network template, which the app creates first if a resource with that name does not exist.
- **Network template** — mode, bridge interface, subnets, name pattern.
- **Volume template** — size, name pattern.

Template actions: New, Edit, Duplicate, Delete, Rename, **Save as Template** from an existing machine/network/volume (reads `inspect`), **Create from Template** (opens the normal create UI prefilled; user may override any field, then Create). Nothing more (no import/export, no sharing, no variables beyond `{n}` in names).

## Stories

Each story is a sequence of steps (screens). Each step shows the exact window state, the user's action, and the contract op(s) it triggers. Include error/edge steps where listed.

| ID | Story (user intent) | Must show | Ops |
|---|---|---|---|
| S01 | **First launch.** "I just installed the app; is everything ready?" | empty state; network helper status (not installed → explanation + Install/instructions, admin prompt); default network auto-created on first networked machine | `machine_ls`, `network_ls` (helper is beyond contract) |
| S02 | **Set up my long-lived agent sandbox.** Create `clankerd` from `ghcr.io/monai/sandbox:full`, 8 GB memory, volumes `clankerd-home:/home/agent`, `clankerd-storage:/storage`, five host-directory bind mounts (one read-only), then **Save as Template**. | full create UI with every create parameter reachable (basic visible, advanced disclosed); picking a host folder with NSOpenPanel; drag a Finder folder onto mounts; new-volume-on-demand hint (16 GiB); image pull in progress (indeterminate, blocking, no cancel — explain); validation error (name conflict / bind source not a directory); result | `machine_create`, `image_pull` (implicit) |
| S03 | **Spin up another one from a template.** "Give me a fresh sandbox like the last one, but called sandbox-2 and with a different workspace folder." | template picker; prefilled create UI; override; volume template auto-creating a volume; "Start after creating" | `volume_create`, `network_create` (if template), `machine_create`, `machine_start` |
| S04 | **Daily loop.** Start `clankerd`, open a shell, later stop it. | start (blocks up to 30 s: spinner in row), status change, Open Shell (interactive `exec -it` → per-version: Terminal.app with `vmctl machine exec -it …` or embedded terminal), Stop with timeout, Kill when stop hangs | `machine_start`, `machine_exec` (tty), `machine_stop`, `machine_kill` |
| S05 | **Run a one-off command.** `run debian:trixie uname -a`, see output, machine auto-removed; variant: run detached; variant: interactive one-off (`-it bash`). | Run dialog (image, command, key options), live output, exit code, "removed after run" note, Ctrl-C/Stop (1st SIGINT, 2nd force) | `machine_run` |
| S06 | **Run a command in a running machine.** e.g. `docker run --rm hello-world` in `dind` as user/workdir/env. | exec panel/sheet with user, workdir, env, output streams (stdout/stderr), exit code, Stop (cancel) | `machine_exec` (+ `machine_exec_result` semantics: running job, cancel) |
| S07 | **Why did it stop?** Machine is `running` but workload exited; another is `dead`; another failed to start (saved `state.error`). | status that distinguishes workload-exited from running; inspect details; logs (console text, snapshot, Reload); error text; next action (Stop+Start) | `machine_inspect`, `machine_logs`, `machine_ls --all` |
| S08 | **Change a stopped machine.** More memory/CPUs, add a bind mount, remove a mount, add a socket binding, change pull policy, move to another network or `none`. | editable vs fixed-at-creation fields (fixed ones read-only with explanation); "Stop to edit" when running; apply → Ops result | `machine_update` |
| S09 | **Upgrade the image, keep my data.** Stop, pull newer `debian:trixie`, reimage, start. | reimage UI explaining what is kept (volumes, mounts, overrides) vs replaced (root disk) | `image_pull`, `machine_reimage` |
| S10 | **Connect machines on a network.** Create `team` (shared), `lab` with chosen IPv4+IPv6 subnets, `lan` bridged on en0; see members; copy a machine's IPv4; delete a network in use (conflict). | network create with mode-dependent fields; network detail with member machines (derived from machine host_config); machine network_status (addresses, routes, DNS); in-use error | `network_create`, `network_ls`, `network_inspect`, `network_rm`, `machine_inspect` |
| S11 | **Manage volumes.** Create `data` 32 GB, see which machines use it, delete (data-loss confirm; in-use conflict). | size entry, users (derived), destructive confirm | `volume_create`, `volume_ls`, `volume_inspect`, `volume_rm` |
| S12 | **Manage images.** Pull, list (references, size, digest), remove a reference, force-remove an ID with several references. | pull progress (indeterminate), other image ops waiting on the cache lock, remove confirm | `image_pull`, `image_ls`, `image_rm` |
| S13 | **Manage templates.** Create a volume template, a network template, a machine template referencing both; edit; duplicate; delete; Save as Template from a network. | template list for all 3 kinds; template editor = same form as create UI (consistency) | beyond contract |
| S14 | **Act on many at once.** Select 3 machines → Stop; one fails → per-target result. Remove several. | multi-selection, batch result sheet listing each target's success/error (Ops) | batch `machine_stop`, `machine_rm` |
| S15 | **Clean up.** Force-remove a running machine, then its volume, network and image. | rm confirm with Force; reminder that named volumes are kept; walk to volume/network/image removal | `machine_rm` (force), `volume_rm`, `network_rm`, `image_rm` |
| S16 | **Settings.** State dir, cache dir, runtime dir, insecure registries, vmspawn path, guest management environment source; network helper status/install/restart/uninstall; refresh interval. | Settings window (macOS Settings pattern, toolbar panes); helper section flagged beyond contract | global options |
| S17 | **Stay in sync.** A machine started/killed from the CLI or an agent over MCP changes state; app shows it (auto refresh + View ▸ Reload ⌘R). | stale-state handling | `machine_ls` |

## Coverage requirement

Each version has a **Coverage** page: a table of all 24 MCP tools + the 7 global options + every create parameter, each linked to the story step where it appears. No blank rows. Mark CLI/MCP-only differences (tty is CLI-only; exec jobs are MCP-only) with how the GUI handles them.

## Shared app skeleton (identical in all versions)

- One main window: `NSSplitViewController`, unified toolbar, source-list sidebar with sections **Machines**, **Templates**, then **Resources** (Volumes, Networks, Images). Versions may differ in what the sidebar lists under Machines (see version briefs).
- Main menu: clankerd (About, Settings… ⌘,, Quit) · File (New Machine… ⌘N, New from Template ▸, Run Command… ⇧⌘R, New Volume…, New Network…, Pull Image…, Close) · Edit · View (Show Sidebar, Show Inspector, Reload ⌘R, Show All Machines/Running Only) · Machine (Start ⌘↩, Stop ⌘., Kill, Open Shell ⌃⌘T, Run Command in Machine… ⌘E, Show Logs ⌘L, Edit… ⌘I, Reimage…, Save as Template…, Remove ⌘⌫) · Window · Help.
- Every op is reachable from the menu bar (HIG), and right-click context menus mirror the Machine menu.
- Destructive actions use NSAlert with the destructive button not default. Errors use NSAlert with the clankerd error kind mapped to plain language.
- Machine status words: Running, Running — workload exited, Stopped (exited n), Created, Dead, Starting… (UI-only, during the blocking start call), Stopping… (UI-only).
