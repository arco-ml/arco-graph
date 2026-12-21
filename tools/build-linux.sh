#!/usr/bin/env bash
# arco-graphd per Linux x64, con SHA-256, sulla glibc di Debian bullseye (2.31).
# arco-graphd for Linux x64, with SHA-256, against the Debian bullseye glibc (2.31).
# Uso / usage: tools/build-linux.sh <cartella di uscita / output folder>
set -euo pipefail
out=${1:?"manca la cartella di uscita / missing output folder"}
mkdir -p "$out"
here() { (cd "$1" && { pwd -W 2>/dev/null || pwd; }); }
src=$(here "$(dirname "$0")/..")
MSYS_NO_PATHCONV=1 docker run --rm -v "$src:/src:ro" -v "$(here "$out"):/out" rust:1.90-bullseye bash -c '
  set -e
  export CARGO_TARGET_DIR=/tmp/target
  mkdir -p /tmp/w && cd /src && tar --exclude=target --exclude=.git -cf - . | tar -xf - -C /tmp/w && cd /tmp/w
  cargo build --release --locked -p arco-graphd
  cp /tmp/target/release/arco-graphd /out/arco-graphd
  cd /out && sha256sum arco-graphd > arco-graphd.sha256 && cat arco-graphd.sha256
  echo "glibc richiesta / required: $(objdump -T arco-graphd | grep -o "GLIBC_[0-9.]*" | sort -uV | tail -1)"'
