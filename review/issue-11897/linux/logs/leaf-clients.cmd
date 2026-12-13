set -euo pipefail; cd /data/workspaces/wide; export PATH="$HOME/.cargo/bin:$HOME/.local/bin:$PATH"; date -u +%FT%TZ; ( cd leaf && bash leaf-probes.sh && bash jumbo-linux.sh build ); date -u +%FT%TZ
