# Arco Graph v0.13.1 · nota di rilascio

21 dicembre 2026. Sopra la v0.13.0. ([English below](#english))

Nomi inglesi accanto a quelli italiani dell'esportazione della conoscenza, e `hash-token` più severo.

- Contratto: [contratto-consumatori.md](contratto-consumatori.md) · Uso: [uso-arco-graphd.md](uso-arco-graphd.md) · Limiti: [limiti.md](limiti.md)
- Il programma per Windows x64 `arco-graphd.exe` è allegato con il suo `.sha256`. Non è firmato e dichiara `0.13.1` in `serverInfo` e con `--version`.
- `arco-e5.exe` non cambia dalla v0.9.0.

## Che cosa cambia

- Il comando `declare-secret` affianca `dichiara-segreto`.
- L'esito di `export-conoscenza` dà anche `relativized_paths` (`key`, `field`) oltre a `percorsi_resi_relativi`.
- I nomi vecchi restano almeno fino alla v0.15.0; la rimozione sarà dichiarata in una nota di rilascio.
- `arco-graphd hash-token` con argomenti in più ora li rifiuta invece di ignorarli: uno script che ne passava si ferma.

## Prove

- Sul commit di rilascio, Windows x64: `cargo fmt --check`, `clippy -D warnings`, `cargo test --workspace --locked` e build di release `--locked`.

Non provati: macOS; build di release su Linux; guasti fisici di I/O.

## English

Release note, 21 December 2026, on top of v0.13.0. The attached Windows x64 `arco-graphd.exe` is unsigned and reports `0.13.1`; `arco-e5.exe` is unchanged since v0.9.0.

**Changes.** `declare-secret` sits next to `dichiara-segreto`; the `export-conoscenza` report also gives `relativized_paths` (`key`, `field`) besides `percorsi_resi_relativi`. The old names stay at least until v0.15.0; removal will be declared in a release note. `arco-graphd hash-token` now rejects extra arguments instead of ignoring them: a script that passed any now stops.

**Tests.** On the release commit, Windows x64: `cargo fmt --check`, `clippy -D warnings`, `cargo test --workspace --locked` and a `--locked` release build. Not tested: macOS; a Linux release build; physical I/O faults.
