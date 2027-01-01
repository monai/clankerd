## Agent skills

### Issue tracker

Issues and specs are local markdown files under `.scratch/<feature>/` in this repo. See `docs/agents/issue-tracker.md`.

### Triage labels

The five default triage roles. Label strings equal the role names. See `docs/agents/triage-labels.md`.

### Domain docs

Single-context: root `CONTEXT.md` and `docs/adr/`. Neither exists yet. Create them lazily. See `docs/agents/domain.md`.

## Tests

- After each change, run `check`.
- Before handing work over, run `test-code` and `test-build`.
- Run `test-end-to-end`, `test-code-superuser` and `test-end-to-end-superuser` only at the end of a ticket.
- If lint fails, fix what it names, not the lint.
- A test that needs superuser access goes in its kind's `superuser` subgroup.
- In the container, do not run the `superuser` targets. `sudo` takes 12 s there because the hostname does not resolve. CI runs them.

These are CMake targets: `mise exec -- cmake --build --preset default --target check`.

Each platform builds in its own directory: `build/cmake-Linux` in the container, `build/cmake-Darwin` on the Mac host. Other presets add their name, for example `build/cmake-stable-Darwin`. Never delete a build directory. A fresh one is a full rebuild.

Run `check` and `test-code` with `run_in_background`. A foreground run killed by the tool timeout leaves a second compiled copy of some crates in `build/cmake-Linux/cargo/build/debug/deps`, and `--check-one-copy` then fails. Delete the duplicate `rlib`, `rmeta`, and `d` files of the newer hashes by full name and rerun. The same lint also fails while another build runs. Rerun it after that build ends.

Keep a test only if it saves an agent time and tokens on a recurring task.

- Before adding a test, name the manual steps it replaces. Skip it if an existing check already does the work.
- Run the real command or public API and check the result a user would inspect. Cut assertions that repeat configuration, count internal calls, or verify a mock's own behavior.
- If a task needs a specific host, provide one command to run there. Avoid simulating the host when the same manual checks would still be necessary.
- Keep successful runs quiet. On failure, show what failed, what was expected, and what happened.
- Delete redundant tests and the fixtures, flags, and wrappers that only supported them.

## Container and host

- Never ask the user to run a command you can run. Hand over only what needs the Mac host. The container has no SSH to GitHub, so the host owns `git push`.
- Delete files by full name, never with a glob.
- Free disk space by deleting scratch files. Keep build caches.
- The shared `.git/index` reads stale or empty in the container even when the file exists, so waiting for the index (skill `working-on-virtiofs`) is not enough. Commit through a temporary index:

```sh
export GIT_INDEX_FILE=/tmp/idx-x
git read-tree HEAD
git add <named files>
git diff --cached --stat
git commit
unset GIT_INDEX_FILE; rm -f /tmp/idx-x
```

- After the commit, replace the real index with a fresh one. Confirm that `git status --short` shows no tracked changes.

```sh
GIT_INDEX_FILE=/tmp/idx-new git read-tree HEAD && cp /tmp/idx-new .git/index.new && mv .git/index.new .git/index && rm -f /tmp/idx-new
```

- Verify the native app and VM journeys in the test VM. See skill `verify-clankerd`.
