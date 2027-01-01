# Running verification

Targets are defined in `cmake/*.cmake`. Read the definition for what a target runs. Run them as `mise exec -- cmake --build --preset <dev|stable> --target <target>`. The README says which preset a target needs.

## Targets

| Target | Site | Note |
| --- | --- | --- |
| `check`, `test-code`, `test-build`, `test-end-to-end` | Container | End-to-end runs a local Linux guestd and boots no VM. `check` fails in the test VM because `$W` has no git. |
| `test-code-superuser`, `test-end-to-end-superuser` | CI | |
| `coverage` | Container | |
| `test-app`, `test-app-walk`, `test-app-walk-superuser` | Test VM, host | |
| `test-app-walk-real` | Host | |
| `verify-package`, `verify-ffi-smoke` | Test VM, host | In the test VM, real boots failing with a `Hypervisor.framework` error is expected. |
| `verify-host-lifecycle`, `test-native` | Host | |
| `verify-host-networking` | Host | |
| `verify-host-mcp`, `verify-host-mcp-host-only` | Host | Record which mode passed. A host-only pass does not cover shared networking. |
| `verify-network-helper` | Host | Proves no guest connectivity. |

No target covers recovery, workloads, relocated bundles, bridged networking or named-volume persistence. The foreground Docker test in `crates/clankerd-tests/tests/vmctl/native_verification.rs` runs through `cmake/scripts/run-tests.py` on the host. Its setup is in `images/dind/README.md`.

When copying a built artifact to the host, keep `darwin-arm64/` and `linux-arm64/guest-management-environment/` together. Deleting a scratch directory on the host does not stop native processes or network attachments, so stop owned machines first.

## Test VM

`clankerd-test` is a macOS 15 arm64 VM with SIP off, no Xcode and no signing identity. Start and SIGINT finish too fast to show transient states.

The repo copy is `$W` (`/Users/agenttest/work/clankerd`). The container's `/workspace` is `/Volumes/My Shared Files/clankerd` in the VM. `$W` has no `.git`.

- Sync from the container with `rsync -a --exclude /build/ --exclude /target/ --exclude /.git/ --exclude /tmp/ "/Volumes/My Shared Files/clankerd/" $W/`.
- Iterate in `$W`, then copy the changed files to the shared folder and commit once in the container.
- If the VM reads an edited shared file stale or truncated even after `touch`, stage it as `tar -cf tmp/push-<n>.tar <paths>` under a fresh name and extract it in `$W`. Name the paths.
- Run stories in `$W` with `swift/StoryWalk/run.sh`. Pass `STORYWALK_ADMIN_PASSWORD` in the exec `env`.
- For a change to stories, `run.sh` or lint only, run `python3 cmake/scripts/check-stories.py swift/StoryWalk/stories` and the affected stories. Skip the `check` build.
- A story that needs another version bumps it in `$W` only. Restore both files from the shared folder afterwards.
- Use `vmpal_exec`, not `vmpal_exec_admin`, in `$W`. It leaves root-owned files.
- A `&` job inside `vmpal_exec` dies when the call returns. Start it with `waitSeconds: 0` and read it with `vmpal_exec_result`.
- Take window shots with `vmpal_screenshot` (region, png, maxWidth 2576). `screencapture` in the VM shows only the wallpaper.
- If a run reports "no window readable", check for a screen lock with `vmpal_tree` and sign in with `vmpal_type_password`.
- Do not `find` or `ls` into `~/Desktop`, `~/Documents` or `~/Downloads`, and do not script System Events or Finder with `osascript`. Each raises a permission prompt that steals focus from story runs.
- Tables re-sort newest first. Select rows by content, not index.
- Use the images `alpine:3.20` and `busybox:1.36`. `ghcr.io/monai/sandbox:full` cannot be pulled. `debian:trixie` cannot be created on the case-insensitive volume.
- Above 70 GB of the 80 GB disk limit, raise it with `vmpal_update_vm` while the VM is shut down. The VM has no snapshots.

A full container disk freezes the VM. To recover, free the space, run `vmpal_stop_vm` with force, then `vmpal_start_vm`. Type the password at "verify startup disk" and at the login screen with `vmpal_act` and `lockScreen`. `/tmp` is empty afterwards.
