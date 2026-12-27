# clankerd interface surface (inventory for GUI design)

Snapshot: `main` @ 849c321, 2026-12-26. Paths are relative to `crates/` unless rooted.
Counts: **23 CLI commands** (+15 root shortcuts), **24 MCP tools** (the same 23 + `machine_exec_result`).

## 1. Interface contract

| Source | Role |
|---|---|
| `clankerd-commands/src/contract.rs` | clap definitions = the contract; validation; `--describe-contract` JSON (metadata + result schemas), :852 |
| `clankerd-commands/src/{parse,input}.rs` | size, mount, volume, socket, path parsers (CLI and MCP) |
| `clankerd-commands/src/execute.rs` | command -> library call; batch semantics |
| `clankerd-commands/src/results.rs` | output records, table columns |
| `clankerd-commands/src/engine.rs:8` | engine config; locates helper binaries |
| `vmctl/src/{main,exec,output}.rs` | CLI streaming, TTY, rendering |
| `clankerd-mcp/src/{main,tools,jobs,run}.rs` | MCP schema generation, exec jobs, foreground run |
| `libclankerd/src/` | behaviour; public API `Engine` / `MachineHandle` (superset of CLI/MCP) |
| `README.md`, `GLOSSARY.md`, `docs/adr/0001-*` (retired), `images/dind/README.md` | docs |

`CONTEXT.md` does not exist. `.scratch/` holds only `.DS_Store` (no specs present).

### Re-run the enumeration (Linux or Mac, from repo root)

```sh
cargo build -q -p vmctl -p clankerd-mcp -p clankerd-guestd
target/debug/vmctl --describe-contract | python3 -I -c '
import json,sys; d=json.load(sys.stdin)
c=[r["name"]+" "+a["name"] for r in d["command"]["commands"] for a in r["commands"]]
print(len(c),c); print(len(d["aliases"]),[a["shortcut"] for a in d["aliases"]])'
S=$(mktemp -d /tmp/s.XXXXXX)   # --dev-guestd is Linux only; omit it on a Mac
(printf '%s\n' '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"x","version":"1"}}}' \
 '{"jsonrpc":"2.0","method":"notifications/initialized"}' '{"jsonrpc":"2.0","id":2,"method":"tools/list"}'; sleep 2) |
 target/debug/clankerd-mcp --state-dir $S --dev-guestd target/debug/clankerd-guestd | python3 -I -c '
import json,sys
for l in sys.stdin:
  r=json.loads(l)
  if r.get("id")==2: t=r["result"]["tools"]; print(len(t),[x["name"] for x in t])'
```

## 2. Operations

Conventions (all rows):
- "M-ref" = machine name, full 64-hex ID, or unique ID prefix (`libclankerd/src/generated_id.rs:19`). Exact name beats prefix.
- "Ops" = array of `{target, id, success, error:{origin,target,kind,message}|null}` (`results.rs:9-27`). Batch ops try every target in order, no rollback (`execute.rs:74`). CLI default prints one ID per success, errors on stderr; `--output json` prints Ops.
- CLI exit: 0 ok, 1 operation/partial failure, 2 bad invocation; foreground run/exec return guest status.
- MCP result: `{result:…, diagnostics:[…]}`, `isError` if any diagnostic; whole-call failure `{error:{kind,message}}` (`clankerd-mcp/src/main.rs:92-144`). Unknown arguments are rejected; `null` is invalid.
- CLI only, on every row with structured output: `--output table|json` (lists), `json` (others).
- Error kinds: not_found, conflict, invalid_parameter, unavailable, system (`libclankerd/src/error.rs:6`).

### Global options / server config

| CLI (before the command) | Env | MCP server flag | Notes |
|---|---|---|---|
| `--state-dir DIR` | `CLANKERD_STATE_DIR` | `--state-dir` | default `~/Library/Application Support/clankerd` (`libclankerd/src/engine.rs:87`); when set, runtime=`DIR/runtime`, cache=`DIR/cache` |
| `--insecure-registry HOST:PORT` (repeat, or comma) | `CLANKERD_INSECURE_REGISTRIES` | same | plain HTTP |
| `--runtime-dir DIR` | `CLANKERD_RUNTIME_DIR` | — | default `$XDG_RUNTIME_DIR/clankerd` else `$TMPDIR/clankerd-UID`; short path required (unix socket limit) |
| `--cache-dir DIR` | `CLANKERD_CACHE_DIR` | — | default `~/Library/Caches/clankerd` |
| `--vmspawn PATH` | `CLANKERD_VMSPAWN` | — | default: next to the executable (`clankerd-commands/src/engine.rs:37-67`) |
| `--guest-management-environment-source DIR` | `CLANKERD_GUEST_MANAGEMENT_ENVIRONMENT_SOURCE` | — | default `<exe dir>/../linux-arm64/guest-management-environment` |
| `--dev-guestd` (hidden), `--describe-contract`, `--version`, `--help` | `CLANKERD_DEV_GUESTD` | `--dev-guestd` (Linux, hidden), `--version` | test backend / introspection |

### Machine (`contract.rs:106-174, 263-389`; `execute.rs:114-254`; `libclankerd/src/{engine.rs:296,machine.rs}`)

| CLI (shortcut) | MCP | Parameters (default) | Output | Notable errors / behaviour |
|---|---|---|---|---|
| `machine create IMAGE [CMD…]` (`create`) | `machine_create` | see Create parameters | Ops (`target`=name or null) | conflict: name in use; invalid: bad name/signal/mount, bind source not a directory, no ENTRYPOINT/CMD; not_found: network, image with `pull=never`; unavailable: registry. Pulls and builds the base disk synchronously |
| `machine run IMAGE [CMD…]` (`run`) | `machine_run` | Create parameters + `-d/--detach` (false). MCP: `timeout_seconds` 1–300 (30), foreground only | CLI foreground: live stdout/stderr, exit code; `-d`: ID / Ops. MCP foreground: `{state:exited\|timed_out, exit_code, stdout, stderr}`; detach: `{target,id,state:"started"}` or `{target,id:null,error}` | Foreground machine is removed afterwards (volumes kept). `--output json` only with `-d`. `-t` needs a TTY. 1st Ctrl-C = SIGINT to workload, 2nd = force remove, exit 130. A failed detached start leaves the machine created |
| `machine start M…` (`start`) | `machine_start` | `machines[]` (≥1, M-ref) | Ops | conflict: already running, volume "is in use"; unavailable: no ready in 30 s, helper/network failure, bridge interface inactive; invalid: bind source vanished. Failure text is saved in `state.error` |
| `machine update M…` (`update`) | `machine_update` | ≥1 of: `--network NET\|none`, `--cpus`, `-m/--memory`, `--pull`, `--mount-add` (typed mount, repeat), `--mount-remove /GUEST`, `--socket-add`, `--socket-remove /GUEST`; omitted = keep. Removes apply before adds; removing an absent target succeeds | Ops | conflict: running; invalid: no change given, duplicate mount target / volume |
| `machine reimage M IMAGE` (`reimage`) | `machine_reimage` | `machine`, `image` | Ops | conflict: running. Replaces root disk; keeps volumes, mounts, user overrides; re-merges new image defaults; honours saved pull policy |
| `machine stop M…` (`stop`) | `machine_stop` | `-t/--time` s (10), then SIGKILL | Ops | not running = success |
| `machine kill M…` (`kill`) | `machine_kill` | — (SIGKILL only) | Ops | conflict: not running. Records exit 137 |
| `machine ls` (`ps`) | `machine_ls` | `-a/--all` (false: **running only**) | table `MACHINE ID, IMAGE, STATUS, NAMES` (`Up`, `Exited (n)`, `Created`, `Dead`); JSON: machine summaries, newest first | |
| `machine inspect M…` (`inspect`) | `machine_inspect` | `machines[]` | JSON array of summaries + `workload` | not_found per target |
| `machine logs M` (`logs`) | `machine_logs` | `machine` | CLI: raw console bytes (kernel+guestd+workload since creation). MCP: `{output:{text,base64,offset,next_offset,total_bytes,truncated}}`, **first** 64 KiB only | No follow, tail, since, or offset. Empty before first start |
| `machine exec M CMD…` (`exec`) | `machine_exec` | CLI: `-i`, `-t`, `-u`, `-w`, `-e` (repeat). MCP: `user`, `workdir`, `env[]`, `wait_seconds` 0–3600 (10), `timeout_seconds` 1–3600 (30); no tty/stdin | CLI: live bytes, exit status. MCP: `{job_id\|null, state:running\|exited\|cancelled\|timed_out\|failed, exit_code, signal, error, stdout{…}, stderr{…}}`; 64 KiB retained per stream (head) | conflict: not running; fails after the workload exited; `-t` needs a TTY. Defaults: machine's configured user/workdir. MCP: 32 jobs max ("too many active exec jobs") |
| — | `machine_exec_result` | `job_id` (required), `stdout_offset`, `stderr_offset` (0), `wait_seconds` 0–3600 (0 = poll), `cancel` (false) | same job record | not_found: unknown/expired (completed jobs kept 300 s; jobs die with the server). Offset past retained output is invalid |
| `machine rm M…` (`rm`) | `machine_rm` | `-f/--force` (false) | Ops | conflict: running without force, or starting. Named volumes kept |

#### Create parameters (`contract.rs:274-339`; defaults `libclankerd/src/config.rs:11-12`, `image_config.rs:70`)

| CLI / MCP name | Type, default | Constraints and semantics | Mutable later? |
|---|---|---|---|
| `IMAGE` / `image` | OCI ref, required | linux/arm64; anonymous registry auth only | reimage |
| `--name` / `name` | string, `machine-<8 hex>` | `[a-zA-Z0-9][a-zA-Z0-9_.-]*`, unique | no |
| `CMD…` / `cmd[]` | argv, image CMD | replaces CMD, keeps ENTRYPOINT | no |
| `--entrypoint` / `entrypoint` | one string, image | drops image CMD; `""` clears | no |
| `-e/--env` / `env[]` | `KEY=value`, repeat | overrides image by key; format not validated | no |
| `-u/--user` / `user` | string, image | | no |
| `-w/--workdir` / `workdir` | path, image else `/` | | no |
| `-i/--interactive` / — | bool false | keeps workload stdin open | no |
| `-t/--tty` / — | bool false | PTY for main process | no |
| `--stop-signal` / `stop_signal` | name or 1–64; image StopSignal else SIGTERM | names: HUP INT QUIT KILL USR1 USR2 TERM CONT STOP WINCH ALRM PIPE (`signal.rs:5`) | no |
| `--cpus` / `cpus` | u32, 2 | >0; silently capped at 255 (`vmm/vmspawn.rs:90`) | update |
| `-m/--memory` / `memory` | bytes or `N[K\|M\|G\|T][B\|iB]` (1024), 1 GiB; MCP also integer | integer only (no `1.5G`); silently raised to ≥128 MiB (`vmspawn.rs:91`) | update |
| `--pull` / `pull` | `missing` (default) \| `always` \| `never` | used at create and reimage | update |
| `--network` / `network` | name/ID/prefix or `none`; `default` (auto-created, shared) | exactly 0 or 1 network | update |
| `--mount` / `mount[]` | `type=bind\|volume,source=S,target=/G[,readonly[=true\|false]][,semantics=simplified\|complete]` | see Mounts | update add/remove |
| `-v/--volume` / `volume[]` (create/run only) | `SOURCE:/GUEST[:ro\|rw]` | source starting `/ ./ ../ ~/` = bind, otherwise **volume name** | via `--mount-add` |
| `--socket` / `socket[]` | `host=/HOST,guest=/GUEST` | absolute, non-root, no `.`/`..`; the host Unix socket is exposed inside the guest (`machine.rs:566`) | update add/remove |

Mounts (`parse.rs:15-137`, `libclankerd/src/mount.rs:247-312`):
- Guest target: absolute, not `/`, no `.`/`..`; unique per machine.
- Bind: host **directory** that exists (no single files). `~/` expands; relative resolves against the process cwd; canonicalized. `ro` supported.
- Bind semantics: `simplified` (default; files appear owned by guest user, chown not persisted, chmod changes Mac permissions) or `complete` (ownership/mode in host xattrs).
- Volume: created on demand at 16 GiB; no `ro`, no size in mount syntax; each volume once per machine. First start of an attachment copies image content at the target into an empty volume (`README.md` "Share files and keep data").
- Text syntax cannot express paths containing `,` (mount) or `:` (shorthand).

### Volume (`contract.rs:217-242`; `execute.rs:290`; `libclankerd/src/volumes.rs`)

| CLI | MCP | Parameters | Output | Errors |
|---|---|---|---|---|
| `volume ls` | `volume_ls` | — | table `VOLUME NAME, SIZE`; JSON by name | |
| `volume create NAME` | `volume_create` | `name` (name pattern as machine); `--size`/`size` (16 GiB, min 1 MiB, sparse) | Ops (`id`=name) | conflict: exists; invalid: name/size |
| `volume inspect NAME…` | `volume_inspect` | `names[]` (exact names only) | JSON array `{name,disk_path,disk_size,created}` | not_found |
| `volume rm NAME…` | `volume_rm` | `names[]` | Ops | conflict: `volume "x" is in use by machine y` (any state). Deletes data; no force. Several machines may reference one volume, but only one can run with it (start: `volume "x" is in use`, `volumes.rs:150-185`) |

### Network (`contract.rs:176-214`; `execute.rs:256`; `libclankerd/src/networks.rs:185-360`)

| CLI | MCP | Parameters | Output | Errors |
|---|---|---|---|---|
| `network ls` | `network_ls` | — | table `NETWORK ID, NETWORK NAME, MODE, IPV4, IPV6` (`automatic` when no subnet yet) | |
| `network create NAME` | `network_create` | `name` (name pattern, ≤128, not `none`); `--mode` `shared` (default)\|`host-only`\|`bridged`; `--bridge-interface`/`bridge_interface` (required iff bridged); `--subnet`/`subnet[]` ≤1 per IP family: IPv4 aligned RFC1918 /8–/30, IPv6 aligned /64 in fd00::/8; none for bridged | Ops (`id`=network ID) | conflict: exists; invalid: name, subnet, bridge |
| `network inspect REF…` | `network_inspect` | `names[]` (name/ID/prefix) | JSON array | not_found; ambiguous prefix |
| `network rm REF…` | `network_rm` | `names[]` | Ops | conflict: `virtual network is in use by NAME` (any state). `default` is removable when unused |

Deferred to start time (not create): chosen subnet already in use (error names subnet and user); IPv6 `--subnet` on host-only always fails; macOS not honouring IPv6 subnet; bridge interface unavailable/inactive (error lists supported interfaces, `network/bridge.rs:9-31`; `clankerd-network/src/subnets.rs:131`).

### Image (`contract.rs:76-103`; `libclankerd/src/images.rs`)

| CLI (shortcut) | MCP | Parameters | Output | Errors / behaviour |
|---|---|---|---|---|
| `image pull IMAGE` (`pull`) | `image_pull` | `image` | digest; JSON image object (`null` on failure) | unavailable: registry/auth/network; invalid: reference. Always contacts registry. **No progress, no cancel** |
| `image ls` (`images`) | `image_ls` | CLI only `--no-trunc` | table `IMAGE ID, REFERENCE, SIZE`, one row per reference (`<none>`), newest first | |
| `image rm REF…` (`rmi`) | `image_rm` | `images[]`: reference, full ID, or ≥6-hex prefix; `-f/--force` | Ops | not_found; conflict: ID with several references without force. A reference removes only that reference. Existing machines unaffected |

### Helper / system: no CLI or MCP command

Network helper = root LaunchDaemon `io.clankerd.network` (`/Library/PrivilegedHelperTools/clankerd-network`, plist in `/Library/LaunchDaemons`, log `/var/log/clankerd-network.log`). Managed by CMake targets only (`cmake/NetworkHelper.cmake`, `cmake/scripts/network-helper.sh`):

| Action | `cmake --build --preset homebrew --target …` | Admin |
|---|---|---|
| install/update | `install-network-helper` (repeat after helper changes; stop VMs first) | sudo prompt |
| restart / uninstall | `restart-network-helper` / `uninstall-network-helper` | sudo prompt |
| status | `status-network-helper` (`launchctl print system/io.clankerd.network`) | no |
| verify | `verify-network-helper` | no |

- XPC requests: `Attach`, `Status{machine_id}`, `List{}` (supported bridge interfaces) (`clankerd-network-ipc/src/lib.rs:131`). `List` has no CLI/MCP exposure.
- Restart/replace/crash cuts networking for running machines until stop/start. No helper version or health query in the contract.
- Without the helper, machines with a network are expected to fail to start (`unavailable`); `--network none` works. Exact message not verified here (needs a Mac).

## 3. Resource models and states

Timestamps: UTC epoch ms, nullable (`results.rs:193`).

| Object | Fields (`results.rs:29-188`) |
|---|---|
| Machine | `id, name, created, image_id, config{image, entrypoint[], cmd[], env[], user, working_dir, tty, open_stdin, stop_signal}, host_config{virtual_network (ID\|null), cpus?, memory?, mounts[{type:bind,source,target,read_only,semantics}\|{type:volume,name,target}], socket_bindings[{host_path,guest_path}], pull_policy}, state{status, exit_code, error, pid?, started_at?, finished_at?}, network_status?` ; inspect adds `workload? {status:running}\|{status:exited,exit_code}` |
| network_status (running + networked only) | `addresses[], address_details[{address,prefix_len,interface,scope_id,tentative,dad_failed,deprecated}], routes[{destination,prefix_len,gateway?,interface,metric}], nameservers[], search[], ipv4{local_available,default_route}, ipv6{…}, diagnostic` |
| Virtual network | `id, name, mode, ipv4{subnets[{address,prefix_len}]}, ipv6{subnets[]}, bridge_interface?, created` |
| Volume | `name (=ID), disk_path, disk_size, created` |
| OCI image | `id (sha256 digest), references[], layers[{digest,media_type,size}], config (JSON string), size (compressed sum), pulled` |

Not reported: `cpus`/`memory` when defaulted (null); volume used space or users; image users; network members; machine disk usage; resource usage stats.

### Lifecycle (`libclankerd/src/state.rs:9`, `machine.rs:213-960`)

States: `created`, `running`, `exited`, `dead` (vanished, `exit_code=-1`). No `starting`, `stopping`, `paused`.

| Operation | created | running | exited | dead |
|---|---|---|---|---|
| start | -> running | conflict | -> running | -> running |
| stop | no-op | -> exited | no-op | no-op |
| kill | conflict | -> exited (137) | conflict | conflict |
| exec | conflict | ok while workload runs | conflict | conflict |
| update, reimage | ok | conflict | ok | ok |
| rm | ok | needs `-f` | ok | ok |
| logs, inspect, ls | ok | ok | ok | ok |

- **Workload exit does not stop the machine**: status stays `running`, exec fails, only `inspect.workload` shows it. Stop + start runs a fresh workload.
- `exited` = stop/kill (or exit file present); `dead` = end without an API request (crash, host reboot). No restart policy or autostart.
- Machines outlive the CLI/MCP process. State is files on disk; per-resource flock serializes processes (`store.rs:111`), so calls can **block**, not only fail.

### Long-running, streaming, async

| Operation | Behaviour |
|---|---|
| pull; create/run/reimage needing an image | synchronous; download + base-disk build; no progress/cancel; holds the image-cache lock, so `image ls/rm/pull` and other creates wait (`engine.rs:296-420`). Machine is not listed until the image is ready |
| start | blocks until guest ready, 30 s limit (`engine.rs:56`); addresses may arrive later (poll inspect) |
| stop | up to `--time`, then kill |
| run (foreground), exec | byte streams; TTY resize (CLI); exec is a separate session |
| logs | snapshot only |
| MCP exec | job + polling |
| events | `Engine::events()`: created/started/exited/killed/updated/removed, **only for changes made by that process** (`events.rs`). Not in CLI/MCP |
| ls/inspect | per running networked machine a guest query with 2 s timeout (`machine.rs:126`) |

### Staleness in long-lived processes (reproduced)

Exit/death is recorded by the monitor thread of the process that started the machine, or at `Engine::new` reattach (`engine.rs:268`, `machine.rs:917`). `list`/`inspect` only read saved state.
Reproduction (Linux, `--dev-guestd` backend): running MCP server; `vmctl create`+`start`; SIGKILL the VM process group and reap it. MCP `machine_ls` still said `running` with the dead pid; `vmctl ps -a` (fresh engine) then said `Dead`, after which MCP said `dead` too.
Implication: a GUI holding one `Engine` must reopen it or add liveness refresh. Not verified on macOS/vmspawn.

## 4. Discrepancies

| Area | CLI | MCP |
|---|---|---|
| tty / interactive (create, run, exec) | yes | absent; such machines cannot be created via MCP |
| `machine_exec_result`, job IDs, cancel, `wait_seconds` | — | only MCP |
| `timeout_seconds` | none (unbounded) | run 1–300 (30), exec 1–3600 (30) |
| run foreground | live stream | captured after completion, 64 KiB head per stream |
| run `-d` result | ID or Ops array | `{target,id,state:"started"}` object |
| logs | complete raw bytes | first 64 KiB |
| image ls | `--no-trunc`, table | full records always |
| `output` format | yes | always JSON |
| short flags, root shortcuts, `--` grammar | yes | n/a |
| relative/`~/` bind sources | user's cwd/HOME | server's cwd/HOME |
| global config | 7 options + describe | `--state-dir`, `--insecure-registry` only |
| error `kind` | `NotFound`, `Conflict`…; message prefixed `conflict: …` | per-target same; whole-call errors use `not_found`, `conflict`…, unprefixed |

In the library but in neither CLI nor MCP: `attach` to the main process (`machine.rs:522`; a `-d -it` machine cannot be attached from vmctl), `events`, `wait`/`wait_workload`, `kill` with other signals, `remove_with_volumes` (`:727`), `sync_clock` (also automatic after host sleep), runtime `bind_socket`, volume growth via mount `driver_opts.size`.

Does not exist anywhere: port publishing (`-p`/`--publish` rejected, `vmctl/tests/host_gateway.rs`), rename, restart (one call), pause/snapshot, copy files, stats, restart policy, image build/push/tag/login, volume resize/clone/export command, network edit/connect while running, prune, root-disk size.
Doc drift: `README.md` (MCP section) says clients can "expose guest services on host ports"; no such feature exists. Guests are reached by their network address.

## 5. Domain terms and constraints

Use verbatim (`/GLOSSARY.md`; name is always lowercase **clankerd**):

| Term | Note |
|---|---|
| machine | not "container", "VM instance" for the object |
| host / guest | host = the Mac; not "server" for its networking role |
| workload, workload environment | main process; image-derived filesystem |
| OCI image, base disk, root disk | not "base root disk"/"cached root disk" |
| volume, volume disk, volume contents | |
| virtual network, virtual network mode (shared, host-only, bridged) | not "group"/"domain"; host-only is not "offline" |
| shared / host-only / bridged network, default network | bridged is not "shared" |
| network membership, peer | at most one network per machine |
| subnet, IP family (IPv4, IPv6, neither preferred), gateway | |
| resource, resource identifier (ID), resource name, resource reference | |
| operation, operation target | |
| guest management environment, guest control plane (+ dependencies) | |

"Bind mount", "socket binding", "pull policy" are contract words not defined in the glossary. Naming rule: one term per concept, no aliases; new concepts (template) need a glossary entry.

Constraints:
- Apple Silicon macOS only; Homebrew `libkrun`/`libkrunfw` must stay installed; keep `build/artifact/` together. GUI app must ship or locate `clankerd-vmspawn` (hypervisor entitlement, `clankerd-vmspawn/entitlements.plist`) and the guest management environment (default paths are relative to the executable).
- Admin prompt only for network helper install/restart/uninstall. Machine operations need none.
- Host directory mounts expose anything the account can read; bind sources must be existing directories at create **and every start**.
- Root disk capacity = 1.5 x unpacked image tar + 1 GiB, not configurable (`rootdisk.rs:148`). Put data in volumes.
- Registry: anonymous pulls only.
- IDs: show 12 hex for machines/networks; images ≥12, unique.

## 6. Real usage patterns

`v=build/artifact/darwin-arm64/vmctl`. Source: N=`/notes.txt`, R=README, D=`images/dind/README.md`, T=tests/scripts, M=`memory/mac-check/`. "Inferred" = composed from documented commands.

| # | Scenario (source) | Commands |
|---|---|---|
| 1 | Long-lived agent sandbox: big memory, home + storage volumes, 5 host directories, custom image (N) | `$v machine create --memory 8G --name clankerd -v clankerd-home:/home/agent -v clankerd-storage:/storage -v ~/projects/agent/clankerd:/workspace -v ~/projects/agent/pi:/mnt/pi -v ~/projects/agent/root/:/mnt/root -v ~/projects/agent/root/ssh/:/run/sandbox/ssh -v ~/projects/agent/skills:/mnt/skills ghcr.io/monai/sandbox:full` |
| 2 | Daily start, shell, stop (R, inferred for #1) | `$v machine start clankerd; $v machine exec -it clankerd /bin/bash; $v machine stop clankerd` |
| 3 | Throwaway sandbox lifecycle (R) | `$v machine create --name sandbox debian:trixie; start; exec -it …; stop; start; stop; rm` |
| 4 | Project dev machine from cwd (R) | `$v machine run -d --name dev --cpus 2 --memory 2G -v "$PWD:/workspace" -v data:/data debian:trixie; $v machine exec -it dev /bin/bash` |
| 5 | One-shot command, auto-removed (R/T) | `$v machine run debian:trixie uname -a` |
| 6 | Interactive one-shot (inferred) | `$v machine run -it debian:trixie bash` |
| 7 | Image upgrade keeping data (R) | `$v machine stop sandbox; $v image pull debian:trixie; $v machine reimage sandbox debian:trixie; $v machine start sandbox` |
| 8 | Docker-in-clankerd from a local registry (D) | `$v --insecure-registry localhost:5001 machine run -d --name dind --memory 2G -v dind-data:/storage localhost:5001/clankerd-dind` |
| 9 | Run/shell inside DinD (D) | `$v machine exec dind docker run --rm hello-world; $v machine exec -it dind sh` |
| 10 | Host Docker context needs the guest IPv4 (D) | `$v machine inspect dind \| jq -r '.[0].network_status.addresses[] \| select(contains(":") \| not)'` |
| 11 | Wait for an address after start (M `verify.sh:124`) | `until $v machine exec M ip -4 -o addr show dev eth0 \| grep 'inet '; do …` |
| 12 | Connect machines on a team network (R) | `$v network create --mode shared team; $v machine run -d --name worker --network team debian:trixie; $v network inspect team` |
| 13 | Chosen subnets (R) | `$v network create --subnet 192.168.120.0/24 --subnet fd42:1::/64 lab` |
| 14 | Join the LAN (R) | `$v network create --mode bridged --bridge-interface en0 lan` |
| 15 | Move a stopped machine / isolate it (R) | `$v machine stop w; $v machine update --network team w` ; `--network none` |
| 16 | Change resources and mounts in place (T `updates.rs`, inferred) | `$v machine update -m 4G --cpus 4 --mount-add type=bind,source=./src,target=/src --mount-remove /old M` |
| 17 | Full Linux ownership on a share (R) | `--mount type=bind,source=./src,target=/src,semantics=complete` |
| 18 | Debug a failed/exited workload (R) | `$v machine ls -a; $v machine inspect M; $v machine logs M` |
| 19 | Cleanup: machine, then volume/network/image (R) | `$v machine rm -f M; $v volume rm data; $v network rm team; $v image ls --no-trunc; $v image rm -f ID` |
| 20 | Agent drives a machine over MCP, locally or via SSH (R, `cmake/scripts/smoke-mcp.py`) | `ssh -T mac-host …/clankerd-mcp --state-dir /tmp/clankerd-team`; tools `machine_run {detach:true}` -> `machine_exec {wait_seconds:0}` -> `machine_exec_result` -> `machine_rm {force:true}` |
