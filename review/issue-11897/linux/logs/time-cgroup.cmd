set -euo pipefail; cd /data/workspaces/wide; export PATH="$HOME/.cargo/bin:$HOME/.local/bin:$PATH"; date -u +%FT%TZ; ( cd leaf && bash linux.sh matrix cgroup 3 cgroup  ); date -u +%FT%TZ
