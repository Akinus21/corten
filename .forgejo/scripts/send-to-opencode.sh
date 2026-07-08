#!/usr/bin/env bash
# =============================================================================
# send-to-opencode.sh — Sends a message file to the opencode agent
# =============================================================================
set -euo pipefail

FILE_PATH="$1"

BASE=$(echo "${OPENCODE_BASE_URL}" | tr -d ' \t\n\r')
AUTH="${OPENCODE_USER}:${OPENCODE_SERVER_PASSWORD}"
REPO_NAME=$(basename "$GITHUB_REPOSITORY")
TARGET_TITLE="Forgejo Pipeline: $REPO_NAME"

echo "Sending message to opencode session: $TARGET_TITLE"

# Find or create the session
SESSION_JSON=$(curl -s -u "$AUTH" "$BASE/session")
printf '%s\n' 'import sys, json, os' 'sessions = json.load(sys.stdin)' 'title = os.environ.get("TARGET_TITLE", "")' 'for s in sessions:' '    if s.get("title") == title or s.get("slug") == title:' '        print(s["id"])' '        break' > /tmp/find_session.py

SESSION_ID=$(echo "$SESSION_JSON" | TARGET_TITLE="$TARGET_TITLE" python3 /tmp/find_session.py 2>/dev/null || echo "")

if [ -z "$SESSION_ID" ]; then
    echo "No session found, creating new one..."
    SESSION_JSON=$(curl -s -u "$AUTH" -X POST "$BASE/session" \
        -H 'Content-Type: application/json' \
        -d "{\"title\":\"$TARGET_TITLE\"}")
    SESSION_ID=$(echo "$SESSION_JSON" | python3 -c "import sys,json; print(json.load(sys.stdin)['id'])" 2>/dev/null || echo "")
fi

if [ -z "$SESSION_ID" ]; then
    echo "ERROR: Could not find or create opencode session"
    exit 1
fi

# Build payload
printf '%s\n' 'import json' "with open(\"$FILE_PATH\", \"r\") as f:" '    prompt = f.read()' 'with open("/tmp/message_payload.json", "w") as f:' '    json.dump({"parts": [{"type": "text", "text": prompt}]}, f)' > /tmp/build_payload.py
python3 /tmp/build_payload.py

# Send to opencode
RESPONSE=$(curl -s -u "$AUTH" -X POST \
    "$BASE/session/$SESSION_ID/message" \
    -H 'Content-Type: application/json' \
    -d @/tmp/message_payload.json)

echo "Message sent to opencode session $SESSION_ID"
echo "Response: $RESPONSE"
