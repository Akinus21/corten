# Pipeline Orchestration (opencode)

opencode is the orchestrator. The workflow YAML is a thin bootstrap that passes context; opencode does everything else.

## Trigger

- **Push** to `main`, `devops`, or `issue-*`
- **Issues** with `bug` or `enhancement` label (opened or labeled)

## What opencode Does

### Detect Language

Check for `Cargo.toml` (rust), `go.mod` (go), `package.json` (node), `pyproject.toml`/`setup.py` (python). Set `LANG`, `BIN`, `VERSION`.

### Build + Test (with AI-fix on failure)

Run build, save output to `/tmp/build.log`:
- rust: `cargo build --release && cargo test --release`
- go: `go build ./... && go test ./...`
- node: `npm ci && npm test`
- python: `pip install -e . -q && python -m pytest`
- other: `echo "No build configured"`

If build fails, run opencode to fix (up to 3 iterations):
```
opencode run "Fix the build error in /tmp/build.log. Read the source code, make the minimal fix, run the build again to confirm."
```

Commit each fix: `git add -A && git commit -m "fix(ci): AI build-fix iteration N"`

### Branch-Specific Action

**If issue with bug/enhancement label (opened or labeled):**
1. `git checkout -b issue-N devops`
2. Implement the fix for the issue
3. Verify build+test pass (use AI-fix loop if needed)
4. `git push -u origin issue-N`
5. Create PR to devops via API
6. Exit 0

**If push to main:**
Full release pipeline runs:
1. If commit message contains `[issue]` tag: skip issue-fix PR creation (commit came from an issue fix)
2. Bump version: PATCH+1 in version file
3. `git add -A && git commit -m "chore: bump version to N"`
4. Build release artifact to `dist/`
5. Generate release notes via opencode from `git log --oneline -30`
6. Create release via API with tag `vN` and notes
7. Upload artifact to release
8. If rust/go: build x86_64+arm64 bottles, pack as `.tar.gz`, upload
9. If `BREW_TAP_ENABLED=true`: render Formula/, commit+push, sync to tap repo
10. Run tidy

**If push to devops WITH `[issue]` in commit message:**
1. Build+test (must pass)
2. Create PR to main via API (human review needed)
3. Run tidy
4. Exit 0

**If push to devops WITHOUT `[issue]` (trusted direct push):**
1. Build+test (must pass)
2. Fetch latest main
3. Merge devops into main: `git checkout main && git merge --no-ff origin/devops && git push origin main`
4. The main pipeline fires automatically and runs release/bottles/formula/tidy
5. Run tidy
6. Exit 0

### Tidy

- Delete orphaned issue branches whose issues are closed
- Mark stale bug/enhancement issues (no activity in 30 days)

## Git

```
GIT_SSH_COMMAND="ssh -i /home/akinus/.ssh/github -o StrictHostKeyChecking=no"
git config user.name "$BOT_NAME"
git config user.email "$BOT_EMAIL"
```

No skip marker needed — the thin bootstrap runs opencode inside a single job; recursion is impossible.

## API

Base: `$GITHUB_SERVER_URL/api/v1/repos/$GITHUB_REPOSITORY`
Use `github.token` for in-repo ops. For homebrew tap: `TAP_TOKEN` env var.

## Artifact Paths

- rust: `target/release/$BIN`
- go: `dist/$BIN`
- node: `dist/index.js`
- python: `dist/*.whl` or `dist/*.tar.gz`

## Bottle Layout

```
$BOTTLE_NAME/$VERSION/bin/$BIN
```
Tar: `tar czf /tmp/$NAME-$VERSION.$ARCH.bottle.tar.gz $BOTTLE_NAME`

## Exit

- Success: `exit 0`
- Unrecoverable / AI-fix exhausted: `exit 1`
