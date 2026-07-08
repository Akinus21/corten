#!/usr/bin/env bash
# =============================================================================
# post-comment.sh — Posts a comment on a GitHub/Gitea issue
# =============================================================================

ISSUE_NUM="${1:-}"
COMMENT_BODY="${2:-}"

if [ -z "$ISSUE_NUM" ] || [ -z "$COMMENT_BODY" ]; then
    echo "Usage: post-comment.sh <issue_number> <comment_body>"
    exit 1
fi

GITHUB_SERVER_URL="${GITHUB_SERVER_URL:-}"
GITHUB_REPOSITORY="${GITHUB_REPOSITORY:-}"
GITHUB_TOKEN="${GITHUB_TOKEN:-}"

if [ -z "$GITHUB_TOKEN" ]; then
    echo "ERROR: GITHUB_TOKEN not set"
    exit 1
fi

curl -s -X POST "$GITHUB_SERVER_URL/api/v1/repos/$GITHUB_REPOSITORY/issues/$ISSUE_NUM/comments" \
    -H "Authorization: token $GITHUB_TOKEN" \
    -H "Content-Type: application/json" \
    -d "{\"body\": \"$COMMENT_BODY\"}"

echo "Comment posted on issue #$ISSUE_NUM"
