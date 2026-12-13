set -euo pipefail; cd /data/workspaces/wide; export PATH="$HOME/.cargo/bin:$HOME/.local/bin:$PATH"; date -u +%FT%TZ; ( python3 -u nested_run.py --tag initial --policies base,read ); date -u +%FT%TZ
