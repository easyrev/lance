set -euo pipefail; cd /data/workspaces/wide; export PATH="$HOME/.cargo/bin:$HOME/.local/bin:$PATH"; date -u +%FT%TZ; ( python3 -u nested_run.py --tag final ); date -u +%FT%TZ
