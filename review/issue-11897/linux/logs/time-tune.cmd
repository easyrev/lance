set -euo pipefail; cd /data/workspaces/wide; export PATH="$HOME/.cargo/bin:$HOME/.local/bin:$PATH"; date -u +%FT%TZ; ( python3 -u sweep_writer.py --reps 3 >logs/tune.log 2>&1 ); date -u +%FT%TZ
