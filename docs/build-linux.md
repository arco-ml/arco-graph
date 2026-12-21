# arco-graphd per Linux x64 · arco-graphd for Linux x64

## Italiano

`tools/build-linux.sh <cartella>` compila `arco-graphd` in un contenitore `rust:1.90-bullseye` e scrive nella cartella il
binario e `arco-graphd.sha256`. Serve solo Docker. La glibc di bullseye è la 2.31: il binario gira sui sistemi con quella
o una più recente. Il sorgente è montato in sola lettura.

In Ken: `chmod +x arco-graphd`, poi `arco-ken config set graph.executable <percorso>` e
`arco-ken config set memory.provider arco-graph`.

## English

`tools/build-linux.sh <folder>` builds `arco-graphd` in a `rust:1.90-bullseye` container and writes the binary and
`arco-graphd.sha256` to the folder. Only Docker is needed. Bullseye ships glibc 2.31: the binary runs on systems with that
version or newer. The source is mounted read-only.

In Ken: `chmod +x arco-graphd`, then `arco-ken config set graph.executable <path>` and
`arco-ken config set memory.provider arco-graph`.
