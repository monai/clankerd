## Agent skills

### Issue tracker

Issues and specs are local markdown files under `.scratch/<feature>/` in this repo. See `docs/agents/issue-tracker.md`.

### Triage labels

Labels equal the five default triage role names. See `docs/agents/triage-labels.md`.

### Domain docs

Single context: root `CONTEXT.md` and `docs/adr/`. Create them when first needed. See `docs/agents/domain.md`.

## Tests

- After each change, run `check`.
- Before handing work over, run `test-code` and `test-build`.
- Run `test-end-to-end`, `test-code-superuser` and `test-end-to-end-superuser` only at the end of a ticket.
- If lint fails, fix what it names, not the lint.
- A test that needs superuser access goes in its kind's `superuser` subgroup.
- Do not run the `superuser` targets in the container. `sudo` takes 12 s there because the hostname does not resolve. CI runs them.

Targets run as `mise exec -- cmake --build --preset default --target check`. See the [verification skill](.agents/skills/verify-clankerd/SKILL.md) for the rest.

Never delete a build directory. A fresh one is a full rebuild.

Run `check` and `test-code` with `run_in_background`. A foreground run killed by the tool timeout leaves a second compiled copy of some crates in `build/cmake-Linux/cargo/build/debug/deps`, and `--check-one-copy` then fails. Delete the duplicate `rlib`, `rmeta` and `d` files of the newer hashes by full name and rerun. The lint also fails while another build runs. Rerun it after that build ends.

Keep a test only if it saves an agent time and tokens on a recurring task.

- Before adding a test, name the manual steps it replaces. Skip it if an existing check already does the work.
- Run the real command or public API and check the result a user would inspect. Cut assertions that repeat configuration, count internal calls, or verify a mock's own behavior.
- If a task needs a specific host, provide one command to run there. Avoid simulating the host when the same manual checks would still be necessary.
- Keep successful runs quiet. On failure, show what failed, what was expected, and what happened.
- Delete redundant tests and the fixtures, flags, and wrappers that only supported them.

## Container and host

- Run every command you can. Hand the user only what needs the Mac host. The container has no SSH to GitHub, so the host owns `git push`.
- Delete files by full name, never with a glob.
- Free disk space by deleting scratch files. Keep build caches.
- Git on the shared mount: follow skill `working-on-virtiofs`.
