set -euo pipefail; cd /data/workspaces/wide; export PATH="$HOME/.cargo/bin:$HOME/.local/bin:$PATH"; date -u +%FT%TZ; ( b=$(find ci-sandbox/target/ci/deps -maxdepth 1 -type f -executable -name 'lance_encoding-*')
test -x "$b"
sha256sum -c logs/ci/encoding-binary.sha256
for case in encodings::logical::list::tests::test_jumbo_list encodings::physical::binary::tests::test_jumbo_string;do
  name=${case##*::}
  test ! -e "logs/ci/$name.log"
  date -u +%FT%TZ
  echo "$name"
  sudo -n systemd-run --quiet --pipe --wait --collect --uid="$(id -u)" --gid="$(id -g)" -p MemoryMax=64G -p MemorySwapMax=0 -p RuntimeMaxSec=900 -p Nice=17 "$PWD/$b" --ignored --exact "$case" > "logs/ci/$name.log" 2>&1 || { tail -5 "logs/ci/$name.log" |cut -c1-170; exit 1; }
  tail -4 "logs/ci/$name.log"
done ); date -u +%FT%TZ
