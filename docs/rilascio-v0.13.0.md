# Arco Graph v0.13.0 · nota di rilascio

20 dicembre 2026. Sopra la v0.12.0. ([English below](#english))

L'esportazione della conoscenza si ferma davanti a segreti e percorsi assoluti (K6), e la riga di comando di `arco-graphd` dice meglio che cosa non va.

- Contratto: [contratto-consumatori.md](contratto-consumatori.md) · Uso: [uso-arco-graphd.md](uso-arco-graphd.md) · Limiti: [limiti.md](limiti.md)
- Il programma per Windows x64 `arco-graphd.exe` è allegato con il suo `.sha256`. Non è firmato e dichiara `0.13.0` in `serverInfo` e con `--version`.
- `arco-e5.exe` non cambia dalla v0.9.0.

## Incompatibilità

- **Export.** `export-conoscenza` (E1 ed E2) non scrive nulla se trova un segreto in forma nota, un testo ad alta entropia, un segreto dichiarato o un percorso assoluto fuori dal repository. Un export che prima riusciva può ora fermarsi.

## Che cosa cambia

- I percorsi assoluti dentro il repository di destinazione diventano relativi; l'esito li elenca in `percorsi_resi_relativi`.
- Segreti dichiarati nella configurazione del vault condiviso (`declared_secrets`), solo come hash; la voce si ricava con `cli … dichiara-segreto`.
- `arco-graphd --help` elenca le forme del comando.
- Un comando sconosciuto risponde `unknown command: <nome>`.
- Se la configurazione non si apre, dopo l'errore di sistema compare `Cannot open configuration: <file>`.

## Limiti

- Il controllo dei segreti riconosce forme note, entropia e valori dichiarati: non garantisce che un export non contenga segreti. Il contenuto va comunque controllato.
- Gli hash delle finestre di 8 byte di un segreto dichiarato si possono indovinare a forza bruta: la configurazione va protetta come un segreto.
- I rami di conflitto e i ritiri (K7) e i blocchi successivi non sono in questa versione.

## Prove

- Sul commit di rilascio, Windows x64: `cargo fmt --check`, `clippy -D warnings`, `cargo test --workspace --locked` e build di release `--locked`.
- Prima di pubblicare, da una copia fresca del commit pubblico: build di release, `--version` e un Ken di prova che passa dalla v0.12.0 alla v0.13.0 e ritorno, su radice e porta di prova.

Non provati: macOS; build di release su Linux; guasti fisici di I/O.

## English

Release note, 20 December 2026, on top of v0.12.0. The knowledge export now stops on secrets and absolute paths (K6), and the `arco-graphd` command line reports problems more clearly. The attached Windows x64 `arco-graphd.exe` is unsigned and reports `0.13.0`; `arco-e5.exe` is unchanged since v0.9.0.

**Breaking.** `export-conoscenza` (E1 and E2) writes nothing when it finds a secret of a known form, high-entropy text, a declared secret or an absolute path outside the repository. An export that used to succeed may now stop.

**Changes.** Absolute paths inside the target repository become relative and are listed in `percorsi_resi_relativi`. Secrets can be declared in the shared vault configuration (`declared_secrets`), as hashes only, with `cli … dichiara-segreto`. New `arco-graphd --help`. Unknown commands answer `unknown command: <name>`. When the configuration cannot be opened, `Cannot open configuration: <file>` follows the system error.

**Limits.** Detection covers known forms, entropy and declared values: it does not guarantee a secret-free export. The 8-byte window hashes of a declared secret can be brute-forced, so protect the configuration as a secret. K7 and later blocks are not included. Not tested: macOS; a Linux release build; physical I/O faults.
