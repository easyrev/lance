set -euo pipefail; cd /data/workspaces/wide; export PATH="$HOME/.cargo/bin:$HOME/.local/bin:$PATH"; date -u +%FT%TZ; ( cd leaf && bash small-groups.sh leaf-tiny ); date -u +%FT%TZ
