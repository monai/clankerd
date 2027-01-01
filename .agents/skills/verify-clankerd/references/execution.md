# Running verification

Targets are defined in `cmake/*.cmake`. Read the definition for what a target runs. Run them as `mise exec -- cmake --build --preset <preset> --target <target>`. A target on the wrong OS prints a reason and fails.

## Targets

| Target | Site | Trap |
| --- | --- | --- |
| `check`, `test-code`, `test-build`, `test-end-to-end` | Container | End-to-end runs a local Linux guestd. It boots no VM. `check` fails in the test VM because `$W` has no git. |
| `test-code-superuser`, `test-end-to-end-superuser` | CI only | Do not run in the container. |
| `coverage` | Container | Installs a pinned nightly toolchain. |
| `test-app`, `test-app-walk`, `test-app-walk-superuser` | Test VM, host | Walks run on the fake hypervisor. The superuser walk needs `STORYWALK_ADMIN_PASSWORD`. |
| `test-app-walk-real` | Host | Needs the real hypervisor. `swift/StoryWalk/run.sh` lists missing prerequisites and exits 2. Preset `dev`. |
| `verify-package`, `verify-ffi-smoke` | Test VM, host | Preset `stable`. `verify-package` needs a non-root user with passwordless sudo and registry access, and refuses to start while a helper or `/usr/local/bin/vmctl[-dev]` exists. Real boots failing with a `Hypervisor.framework` error is expected in the test VM. |
| `verify-host-lifecycle`, `test-native` | Host | Real boots. |
| `verify-host-networking` | Host | Needs the helper installed from the same bundle. The subnets in the test source must be free. |
| `verify-host-mcp`, `verify-host-mcp-host-only` | Host | Preset `stable`. Record which mode passed. A host-only pass does not cover shared networking. |
| `verify-network-helper` | Host | `192.168.231.0/24` must be free. Proves no guest connectivity. |

No target covers recovery, workloads, relocated bundles, bridged networking or named-volume persistence. The foreground Docker test in `crates/clankerd-tests/tests/vmctl/native_verification.rs` runs through `cmake/scripts/run-tests.py` on the host. Its setup is in `images/dind/README.md`.

## Fake guestd

`CLANKERD_INTERNAL_HYPERVISOR_GUESTD=<path>` makes `clankerd-vmspawn` run that program instead of booting. On macOS use `clankerd-internal-fake-guestd`. It attaches no network and reports no IP address. On Linux use `clankerd-guestd`. Stable builds ignore the variable.

## Test VM

`clankerd-test` is a macOS 15 arm64 VM with SIP off, no Xcode and no signing identity. Start and SIGINT finish too fast to show transient states.

The repo copy is `$W` (`/Users/agenttest/work/clankerd`). The container's `/workspace` is `/Volumes/My Shared Files/clankerd` in the VM. `$W` has no `.git`.

- Sync from the container with `rsync -a --exclude /build/ --exclude /target/ --exclude /.git/ --exclude /tmp/ "/Volumes/My Shared Files/clankerd/" $W/`.
- Iterate in `$W`, then copy the changed files to the shared folder and commit once in the container.
- If the VM reads an edited shared file stale or truncated even after `touch`, stage it as `tar -cf tmp/push-<n>.tar <paths>` under a fresh name and extract it in `$W`. Name the paths.
- The dev app lands in `build/app-dev/Roger Roger Dev.app`. Build it with the `roger-roger-app` target. Use `--preset stable` for the stable app.
- Run stories in `$W` with `sh swift/StoryWalk/run.sh [--superuser] swift/StoryWalk/stories/sNN.json ...`. A story edit needs no rebuild. Pass `STORYWALK_ADMIN_PASSWORD` in the exec `env`. `s13-channels` passes on the stable app only.
- For a change to stories, `run.sh` or lint only, run `python3 cmake/scripts/check-stories.py swift/StoryWalk/stories` and the affected stories. Skip the `check` build.
- A story that needs another version bumps it in `$W` and runs `cargo update --workspace --offline`, because builds use `--locked`. Afterwards revert both files and `cmp` them with the shared-folder originals. Use `vmpal_exec`, not `vmpal_exec_admin`, which leaves root-owned files.

Tool habits.

- A `&` job inside `vmpal_exec` dies when the call returns. Start it with `waitSeconds: 0` and read it with `vmpal_exec_result`.
- Take window shots with `vmpal_screenshot` (region, png, maxWidth 2576). `screencapture` in the VM shows only the wallpaper.
- If a run reports "no window readable", check for a screen lock with `vmpal_tree` and sign in with `vmpal_type_password`.
- Do not `find` or `ls` into `~/Desktop`, `~/Documents` or `~/Downloads`, and do not script System Events or Finder with `osascript`. Each raises a permission prompt that steals focus from story runs.
- Tables re-sort newest first. Select rows by content, not index.
- Use the images `alpine:3.20` and `busybox:1.36`. `ghcr.io/monai/sandbox:full` cannot be pulled. `debian:trixie` cannot be created on the case-insensitive volume.
- Above 70 GB of the 80 GB disk limit, raise it with `vmpal_update_vm` while the VM is shut down. The VM has no snapshots.
- Ignore macOS xattr warnings from evidence tars.

A full container disk freezes the VM. Before a long run, delete old `tmp/push-<n>.tar` files by name and `build/cmake-Linux/cargo/build/debug/incremental`. To recover, free the space, run `vmpal_stop_vm` with force, then `vmpal_start_vm`. Type the password at "verify startup disk" and at the login screen with `vmpal_act` and `lockScreen`. `/tmp` is empty afterwards.

## Host Mac handoff

- Setup is in the [README](../../../../README.md). Give the operator the revision and the dirty patch. Version alone does not identify a dirty build.
- Keep `darwin-arm64/` and `linux-arm64/guest-management-environment/` together.
- Separate state directories do not prevent network conflicts. The helper treats the Mac's interface subnets and every network it serves as in use.
- Installing or restarting the helper needs administrator authorization and drops networking of running machines until they restart.
- Ask for the Cargo exit status and the printed `/tmp/clankerd-verification-*` directory.

## Cleanup

Stop or force-remove owned machines before their networks and volumes, and collect logs first. Deleting a scratch directory does not end native processes or network attachments. Check the cleanup result. Leave unrelated machines and host firewall settings alone.
