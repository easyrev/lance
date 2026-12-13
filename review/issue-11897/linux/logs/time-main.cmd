set -euo pipefail; cd /data/workspaces/wide; export PATH="$HOME/.cargo/bin:$HOME/.local/bin:$PATH"; date -u +%FT%TZ; ( cd adaptive && bash linux.sh matrix main 5 main  ); date -u +%FT%TZ
