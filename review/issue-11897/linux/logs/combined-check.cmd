set -euo pipefail; cd /data/workspaces/wide; export PATH="$HOME/.cargo/bin:$HOME/.local/bin:$PATH"; date -u +%FT%TZ; ( bash check_combined_linux.sh adaptive ); date -u +%FT%TZ
