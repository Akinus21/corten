#!/usr/bin/env bash
# Generates /tmp/pipeline_prompt.md from event context
set -euo pipefail

is_issue() { [[ "${ISSUE_NUMBER:-}" != "" ]]; }

if is_issue; then
    comments_md=$(python3 -c "
import json, os
try:
    comments = json.load(open('/tmp/comments.json'))
    lines = ['--- comment by ' + c.get('user',{}).get('login','unknown') + ' ---\n' + c.get('body','') for c in comments if c.get('body')]
    print('\\n'.join(lines) or '(no comments)')
except Exception:
    print('(no comments)')
"  2>/dev/null || echo '(no comments)')

    context=$(python3 -c "
import os, json
title   = os.environ.get('ISSUE_TITLE', '')
body    = os.environ.get('ISSUE_BODY', '')
number  = os.environ.get('ISSUE_NUMBER', '0')
labels  = os.environ.get('ISSUE_LABELS', '')
print('# Issue Context\n')
print(f'**Issue #{number}**  |  **Labels:** {labels}\n')
print(f'**Title:** {title}\n')
print(f'**Body:**\n{body or \"(empty)\"}\n')
print(f'**Comments:**\n{os.environ.get('COMMENTS_MD', '')}\n')
" 2>/dev/null)
else
    context=$(python3 -c "
import os
ref = os.environ.get('GITHUB_REF', '')
sha = os.environ.get('GITHUB_SHA', '')[:8]
msg = os.environ.get('COMMIT_MESSAGE', '')
print('# Push Context\n')
print(f'**Ref:** {ref}\n')
print(f'**Commit:** {sha}\n')
print(f'**Message:** {msg}\n')
" 2>/dev/null)
fi

cat > /tmp/pipeline_prompt.md <<"PROMPT_END"
# Pipeline Orchestration

You are the CI/CD orchestrator. opencode does everything — detect language, build, test, AI-fix failures, release, bottles, formula-update, PRs, tidy. The workflow YAML is just a bootstrap.

## Environment

```
GITHUB_SERVER_URL=__GITHUB_SERVER_URL__
GITHUB_REPOSITORY=__GITHUB_REPOSITORY__
BOT_NAME=__BOT_NAME__
BOT_EMAIL=__BOT_EMAIL__
MAIN_BRANCH=__MAIN_BRANCH__
DEVOPS_BRANCH=__DEVOPS_BRANCH__
ISSUE_BRANCH_PREFIX=__ISSUE_BRANCH_PREFIX__
BREW_TAP_ENABLED=__BREW_TAP_ENABLED__
BREW_TAP_REPO=__BREW_TAP_REPO__
BREW_TAP_BRANCH=__BREW_TAP_BRANCH__
SOURCE_BIN_NAME=__SOURCE_BIN_NAME__
OPENCODE_MODEL=__OPENCODE_MODEL__
PLATFORM=__PLATFORM__
```

__CONTEXT__

## Execute

### 1. Detect Language

Check for `Cargo.toml` (rust), `go.mod` (go), `package.json` (node), `pyproject.toml`/`setup.py` (python). Set `LANG`, `BIN`, `VERSION`, `VF` as shell variables.

### 2. Build + Test (with AI-fix on failure)

Run build and save output to /tmp/build.log:
- rust: `cargo build --release && cargo test --release`
- go: `go build ./... && go test ./...`
- node: `npm ci && npm test`
- python: `pip install -e . -q && python -m pytest`
- other: echo "No build configured"

If build fails, run opencode to fix (up to 3 iterations):
```
opencode run "Fix the build error in /tmp/build.log. Read the source code, make the minimal fix, run the build again to confirm."
```
After each opencode fix, re-run build. If still failing after 3 attempts, exit 1.

Commit each fix: `git add -A && git commit -m "fix(ci): AI build-fix iteration N"`

### 3. Branch-Specific Action

**If issue with bug/enhancement label:**
1. `git checkout -b issue-N devops`
2. Implement the fix for the issue
3. Verify build+test pass (use AI-fix loop if needed)
4. `git push -u origin issue-N`
5. Create PR to devops via API: `POST .../pulls` with `head=issue-N`, `base=devops`, body="Fixes #N"
6. Exit 0

**If push to main:**
1. If commit message contains `[issue]` tag: skip issue-fix PR creation (this commit came from an issue fix, proceed directly)
2. Bump version: PATCH+1 in version file (VF)
3. `git add -A && git commit -m "chore: bump version to N"`
4. Build release artifact to dist/
5. Generate release notes via opencode: ask opencode to write 3-5 bullet points from `git log --oneline -30` into /tmp/notes.txt
6. Create release via API: `POST .../releases` with tag vN, body from /tmp/notes.txt
7. Upload artifact to release
8. If LANG is rust/go: build x86_64+arm64 bottles, pack as .tar.gz, upload
9. If BREW_TAP_ENABLED=true: render Formula/ file with bottle shas, commit+push, sync to tap repo
10. Run tidy (see step 4)

**If push to devops WITH `[issue]` in commit message:**
1. Build+test (must pass)
2. Create PR to main via API (human review needed)
3. Run tidy
4. Exit 0

**If push to devops WITHOUT `[issue]` (trusted direct push):**
1. Build+test (must pass)
2. Fetch latest main
3. Merge devops into main: `git checkout main && git merge --no-ff origin/devops && git push origin main`
4. The main pipeline will fire automatically and run release/bottles/formula/tidy
5. Run tidy
6. Exit 0

### 4. Tidy

- Delete orphaned issue branches whose issues are closed (API: DELETE .../branches/name)
- Mark bug/enhancement issues stale if no activity in 30 days

## Git

```
GIT_SSH_COMMAND="ssh -i /home/akinus/.ssh/github -o StrictHostKeyChecking=no"
git config user.name "$BOT_NAME"
git config user.email "$BOT_EMAIL"
```

## API

Base: `$GITHUB_SERVER_URL/api/v1/repos/$GITHUB_REPOSITORY`
Use `github.token` for in-repo ops. For homebrew tap: `TAP_TOKEN` env var.

## Artifact Paths

- rust: `target/release/$BIN`
- go: `dist/$BIN`
- node: `dist/index.js`
- python: find `dist/*.whl` or `dist/*.tar.gz`

## Bottle Layout

```
$BOTTLE_NAME/$VERSION/bin/$BIN
```
Tar: `tar czf /tmp/$NAME-$VERSION.$ARCH.bottle.tar.gz $BOTTLE_NAME`

## Exit

- Success: exit 0
- Unrecoverable / AI-fix exhausted: exit 1
PROMPT_END

# Replace __VAR__ placeholders with actual env values
python3 - <<'PYEOF'
import os
with open('/tmp/pipeline_prompt.md') as f:
    content = f.read()

replacements = {
    '__GITHUB_SERVER_URL__': os.environ.get('GITHUB_SERVER_URL',''),
    '__GITHUB_REPOSITORY__': os.environ.get('GITHUB_REPOSITORY',''),
    '__BOT_NAME__': os.environ.get('BOT_NAME',''),
    '__BOT_EMAIL__': os.environ.get('BOT_EMAIL',''),
    '__MAIN_BRANCH__': os.environ.get('MAIN_BRANCH',''),
    '__DEVOPS_BRANCH__': os.environ.get('DEVOPS_BRANCH',''),
    '__ISSUE_BRANCH_PREFIX__': os.environ.get('ISSUE_BRANCH_PREFIX',''),
    '__BREW_TAP_ENABLED__': os.environ.get('BREW_TAP_ENABLED',''),
    '__BREW_TAP_REPO__': os.environ.get('BREW_TAP_REPO',''),
    '__BREW_TAP_BRANCH__': os.environ.get('BREW_TAP_BRANCH',''),
    '__SOURCE_BIN_NAME__': os.environ.get('SOURCE_BIN_NAME',''),
    '__OPENCODE_MODEL__': os.environ.get('OPENCODE_MODEL',''),
    '__PLATFORM__': os.environ.get('PLATFORM',''),
    '__CONTEXT__': os.environ.get('CONTEXT',''),
}
for k, v in replacements.items():
    content = content.replace(k, v)

with open('/tmp/pipeline_prompt.md', 'w') as f:
    f.write(content)
PYEOF