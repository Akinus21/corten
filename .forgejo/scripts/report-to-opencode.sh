#!/usr/bin/env bash
# =============================================================================
# report-to-opencode.sh — Reports CI results to the opencode agent
# =============================================================================

REASON="${1:-}"
SHA="${2:-}"

BASE=$(echo "${OPENCODE_BASE_URL}" | tr -d ' \t\n\r')
AUTH="${OPENCODE_USER}:${OPENCODE_SERVER_PASSWORD}"
REPO_NAME=$(basename "$GITHUB_REPOSITORY")
TARGET_TITLE="Forgejo Pipeline: $REPO_NAME"
JOB_URL="${GITHUB_SERVER_URL}/${GITHUB_REPOSITORY}/actions/runs/${GITHUB_RUN_ID}"

echo "=== REPORTING $REASON ==="
echo "BASE: $BASE"

# Find session
SESSION_ID=""
for i in 1 2 3 4 5; do
    echo "Session lookup $i..."
    SESSIONS=$(curl -s --connect-timeout 10 -u "$AUTH" "$BASE/session")
    if [ -n "$SESSIONS" ]; then
        SESSION_ID=$(echo "$SESSIONS" | TARGET_TITLE="$TARGET_TITLE" python3 -c "
import sys, json, os
title = os.environ.get('TARGET_TITLE', '')
for s in json.load(sys.stdin):
    if title in (s.get('title','') or ''):
        print(s['id'])
        break
" 2>/dev/null || echo "")
        if [ -n "$SESSION_ID" ]; then
            echo "Found session: $SESSION_ID"
            break
        fi
    fi
    sleep 2
done

if [ -z "$SESSION_ID" ]; then
    echo "ERROR: No session found"
    exit 0
fi

# Build message with log tails
if [[ "$REASON" == *"_SUCCESS"* ]]; then
    echo "CI Success | Reason: $REASON | Commit: $SHA | Branch: ${GITHUB_REF:-} | Job: $JOB_URL | CI completed successfully" > /tmp/msg_text.txt
else
    echo "CI Failure | Reason: $REASON | Commit: $SHA | Branch: ${GITHUB_REF:-} | Job: $JOB_URL" > /tmp/msg_text.txt
    echo "" >> /tmp/msg_text.txt
    echo "=== BUILD LOG (last 50 lines) ===" >> /tmp/msg_text.txt
    tail -50 /tmp/build.log 2>/dev/null >> /tmp/msg_text.txt || echo "(no build log)" >> /tmp/msg_text.txt
    echo "" >> /tmp/msg_text.txt
    echo "=== TEST LOG (last 30 lines) ===" >> /tmp/msg_text.txt
    tail -30 /tmp/test.log 2>/dev/null >> /tmp/msg_text.txt || echo "(no test log)" >> /tmp/msg_text.txt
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
for i in 1 2 3 4 5; do
    echo "Send attempt $i..."
    if [ -f /tmp/opencode_payload.json ]; then
        RESPONSE=$(curl -s --connect-timeout 15 -u "$AUTH" -X POST \
            "$BASE/session/$SESSION_ID/message" \
            -H 'Content-Type: application/json' \
            --data-binary @/tmp/opencode_payload.json)
        CURL_CODE=$?
        echo "Curl code: $CURL_CODE"
        if [ $CURL_CODE -eq 0 ] && [ -n "$RESPONSE" ]; then
            echo "Success! Response: ${RESPONSE:0:100}"
            exit 0
        fi
    fi
    echo "Retry $i..."
    sleep 2
done

echo "=== REPORT FAILED ==="
exit 0
