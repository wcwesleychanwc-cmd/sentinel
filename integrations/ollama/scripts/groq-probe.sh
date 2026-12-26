#!/usr/bin/env bash
# Test stand-in for P6-D1-03, not a product path. Sends the production prompt to Groq (an external
# cloud service, so the intent text leaves this machine) and checks the reply with parse_proposal.
# Prints only a verdict. The key is read from the macOS keychain and passed to curl on stdin.
#
# Usage: groq-probe.sh [model] [workspace_root] [intent]
set -euo pipefail

MODEL="${1:-openai/gpt-oss-20b}"
ROOT="${2:-/tmp/sentinel-probe-ws}"
INTENT="${3:-Let the agent read and edit files in this project and run git status, but never read .env files}"
URL="https://api.groq.com/openai/v1/chat/completions"

REPO="$(cd "$(dirname "$0")/../../.." && pwd)"
cd "$REPO"

WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

KEY="$(security find-generic-password -s sentinel-cloud-groq -w)" \
  || { echo "no keychain entry sentinel-cloud-groq" >&2; exit 1; }

cargo run -q -p sentinel-ollama --example print_prompt -- "$MODEL" "$ROOT" "$INTENT" > "$WORK/body.json"

# The header is read from stdin (-H @-), so the key is never on the command line.
status="$(printf 'Authorization: Bearer %s\n' "$KEY" | curl -sS --max-time 120 \
  -o "$WORK/resp.json" -w '%{http_code}' \
  -H @- -H 'Content-Type: application/json' \
  --data-binary "@$WORK/body.json" "$URL")"
unset KEY

if [ "$status" != "200" ]; then
  # Print the provider's error code and message only. Never the raw body.
  python3 -I -c '
import json, sys
try:
    err = json.load(open(sys.argv[1])).get("error", {})
    print("groq error:", str(err.get("code", "")), str(err.get("message", ""))[:300])
except Exception:
    print("groq error: unreadable response")
' "$WORK/resp.json" >&2
  echo "http $status" >&2
  exit 1
fi

python3 -I -c '
import json, sys
print(json.load(open(sys.argv[1]))["choices"][0]["message"]["content"] or "")
' "$WORK/resp.json" > "$WORK/content.txt"

echo "model: $MODEL"
cargo run -q -p sentinel-ollama --example check_proposal -- "$ROOT" < "$WORK/content.txt"
