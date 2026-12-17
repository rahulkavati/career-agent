#!/bin/zsh
# Starts Career Agent in development mode and keeps a log next to this file.
cd "$(dirname "$0")"
[ -f "$HOME/.cargo/env" ] && source "$HOME/.cargo/env"
export PATH="/opt/homebrew/bin:/usr/local/bin:$HOME/.cargo/bin:$PATH"
echo "Starting Career Agent… (log: $(pwd)/run-dev.log)"
npm run tauri dev 2>&1 | tee run-dev.log
