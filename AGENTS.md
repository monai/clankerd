## Agent skills

### Issue tracker

Issues and specs are local markdown files under `.scratch/<feature>/` in this repo. See `docs/agents/issue-tracker.md`.

### Triage labels

The five default triage roles; label strings equal the role names. See `docs/agents/triage-labels.md`.

### Domain docs

Single-context: root `CONTEXT.md` + `docs/adr/` (neither exists yet; created lazily). See `docs/agents/domain.md`.

## Tests

- After each change, run `check`.
- Before handing work over, run `test-code` and `test-build`.
- Run `test-end-to-end`, `test-code-superuser` and `test-end-to-end-superuser` only at the end of a ticket.
- If lint fails, fix what it names, not the lint.
- A test that needs superuser access goes in its kind's `superuser` subgroup.

These are CMake targets: `mise exec -- cmake --build --preset default --target check`.

Keep a test only if it saves an agent time and tokens on a recurring task.

- Before adding a test, name the manual steps it replaces. Skip it if an existing check already does the work.
- Run the real command or public API and check the result a user would inspect. Cut assertions that repeat configuration, count internal calls, or verify a mock's own behavior.
- If a task needs a specific host, provide one command to run there. Avoid simulating the host when the same manual checks would still be necessary.
- Keep successful runs quiet. On failure, show what failed, what was expected, and what happened.
- Delete redundant tests and the fixtures, flags, and wrappers that only supported them.
