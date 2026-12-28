# Distributed layers contract

[Versione italiana](contratto-strati-distribuiti.md) · [Today's test](prova-strati/oggi.py) · [Handover model](prova-strati/passaggio.py) · [Import modes](importazione.md) · [Consumer contract](contratto-consumatori.md)

**23 December 2026 · version 3, proposal to be reviewed.** Cards E-890afa508703 and E-e557f8af3bd6. Version 3 brings in the command forms written by the builder of blocks G4, G5 and G6 (chapters 4, 5 and 12; in 0.16.0; the review state of each block is on its card) and fixes scope and lifetime of the `layer-adopt` consent (chapter 2, cases L37–L40). Where the program differs from the earlier text, the difference is written next to it, in a line starting with **Difference**. Version 2 rewrote the change of `publisher` (chapters 2, 3, 4, 5, 9), which contradicted itself with three copies in the first one: cause and check are at the end of chapter 9. This contract is partly built: **0.16.0 ships blocks G3–G6 (manifest, generation, subscription, alignment, publication) and document retirement; the signature, proposals with an outcome and the `adopt` takeover do not exist yet**. What exists and what is missing is in chapter 13, with ten rerunnable cases. "Must" marks an obligation; **[OPEN Qn]** marks a choice that belongs to the owner of the project, listed in chapter 16. Where a behaviour is needed before the answer, the text gives the cautious one without treating it as decided. The Italian text is the reference if the two differ.

## 1. Scope and boundaries

Several arco-graph copies, on different computers or on the same one, keep a **layer** aligned: a set of shared notes with a name, a single computer that publishes it and a version number. Two or more arco-graph are enough: no other product is needed.

- arco-graph **produces and consumes a folder** (chapter 3). It does not move it, opens no ports and sends no mail.
- A **host application**, a scheduled script or a person decides when to align and moves the folder. The contract assumes none of them.
- The contract depends neither on the transport (chapter 10) nor on who issues the keys (chapter 11).
- Out of scope: edges between different layers, live reading of neighbours (the experimental federation stays as it is), several computers publishing the same layer, content encryption.

New names of fields, commands, states and codes are in English. Existing ones (`export-conoscenza`, `import-conoscenza`, `indice.json`, the outcomes `nuovo`, `uguale`, `cambiato_nel_file`, `cambiato_nel_vault`, `conflitto`) are not changed by this contract.

## 2. Layer, copy, publisher

| Term | What it is |
|---|---|
| `layer` | The layer: one name, the same on every computer, for example `hw-intel-b60` or `llm-comune` |
| copy | The shared-zone vault that holds the layer on one computer |
| notebook | The computer's operational vault: it stays local and does not travel. Notes are born here |
| `publisher` | **The computer** that publishes the layer's generations. One per layer |
| deposit | The folder the copies read from and the `publisher` writes to (chapter 10) |
| base | The generation, with its digest, that a copy last applied or published. It lives in the local configuration |
| lineage | The chain of generations a state comes from (chapter 3). A state **descends** from another if its chain contains it, with the same number, the same digest and the same `publisher` |

- **A person approves, a computer publishes.** arco-graph recognises the computer, not the person or the program using it: with a signature it knows *which computer* a generation comes from (chapter 11), and the outcome of a review carries the reviewer's name as **declared**, never as attested.
- The word `owner` is not used here: in the key and mail contracts it means the person or organisation the computers belong to. A layer has a `publisher`.
- The `publisher` is written in the manifest. Every copy keeps the **expected `publisher`**: the one of the first manifest it applied, then the one the rules below make it accept. It changes in two ways only.
- **Declared handover** (`layer-transfer <layer> <computer>`). The old `publisher` publishes a generation whose manifest names the `successor`; from then on it no longer publishes and its copy is read-only. The new one becomes `publisher` once it has applied that generation: it restarts from there, and its first generation is the next one. The other copies accept it with no local command, even if they skipped the handover generation: the chain and the old `publisher`'s manifest, kept in the deposit, prove it (chapters 3 and 4). A handover is not withdrawn: to go back, the new one makes another.
- **Takeover without handover** (`layer-adopt`), when the old one is lost. It is always a local operator command, never the effect of a received folder, and has two forms. On the computer taking over, `layer-adopt <layer> --self`: it is accepted **only if its copy is at the same generation and digest as the deposit**; if it is behind it receives `takeover_behind` with both numbers and must align first. On every other copy, `layer-adopt <layer> <computer> --generation <n>`: the copy gives its **consent** to the takeover by that computer, and by no other, within the limits written below.
- **The consent to a takeover has a scope and a lifetime.** *(Decision of coord-01 on 23/12/2026, card E-e557f8af3bd6: a technical choice, the owner of the project can change it.)* `layer-adopt <layer> <computer> --generation <n>` records in the local state a consent for **that computer** and **that generation**: `n` is the generation at which the chain changes `publisher`, that is the first one of the new publisher, the one `publisher_changed` names together with the computer; it can be given before that generation is published. Without `--generation` the command is refused (`layer_config`). The consent justifies one change of `publisher` only (chapter 4): the one whose chain entry carries `takeover: "adopt"`, that computer and that number.
  - **It is consumed by the first applied takeover.** When an alignment that uses it is applied, the expected `publisher` becomes the new one and the consent is removed from the state. A refusal does not consume it.
  - **It expires.** It is valid for 24 hours from the command, by this computer's clock. 24 is the starting value of the local configuration parameter `adopt_consent_hours`; the expiry is computed and written when the command is given, and changing the parameter later does not move it.
  - **Only one.** A copy keeps one consent per layer: a new `layer-adopt` replaces the previous one. It is kept in `layers/<layer>.json`, field `consent` (`computer`, `generation`, `grantedAt`, `expiresAt`), and `layer-show` shows it.
  - **When it does not hold.** Expired, already used, given for another computer or for another generation, the consent justifies nothing: the alignment is refused with `publisher_changed`, the copy does not change, and the text says why the consent that is there does not hold. These are cases L37, L38, L39 and L40 of chapter 14.
  - **Giving up publishing does not expire.** On a copy that was publishing, the same command immediately removes the effective right to publish (`not_publisher`, case L33): this effect has no lifetime and is not undone. Only the consent to apply the new publisher's generations expires.
- **Which copy takes over.** The most advanced *state* takes over, on the computer the operator chooses. If the deposit is there, the chosen computer aligns to the deposit and then takes over. If the deposit is lost together with the `publisher`, the operator reads the generation of every remaining copy (`layer-show`), reseeds the deposit from the most advanced one (`layer-reseed`, chapter 5), and the chosen computer aligns and takes over. Copies at the same generation have the same digest: any of them will do. The program cannot know whether a more advanced copy exists that it does not see: if the operator restarts from a lagging copy, the more advanced copy refuses the new branch (`layer_fork`) and its retirements are not lost (chapter 9).
- **If the old one comes back.** After a declared handover, even when restored from a backup, it aligns, recognises its own handover and is no longer the `publisher`. After a takeover, its publication on the deposit stops (`publish_behind`) and its alignment is refused (`publisher_changed`) until its operator accepts the takeover with `layer-adopt <layer> <computer>`: it then stops being the `publisher`, and what it had written without publishing becomes a proposal (chapter 4). If it keeps publishing in another folder, the copies that accepted the takeover refuse its generations.
- A computer holds one of three rights on a layer: `read`, `propose`, `publish`. The right lives in the local configuration; `publish` is effective only if the computer is the `publisher` its own copy expects: it created the layer, or it applied the generation naming it `successor`, or it took over with `layer-adopt --self`.
- **The copy of a non-publisher is read-only.** Direct writes to the layer vault must be refused (`layer_read_only`): one writes in the notebook and proposes (chapter 7). An alignment is therefore never a conflict.

## 3. Manifest and generation

The layer folder is today's folder plus one file:

```text
<layer root>/
  conoscenza/layer.json          manifest, written only by the publisher
  conoscenza/layer.sig           signature of the manifest, when present (chapter 11)
  conoscenza/layer-chain.json    chain of the generations, written only by the publisher
  conoscenza/layer-handover-<n>.json, .sig
                                 manifest and signature of generation n, by which a publisher named its successor
  conoscenza/arco/indice.json    today's index, with the BLAKE3 digest of every file
  conoscenza/arco/…              one file per note, as today
  proposals/<node>/<id>/…        proposals: each computer writes only in its own folder (chapter 7)
  outcomes/<node>/<id>.json      proposal outcomes, written only by the publisher
```

```json
{
  "layerFormat": 1,
  "layer": "hw-intel-b60",
  "project": "hw-intel-b60",
  "publisher": "pca",
  "identity": "unverified",
  "generation": 7,
  "index": "blake3:4ff785c5…",
  "chain": "blake3:9a01c3e7…",
  "publishedAt": "2026-12-23T13:00:00Z",
  "finding": { "conditions": ["card", "cards", "driver", "engine", "mode", "model", "os"],
               "names": ["model"] }
}
```

- **Why there.** Tested on 0.15.1 (case O8): an extra file inside `conoscenza/arco/` makes the folder refused; in `conoscenza/` or in the root it is ignored, and an export keeps it (O5). The same holds for `layer-chain.json` and `layer-handover-7.json`, tested under these names. An extra field in the index is ignored by the importer and erased by the next export (O5, O8): the index cannot carry the generation.
- `index` is the digest of the bytes of `indice.json`. The index names every file with its digest: the manifest, and its signature, therefore cover the whole layer. A manifest that does not match the index must be refused (`manifest_mismatch`).
- `generation` is an integer that grows by one at each publication. Only the `publisher` assigns it. **It is the only ordering number, and there is no second one**: dates and vault revision numbers are not comparable between computers. It orders the states of one lineage. Two states that do not descend from one another have no order: the higher number does not win (`layer_fork`, chapter 4).
- **The chain.** `layer-chain.json` has one entry for every generation of the layer, from the first: number, index digest, `publisher`; plus `successor` in the generation of a handover, and `takeover` (`transfer` or `adopt`) in the first generation of a new `publisher`:

```json
{ "chainFormat": 1, "layer": "hw-intel-b60", "generations": [
  { "generation": 1, "index": "blake3:07c2…", "publisher": "pca" },
  { "generation": 7, "index": "blake3:4ff785c5…", "publisher": "pca", "successor": "pcc" },
  { "generation": 8, "index": "blake3:e19a…", "publisher": "pcc", "takeover": "transfer" } ] }
```

  (generations 2 to 6 are left out here for brevity: the file has them all.) The last entry must match the manifest. `chain` in the manifest is the digest of the file's bytes: the manifest signature covers the chain too. A chain that does not match is `manifest_mismatch`. It is needed because a copy skips generations: with the chain it checks that what it receives **descends** from what it has. It weighs about 150 bytes per generation; in this version it is not shortened. It replaces the `previousIndex` field of the first draft, which only told the previous step and had no rule.
- `successor` appears in the manifest only in the generation of a handover. The new `publisher`, at its first publication, copies into the deposit the bytes of that manifest and of its signature (`layer-handover-<n>.json`, `.sig`): they serve those who skipped that generation.
- `identity` is `unverified` until there is a key provider: `publisher` is then a declared name. With a signature it becomes `verified` and `publisher` is the node identifier.
- `finding.conditions` declares which fields are conditions of a finding in this layer; `finding.names` those that hold proper names (chapter 6).
- A folder with a manifest must declare in the index a format that versions without layers do not read (`arco-conoscenza/3`): an old program must refuse it and say so, not import it while skipping the checks. Today a folder with a retirement declares `arco-conoscenza/2`, and 0.14.0 refuses it as a whole (tested on 23/12 with a folder written by 0.15.0): the same mechanism.
- The manifest is verified on the bytes received, without rewriting it. This is why a git deposit needs `conoscenza/** -text` (chapter 10).

## 4. Subscription and alignment

**Subscribing** (`layer-subscribe <layer> <root> --right read|propose|publish`) writes to the local configuration: name, root, right, signature rule and, after the first import, the expected `publisher` and the base (generation and digest), with manifest, signature and chain exactly as received. It creates the empty copy and the link to the notebook. Only the local operator changes it. Unsubscribing removes the entry: the copy stays and is no longer updated.

**Command forms (block G4).** The copy and the notebook are two vaults **already declared in the configuration**, and the computer is given a name, until there is a key provider:

```text
layer-init      <layer> <root> --vault <copy> --notebook <notebook> --computer <name> [--conditions a,b] [--names c]
layer-subscribe <layer> <root> --right read|propose|publish --vault <copy> --notebook <notebook> --computer <name>
layer-show      <layer>
```

- `layer-init` creates the layer: the right is `publish`, the expected `publisher` is `--computer`, the folder must not already have a manifest. The copy may already hold notes; for `layer-subscribe` it must be empty.
- The copy has `shared_zone`; the notebook is another vault, without `shared_zone`. Layer and computer names: lowercase ASCII letters, digits, `-`, `_`, `.`.
- **The state belongs to this computer**: `layers/<layer>.json` next to the copy's folder, with `layer`, `root`, `right`, `computer`, `vault`, `notebook`, `publisher`, `base`, and `consent` when there is a consent to a takeover (chapter 2). `root` is relative to the folder that contains `layers/` (absolute only when it is on another disk). It is never in the layer folder nor in the deposit: a command that would put it there, or put the copy there, is refused. No export and no publication carries it out.
- Refusals: `not_subscribed`, `already_subscribed` (the layer is already here, or the copy belongs to another layer), `layer_config` (unsuitable request or configuration). Every refusal comes before the first write of the state.

**Aligning** (`layer-sync <layer>`) reads the manifest and applies the published state. The following must hold, in this order:

| What it finds | Outcome |
|---|---|
| The manifest is missing, or the format is unknown | Refusal: `manifest_missing`, `format_unsupported` |
| Layer name different from the subscription's | Refusal: `layer_mismatch` |
| `index` different from the digest of `indice.json`, or a file different from its digest | Refusal: `manifest_mismatch` |
| `chain` different from the digest of `layer-chain.json`, or last chain entry different from the manifest | Refusal: `manifest_mismatch` |
| Signature required and absent, invalid, or from a computer other than the `publisher` written in the manifest | Refusal: `signature_required`, `signature_invalid` |
| The copy has no base yet | Apply and record, with `first_sync: true` |
| Same generation and same digest as the base | Nothing to do: `up_to_date`, nothing written. One exception only, from block G6: the copy that went back (chapter 5) |
| Lower generation, which the copy's chain contains with that digest | Refusal: `layer_stale`, **with both numbers** |
| Any other state that **does not descend** from the base: same generation with another digest; higher generation whose chain does not contain the base; lower generation of another branch | Refusal: `layer_fork`, with the base generation |
| It descends from the base, but after the base the chain changes `publisher` without justification | Refusal: `publisher_changed`, with the computer and the generation |
| It descends from the base, and every change of `publisher` is justified | Apply, then record base, chain and expected `publisher` |

- **The higher number is not enough: the state must descend from the base.** A copy applies only what has a chain containing its base. A branch restarted from an old generation does not get in, whatever number it has reached, and a copy never mixes two branches.
- **A change of `publisher` is justified** in two cases only. *Handover*: the previous entry names that computer as `successor`, the new entry carries `takeover: "transfer"`, and the deposit holds the manifest of the handover generation (`layer-handover-<n>.json`), equal to the chain entry and, where signatures are in use, signed by the old `publisher`. *Takeover*: the new entry carries `takeover: "adopt"` and this copy has a valid consent for that computer and for the generation of that entry (`layer-adopt`, chapter 2): not expired and not yet used. After an entry with `successor`, the next generation must be the successor's: if the old one publishes again, it is `publisher_changed`.
- **The state is applied, not the history.** A copy many generations behind aligns in a single step, without recovering them in order. Repeating the alignment changes nothing.
- **Leaving the state one has for one that does not descend from it** (a lower generation, or another branch) is possible only by an explicit choice: `layer-sync --rollback <generation>`. The number must be the one the deposit carries, otherwise the outcome stays the refusal. Towards another branch the deposit's `publisher` must be the expected one or an adopted one, otherwise `publisher_changed`. Going back to an old generation of one's own lineage does not change the expected `publisher`. Without that choice an old folder or one from another branch never gets in.
- **The explicit choice does not lose retirements.** The receipt must list the retirements and deletions the copy had and the new state lacks (`lostRetirements`), and the notes that are no longer there (`droppedNotes`). With the `propose` or `publish` right the lost retirements must also be written as a `retire` proposal in the copy's own folder (chapter 7): the `publisher` finds them in review.
- **Unpublished writes.** If the copy belongs to a computer that was the `publisher` and no longer is, and holds writes never published, the alignment must first write them as a proposal in its own folder. Nothing is dropped silently.
- Every alignment that writes takes a backup first and leaves the receipt, as today; the receipt must also carry layer, starting generation and resulting generation.
- A newly subscribed computer has no base: it accepts what it finds and takes as expected `publisher` the one in the manifest, or the `successor` if the manifest names one. It is the only moment an old folder can get in without an explicit choice, and the outcome must say so (`first_sync: true`).
- The notebook's state does not travel and is not touched by the alignment.
- With the copy mounted by a running service the alignment must work all the same: it is asked of the service, also over MCP. Today it is refused (chapter 13).

**Command form (block G5).** `layer-sync <layer> [--rollback <generation>]` writes **one JSON object** to stdout, also when it refuses:

```json
{ "layer": "hw", "outcome": "applied|up_to_date|refused", "code": null, "message": null,
  "fromGeneration": 1, "toGeneration": 4, "firstSync": false,
  "added": [{"key": "hw:nota/b", "title": "b"}], "changed": [], "retired": [], "restored": [],
  "lostRetirements": [], "droppedNotes": [], "receipt": {} }
```

Exit 0 for `applied` and `up_to_date`, 1 for `refused`; a usage or disk error exits with 1 and writes to stderr only. `title` is `null` for notes without a title. The receipt (layer, generations, digest, `--rollback`, backup, lost retirements and dropped notes) is also in `receipts/<copy>/<backup>.json`.

**Notes that left.** A note the copy has and the folder no longer has is retired in the copy, in the same application: search and reads no longer show it, history and backup keep it. This also holds for a note written by hand on the copy. An export of the copy carries neither its retirement nor, if it comes back, the restore mark, until the `publisher` retires it. On the `publisher`'s computer, without `--rollback`, the note stays: it may be a write not yet published.

**Never an empty layer.** The old generation moves to `.layer-replaced/conoscenza` before the new one takes its place. If `conoscenza/` is missing at that moment, `layer-sync`, `layer-subscribe` and `layer-check` read the old one from there, whole; the next `publish` puts it back. This is an accepted limit: whoever reads the folder with other tools uses the git commit and not the working files, because in that interval `conoscenza/` may be missing.

**Not done yet in this block:** the signature (chapter 11); the proposals for lost retirements and unpublished writes (they stay listed in the answer; block G9 and later); the `adopt` takeover, always refused (G20); the alignment with the copy mounted by a running service, which today answers `vault_busy` (G14).

## 5. Publication

`layer-publish <layer>` writes to the deposit the state of the `publisher`'s copy, the index, the chain with one more entry and the manifest with the generation after the base.

- Only the `publisher` publishes: the computer with the `publish` right that is the `publisher` its own copy expects (chapter 2). Any other computer must receive `not_publisher` **before a single byte is written**: including the one that handed the layer over, and the successor that has not yet applied the handover generation.
- **One publishes only on top of one's own base.** The deposit must carry the same generation and the same digest as the publisher's base: the one it last published or, if it has not published yet (after a handover or a takeover), the one it applied. The new generation is the base plus one: **a new `publisher` restarts from the generation it takes over from, never from an older one.** Otherwise the command stops, gives the two pairs of number and digest and the remedy:

| The deposit | Outcome | Remedy |
|---|---|---|
| descends from the base: somebody published later (restore from backup, takeover) | `publish_behind` | `layer-sync`, then repeat; if the alignment is refused a person decides |
| is a generation the base descends from (deposit gone back to an old state) | `publish_behind` | `layer-reseed`, then repeat |
| neither descends from the base nor precedes it | `layer_fork` | A person decides |
| has no manifest, and the publisher has a base | `manifest_missing` | `layer-reseed`: a wrong path must not create a second deposit |

- **`layer-transfer <layer> <computer>`** is a publication, under the same conditions, whose manifest and chain entry name the `successor`. Right after it, the computer that made it is no longer the `publisher`.
- **The first publication of a new `publisher`** carries `takeover` (`transfer` or `adopt`) in the chain entry. After a handover it copies into the deposit, byte for byte, manifest and signature of the handover generation.
- **`layer-reseed <layer>`** puts back into the deposit the generation the copy has: manifest, signature, chain, handover manifests and content, **with the same bytes received**. It creates no generation and does not change the `publisher`. Any subscribed copy can do it, because it writes what the `publisher` already published; it is allowed only if the deposit has no manifest or carries a generation the copy descends from. Deposit at the same generation: `up_to_date`. Deposit further ahead: `layer_stale`. Another branch: `layer_fork`. The rewritten content must give the same index digest, otherwise `manifest_mismatch` and nothing is written.
- Content checks have already passed at write time (chapter 6). If one fires at publication all the same, the error must name the note and the field, and leave no half-written files.
- Publication does not touch what lies outside `conoscenza/`: proposals and outcomes stay.
- The answer contains the **notice** (chapter 10), ready to be delivered by whoever transports.
- Returning to an earlier state is a new publication with a higher generation. History is not rewritten.

**Command form (block G6).** `layer-publish <layer>` answers with the notice `{"notice":"layer_published","layer","generation","index"}`; a refusal is an error on stderr that starts with the code (unlike `layer-sync`, which answers with a JSON object also when it refuses).

- **All or nothing.** The new `conoscenza/` is prepared in `<root>/.layer-publish/`; the old one moves to `.layer-replaced/conoscenza` and the new one takes its place. If the process dies between the two steps, «Never an empty layer» (chapter 4) applies and the next publication puts it back. The generation in progress is noted in the local state: if it went out but the state was not written, the next publication recognises it as its own.
- **Difference** from "whole write or nothing" (chapter 15, G6), to be decided in the review of the block: between the two steps there is a moment when the deposit has no `conoscenza/`, neither the old generation nor the new one. A reader is refused without writing and the old one stays in `.layer-replaced/`; but if the `publisher` stops there and never publishes again, the deposit stays without a manifest until a subscribed copy reseeds it (`layer-reseed`, which does not exist yet).
- **Copy that went back.** If the copy no longer has notes or retirements the deposit carries (vault backup restored), `layer-publish` answers `publish_behind` and `layer-sync` applies the deposit again even at the same generation: this is the exception to the `up_to_date` row of the table in chapter 4, and a third use of `publish_behind` besides the two in the table above. Older versions of a document that is still present are not recognised this way.
- **Manifest put back.** If in the deposit only `layer.json` went back to an earlier generation of the same chain (put back by hand or from a git commit), `layer-check` and `layer-sync` answer `manifest_mismatch` and the `publisher` resumes with `layer-publish`: this holds when the chain is identical to the one of its base, the index is the one of its base and the manifest found is the one of a generation of that chain. The new generation is the last plus one; history is not rewritten. Every other case stays `manifest_mismatch`. `layer-stamp`, which has no base, stays refused.
- **Not done yet:** `layer-sync --notice`, the signature, `layer-reseed`. An absolute path that lies under the layer root is not made relative: it is refused.

**Read-only copy (block G7).** A computer that does not publish a subscribed layer does not write in its vault: the write is refused with `layer_read_only: <vault> is the copy of the layer <layer> and this computer does not publish it, nothing was written; write in the notebook <notebook>`. This covers the service calls that change content (CLI `call`, MCP and HTTP: the write calls, `corpus_purge`, `corpus_sequence_restore`, the `branch_control` actions other than reading) and the commands `retire-knowledge`, `restore-retired`, `import-conoscenza` (also when the subscribed vault is the `--operativo` one), `derive`, `restore` and `sync`.

- The read-only mark is **in the data of the vault**: it holds under any name, folder and configuration. `layer-subscribe` and every successful `layer-sync` write it, also when the answer is `up_to_date`; only becoming the `publisher` removes it. There is no command to free a copy.
- A copy subscribed before the mark gets it at its first opening, when its folder matches the subscription state, or at its first `layer-sync`. Until then it is recognised by vault name and folder (`directory`). A 0.16.0 state has no folder: if the copy is only opened under another name, and the configuration lacks the subscribed vault, only the notebook is written.
- A backup taken **before** the subscription has no mark: `restore-backup` says so in `warning`; the restored vault, under another name, can be written until a `layer-sync` runs on it.
- Export and import do not carry the mark.
- Only the computer subscribed as `publisher` with the `publish` right writes. `layer-sync` still aligns the copy.
- If a subscription file cannot be read, writes are refused (`layer_config`) until it is readable again.
- Management operations that do not change content stay allowed: mount, backup, `set_project`, scope registration, packing, search index.
- The refusal is made by this program: an earlier version still writes in the copy.

## 6. The finding

A finding is **a measurement under stated conditions**, not a general sentence. It is a document with fields, because fields are searched by value.

| Part | Fields |
|---|---|
| Conditions | Those declared in the manifest's `finding.conditions`, all present |
| Claim | `claim` (text), `value`, `unit` |
| Evidence | `command`, `log_digest`, `measured_at`, `machine` |
| State | `status`: `valid` or `retired` (chapter 9) |

- **The key carries every condition and the measuring computer**, in lower case: `finding/<conditions in order>-by-<machine>`. Allowed characters: lower-case letters, digits, dot, hyphen. Two computers never write the same key; two measurements under different conditions never end up under one name.
- **Checks happen at write time**, on the note being written and with the reason: key outside the rule (`key_rule`), declared condition missing or different from the one in the key (`key_rule`), forbidden text in key, title, field or text (`forbidden_text`, naming the field), key already present differing only by case (`key_rule`). Today they fire at export and stop the whole layer (chapter 13).
- **Proper names pass.** A field listed in `finding.names` (the name of a model, a driver, an engine) is not subject to the entropy rule; it stays subject to the bans on secrets of known form and on absolute paths. A real secret always stays blocked.
- Without complete evidence a finding can be proposed but does not enter automatically (chapter 7): `evidence_missing` is a reason for review, not a refusal at write time.
- Conditions are searched by overlap: whoever has eight cards asks for "B60 card" and also finds measurements made with one.
- Which conditions are right for a layer is decided by whoever knows the domain: the contract fixes the mechanism, not the list. **[OPEN Q4]**

**Form (block G8).** `layer-init` accepts `--conditions a,b` and `--names c`, both optional: field names in lower case letters, digits, `_ - .`, none empty or repeated; a wrong list is `layer_config` and nothing is written. Without them the layer has no conditions, as before. They go into the manifest of the first generation; later ones keep those of the manifest. A repeated `layer-init` is refused (`already_subscribed`) and overwrites nothing. **Changing them in a published layer is a correction: use `layer-rules` (below).** Without conditions and names nothing changes from before; without conditions the key and the conditions are not checked. The checks hold for documents whose key is `finding/…`, written in the copy or the notebook of a layer with `corpus_import` and `corpus_transaction`. In `<conditions in order>` the values follow the order of the manifest, in lower case, joined with `--`; a value is made of words of letters, digits and dots joined by a single `-`, none of them `by`: another value (with spaces, `_`, `/`) is `key_rule`, it is not rewritten, so different conditions never give the same key. Upper and lower case are the same value. The fourth case of L9 (two keys that differ only by case) holds for every new document of the copy and of the notebook.

## 7. Proposal, approval, outcome

**Proposing** (`layer-propose <layer> <key>…`) takes the chosen notes from the notebook and writes `proposals/<node>/<id>/`: only the proposed notes, in the folder format, plus `proposal.json`:

```json
{ "proposalFormat": 1, "layer": "hw-intel-b60", "proposalId": "…", "proposer": "pcb",
  "basedOn": 7, "createdAt": "2026-12-23T14:00:00Z",
  "notes": [ { "key": "…", "action": "add", "blake3": "…" } ] }
```

**Form of the command (block G9).** `layer-propose <layer> <key>…` needs the right `propose` or `publish` and a first `layer-sync`. The key is the one of the folder or the one of the document in the notebook; the notebook must have the project of the layer. `action`: `retire` when the note is retired in the notebook, `restore` when it was restored there and is retired in the layer, `change` when the layer has it live and different, `add` otherwise (also on a key retired in the layer: the review answers `key_retired`). A note equal to the one of the layer is `layer_config`: nothing to propose. The `id` comes from layer, proposer and notes (key, action, digest): proposing them again answers `layer_already_proposed` and writes nothing. Forbidden texts are looked for in the proposed notes only.

**Who may propose** is decided by the `publisher` with a local list (`layer-allow <node>`): without signatures, the declared names the operator wrote; with signatures, the nodes of the same owner or single nodes of another owner, admitted one by one. A proposal from a node that is not admitted must be ignored and logged (`proposer_not_allowed`), with no published outcome. Proposals from another owner always go to review, never automatic.

`action` is `add`, `change`, `retire` or `restore`. `basedOn` is the generation the proposer had in front of it. The `id` is assigned once by the proposer: submitting the same proposal again does not create a second one.

**Examining.** The `publisher` reads new proposals when it aligns or with `layer-review <layer>`. Each note takes a route:

| Case | How it is recognised | Route |
|---|---|---|
| New finding with evidence | `add`, key never seen, key rule respected, evidence complete, `machine` equal to the proposer | **Automatic**: it enters the next generation |
| Opposite or confirming measurement, same conditions, another computer | It is a new key (`-by-<machine>` differs) | Automatic, as above: it does not touch the existing note |
| Finding without complete evidence | `evidence_missing` | Review |
| Correction, also of one's own note | `change` | Review |
| Retirement or restore | `retire`, `restore` | Review |
| Key retired in the layer | `add` or `change` on a key with a retirement | Review, never automatic (`key_retired`) |
| Proposal based on a generation superseded for that key | `basedOn` lower than the generation that changed the key | Review (`proposal_stale`) |

- "Automatic" means without a person's gesture; the writer is always the `publisher`. If its computer is off the proposals wait. **[OPEN Q1]**
- The review must **show the content** of each note (text and fields, and for `change` the before and the after) and allow accepting one and rejecting another within the same proposal. Today only counts are shown and the whole branch is decided (chapter 13).
- A note that entered automatically is not "approved": it becomes so with the review gesture, and search must show the difference.

**Form of the commands (block G10).** `layer-allow <layer> <computer>` and `layer-review <layer>` belong to the publisher (`not_publisher` for the others). The publisher's `layer-sync` reviews in the same way and puts the review in the field `review`. Answer: `accepted`, `waiting` (with the code), `ignored` (`proposer_not_allowed`: also kept in `layer-show`), `broken` (a proposal that does not match its `proposal.json`: it does not stop the others). A proposal with an outcome is not reviewed again. `waiting` is written in `outcomes/` at review; `accepted` only at publication, with the generation. Automatic only for a `finding/…` with `action` `add`, a key never seen, a key that follows the rule, `command`, `log_digest`, `measured_at`, `machine` filled and `machine` equal to the proposer; every other new note is `review`. **Not yet:** `rejected`, `layer-status` and the human review (G11); `proposal_stale`; another owner and signatures; `proposal_stale`.

**Changing the rules of a published layer.** `layer-rules <layer> [--conditions a,b] [--names c] --by NAME [--confirm MARK]`, of the publisher only (`not_publisher`). A list that is given replaces the former one, `-` empties it, one that is not given stays. Without `--confirm` the answer shows the rules before and after (`before`, `after`), the findings that go out of rule (`outOfRule`) and the mark (`confirm`): nothing changes. With `--confirm MARK` the change is taken and holds **from the next publication**; until then notes are written under the former rules. The mark is of the rules the change was shown against: of two changes prepared together one enters and the other gets `rules_changed`. Notes already written are not rewritten. The manifest says who and when (`findingChanged`), and the other copies receive the rules with their `layer-sync`. If a field is removed from `names`, a note whose name passed there may stop the publication (`forbidden_text`): it is in `outOfRule`.

**Unsubscribing (E-500a).** `layer-unsubscribe <layer>` says what it would remove and changes nothing: the vault of the copy, the notes it holds, how many backups of the alignments; and what stays: the notebook (where what this computer wrote is) and the folder of the layer. With `--confirm MARK` it does it: the copy leaves reads, search, fields and the disk, with the backups and receipts of the `layer-sync` runs of that layer, and the vault is empty again, ready for a new subscription. Backups made by hand with `vault_backup` stay. Other layers and vaults do not change. If it stops half way the same command finishes the work; meanwhile `layer-sync` refuses. Run again after the end it answers `not_subscribed` without an error. Refusals: the publisher (`layer_publisher`), no management permission, another process holding the vault (`vault_busy`), the state changed since it was shown (`layer_changed`). Whoever caches reads of that vault drops them: the vault is made anew.

**What a finding is.** One point of the program decides it, on the normal form of the key. A finding is a key written exactly `finding/<name>`, with no blank, `%`, `\`, `:`, `//` or non-ASCII letter. A key that **reads like** a finding without being one (`hw:finding/…`, `documento/finding/…`, `documento/hw:finding/…`, capitals, blanks, invisible characters, percent encoding, double slashes, letters or slashes of other alphabets; for characters one cannot see, the key is also read without anything outside ASCII) is refused (`key_rule`) in the vault and the notebook of a layer, at publication and at the acceptance of a proposal. In a vault of a layer the fields `approval`, `approved_by` and `approved_at` are refused to whoever writes, **under any key** (`approval_reserved`). Publication refuses those fields on whatever is not a finding, and at the first generation on everything: a value written before the vault joined the layer does not reach a subscriber. The remedy is to write the note again without the field, or to retire the one with the disguised key.

**Approval.** A `finding/…` has the field `approval`, written only by the program: an author who puts it in the document is refused (`approval_reserved`), and a proposal that carries it waits with the same code. Values: `automatic` (entered without a person) and `approved` (with who and when; it comes with the human review, G11). A finding without the field reads as `automatic`, without being rewritten. In the vaults of a layer `corpus_document` and `corpus_search` (field `approvals`) say it; in the copy of another's layer they add `approval_declared_by`: it is what the publisher declares. For `layer-propose` the field alone is not a change. Corrections and retirements still need approval. Limits: `corpus_select` on the field finds only the notes that have it; `corpus_similar` and `corpus_knowledge_path` do not say it.

**Form of the commands (block G11).** `layer-review <layer>` adds `pending`: every waiting note with `proposalId`, `proposer`, `key`, `code`, `action`, `note` (title, text, fields) and `before` (the same key in the last generation, or null). The publisher decides one note at a time, under a **declared** name: `--accept <proposal> <key> --by NAME`, `--reject <proposal> <key> --reason TEXT --by NAME`, `--approve <key> --by NAME` (a finding already in). Only a `waiting` note is decided, once (`layer_config` otherwise). `rejected` is written at once in `outcomes/` with `reason` and `by`; `accepted` at publication, with the generation. Accepted or approved, the finding has `approval: approved`, `approved_by`, `approved_at`, reserved to the program like `approval`. `layer-status <layer>` gives the proposals of this computer and the outcome of each note, or `sent` if nobody has answered. **Not yet:** the proposer does not remove the proposal by itself after a final outcome; `proposal_stale`; signatures and another owner.

**Outcome to the proposer.** For each proposal the `publisher` writes `outcomes/<node>/<id>.json`, one entry per key:

| `outcome` | What it says |
|---|---|
| `accepted` | Entered, with the generation |
| `rejected` | Rejected, with the reason written by the reviewer and the reviewer's **declared** name |
| `waiting` | Under review, with the code (`evidence_missing`, `key_retired`, `proposal_stale`, `review`) |

The outcome travels with the same layer folder; `layer-status <layer>` shows it to the proposer. The proposer removes the proposal after a final outcome. An outcome is never inferred from the absence of the note.

## 8. Contradictions

- **Two computers, two truths.** If A with one card measures "faster" and B with eight measures "slower", they are two findings with two keys: both stay, each with its conditions. A search on the shared conditions returns both and must say that they diverge (same declared conditions, different `value`, different computers).
- **Same conditions, same computer, different value** is a correction (`change`): it goes through review.
- **Generalising is a separate act.** "With the B60, M is the better choice" is a new note of the common layer, citing the measurements; it goes through its `publisher`'s review.
- **Same key changed in two places.** In read-only copies it cannot happen. It can happen on the `publisher` between one of its own edits and a `change` proposal: the review chooses, and the discarded version stays in the outcome with the reason.

## 9. Retirement, restore and deletion with three or more copies

The case to stop, tested today (O6): A retires a note and publishes; B aligns; C, lagging behind, publishes its folder; the note comes back to life on B **and on A**, with a successful outcome.

- **A retirement is an entry of the state, not an absence.** It applies to documents as well as nodes. The entry carries key, generation of the retirement and reason. The key stays taken.
- A retired note does not appear in searches, unless explicitly asked for, and can be restored.
- **Retirement and restore are published only by the `publisher`**, in a new generation.
- **What is guaranteed.** A copy that has applied a retirement does not see that note alive again, except in two ways: a restore published on its lineage, or an explicit choice by its operator (`layer-sync --rollback`), which leaves the lost retirement in the receipt and in a proposal. Four rules hold it together: a non-publisher does not publish (chapter 5); a new `publisher` restarts from the generation it takes over from, retirements included (chapters 2 and 5); a copy applies only what descends from its base, whatever number it carries (chapter 4); a proposal touching a retired key goes to review (chapter 7).
- **What is not guaranteed.** If all the computers that had applied a retirement are lost, the retirement is lost: the layer restarts from the highest generation left. If the deposit is lost and the operator lets a lagging copy take over while a more advanced one exists, the published layer loses the generations in between: the more advanced copy finds out at its first alignment (`layer_fork`), stays as it is, and with the explicit choice puts its retirements back as a proposal. Copies even further behind, which had never applied that retirement, follow the new branch: on them the note does not come back to life, it had never been retired.
- Alignment applies retirements also to a copy that skipped many generations, including the one in which the retirement happened.
- **Retirement of a note the copy never had.** The copy has no content, but records in its vault the key and the date of the retirement: its export carries the same retirement as the `publisher`, and a `layer-sync` with nothing new answers `up_to_date`. Restoring stays with who has the content; when the note comes back in the layer the copy receives it and forgets the retirement.
- A note that is no longer in the index deletes nothing: removing requires the retirement entry.
- **Deleting** (`purge`) is a distinct act, for what should never have been published: the entry carries key and digest, without content, and every copy that aligns erases the content from every revision. It removes nothing from the history of a git deposit. **[OPEN Q3]**

**Three copies, the `publisher` changes.** A publishes seven generations and retires a note in the fifth; B is at 7; C stopped at 3, where the note is alive. The model [`prova-strati/passaggio.py`](prova-strati/passaggio.py) applies the rules of chapters 2, 4 and 5 to these situations and prints every outcome next to the expected one (exit code 0 if they match). It is a model of the rules, not of the program, and leaves out signatures and deletions; cases L25 and L29–L36 ask the program the same things.

| | Situation | What happens | Case |
|---|---|---|---|
| P1 | A is lost, the deposit is there. C takes over | C at 3: `takeover_behind`. C aligns to 7, takes over, publishes 8. B: `publisher_changed` until it gives `layer-adopt` for C, then applies. The note stays retired on all | L29 |
| P2 | A is lost with the deposit. The operator gets it wrong and restarts from C | C reseeds the deposit from 3, takes over, reaches 8 with the note alive. B, at 7: `layer_fork`, the note stays retired. With `--rollback 8` B moves to C's branch: the retirement is in the receipt and in a proposal, C accepts it, the note is retired from 9 | L30 |
| P3 | A is lost with the deposit. The right way | B, the most advanced, reseeds the deposit at 7 with A's bytes; C aligns, takes over, publishes 8 | L31 |
| P4 | Declared handover from A to C | A publishes 8 naming C, and stops. C, from 3, applies 8 and publishes 9: its first publication ever. B, from 7, applies 9 with no local command. Without the handover manifest in the deposit: `publisher_changed` | L32 |
| P5 | After P1, A comes back, with the folder of the old deposit | On the real deposit: `publish_behind`, then `publisher_changed`. On the old folder A publishes an 8 of its own: B refuses it (`layer_fork`; with `--rollback`, `publisher_changed`). A accepts the takeover: it no longer publishes, leaves its branch by the explicit choice, its retirements become proposals | L33 |
| P6 | After P4, A comes back from a backup of 5 | `publish_behind`; it aligns and recognises its own handover; then `not_publisher`. If it publishes in a new folder, B refuses its branch (`layer_fork`) | L34 |
| P7 | Old folder, same `publisher` | `layer_stale` with both numbers; `--rollback` with the right number applies it and puts the lost retirement in the receipt; a deposit left behind stops publication until it is reseeded | L35 |
| P8 | After P1, A comes back at 7 with a write never published | A accepts the takeover and aligns: the write becomes a proposal, A's copy is read-only | L36 |
| P9 | Altered folders: another computer in the chain without justification; chain different from the manifest; the old one publishing after the handover | `publisher_changed`; `manifest_mismatch`; `publisher_changed`. The copy does not change | L25 |

**Why the first draft contradicted itself.** Publication and alignment were written for a single `publisher` that never changes. "Publishes on top of its own last generation" gave no base to one that had never published. "Higher generation: apply" treated as ordered two branches that are not. `previousIndex` had no rule. The change of `publisher` was one line in chapter 2 and a single case, never followed copy by copy. The fix is the base, the chain and the lineage; the check is the model, to be rerun whenever these chapters change.

## 10. Transport

arco-graph reads and writes **a folder on disk**. How it gets there is not its concern.

| Way | What it needs | Notes |
|---|---|---|
| Folder (shared disk, USB stick) | Nothing | The whole root is copied: a copy missing a file named by the index is refused (`manifest_mismatch`) |
| Git deposit | `conoscenza/** -text` in `.gitattributes` **from the first commit**; whoever launches does fetch and push | Without that line, on Windows the import refuses the files because git changes their line endings. Added later it does not repair existing clones |
| Notice | A few lines of text delivered by any mail system | It only anticipates the alignment |

- **One writer per path.** `conoscenza/` and `outcomes/` are written by the `publisher`; `proposals/<node>/` by that computer. `layer-reseed` rewrites in `conoscenza/` bytes the `publisher` already published: it is not a second author. Two computers never write the same file: the transport has no conflicts to resolve. The contract does not impose the deposit's permissions, but makes them expressible by path.
- One root per layer. A deposit can hold more than one, in different folders.
- **The notice** is the text `layer-publish` returns:

```json
{ "notice": "layer_published", "layer": "hw-intel-b60", "generation": 7, "index": "blake3:4ff785c5…" }
```

  Whoever receives it can pass it to `layer-sync --notice`: if the generation is not higher than the one it has, the command does nothing. The notice carries no content and is not trusted: only what is found in the root counts. arco-graph neither sends nor receives it.
- Without a notice one aligns at intervals: it works, it arrives later.

## 11. Port to the key provider

arco-graph neither generates nor keeps keys. It asks a configured provider for signature and verification, through the process contract `arco-key-provider/1` (a JSON request on stdin, a JSON answer on stdout; the name comes from the arco-vault key design, still under review). It does not import its code; a fake provider is enough for the tests.

| What is signed | Purpose (`purpose`) | Who signs |
|---|---|---|
| The bytes of `layer.json` | `arco-graph/layer-manifest/v1` | The `publisher` |
| The bytes of `proposal.json` | `arco-graph/proposal/v1` | The proposer |
| The bytes of an outcome | `arco-graph/outcome/v1` | The `publisher` |

- The SHA-256 digest of the received bytes is passed, never a value read inside the file, and always together with the purpose. Notes are covered because the manifest carries the index digest.
- **The provider says whether the signature is authentic and from which computer. arco-graph decides whether that computer has the right**: being the expected `publisher`, or a node admitted to propose.
- The manifest of a handover (`layer-handover-<n>.json`) is verified the same way and with the same purpose, and must turn out signed by the `publisher` the chain gives for that generation. The chain is covered because the manifest carries its digest. A takeover has no signature from the old `publisher`: the local command of each copy carries it.
- Signature rule per subscription: `absent`, `optional`, `required`. Once a valid signature has been seen for a layer, that layer moves to `required` and does not go back: removing the signature is not enough to get through.
- A provider outcome other than `valid` is `signature_invalid`, with the provider's reason in the local log. With an expired revocation list: a warning if the signer belongs to the same owner, a refusal if it belongs to another.
- Without a provider the layer works and says so (`identity: "unverified"`, `signature: "absent"`). With the `required` rule, an absent or failing provider is a refusal (`key_provider_unavailable`), never a fallback.
- Between computers of the same owner one may start without signatures (decided by the owner of the project on 23/12): trust comes from who can write to the deposit. With another organisation the subscriber sets `required` from day one: it is a rule of use, not a check the program can make by itself.
- The signature says "from this computer". On a computer where several programs work under the same account, each of them can publish in that computer's name: the contract neither prevents nor hides it.

## 12. Error codes

Every refusal has a stable code and a text, and leaves no half-done writes.

| Code | When |
|---|---|
| `not_subscribed` | The layer is not in the local configuration |
| `already_subscribed` | The layer is already subscribed here, or the vault is the copy of another layer |
| `layer_config` | The request or the local configuration is unsuitable (name, right, vault, folder; `layer-adopt` without `--generation`) |
| `manifest_missing`, `format_unsupported` | `layer.json` is missing (also when publishing or taking over on a folder without a manifest while already having a base), or `layerFormat` or the index format is unknown |
| `layer_mismatch` | The manifest names another layer |
| `manifest_mismatch` | Digest of the index, of a file or of the chain different from the declared one; last chain entry different from the manifest |
| `publisher_changed` | The chain changes `publisher` with neither a declared handover nor a local `layer-adopt`, or after a handover the old one publishes again; the text carries computer and generation, and says whether a consent is there but is expired, already used, or given for another computer or another generation |
| `layer_stale` | Generation lower than the base, on the same lineage; the text carries both numbers |
| `layer_fork` | The offered state neither descends from the base nor precedes it: same generation with another digest, or another branch |
| `layer_read_only` | Direct write to a non-publisher's copy |
| `not_publisher` | Publication from a computer that is not the `publisher` its own copy expects |
| `publish_behind` | The deposit is not at the base of the computer publishing or taking over, but is on the same lineage, or (block G6) the publishing computer's copy no longer has notes or retirements the deposit carries; the text says whether to align or to reseed the deposit |
| `takeover_behind` | `layer-adopt --self` from a copy behind the deposit; the text carries both numbers |
| `rules_changed` | The rules changed after the change was shown: run `layer-rules` without `--confirm` again |
| `key_rule` | Key outside the rule, condition missing or different, key duplicated by case |
| `layer_publisher` | `layer-unsubscribe` run by the publisher of the layer |
| `layer_changed` | The confirmed unsubscribe is no longer the one shown |
| `forbidden_text` | Forbidden text; the error text names note and field, never the content |
| `evidence_missing`, `key_retired`, `proposal_stale` | Reasons for reviewing a proposal |
| `proposer_not_allowed` | Proposal from a node the `publisher` has not admitted |
| `signature_required`, `signature_invalid`, `key_provider_unavailable` | Chapter 11 |
| `vault_busy` | The copy is held by another process that does not offer the operation |

`up_to_date` is not an error.

## 13. What exists and what is missing

Base: published arco-graph 0.15.1 (`main` 8688656). **"Tested O*n*"** means run on 23/12 with `python -I docs/prova-strati/oggi.py <arco-graphd> <new-folder>` on the release's Windows binary (sha256 `4071838c…6cf016b0`): one computer, five configurations acting as copies, a folder as the deposit, about 45 seconds and 1 GB of disk (every import takes a backup). "S0" refers to graph-01's test on 0.15.1 (branch `graph-01/s0-99dc`, `docs/prova-s0-strato-condiviso.md`). "0.15.0" means tested on 23/12 on 0.15.0 and not repeated on 0.15.1: between the two versions a single source file changes, `crates/arco-doc/src/knowledge_apply.rs`, plus one test.

| Topic | What exists | What is missing |
|---|---|---|
| Exchange | Export and import of a folder by key and digest; first import into an empty vault; field search on the arrived note (tested O1). With `--operativo` the exchange repeats in both directions (S0) | Layer name, manifest, subscription |
| Who publishes | Nothing: **any copy exports over the deposit**, and the note another copy had published disappears from the folder (tested O5; S0, point 4) | `publisher`, base, `not_publisher`, `publish_behind` |
| Order | Nothing: an older folder is applied with a successful outcome and rolls back notes and retirements (tested O7; defect E-a1a80128269b) | Generation, chain, lineage, `layer_stale`, `layer_fork` |
| Change of `publisher` | Nothing | Handover, takeover, `layer-reseed`, lost retirements in the receipt. The rules are checked by a model (`passaggio.py`), not by a program; scope and lifetime of the consent (chapter 2) are not in the model, which keeps the consent without limits. **Not tested:** that exporting the same generation from two different copies gives the same bytes, as `layer-reseed` requires |
| Node retirement | `retire-knowledge` and `restore-retired`; the retirement travels as an entry with key, date and state (tested O2) | Reason and generation in the entry |
| Document retirement | Nothing: `unknown key` (tested O3; defect E-a79e4b1d2a54). The field `stato: ritirata` travels and search excludes it (tested O4), but the note stays readable | Retirement and restore of documents |
| Three or more copies | **A lagging copy brings the retired node and the note marked retired back to life, also on the copy that retired them** (tested O6; 0.15.1 release note) | The whole of chapter 9 |
| Extra files | Next to the index: folder refused. In `conoscenza/` or in the root: ignored by the importer and kept by the exporter, also under the names of the chain and of a handover manifest. Extra field in the index: ignored and then lost (tested O5, O8) | Reading the manifest and the chain |
| Proposal | A separate vault exported to a separate folder; import on a waiting branch, which does not touch main; merge or discard with a reason (tested O9; S0) | Choosing notes from the notebook, `proposal.json`, content under review, note-by-note choice, outcome to the proposer: the reason stays in the branch list of whoever discarded (O9) |
| Automatic merge | A new key enters with `merge` (O1) | The routes of chapter 7; mandatory evidence |
| Receipt and backup | One receipt per import with mode, outcome, backup and index digest (tested O10) | Layer and generation in the receipt |
| Write-time checks | For nodes, two keys differing only by case are refused (0.15.0) | For documents they are accepted and stop the export later; a word of 32 or more characters mixing upper case, lower case and digits (real model names) stops the export of the whole layer without naming the note (0.15.0; defect E-72d69a2beb63) |
| Running service | A vault is opened by one process only | With the copy mounted by `arco-graphd stdio`, export and import are refused, and they are not among the MCP methods (S0, point 5; 0.15.0) |
| Git | With `conoscenza/** -text` from the first commit the exchange works in both directions, local deposit (0.15.0) | Without it, with `core.autocrlf=true`: "does not match its blake3" (0.15.0). Remote deposit not tested |
| Signature | Nothing in product code | The whole of chapter 11 |

**What this test does not say:** two real computers, Linux, a remote git deposit, large vaults, two imports at once. The "0.15.0" rows hold for that version.

## 14. How to test it to 100%

**Bench:** one computer, the same binary, **three** separate roots A, B, C (own configuration, copy and notebook), plus D and E for the cases that need a fresh copy; a folder as the deposit and, for L20, a local git deposit. No other product. Only public commands are used and the outcome is checked **on every copy**. "100%" means: every "must" of chapters 2–11 has at least one case, and all pass.

Proposed commands, to be built: `layer-init`, `layer-show`, `layer-subscribe`, `layer-sync`, `layer-publish`, `layer-propose`, `layer-allow`, `layer-review`, `layer-status`, `layer-retire`, `layer-restore`, `layer-purge`, `layer-transfer`, `layer-adopt`, `layer-reseed`; the same as service methods.

**From L29 to L36 the bench always starts like this:** A publishes seven generations and retires a note in the fifth; B is at 7; C stopped at 3, where the note is alive. They are situations P1–P8 of chapter 9; P9 is case L25.

Test tools, outside the product: a **fake key provider** that honours `arco-key-provider/1` (throw-away keys, lives only in the tests).

| Case | What is done | Expected outcome | Chapters |
|---|---|---|---|
| L1 | A creates the layer and publishes; B and C subscribe and align; B searches by condition; D aligns without having subscribed | Generation 1 on all, with `first_sync: true`; the search finds the finding with its fields; D: `not_subscribed` | 2, 3, 4 |
| L2 | B writes directly to the copy | `layer_read_only`, nothing written | 2 |
| L3 | B and C run `layer-publish` | `not_publisher`, deposit unchanged byte for byte | 5 |
| L4 | C skips three generations, then aligns twice | A single step, with layer and starting and resulting generations in the receipt; the second time `up_to_date` with nothing written | 4 |
| L5 | B, at generation 3, receives the folder of generation 1; then with `--rollback 1` | `layer_stale` with "3" and "1", copy unchanged; then applied, with a trace in the receipt | 4 |
| L6 | Same generation with a different digest; manifest with another name; altered index; altered file; file named by the index and absent; folder without a manifest | `layer_fork`; `layer_mismatch`; `manifest_mismatch` three times; `manifest_missing`. Copy unchanged every time | 3, 4 |
| L7 | A version without layers imports a folder with a manifest | Refusal naming the format; nothing applied | 3 |
| L8 | A restores an old backup and publishes; then realigns and publishes | `publish_behind`; then a generation higher than the last | 5 |
| L9 | Finding with an upper-case key; with a missing condition; with a condition different from the field; document with a key duplicated by case | `key_rule` at write time, on that note; the other notes are written | 6 |
| L10 | Real names of models, drivers and engines in a `names` field; the same text in any other field; a secret of known form in a `names` field; an absolute path | Passes; `forbidden_text` with note and field; blocked; blocked | 6 |
| L11 | B proposes a new finding with evidence; A aligns without review; then A reviews it | It enters the next generation; outcome `accepted` with the number; B sees it in the layer; search shows it as not approved before the review and approved after | 7 |
| L12 | B proposes without `log_digest`; proposes a correction of its own note; proposes a retirement | Three `waiting` with the code; the layer does not change | 7 |
| L13 | A examines a proposal of two notes: accepts one, rejects one with a reason | The review shows text and fields; two distinct outcomes; B reads reason and declared name | 7 |
| L14 | The same proposal submitted again; a proposal whose `machine` differs from the proposer | A single outcome; review, not automatic | 7 |
| L15 | A with one card and C with eight measure the opposite under the same declared conditions | Two notes; the search returns both and flags the divergence | 8 |
| L16 | **Three copies.** A retires a finding (document) and publishes; B aligns; C, lagging, tries to publish, then proposes the same key | C: `not_publisher`; proposal `waiting` with `key_retired`; the note stays retired on A, B and, after alignment, on C | 5, 7, 9 |
| L17 | As L16, but C receives the old folder by hand after aligning | `layer_stale`; the note stays retired | 4, 9 |
| L18 | A restores the note; B and C align; search with and without retired notes | Alive on all from the new generation; while retired it appeared only on request | 9 |
| L19 | A deletes (`purge`) a note; B aligns; a generation whose index no longer has a note, with no retirement entry | Content absent from every revision on B; the note absent from the index stays on B | 9 |
| L20 | Local git deposit with and without `.gitattributes`, `core.autocrlf` set to `true` | With: exchange in both directions; without: `manifest_mismatch` | 10 |
| L21 | B and C propose at the same time; A publishes | No file written by two computers; proposals and outcomes survive the publication | 5, 10 |
| L22 | `layer-sync --notice` with an equal generation, a higher one, and a false notice | Nothing; alignment; alignment that finds `up_to_date` | 10 |
| L23 | Fake provider: manifest signed by the `publisher`; by another node; signature with another purpose; one byte changed | Only the first passes: `signature_invalid` for the others | 11 |
| L24 | Rule `optional`: valid signature, then the same folder without a signature; rule `required` with the provider stopped | The second is `signature_required`; `key_provider_unavailable`, no fallback | 11 |
| L25 | Manifest with another `publisher` and a chain without `takeover`, or with a `takeover` nothing justifies; `chain` different from the chain's digest; last chain entry different from the manifest; after an entry with `successor`, one more generation by the old `publisher` | `publisher_changed`; `manifest_mismatch` twice; `publisher_changed`. Copy unchanged every time | 3, 4 |
| L26 | Alignment, proposal and publication with the copy mounted by a running service, also over MCP | Same outcomes as L1, L11 | 4 |
| L27 | A failure halfway through a publication and an alignment (process killed) | No partial write: deposit and copy at the previous state | 5, 12 |
| L28 | Proposal from a node that is not admitted; from an admitted node of another owner, with complete evidence; valid signature with an expired revocation list, of the same and of another owner | Ignored and logged, no published outcome; review, not automatic; warning; refusal | 7, 11 |
| L29 | **`publisher` lost, deposit left (P1).** C: `layer-adopt --self`; `layer-publish`; `layer-sync`; `layer-adopt --self`; `layer-publish`. B: `layer-sync`; `layer-adopt` for C; `layer-sync`. D subscribes and aligns | C: `takeover_behind` with "3" and "7"; `not_publisher`; 7 applied; accepted; generation 8 with `takeover: "adopt"` in the chain. B: `publisher_changed` with C and "8", copy unchanged; then applied. Note retired on B, C and D | 2, 4, 5, 9 |
| L30 | **Takeover from a lagging copy (P2).** Deposit lost. C: `layer-adopt --self` on an empty folder; `layer-reseed`; `layer-adopt --self`; publishes up to 8. B: `layer-adopt` for C, `layer-sync`; then `--rollback 8`. C reviews and publishes; B aligns | C: `manifest_missing`; deposit at 3; accepted. B: `layer_fork`, copy unchanged and note retired; then applied, with `lostRetirements` and `droppedNotes` in the receipt and a `retire` proposal in B's folder. From 9 the note is retired on B and C | 2, 4, 9 |
| L31 | **Deposit lost, the right way (P3).** B: `layer-reseed`. C: `layer-sync`, `layer-adopt --self`, `layer-publish`, then `layer-reseed`. B: `layer-adopt` for C, `layer-sync` | Deposit at 7 with manifest, signature and chain equal byte for byte to those published by A; C at 7, then generation 8; `up_to_date`; note retired on B and C | 2, 5 |
| L32 | **Declared handover (P4).** C, with the `publish` right, publishes before the handover. A: `layer-transfer` to C; `layer-publish`; direct write. C from 3: `layer-sync`, `layer-publish`. B from 7: `layer-sync`. A copy at 7 receives the same folder without `layer-handover-8.json` | `not_publisher`. Generation 8 with `successor`; `not_publisher`; `layer_read_only`. C: 8 applied, then generation 9 with `takeover: "transfer"` and the handover manifest in the deposit. B: 9 applied with no local command. The last one: `publisher_changed` | 2, 3, 4, 5 |
| L33 | **The old one comes back after a takeover (P5).** After L29, A at 7: `layer-publish` and `layer-sync` on the deposit; `layer-publish` on the folder of the old deposit; B receives that folder, also with `--rollback 8`. C publishes 9. A: `layer-adopt` for C, `layer-publish`, `layer-sync`, `--rollback 9` | `publish_behind` saying to align; `publisher_changed`; A publishes an 8 of its own. B: `layer_fork`, then `publisher_changed`; copy unchanged. A: `not_publisher`; `layer_fork`; applied, with the retirements only A had in the receipt and as proposals | 2, 4, 5, 9 |
| L34 | **The old one comes back after a handover (P6).** After L32, A is restored from a backup of 5: `layer-publish`, `layer-sync`, `layer-publish`. Then, from the same backup, it publishes in a new folder: `layer-publish`, `layer-reseed`, five publications; B receives that folder | `publish_behind`; 9 applied; `not_publisher`. In the new folder: `manifest_missing`, then A's branch reaches 10; B, at 9: `layer_fork`, note still retired | 2, 4, 5 |
| L35 | **Old folder and old deposit (P7).** B at 7 receives the folder of 3; `--rollback 2`; `--rollback 3`; then it aligns to the real deposit. C at 3: `layer-reseed` on the deposit at 7. A publishes on a deposit left at 3; `layer-reseed`; `layer-publish` | `layer_stale` with "7" and "3", twice; applied, with the retirement in `lostRetirements`; back at 7, note retired. `layer_stale`, deposit unchanged. `publish_behind` saying to reseed the deposit; deposit at 7; generation 8 | 4, 5, 9 |
| L36 | **Unpublished writes (P8).** After L29, A at 7 has a retirement written and never published: `layer-adopt` for C, `layer-sync`; direct write. C reviews and publishes; A and B align | 8 applied; the retirement is a proposal in A's folder; `layer_read_only`. From 9 the retirement is in the layer, on A, B and C | 2, 4 |
| L37 | **Expired consent.** As L29 up to C's generation 8; B is at 7. B: `layer-adopt` for C with `--generation 8`; `layer-show`; the lifetime passes (in a test: `expiresAt` moved to the past in the local state); `layer-sync`; `layer-adopt` again; `layer-sync`. D, at 7, with `adopt_consent_hours` set to 48: `layer-adopt` for C, `layer-show` | The consent is shown, expiring 24 hours after the command; `publisher_changed` with C and "8", the text says the consent has expired, copy unchanged; then 8 applied. On D the expiry is at 48 hours | 2, 4 |
| L38 | **Consent already used.** After L29: `layer-show` on B. C hands the layer over to D (`layer-transfer`, generation 9), D publishes 10, B aligns. D is lost: C aligns, `layer-adopt --self`, publishes 11. B: `layer-sync` | After 8 the state of B has no consent any more. At the end `publisher_changed` with C and "11", copy unchanged: the consent once given for C does not cover a second takeover | 2, 4 |
| L39 | **Consent for another computer.** As L37, but B: `layer-adopt` for D with `--generation 8`; `layer-sync`; `layer-show` | `publisher_changed` with C and "8", copy unchanged; the consent for D is still in the state, unused | 2, 4 |
| L40 | **Consent for another generation.** As L37, but B: `layer-adopt` for C with `--generation 9`; `layer-sync`. C publishes 9; B: `layer-sync`. Then B: `layer-adopt` for C without a number | `publisher_changed` with C and "8" both times, copy unchanged: the chain changes `publisher` at 8, not at 9. Without a number: `layer_config`, and the earlier consent stays as it was | 2, 4 |

In cases L29 to L36, "`layer-adopt` for C" is read with `--generation` and the number of the first generation published by C.

**From each obligation to its case.** When a "must" is added, its row is added here.

| Chapter | Obligation | Cases |
|---|---|---|
| 2 | A non-publisher's copy refuses direct writes | L2 |
| 2 | The `publisher` changes only by declared handover or local command | L25, L29, L32 |
| 2 | Only a copy at the deposit's generation takes over; if the deposit is lost it is reseeded from the most advanced copy | L29, L30, L31 |
| 2 | The consent to a takeover holds for one computer and one generation, once only, and expires (24 hours, a parameter) | L37, L38, L39, L40 |
| 2 | The old `publisher` coming back does not publish over the new one | L33, L34 |
| 3 | Manifest not matching the index or the files: refusal | L6 |
| 3 | Chain consistent with the manifest and covered by its digest | L25 |
| 3 | A version without layers refuses the folder and says so | L7 |
| 4 | Subscription, first import declared in the outcome, local state of the last generation | L1 |
| 4 | Folder without a manifest or of another layer: refusal | L6 |
| 4 | The receipt carries layer and generations | L4, L5 |
| 4 | Lower generation refused with both numbers; going back only explicit and traced | L5, L17 |
| 4 | Same generation with another digest: refusal | L6 |
| 4 | The state is applied in one step; repeating changes nothing | L4 |
| 4 | Only what descends from the base is applied, whatever number it carries | L30, L33, L34 |
| 4 | A change of `publisher` gets in only if justified; after a handover the successor publishes | L25, L29, L32 |
| 4 | Change of branch only explicit, with the lost retirements in the receipt and as a proposal | L30, L33, L35 |
| 4 | The unpublished writes of a former `publisher` become a proposal | L36 |
| 4 | It works with the copy mounted by a running service | L26 |
| 5 | Only the `publisher` publishes, and no byte is written by the others | L3, L16 |
| 5 | One publishes only on top of one's own base; a new `publisher` restarts from the generation it takes over from | L8, L29, L32, L35 |
| 5 | `layer-reseed` rewrites the same bytes, only on an empty folder or one the copy descends from | L31, L35 |
| 5 | Publication does not touch proposals and outcomes; no half-done writes | L21, L27 |
| 6 | Key and conditions checked at write time, on that note only | L9 |
| 6 | Proper names pass; secrets stay blocked; the error names note and field | L10 |
| 7 | New finding with evidence: automatic, with an outcome; approved only after review, and search shows it | L11 |
| 7 | Without evidence, corrections, retirements: review | L12 |
| 7 | The review shows the content and decides note by note | L13 |
| 7 | Outcome to the proposer for every key, with the reason; repeated proposal without a duplicate | L13, L14 |
| 7 | Only admitted nodes propose; another owner always goes to review | L28 |
| 8 | Two opposite measurements both stay and search says so | L15 |
| 9 | Retirement applies to documents, travels, does not come back | L16, L17 |
| 9 | A copy that applied a retirement does not see the note alive again without a restore or an explicit choice, even when the `publisher` changes | L29, L30, L33, L34 |
| 9 | Restore only by the `publisher`; retired notes visible only on request | L18 |
| 9 | Deletion distinct from retirement; a note absent from the index is not deleted | L19 |
| 10 | One writer per path | L21 |
| 10 | The notice anticipates and is not trusted | L22 |
| 10 | Git with protected line endings | L20 |
| 11 | Signature per purpose on the received bytes; arco-graph decides the right | L23 |
| 11 | The signature rule does not go back; no fallback | L24 |
| 11 | Expired revocation list: warning or refusal depending on the owner | L28 |

**What this bench does not test:** two real computers and real networks, Linux, a remote git deposit with its permissions, real keys, large vaults. They are later tests and are not inferred from this one.

## 15. Work blocks

Each block is meant to fit in **60 minutes at most**, test included. The ceiling is a cutting constraint, not a measurement: if a block does not fit, it is split.

| Block | Content | After | Test |
|---|---|---|---|
| G1 | Retirement and restore of a document, as an entry that travels (E-a79e4b1d2a54) | — | O3 and O4 change; L18 in part |
| G2 | Write-time checks: key, case, forbidden text with note and field (E-72d69a2beb63) | — | L9, L10 in part |
| G3 | Manifest `layer.json` and chain `layer-chain.json`: writing, reading, digests, index format | — | L6, L7, L25 in part |
| G4 | `layer-init`, `layer-subscribe`, `layer-show`: local state of the subscription | G3 | L1 |
| G5 | `layer-sync`: the table of chapter 4, generation, lineage, explicit rollback (closes E-a1a80128269b) | G4 | L4, L5, L17, L25 |
| G6 | `layer-publish`: `not_publisher`, base, `publish_behind`, notice, all-or-nothing write | G4 | L3, L8, L27 |
| G7 | Read-only copy for non-publishers | G4 | L2 |
| G8 | Finding format: conditions from the manifest, evidence, `names` fields | G2, G3 | L9, L10 |
| G9 | `layer-propose` and `proposal.json`: choosing notes from the notebook | G4, G8 | L11 in part, L21 |
| G10 | Examining proposals: routes of chapter 7, automatic; list of who may propose | G5, G9 | L11, L12, L14, L28 in part |
| G11 | Review with content, note by note; `outcomes`; `layer-status` | G10 | L13 |
| G12 | Retirement with generation and reason; retired key in proposals; three copies | G1, G5, G10 | L16, L18 |
| G13 | `purge` that travels | G12 | L19 |
| G14 | The same operations from the running service and over MCP | G5, G6, G9 | L26 |
| G15 | Divergence flagged by search | G8 | L15 |
| G16 | Port `arco-key-provider/1`, fake provider, signature rule | G3 | L23, L24, L28 |
| G17 | Declared handover: `layer-transfer`, `successor`, handover manifest; with the signature after G16 | G5, G6 | L32, L34 |
| G18 | Full bench L1–L36 on Windows, with local git | all, G20 included | L1–L36 |
| G19 | The same bench on Linux, and between two real computers with a remote deposit | G18 | L1–L36 |
| G20 | Takeover: `layer-adopt` in both forms, consent with scope and lifetime, `layer-reseed`, lost retirements and unpublished writes as proposals | G5, G6, G9, G12 | L29, L30, L31, L33, L35, L36, L37, L38, L39, L40 |

G1 and G2 do not depend on the layer and are defects already open: they can start at once. **G3–G6 close the three-copy limit** as long as the `publisher` stays the same, and come before any use between more than two computers. **G17 and G20 close it when the `publisher` changes**: until then a `publisher` is not replaced, and if it is lost the layer is recreated. G14 carries the largest unknown: today a vault belongs to one process and the exchange commands do not go through the service.

## 16. Open choices for the owner of the project

None is decided by this document. Already decided, on 23/12: new findings with evidence are automatic, corrections and retirements go to review; starting without signatures between the owner's computers; a dedicated private deposit. Not an open choice, but the owner of the project can change it: scope and lifetime of the `layer-adopt` consent (chapter 2), decided by coord-01 on 23/12 as a technical choice.

| | Question | Cautious behaviour meanwhile |
|---|---|---|
| Q1 | If the publishing computer is off, do new findings wait, or do the other copies read them as "waiting"? | They wait |
| Q2 | Which computer is the `publisher` of each layer? Who approves is decided; the program recognises a computer | No layer between more than two computers until it is written. A `publisher` is decommissioned with `layer-transfer`, not by switching it off |
| Q3 | A deleted note stays in the history of the git deposit: is that enough, or must the deposit be rebuilt? | Private deposit; the leaked secret is changed |
| Q4 | Who fixes the conditions of a hardware layer | Whoever follows the domain; the manifest declares them |
