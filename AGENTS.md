# Pipeline Orchestration

opencode is the CI/CD orchestrator. The workflow YAML is a thin bootstrap that runs this script; opencode does everything else.

## Repo-Specific Instructions

**READ THIS FILE FIRST** after checking out the code. This file may contain overrides or additions specific to this repo.

---

## Triggers

- **Push** to `main`, `devops`, or `issue-*`
- **Issues** with `bug` or `enhancement` label (opened or labeled)
- **@forgejo-actions** mention in issue/PR comments

---

## Step 1: Read AGENTS.md

After checking out the code, READ THIS FILE. If it contains custom instructions, follow them.

---

## Step 2: Detect Language

Set these variables based on what files exist:
- Rust: `Cargo.toml` → `LANG=rust`, `BIN=name from Cargo.toml`, `VF=Cargo.toml`
- Go: `go.mod` → `LANG=go`, `BIN=module name`, `VF=go.mod`
- Node: `package.json` → `LANG=node`, `BIN=name from package.json`, `VF=package.json`
- Python: `pyproject.toml` → `LANG=python`, `BIN=name`, `VF=pyproject.toml`
- Other: → `LANG=other`, `BIN=unknown`, `VF=`

---

## Step 3: Build + Test

Run the appropriate command:
- Rust: `cargo build --release --features fuse && cargo test --release` **NOTE: THIS APP MUST BE BUILT WITH THE FUSE FEATURES ENABLED**
- Go: `go build ./... && go test ./...`
- Node: `npm ci && npm test`
- Python: `pip install -e . -q && python -m pytest`
- Other: `echo "No build configured"`

**If build fails:** Run opencode to fix (up to 3 times):
```
opencode run "Fix the build error in /tmp/build.log. Read the source code, make the minimal fix, run the build again."
```
After each fix, commit: `git add -A && git commit -m "fix(ci): iteration N"`

---

## Step 4: Branch-Specific Action

### Issue with bug/enhancement label
1. `git checkout -b issue-N devops`
2. Run opencode to implement the fix
3. Verify build+test pass
4. `git push -u origin issue-N`
5. Create PR to devops via API
6. Exit 0

### Push to main
1. If commit has `[issue]` tag: skip to tidy (came from issue fix)
2. **Bump version by exactly 1** (e.g. 0.0.92 → 0.0.93):
   - Read current version from VF
   - Parse MAJOR.MINOR.PATCH
   - NEW_VERSION="${MAJOR}.${MINOR}.$((PATCH + 1))"
   - Update VF with new version
   - `git add -A && git commit -m "chore: bump version to $NEW_VERSION"`
   - `git tag "v$NEW_VERSION"`
3. Build release artifact
4. `git log --oneline -30 > /tmp/notes.txt`
5. Create release via API (tag vN, body from notes.txt)
6. Upload artifact to release
7. If rust/go AND BREW_TAP_ENABLED=true: build bottles (x86_64 + arm64), pack, shasum, upload
8. If BREW_TAP_ENABLED=true: update Formula/ with new version + shas, push to tap repo
9. Run tidy
10. Exit 0

### Push to devops with `[issue]`
1. Build+test must pass
2. Create PR to main via API
3. Run tidy
4. Exit 0

### Push to devops without `[issue]` (trusted)
1. Build+test must pass
2. Fetch main: `git fetch origin main`
3. Merge: `git checkout main && git merge --no-ff origin/devops && git push origin main`
4. (Main pipeline fires automatically for release)
5. Run tidy
6. Exit 0

### @forgejo-actions mention
1. Parse command from comment body
2. Execute the requested action
3. Post reply comment
4. Exit 0

---

## Git Setup (REQUIRED before any git operation)

```bash
git config --global user.email "$BOT_EMAIL"
git config --global user.name "$BOT_NAME"
```

When pushing with SSH:
```bash
export GIT_SSH_COMMAND="ssh -i /home/akinus/.ssh/github -o StrictHostKeyChecking=no"
```

---

## API Reference

Base: `$GITHUB_SERVER_URL/api/v1/repos/$GITHUB_REPOSITORY`
Auth: `-H "Authorization: token $GITHUB_TOKEN"`

| Action | Command |
|--------|---------|
| Create release | `POST /releases` with `{"tag_name":"vN","name":"vN","body":"..."}` |
| Upload asset | `POST /releases/tags/vN/assets?name=FILENAME` with binary body |
| Create PR | `POST /pulls` with `{"head":"SRC","base":"DST","title":"..."}` |
| Delete branch | `DELETE /branches/NAME` |
| Post comment | `POST /issues/N/comments` with `{"body":"..."}` |

---

## Bottle Building (rust/go only, when BREW_TAP_ENABLED=true)

1. Build: `cargo build --release --target x86_64-unknown-linux-gnu` (and arm64)
2. Create dir: `mkdir -p /tmp/bottles/$NAME/$VERSION/bin`
3. Copy binary to that dir
4. Pack: `tar czf /tmp/NAME-VERSION.x86_64.bottle.tar.gz -C /tmp/bottles/NAME/VERSION .`
5. Shasum: `shasum -a 256 /tmp/*.bottle.tar.gz`
6. Upload to release assets

---

## Homebrew Formula (when BREW_TAP_ENABLED=true)

1. Clone tap repo: `git clone https://$TAP_TOKEN@forge.akinus21.com/$BREW_TAP_REPO.git /tmp/tap`
2. Update Formula/ file with new version and bottle shas
3. Commit and push: `git push https://$TAP_TOKEN@forge.akinus21.com/$BREW_TAP_REPO.git main`

---

## Tidy

- Delete orphaned issue branches whose issues are closed
- Mark stale bug/enhancement issues (no activity in 30 days)

---

## Exit Codes

- `0` = success
- `1` = unrecoverable / AI-fix exhausted
