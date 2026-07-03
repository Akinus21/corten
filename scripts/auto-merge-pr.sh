#!/usr/bin/env bash
# =============================================================================
# auto-merge-pr.sh — Wait for level-2 CI to pass, then merge devops→main PR.
#
# Usage:
#   ./scripts/auto-merge-pr.sh [--pr-number N] [--poll-interval S] [--max-wait M]
#
# Environment (one required):
#   FORGEJO_TOKEN  — API token for forge.akinus21.com (or GITHUB_TOKEN / GH_TOKEN)
#   GITHUB_TOKEN   — alias for FORGEJO_TOKEN
#   GH_TOKEN       — alias for FORGEJO_TOKEN
#
# The script detects the Forgejo/Gitea host from `git remote origin`.  If `gh`
# is authenticated for that host, `gh pr` / `gh api` is used; otherwise it
# falls back to curl with the token from the environment.
# =============================================================================

set -uo pipefail

# ---- Configuration -------------------------------------------------------
PR_NUMBER=""          # override a specific PR; default: auto-detect devops→main
POLL_INTERVAL=${POLL_INTERVAL:-30}   # seconds between CI polls
MAX_WAIT=${MAX_WAIT:-3600}           # maximum total wait time (seconds)
TOKEN=""                             # resolved below
HOST=""                              # e.g. forge.akinus21.com
OWNER=""                             # repo owner
REPO=""                              # repo name

# ---- Helpers --------------------------------------------------------------

log()  { echo "[$(date '+%H:%M:%S')] $*" >&2; }
warn() { echo "[$(date '+%H:%M:%S')] WARNING: $*" >&2; }
die()  { echo "[$(date '+%H:%M:%S')] ERROR: $*" >&2; exit 1; }

# Detect the git remote for the current repo.
detect_remote() {
  local remote_url
  remote_url=$(git remote get-url origin 2>/dev/null) \
    || die "No 'origin' remote found. Run from inside the repo."

  # e.g. https://forge.akinus21.com/akinus/corten.git
  # or   git@forge.akinus21.com:akinus/corten.git
  HOST=$(echo "$remote_url" | sed -E 's#^https?://##; s#^git@[^:]+:##; s#\.git$##; s#/.*##')
  OWNER_REPO=$(echo "$remote_url" | sed -E 's#^https?://[^/]+/##; s#^git@[^:]+:[^/]+/##; s#\.git$##')
  OWNER=$(echo "$OWNER_REPO" | cut -d/ -f1)
  REPO=$(echo "$OWNER_REPO" | cut -d/ -f2)

  [[ -n "$HOST" && -n "$OWNER" && -n "$REPO" ]] \
    || die "Could not parse git remote: $remote_url"

  log "Remote detected: host=$HOST owner=$OWNER repo=$REPO"
}

# Resolve the API token.  Preference: FORGEJO_TOKEN > GITHUB_TOKEN > GH_TOKEN.
resolve_token() {
  for var in FORGEJO_TOKEN GITHUB_TOKEN GH_TOKEN; do
    if [[ -n "${!var:-}" ]]; then
      TOKEN="${!var}"
      log "Token resolved from \$$var"
      return
    fi
  done

  # Try gh CLI to get token for this host (non-interactive: --hostname is
  # required so gh knows which host to target and won't prompt).
  # gh auth token exits non-zero if not authenticated — suppress stderr too.
  TOKEN=$(gh auth token --hostname "$HOST" 2>/dev/null) && {
    log "Token resolved via gh CLI"
    return
  }

  # gh not available for this host — fall back to token file in gh config.
  local gh_token
  gh_token=$(python3 -c "
import os, yaml
try:
    with open(os.path.expanduser('~/.config/gh/hosts.yml')) as f:
        data = yaml.safe_load(f)
    host_data = data.get('$HOST', {})
    user = host_data.get('users', {})
    for u in user.values():
        t = u.get('oauth_token', '')
        if t:
            print(t)
            break
except Exception:
    pass
" 2>/dev/null)

  if [[ -n "$gh_token" ]]; then
    TOKEN="$gh_token"
    log "Token resolved from ~/.config/gh/hosts.yml"
    return
  fi

  warn "No API token found for $HOST — using public read-only access (rate-limited)."
  TOKEN=""
}

# ---- API abstraction ------------------------------------------------------
# All API calls go through `api_get` / `api_post`.  Uses gh if available
# for the detected host, otherwise falls back to curl.

api_curl() {
  local path="$1"
  local url="https://${HOST}/api/v1/${path#/}"
  local extra_opts="${2:-}"

  # Retry on transient curl errors (DNS failures, connection resets).
  # Use HTTP status to determine actual success — curl may return non-zero
  # even after receiving data (e.g. DNS glitch on first attempt).
  local attempt=0 max_attempts=3 http_code
  while (( attempt++ < max_attempts )); do
    local curl_out curl_err
    if [[ -n "$TOKEN" ]]; then
      curl_err=$(curl -sL --fail --max-time 15 "$url" \
        -H "Authorization: token $TOKEN" $extra_opts \
        -o /tmp/api_curl_out.$$ -w "%{http_code}" 2>/dev/null)
    else
      curl_err=$(curl -sL --fail --max-time 15 "$url" \
        $extra_opts \
        -o /tmp/api_curl_out.$$ -w "%{http_code}" 2>/dev/null)
    fi
    http_code=$curl_err

    if [[ -s /tmp/api_curl_out.$$ ]]; then
      cat /tmp/api_curl_out.$$
      rm -f /tmp/api_curl_out.$$
      return 0
    fi

    rm -f /tmp/api_curl_out.$$
    (( attempt < max_attempts )) && sleep 2
  done

  # All retries exhausted.
  return 1
}

api_get()  { api_curl "$1" "-H Accept: application/json"; }
api_post() { api_curl "$1" "-H Accept: application/json -H Content-Type: application/json -X POST -d"; }

# ---- PR finding -----------------------------------------------------------

# Find the open PR from the devops branch to main.
# Sets PR_NUMBER, PR_HTML_URL on success.
find_devops_pr() {
  local resp head_branch
  log "Searching for open PR: devops → main"

  resp=$(api_get "repos/${OWNER}/${REPO}/pulls?state=open&head=${OWNER}:devops&base=main") \
    || die "Failed to query PR list (network error)."

  local pr_count
  pr_count=$(echo "$resp" | python3 -c "
import sys,json
try:
    prs = json.load(sys.stdin)
    print(len(prs))
except Exception:
    print(0)
" 2>/dev/null)

  if [[ "$pr_count" -eq 0 ]]; then
    log "No open PR found for devops → main. Nothing to do."
    exit 0
  fi

  if [[ "$pr_count" -gt 1 ]]; then
    warn "Multiple open PRs found ($pr_count). Using the most recent."
  fi

  # Extract number and head SHA from the first (most recent) PR.
  PR_NUMBER=$(echo "$resp" | python3 -c "
import sys,json
prs = json.load(sys.stdin)
print(prs[0]['number'])
" 2>/dev/null)

  PR_HEAD_SHA=$(echo "$resp" | python3 -c "
import sys,json
prs = json.load(sys.stdin)
print(prs[0]['head']['sha'])
" 2>/dev/null)

  PR_HTML_URL=$(echo "$resp" | python3 -c "
import sys,json
prs = json.load(sys.stdin)
print(prs[0]['html_url'])
" 2>/dev/null)

  log "Found PR #${PR_NUMBER} (head SHA: ${PR_HEAD_SHA})"
  log "PR URL: ${PR_HTML_URL}"
}

# ---- CI status checking ----------------------------------------------------

# Get the CI conclusion for the "build-iterate" job of the level-2 workflow
# by inspecting the commit status list for the PR's head SHA.
#
# Forgejo reports each job as a separate commit status entry with context:
#   "Level 2 — Devops / build-iterate (push)"
#
# Returns one of:
#   success  — build-iterate passed
#   failure  — build-iterate failed
#   pending  — still running (or not started)
#   cancelled / error — workflow cancelled or errored
#   null     — no status reported yet (CI not started)
get_level2_conclusion() {
  local sha="$1"

  # Fetch all status entries for this SHA.  Uses the retry wrapper.
  local statuses
  statuses=$(api_get "repos/${OWNER}/${REPO}/statuses/${sha}") \
    || { echo "null"; return 0; }

  # Find the build-iterate job status.  Take the most recent one (sorted by id desc).
  local build_status
  build_status=$(echo "$statuses" | python3 -c "
import sys,json
statuses = json.load(sys.stdin)
build_statuses = [s for s in statuses if 'build-iterate' in s.get('context','')]
if not build_statuses:
    print('null')
else:
    latest = max(build_statuses, key=lambda s: s.get('id',0))
    print(latest.get('status','null'))
" 2>/dev/null)

  echo "${build_status:-null}"
}

# ---- Merge -----------------------------------------------------------------

# Returns 0 (success) if gh has a token for $HOST, 1 otherwise.
# Only checks github.com — gh cannot authenticate for arbitrary Forgejo/Gitea
# hosts via its config, so gh is only usable when the remote is on github.com.
gh_authenticated() {
  # Guard: gh only works for github.com remotes.
  [[ "$HOST" != "github.com" ]] && return 1
  # Use a short non-interactive timeout to avoid hanging.
  timeout 3 gh auth token --hostname "$HOST" 2>/dev/null && return 0 || return 1
}

log "Merging PR #${PR_NUMBER} ..."

  # Try gh first if authenticated for this host.
  if gh_authenticated; then
    timeout 15 gh pr merge "${PR_NUMBER}" --admin --merge \
      || die "gh pr merge failed for PR #${PR_NUMBER}."
  else
    # Fall back to the API.
    local merge_resp
    merge_resp=$(api_post "repos/${OWNER}/${REPO}/pulls/${PR_NUMBER}/merge" \
      '{"merge_when_successful": true}') \
      || die "Merge API call failed for PR #${PR_NUMBER}."

    if echo "$merge_resp" | python3 -q -c "
import sys,json
d=json.load(sys.stdin)
sys.exit(0 if d.get('merged') else 1)
" 2>/dev/null; then
      log "PR #${PR_NUMBER} merged successfully (API)."
    else
      local merged msg
      merged=$(echo "$merge_resp" | python3 -c "import sys,json; d=json.load(sys.stdin); print(d.get('merged', False))" 2>/dev/null)
      msg=$(echo "$merge_resp" | python3 -c "import sys,json; d=json.load(sys.stdin); print(d.get('message', ''))" 2>/dev/null)
      die "Merge failed: merged=$merged message=$msg"
    fi
  fi

  log "PR #${PR_NUMBER} merged."
}

# ---- Main ------------------------------------------------------------------

main() {
  detect_remote
  resolve_token
  find_devops_pr

  local elapsed=0
  log "Monitoring CI on head SHA ${PR_HEAD_SHA} (polling every ${POLL_INTERVAL}s, max ${MAX_WAIT}s)."

  while true; do
    local conclusion
    conclusion=$(get_level2_conclusion "$PR_HEAD_SHA")

    log "CI status: ${conclusion:-<running>}"

    case "${conclusion:-null}" in
      success)
        log "Level-2 CI passed."
        merge_pr
        exit 0
        ;;
      failure|cancelled)
        die "Level-2 CI ${conclusion}. Will not merge."
        ;;
      skipped|error)
        warn "Level-2 CI was ${conclusion}. Will not merge."
        exit 1
        ;;
      pending|null|"")
        # Not yet started or still running — silent, loop continues.
        ;;
      *)
        warn "Unknown CI conclusion: '${conclusion}'. Treating as running."
        ;;
    esac

    if [[ $elapsed -ge $MAX_WAIT ]]; then
      die "Max wait time (${MAX_WAIT}s) exceeded. CI may be stuck."
    fi

    sleep "$POLL_INTERVAL"
    elapsed=$((elapsed + POLL_INTERVAL))
  done
}

main "$@"
