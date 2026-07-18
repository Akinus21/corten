# Corten - Project Overview

## What This Project Is

Corten is a **file tagging system** written in Rust. It lets you organize files using arbitrary labels (tags), search files by tag expressions, and provides multiple interfaces to interact with tagged files.

## Search Before Coding

**IMPORTANT**: When working with external libraries or unfamiliar APIs, use web search to find documentation and correct usage patterns. Don't guess or randomly try parameters - research the correct approach first.

### Quick Search Tips
- Check crates.io / docs.rs for Rust library API documentation
- Check GitHub READMEs for correct usage examples
- Search for error messages to find common issues
- When using a new library, search for "example" or "tutorial" in the docs

## Core Components (in priority order)

1. **CLI** - Tag files, list tags, query files by boolean tag expressions (AND, OR, NOT)
2. **FUSE Filesystem** - Mount a directory as a virtual tagged filesystem; tags stored in extended attributes
3. **AI Auto-Tagging** - Suggest tags for files using local AI models via Ollama
4. **MCP Server** - Model Context Protocol server for AI tool integrations

## Tag Taxonomy

Tags support **parent/child relationships**. When a child tag is applied, all parent tags are automatically applied. Example:
- Tag: `school` (parent)
- Tag: `art-class` (child of `school`)
- Applying `art-class` to a file automatically applies both `art-class` AND `school`

## Key Commands

| Command | Purpose |
|---------|---------|
| `corten init` | Initialize database |
| `corten tag <file> --add <tags>` | Add tags to a file |
| `corten files --tag "query"` | Search files by tag expression |
| `corten suggest <path>` | Get AI tag suggestions |
| `corten mount [mountpoint]` | Mount 9P filesystem (default: /mnt/corten) |
| `corten mcp [port]` | Start MCP server |

---

# Pipeline Orchestration

The Forgejo Actions workflow (`.forgejo/workflows/pipeline.yml`) handles CI/CD jobs. opencode acts as the orchestrator, receiving reports and fixing failures.

## Repo-Specific Instructions

**READ THIS FILE FIRST** after checking out the code. This file may contain overrides or additions specific to this repo.

### CI Runner: rust-ci

This project uses the **rust-ci** runner (configured via `RUNNER_LABEL` variable). This runner:
- Has Rust and Cargo pre-installed
- Uses Debian-based Linux
- **Does NOT have FUSE dev libraries by default**

If the build requires FUSE (e.g., `--features fuse`), you MUST add an install step before the build:
```yaml
- name: Install FUSE dev libraries
  run: |
    apt-get update && apt-get install -y libfuse-dev pkg-config
```

### Build Commands

The Corten project requires `--features fuse` to enable FUSE filesystem support:
```bash
cargo build --release --features fuse
cargo test --release --features fuse
```

### CRITICAL: Branch Workflow

**ALL changes go to `devops` first for CI verification. NEVER push directly to `main`.**

- Push fixes/features → `devops` → wait for CI → CI passes → merge to `main`
- `main` receives only tested, verified code
- Bypassing devops and pushing directly to main is a serious workflow violation

---

## Quick Start for New Repos

To set up this pipeline in a new repo:

1. **Copy these files**:
   - `.forgejo/workflows/pipeline.yml` - Main CI workflow
   - `.forgejo/scripts/report-to-opencode.sh` - Reports CI results to opencode
   - `.forgejo/scripts/send-to-opencode.sh` - Sends issues/comments to opencode

2. **Set these repository VARIABLES** in Forgejo settings (Settings → Actions → Variables):
   - `OPENCODE_BASE_URL` - Your opencode instance URL (e.g., `http://10.200.200.3:4000`)
   - `OPENCODE_USER` - opencode username (usually `opencode`)
   - `OPENCODE_URL` - Alternative variable name for base URL
   - `BREW_TAP_ENABLED` - Set to `true` if using Homebrew bottles
   - `BREW_TAP_REPO` - Homebrew tap repo path (e.g., `owner/homebrew-tap-name`)
   - `BOT_NAME` - Bot name for commits (e.g., `devops-bot`)
   - `BOT_EMAIL` - Bot email for commits
   - `RUNNER_LABEL` - Label for the CI runner (optional)

3. **Set these repository SECRETS** in Forgejo (Settings → Actions → Secrets):
   - `OPENCODE_SERVER_PASSWORD` - Password for the opencode user
   - `TAP_TOKEN` - Git token with push access to the homebrew tap repo

4. **Create opencode session** with title `Forgejo Pipeline: {repo-name}` where `{repo-name}` matches your repo name

5. **Key принцип**: Only use `if: success()` OR `if: failure()` - NEVER `if: always()` as fallback!

6. **Homebrew bottles** (if applicable):
   - Filename: `{name}-{version}.x86_64_linux.bottle.tar.gz` (note `_linux` suffix)
   - Structure: `{name}/{version}/bin/{binary}` (formula name as top-level directory)
   - Permissions: `chmod +x` on binary before tarring

---

## Triggers

- **Push** to `main` or `devops`
- **Issues** with `bug` or `enhancement` label (opened or labeled)
- **Issue comments** mentioning `@forgejo_bot`

---

## ⚠️ CRITICAL: Wait for CI Reports, Do NOT Poll

**The CI workflow reports its own completion.** It posts a message to the
opencode session when verify/orchestrate finishes (success or failure).
**Do not poll the Forgejo Actions API in a loop waiting for completion.**

- ❌ Wrong: a `for i in $(seq 1 60); do curl ...; sleep 15; done` loop
  checking `actions/runs/N` status
- ✅ Right: push the code, then **stop and wait**. The CI will tell you
  when it's done via a session message.

If the report doesn't arrive after a reasonable time (or you need to
investigate *why* a report was missed), use a single API call to check
status — but do not run a polling loop. Polling wastes compute, floods
the Forgejo API, and the API's `running` state is unreliable anyway
(workflows often show `running` long after the report script has fired
because the Forgejo server doesn't immediately update the cached state).

**Work pattern after pushing to `devops` or `main`:**
1. `git push` your changes.
2. Do nothing. Wait for the user / CI to send a session message.
3. When the report arrives, act on it (merge to main, install, test,
   or fix).

The same applies to issue/comment triggers — the workflow reports;
you do not poll.

---

## Architecture Overview

The CI pipeline consists of:
1. **Forgejo Actions** (`.forgejo/workflows/pipeline.yml`) - runs builds/tests/releases
2. **Report Script** (`.forgejo/scripts/report-to-opencode.sh`) - sends results to opencode
3. **opencode session** - receives reports and orchestrates fixes

```
┌─────────────┐    push     ┌──────────────┐
│   devops    │ ──────────► │   Forgejo    │
│   branch    │             │   Actions     │
└─────────────┘             └──────┬───────┘
                                  │ report
                                  ▼
                           ┌──────────────┐
                           │  opencode    │
                           │  session     │
                           │ "Forgejo     │
                           │ Pipeline: X"  │
                           └──────────────┘
```

---

## Setting Up a New Repo

### Key Principle: Only success() OR failure(), Never always() as Fallback

The most critical lesson: **Never use `if: always()` as a "fallback"** when you also have `if: success()` or `if: failure()` on other steps. This causes duplicate reports.

Bad (causes duplicates):
```yaml
- name: Report success
  if: success()
  run: report.sh "SUCCESS"
- name: Always report  # WRONG: fires even when success() = true
  if: always()
  run: report.sh "COMPLETE"
```

Good (no duplicates):
```yaml
- name: Report success
  if: success()
  run: report.sh "SUCCESS"
- name: Report failure
  if: failure()
  run: report.sh "FAILURE"
```

### 1. Required Files

```
.forgejo/
  workflows/
    pipeline.yml        # Main CI workflow
  scripts/
    report-to-opencode.sh  # Reports to opencode session
    send-to-opencode.sh   # Sends files/issues to opencode
```

### 2. Workflow Jobs

**verify job** (on push to devops):
- Build + Test
- Reports: `VERIFY_SUCCESS` or `VERIFY_FAILURE`

**orchestrate job** (on push to main):
- Build + Test + Version Bump + Release + Push
- Reports: `RELEASE_SUCCESS` or `ORCH_FAILURE`

**handle-issue job** (on issues with bug/enhancement):
- Reports issue to opencode session

**handle-comment job** (on comments mentioning @forgejo_bot):
- Reports comment + full issue context to opencode session

### 3. Issue Author Notification

After a successful release, the workflow automatically comments on issues that were fixed. Commit messages should reference issues using keywords:
- `Closes #123`
- `Fixes #123`
- `Resolves #123`

The workflow parses recent commits and posts a comment like:
> ✅ **This issue has been addressed in release vX.Y.Z!** The fix has been released. Please test and let us know if it works for you. If you encounter any further problems, please comment here and @forgejo_bot will be notified.

### 4. Responding to Issues/Comments

When opencode receives an issue or comment and needs more information, it can post a comment directly to the issue using the Forgejo API:

```bash
curl -s -X POST "$GITHUB_SERVER_URL/api/v1/repos/$GITHUB_REPOSITORY/issues/$ISSUE_NUM/comments" \
    -H "Authorization: token $GITHUB_TOKEN" \
    -H "Content-Type: application/json" \
    -d '{"body": "Can you provide more details about..."}'
```

This allows two-way communication through GitHub issues.

### 5. Report Script Requirements

The report script MUST:
- Use `if: success()` and `if: failure()` - NOT `if: always()` as fallback
- **Never use `always()` alongside success/failure** - this causes duplicate reports
- Exit 0 always (don't fail CI if reporting fails)
- Use temp files for JSON payload (avoids shell expansion issues)
- Trim trailing whitespace from BASE URL

### 6. Session Name Convention

Format: `Forgejo Pipeline: {repo-name}`

The report script searches for a session with this title.

---

## Report Script Template

```bash
#!/usr/bin/env bash
# report-to-opencode.sh — Reports CI results to the opencode agent

REASON="${1:-}"
SHA="${2:-}"
BUILD_LOG="${3:-}"
TEST_LOG="${4:-}"
PUSH_LOG="${5:-}"

BASE=$(echo "${OPENCODE_BASE_URL}" | tr -d ' \t\n\r')
AUTH="${OPENCODE_USER}:${OPENCODE_SERVER_PASSWORD}"
TARGET_TITLE="Forgejo Pipeline: $REPO_NAME"
JOB_URL="$GITHUB_SERVER_URL/$GITHUB_REPOSITORY/actions/runs/$GITHUB_RUN_ID"

# Find session with retry
SESSION_ID=""
for i in 1 2 3 4 5; do
    SESSIONS=$(curl -s --connect-timeout 10 -u "$AUTH" "$BASE/session")
    SESSION_ID=$(echo "$SESSIONS" | TARGET_TITLE="$TARGET_TITLE" python3 -c "
import sys, json, os
title = os.environ.get('TARGET_TITLE', '')
for s in json.load(sys.stdin):
    if title in (s.get('title','') or ''):
        print(s['id'])
        break
" 2>/dev/null || echo "")
    if [ -n "$SESSION_ID" ]; then
        break
    fi
    sleep 2
done

if [ -z "$SESSION_ID" ]; then
    exit 0
fi

# Build message to temp file
if [[ "$REASON" == *"_SUCCESS"* ]]; then
    echo "CI Success | Reason: $REASON | Commit: $SHA | Branch: ${GITHUB_REF:-} | Job: $JOB_URL | CI completed successfully" > /tmp/msg_text.txt
else
    echo "CI Failure | Reason: $REASON | Commit: $SHA | Branch: ${GITHUB_REF:-} | Job: $JOB_URL" > /tmp/msg_text.txt
fi

# Create JSON payload using Python
python3 <<PYEOF
import json
with open('/tmp/msg_text.txt') as f:
    text = f.read().strip()
payload = {"parts": [{"type": "text", "text": text}]}
with open('/tmp/opencode_payload.json', 'w') as f:
    json.dump(payload, f)
PYEOF

# Send message
curl -s --connect-timeout 15 -u "$AUTH" -X POST \
    "$BASE/session/$SESSION_ID/message" \
    -H 'Content-Type: application/json' \
    --data-binary @/tmp/opencode_payload.json

exit 0
```

---

## Critical Lessons Learned

### always() Causes Duplicate Reports

**Problem**: Using `if: always()` as a "fallback" alongside `if: success()` and `if: failure()` causes duplicate reports because all conditions fire when the job succeeds.

**Wrong pattern**:
```yaml
- name: Report success
  if: success()
  run: report.sh "SUCCESS"

- name: Always report  # DANGER: fires even when success() is true
  if: always()
  run: report.sh "COMPLETE"
```

**Correct pattern** - use only one:
```yaml
- name: Report success
  if: success()
  run: report.sh "SUCCESS"

- name: Report failure
  if: failure()
  run: report.sh "FAILURE"
```

### Curl Exit Code 3 with Temp Files

**Problem**: `curl` can fail with exit code 3 (malformed URL) when using complex shell variable expansion in the URL, especially with `--data-binary @file` patterns.

**Solution**: Write JSON payload to a temp file using Python, then use `--data-binary @/tmp/payload.json`:

```bash
python3 <<PYEOF
import json
with open('/tmp/msg_text.txt') as f:
    text = f.read().strip()
payload = {"parts": [{"type": "text", "text": text}]}
with open('/tmp/opencode_payload.json', 'w') as f:
    json.dump(payload, f)
PYEOF

curl -s --connect-timeout 15 -u "$AUTH" -X POST \
    "$BASE/session/$SESSION_ID/message" \
    -H 'Content-Type: application/json' \
    --data-binary @/tmp/opencode_payload.json
```

### URL Trimming

**Problem**: Trailing whitespace in BASE URL causes curl to fail with exit code 3.

**Solution**: Always trim whitespace:
```bash
BASE=$(echo "${OPENCODE_BASE_URL:-http://10.200.200.3:4000}" | tr -d ' \t\n\r')
```

### Session Lookup Retry Pattern

The session may not be immediately available after CI starts. Use a retry loop:
```bash
for i in 1 2 3 4 5; do
    SESSIONS=$(curl -s --connect-timeout 10 -u "$AUTH" "$BASE/session")
    SESSION_ID=$(echo "$SESSIONS" | python3 -c "...")
    if [ -n "$SESSION_ID" ]; then
        break
    fi
    sleep 2
done
```

### Homebrew Bottle Building - Critical Lessons

**Problem 1**: Bottle filename missing `_linux` suffix
- Wrong: `akclip-0.1.32.x86_64.bottle.tar.gz`
- Correct: `akclip-0.1.32.x86_64_linux.bottle.tar.gz`
- Homebrew uses the filename suffix to determine which bottle to download

**Problem 2**: Bottle tarball missing formula name prefix
- Wrong structure: `0.1.32/bin/akclip`
- Correct structure: `akclip/0.1.32/bin/akclip`
- Homebrew expects the formula name as the top-level directory

**Problem 3**: Binary missing executable permission
- Must run `chmod +x` on the binary before tarring
- Without this, users get "permission denied" errors

**Correct bottle build workflow**:
```bash
mkdir -p /tmp/bottles/akclip/$VERSION/bin
cp target/release/akclip /tmp/bottles/akclip/$VERSION/bin/
chmod +x /tmp/bottles/akclip/$VERSION/bin/akclip
cd /tmp/bottles
tar czf /tmp/akclip-$VERSION.x86_64_linux.bottle.tar.gz akclip
```

**Forgejo release assets**: When uploading bottles to Forgejo releases, delete the old asset first before uploading a new one with the same name, otherwise Forgejo may serve the old file.

### Verify Sync Before Merging

When merging fix commits from main to devops, first fetch and verify:
```bash
git fetch origin
git merge origin/main --no-edit
git push origin devops
```

Then separately merge to main:
```bash
git checkout main
git pull --ff-only
git merge origin/devops --no-edit
git push origin main
```

---

## CI Troubleshooting

### When CI Reports Are Missing

If a CI run completes but you never received the report, **make a single
status check**, not a polling loop:

```bash
curl -s -H "Authorization: token $GITHUB_TOKEN" \
  "$GITHUB_SERVER_URL/api/v1/repos/$GITHUB_REPOSITORY/actions/runs/<id>"
```

A workflow run may show `running`, `success`, `failure`, or `cancelled`.
**Do not loop on this.** If the run is `success` and no report arrived,
investigate why the report step was skipped (check `continue-on-error`
settings or step ordering). The session-title retry pattern in the report
script handles the common "session not yet visible" race.

### Debug Output Strategy

When CI reports are insufficient:
1. Add `echo` statements at each step boundary to trace execution
2. Use `tee /tmp/step.log` to capture command output to a file
3. In failure reporter, cat the log files before calling the report script
4. Use `$GITHUB_OUTPUT` to set step-level outputs for later steps to consume

Example pattern:
```bash
- name: Step Name
  run: |
    echo "Step starting" > /tmp/step.log
    command >> /tmp/step.log 2>&1
    echo "Step done" >> /tmp/step.log
```

### If Reports Are Not Reaching opencode

1. Check workflow run status via API to confirm it succeeded
2. Verify session exists with correct title ("Forgejo Pipeline: {repo}")
3. Check curl exit codes - exit code 3 = URL malformed
4. Check BASE URL has no trailing whitespace
5. Use `tee /tmp/send.log` to capture curl output for debugging

### Report Reasons Reference

| Reason | When | From Job |
|--------|------|----------|
| `VERIFY_SUCCESS` | Build/test pass | verify |
| `VERIFY_FAILURE` | Build/test fail | verify |
| `RELEASE_SUCCESS` | Build/test/release pass | orchestrate |
| `ORCH_FAILURE` | Build/test/release fail | orchestrate |

### Version Bumping Strategy

When incrementing versions:
1. **Fetch tags from remote first**: `git fetch origin main --tags`
2. **Use `ls-remote` to check remote tags**: `git ls-remote --tags origin "v$VERSION"` - this queries the remote directly, avoiding issues with shallow clones where local tag objects exist but aren't actually reachable
3. **Loop until finding a non-existent tag**:
```bash
while git ls-remote --tags origin "v$NEW_VERSION" 2>/dev/null | grep -q "v$NEW_VERSION"; do
  PATCH=$((PATCH + 1))
  NEW_VERSION="${MAJOR}.${MINOR}.$PATCH"
done
```

### Release API Creates Tags

The Forgejo Release API (`POST /releases`) automatically creates the tag on the remote. **Do NOT** push tags separately after creating a release - this will cause `! [rejected] tag -> tag (already exists)` errors.

Correct sequence:
1. Create release via API (creates tag remotely)
2. Push only the branch: `git push origin HEAD:main`

### Push Failures in Detached HEAD

When checking out `$GITHUB_SHA` directly, you're in detached HEAD state. Use `HEAD:main` when pushing:
```bash
git push origin HEAD:main  # Correct
git push origin main      # Wrong - refspec 'main' doesn't exist in detached HEAD
```
=======
- **@forgejo-actions** mention in issue/PR comments
>>>>>>> origin/devops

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

## Stay within the detected language

Once LANG is detected in Step 2, do not attempt build commands for other
languages as a fallback (e.g. do not try `go build` on a Rust project).
If a build step fails for the detected language, troubleshoot within that
language's toolchain — don't guess across languages.

## Step 3: Build + Test

Run the appropriate command:
- Rust: `cargo build --release && cargo test --release`
- Go: `go build ./... && go test ./...`
- Node: `npm ci && npm test`
- Python: `pip install -e . -q && python -m pytest`
- Other: `echo "No build configured"`

**If build fails:** Run opencode to fix (up to 3 times):
opencode run "Fix the build error in /tmp/build.log. Read the source code, make the minimal fix, run the build again."
After each fix, commit: `git add -A && git commit -m "fix(ci): iteration N"`

Never write a plausible-looking placeholder value (an ID, a UUID, a made-up
hash) into any file when the real value isn't available yet. If a required
value can't be computed, stop and report the error rather than substituting
something that merely looks correct.

---

## Step 4: Branch-Specific Action

### Issue with bug/enhancement label
**IMPORTANT: When responding to issues, POST COMMENTS DIRECTLY TO THE ISSUE rather than relying on chat. Use the Forgejo API to comment on issues for two-way communication.**
1. Receive issue report from CI
2. `git checkout devops`
3. Implement the fix
4. `git push origin devops`
5. Verify job runs on devops → if fail, fix until pass
6. When verify passes, `git push origin main`
7. Orchestrate job runs on main → if fail, go back to devops and fix
8. Exit 0

### Push to main (after verify passes)
1. `git push origin main`
2. Orchestrate job runs (build + test + release + report)
3. If ORCH_FAILURE: go back to devops, fix, re-verify, push again
4. Exit 0

**Note**: The current implementation uses a Forgejo Actions workflow (`.forgejo/workflows/pipeline.yml`) that handles the entire release process. The workflow:
- Fetches tags from remote using `git fetch origin main --tags`
- Uses `git ls-remote --tags origin` to find the highest existing version
- Increments version until finding one that doesn't exist remotely
- Creates the release via Forgejo API (which auto-creates the tag)
- Pushes only the branch (NOT the tag - the release API creates it)
- Reports success/failure to opencode session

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
**IMPORTANT: When responding to comments, POST REPLY COMMENTS directly to the issue rather than relying on chat. Use the Forgejo API to comment on issues for two-way communication.**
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

**Note:** The bot's Forgejo token is available as `$FORGEJOBOT_TOKEN` in the environment. Use this for API operations like posting comments.

---

## API Reference

Base: `$GITHUB_SERVER_URL/api/v1/repos/$GITHUB_REPOSITORY`
Auth: `-H "Authorization: token $FORGEJOBOT_TOKEN"`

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
2. Create dir: `mkdir -p /tmp/bottles/$VERSION/bin`
3. Copy binary: `cp target/release/$NAME /tmp/bottles/$VERSION/bin/`
4. Pack from `/tmp/bottles`:
   `tar czf /tmp/$NAME-$VERSION.x86_64.bottle.tar.gz -C /tmp/bottles .`
   (This creates tarball with structure `0.1.1/bin/akclip` at root - version dir, not package dir)
5. **Compute real shasums and capture them:**
```bash
   X86_64_SHA=$(shasum -a 256 /tmp/$NAME-$VERSION.x86_64.bottle.tar.gz | cut -d' ' -f1)
   ARM64_SHA=$(shasum -a 256 /tmp/$NAME-$VERSION.arm64.bottle.tar.gz | cut -d' ' -f1)
```
   Each must be exactly 64 lowercase hex characters. If either fails, stop.
6. Upload to release assets

---

## Homebrew Formula (when BREW_TAP_ENABLED=true)

1. Clone tap repo: `git clone https://$TAP_TOKEN@$GITHUB_SERVER_URL/$BREW_TAP_REPO.git /tmp/tap`
2. Update the formula file (`Formula/*.rb`) with the new version and the
   **real** bottle shasums computed in the Bottle Building step. The sha256
   fields in the `bottle do` block must be actual output of `shasum -a 256`
   — 64 lowercase hex characters, no dashes, no release/asset IDs, no
   placeholders of any kind. A field in this format is WRONG and must never
   be written:
sha256 cellar: :any_skip_relocation, x86_64_linux: "db677f38-84d8-4ecb-9113-bddf52ed83b8"
   That's a UUID, not a hash — Homebrew will reject it with "Invalid sha256
   hash" (with nothing shown after the colon, since it isn't parseable as a
   digest at all). Use exact, targeted substitution against the known
   formula structure:
```bash
   FORMULA_PATH=$(ls Formula/*.rb | head -1)

   sed -i "s/^  version \".*\"/  version \"$VERSION\"/" "$FORMULA_PATH"
   sed -i "s|^  url \".*\"|  url \"$GITHUB_SERVER_URL/$GITHUB_REPOSITORY/releases/download/v$VERSION/$BIN-v$VERSION\"|" "$FORMULA_PATH"

   SOURCE_SHA=$(curl -sL "$GITHUB_SERVER_URL/$GITHUB_REPOSITORY/releases/download/v$VERSION/$BIN-v$VERSION" | shasum -a 256 | cut -d' ' -f1)
   sed -i "s/^  sha256 \"[^\"]*\"/  sha256 \"$SOURCE_SHA\"/" "$FORMULA_PATH"

   sed -i "s/x86_64_linux: \"[^\"]*\"/x86_64_linux: \"$X86_64_SHA\"/" "$FORMULA_PATH"
   sed -i "s/arm64_linux:  \"[^\"]*\"/arm64_linux:  \"$ARM64_SHA\"/" "$FORMULA_PATH"
```
   Note the formula's actual whitespace matters for the sed pattern to
   match (e.g. two spaces after `arm64_linux:` in some formulas, one
   elsewhere) — check the target file's real formatting before assuming
   the pattern above matches verbatim.
3. Commit and push: `git push https://$TAP_TOKEN@$GITHUB_SERVER_URL/$BREW_TAP_REPO.git main`

### Homebrew Formula Example (with bottle block):
```ruby
class Akclip < Formula
  desc "Command-line utility"
  homepage "$GITHUB_SERVER_URL/$GITHUB_REPOSITORY"
  url "$GITHUB_SERVER_URL/$GITHUB_REPOSITORY/releases/download/v0.0.95/akclip-v0.0.95"
  version "0.0.95"
  sha256 "b03cd898c521b5218a993de3f7b9199682c941ab41683ed20dfa87113e1075bc"
  license "MIT"
  bottle do
    root_url "$GITHUB_SERVER_URL/$GITHUB_REPOSITORY/releases/download/v0.0.95"
    sha256 cellar: :any_skip_relocation, x86_64_linux: "<64-char hex sha256 of the x86_64 bottle tarball>"
    sha256 cellar: :any_skip_relocation, arm64_linux:  "<64-char hex sha256 of the arm64 bottle tarball>"
  end
  def install
    bin.install "akclip"
  end
  test do
    assert_match version.to_s, shell_output("#{bin}/akclip --version")
  end
end
```

---

## Before moving to the tidy step, run through this checklist:
1. Language detected and maintained throughout the build
2. Code compiled correctly
3. All unit tests passed
4. Scanned highest tag or found highest version existing release, and bumped that version number by 1 to use for this build's version number
5. Bottles built correctly (if applicable)
6. SHA's for brew formula download targets are correctly calculated and used for the homebrew formula (if applicable)
7. Homebrew formula in the BREW_TAP_REPO has been updated and is formatted correctly (if applicable)
8. Versioning file (ie: rust versioning file = Cargo.toml) has been updated to the new version.
9. All changes are committed and pushed to the originating branch.
10. PRs are created (if applicable)

## Tidy

- Delete orphaned issue branches whose issues are closed
- Mark stale bug/enhancement issues (no activity in 30 days)
- If program is a rust program, ensure that the version in Cargo.toml was incremented by +1 from when the run started. This is important to prevent new releases from being stifled because one with the same version number already exists.

---

## Exit Codes

- `0` = success
- `1` = unrecoverable / AI-fix exhausted

---

## Quick Reference

### Posting Comments to Issues
```bash
curl -s -X POST "$GITHUB_SERVER_URL/api/v1/repos/$GITHUB_REPOSITORY/issues/$ISSUE_NUM/comments" \
  -H "Authorization: token $FORGEJOBOT_TOKEN" \
  -H "Content-Type: application/json" \
  -d '{"body": "Your comment here"}'
```

**IMPORTANT: Always post comments to issues directly rather than relying on chat. Use the Forgejo API for two-way communication.**

### Posting Comments as Bot
The bot user that posts comments is configured via `BOT_NAME` and `BOT_EMAIL` variables. Make sure the bot account has permission to comment on issues.

### Homebrew Bottle Checklist
- [ ] Filename ends with `.x86_64_linux.bottle.tar.gz`
- [ ] Tarball structure: `{formula}/{version}/bin/{binary}`
- [ ] Binary has executable permissions (`chmod +x`)
- [ ] SHA256 matches between formula and actual bottle

### Version Bumping
The workflow auto-increments version by:
1. Fetching tags from remote
2. Finding highest existing version
3. Incrementing patch number
4. Checking remote doesn't already have that tag
5. Creating release with that version