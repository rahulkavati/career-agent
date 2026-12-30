#!/bin/zsh
# Builds Career Agent as a macOS app (quick to compile, libraries optimized), opens it, and mirrors its log here.
cd "$(dirname "$0")"
[ -f "$HOME/.cargo/env" ] && source "$HOME/.cargo/env"
export PATH="/opt/homebrew/bin:/usr/local/bin:$HOME/.cargo/bin:$PATH"
# Career Agent's Google client for Gmail (see docs/google-oauth.md). Not committed.
[ -f google-client.env ] && { set -a; source google-client.env; set +a; }
pkill -f "target/debug/career-agent" 2>/dev/null
pkill -f "Career Agent.app/Contents/MacOS/career-agent" 2>/dev/null
sleep 1
# The local test portal for multi-page Auto-apply (127.0.0.1:47811, this computer only). Its drafts and sign-ins live
# in tools/fixture-portal/state.json, so it keeps them across app restarts like a real employer would.
if ! nc -z 127.0.0.1 47811 2>/dev/null; then
  (cd tools/fixture-portal && nohup node server.mjs > ../../fixture-portal.log 2>&1 &)
fi
echo "Building Career Agent.app… (log: $(pwd)/run-app.log)"
npx tauri build --debug --bundles app > run-app.log 2>&1
echo "build exit: $?" >> run-app.log
APP="src-tauri/target/debug/bundle/macos/Career Agent.app"
LOG="$HOME/Library/Application Support/com.careeragent.desktop/logs/career-agent.log"
open "$APP" && echo "opened app" >> run-app.log
sleep 2
tail -n 200 -F "$LOG" > app-runtime.log 2>&1 &
echo "Mirroring app log to app-runtime.log. Close this window to stop mirroring."
wait
