set -euo pipefail; cd /data/workspaces/wide; export PATH="$HOME/.cargo/bin:$HOME/.local/bin:$PATH"; date -u +%FT%TZ; ( bash many-build.sh base write-fast read-safe ); date -u +%FT%TZ
