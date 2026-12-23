#!/usr/bin/env python3
"""Che cosa fa OGGI arco-graphd con uno strato condiviso fra tre copie (casi O1-O10 del contratto degli strati).

Uso:  python -I docs/prova-strati/oggi.py <arco-graphd> <cartella-nuova>

Un solo computer, dati inventati, nessun altro prodotto. Ogni chiamata passa dalla riga di comando vera
(`arco-graphd cli`). Lo script descrive il comportamento di oggi, difetti compresi: esce con 0 se ogni
osservazione coincide con quella scritta nel capitolo 13 del contratto. Quando un difetto viene corretto,
il caso corrispondente diventa «DIVERSO» e il capitolo 13 va aggiornato.

What arco-graphd does TODAY with a layer shared by three copies (cases O1-O10 of the layers contract).
One computer, invented data, no other product; exits 0 when every observation matches chapter 13.
"""
import base64, json, os, shutil, subprocess, sys, time

if hasattr(sys.stdout, "reconfigure"):
    sys.stdout.reconfigure(encoding="utf-8")
if len(sys.argv) != 3:
    raise SystemExit(__doc__)
EXE = os.path.abspath(sys.argv[1])
WORK = os.path.abspath(sys.argv[2])
if os.path.exists(WORK):
    raise SystemExit("la cartella esiste già / the folder already exists: " + WORK)
os.makedirs(WORK)
P = "hw-intel-b60"
N1 = P + ":nota/attenzione-sycl"
D1 = "b60-x1-drv1-m1-sycl-qwen-win-da-pca"
DB = "b60-x1-drv1-m5-sycl-qwen-win-da-pcb"
D3 = "b60-x8-drv2-m1-sycl-qwen-lin-da-pcc"
F = {"scheda": "b60", "schede": "1", "driver": "drv1", "motore": "m1", "modo": "sycl",
     "macchina": "pca", "tps": "45", "stato": "valida"}
DIVERSI = []


def config(m, extra=()):
    os.makedirs(os.path.join(WORK, m))
    s = {"write": True, "manage": True, "all_scopes": True,
         "context": {"max_ring": "Operational", "allowed_scopes": [0]}}
    shared = {"durability": "buffer", "create": True, "shared_zone": True, "main_branch_ring": "Operational"}
    vaults = {"strato": dict(shared, path="vault-strato"),
              "quaderno": {"path": "vault-quaderno", "durability": "buffer", "create": True,
                           "main_branch_ring": "Operational"}}
    for e in extra:
        vaults[e] = dict(shared, path="vault-" + e)
    cfg = {"vaults": vaults, "sessions": {"io": {"vaults": {v: dict(s) for v in vaults}}}}
    with open(os.path.join(WORK, m, "config.json"), "w") as f:
        json.dump(cfg, f)


def run(m, *args):
    p = subprocess.run([EXE, "cli", "config.json", "io", *args], cwd=os.path.join(WORK, m),
                       capture_output=True, text=True, encoding="utf-8", timeout=300)
    return p.returncode, (p.stdout.strip() or p.stderr.strip())


def call(m, method, data):
    rc, out = run(m, "call", method, json.dumps(data))
    try:
        return rc, json.loads(out)
    except ValueError:
        return rc, out


def doc(m, name, text, fields, vault="strato"):
    d = {"key": "scoperta/" + name, "title": name, "original_base64": base64.b64encode(text.encode()).decode(),
         "ring": "Operational", "scope": 0,
         "segments": [{"text": text, "location": {"Lines": {"first": 1, "last": 1}}}], "claims": [],
         "subject": {"kind": "scoperta", "name": name}, "fields": fields}
    rc, out = call(m, "corpus_import", {"vault": vault, "document": d})
    assert rc == 0, out


def node(m, key, text):
    n = {"kind": "nota", "original": list(text.encode()), "access_ring": "Operational", "scope_id": 0,
         "status": "Inferred", "horizon": 9, "key": key}
    rc, out = call(m, "graph_put_batch", {"vault": "strato", "branch": 0, "batch": {"nodes": [n], "edges": []}})
    assert rc == 0, out


def publish(m, deposit, vault="strato"):
    rc, out = run(m, "export-conoscenza", vault, os.path.join(WORK, deposit), "--operativo", "quaderno")
    assert rc == 0, out


def take(m, deposit, mode):
    """importa; restituisce (uscita, {nome: esito}, risposta)"""
    rc, out = run(m, "import-conoscenza", "strato", os.path.join(WORK, deposit), "--operativo", "quaderno",
                  "--mode", mode)
    found = {}
    try:
        j = json.loads(out)
    except ValueError:
        return rc, found, out

    def walk(x):
        if isinstance(x, dict):
            k, e = x.get("chiave"), x.get("esito")
            if isinstance(k, str) and isinstance(e, str):
                found[k.split("/")[-1]] = e
            for v in x.values():
                walk(v)
        elif isinstance(x, list):
            for v in x:
                walk(v)
    walk(j)
    return rc, found, j


def findings(m, where=None):
    q = {"vault": "strato", "kind": "scoperta", "fields": ["stato", "tps"]}
    if where:
        q["where"] = where
    rc, j = call(m, "corpus_select", q)
    return {e["name"]: e["sources"][0]["fields"].get("stato") for e in j.get("entities", [])}


def alive(m):
    rc, j = call(m, "graph_get_node", {"vault": "strato", "key": N1})
    return bool(isinstance(j, dict) and j.get("node"))


def files(deposit):
    out = []
    base = os.path.join(WORK, deposit)
    for dp, _, fs in os.walk(base):
        for f in fs:
            out.append(os.path.relpath(os.path.join(dp, f), base).replace("\\", "/"))
    return sorted(out)


def write(deposit, rel, text):
    p = os.path.join(WORK, deposit, rel)
    os.makedirs(os.path.dirname(p), exist_ok=True)
    with open(p, "w", encoding="utf-8", newline="\n") as f:
        f.write(text)


def see(case, what, observed, today):
    """today: il comportamento di oggi scritto nel capitolo 13"""
    same = observed == today
    if not same:
        DIVERSI.append(case)
    print(f"{case} {'come nel capitolo 13' if same else 'DIVERSO'} | {what} | osservato: {json.dumps(observed, ensure_ascii=False)}")


v = subprocess.run([EXE, "--version"], capture_output=True, text=True).stdout.strip()
print("binario / binary:", v, "|", time.strftime("%Y-%m-%d %H:%M:%S"))
for m in ("A", "C", "D", "E"):
    config(m)
config("B", extra=("proposte",))
INDEX = "conoscenza/arco/indice.json"

# --- generazione 1: A pubblica, B e C si iscrivono
rc, j = call("A", "vault_set_project", {"vault": "strato", "project": P}); assert rc == 0, j
doc("A", D1, "m1 con sycl: 45 token/s su una b60", F)
node("A", N1, "con sycl la gestione dell'attenzione X va spenta")
publish("A", "deposito")
shutil.copytree(os.path.join(WORK, "deposito"), os.path.join(WORK, "deposito-gen1"))
rcb, eb, _ = take("B", "deposito", "merge")
rcc, ec, _ = take("C", "deposito", "merge")
see("O1", "prima importazione in un vault vuoto: B e C ricevono documento e nodo; B cerca per campo",
    [rcb, eb.get(D1), eb.get("attenzione-sycl"), rcc, findings("B", {"field": "scheda", "equals": "b60"})],
    [0, "nuovo", "nuovo", 0, {D1: "valida"}])

# --- generazione 2: A ritira il nodo, prova a ritirare il documento, lo segna ritirato nel campo
rc_n, _ = run("A", "retire-knowledge", "strato", N1)
rc_d, out_d = run("A", "retire-knowledge", "strato", P + ":documento/scoperta/" + D1)
see("O3", "retire-knowledge su un documento con campi", [rc_d, "unknown key" in out_d], [1, True])
doc("A", D1, "m1 con sycl: 45 token/s su una b60", dict(F, stato="ritirata"))
publish("A", "deposito")
shutil.copytree(os.path.join(WORK, "deposito"), os.path.join(WORK, "deposito-gen2"))
rcb, eb, _ = take("B", "deposito", "merge")
with open(os.path.join(WORK, "deposito", "conoscenza", "arco", "nota", "attenzione-sycl.json"), encoding="utf-8") as f:
    voce = json.load(f)
see("O2", "il ritiro di un nodo viaggia come voce con chiave, data e stato: dopo l'importazione B non lo legge più",
    [rc_n, rcb, eb.get("attenzione-sycl"), alive("A"), alive("B"), sorted(voce.keys()), voce.get("stato")],
    [0, 0, "cambiato_nel_file", False, False, ["chiave", "quando", "stato"], "ritirata"])
see("O4", "il campo stato=ritirata viaggia e la ricerca lo esclude con «not»",
    [findings("B"), findings("B", {"not": {"field": "stato", "equals": "ritirata"}})], [{D1: "ritirata"}, {}])

# --- B pubblica una nota sua; A importa (da qui A ha una base di confronto)
doc("B", DB, "m5: 50 token/s", dict(F, motore="m5", macchina="pcb", tps="50"))
publish("B", "deposito")
rca, ea, _ = take("A", "deposito", "merge")
assert rca == 0 and ea.get(DB) == "nuovo", ea

# --- la terza copia, ferma alla generazione 1, pubblica
for rel in ("layer.json", ".gitattributes", "conoscenza/layer.json", "conoscenza/layer-chain.json",
            "conoscenza/layer-handover-7.json"):
    write("deposito", rel, '{"layer":"hw-intel-b60","generation":3}\n')
with open(os.path.join(WORK, "deposito", INDEX), encoding="utf-8") as f:
    idx = json.load(f)
idx["generazione"] = 3
write("deposito", INDEX, json.dumps(idx, ensure_ascii=False))
doc("C", D3, "m1 con sycl: 30 token/s su otto b60", dict(F, schede="8", driver="drv2", macchina="pcc", tps="30"))
publish("C", "deposito")
after = files("deposito")
with open(os.path.join(WORK, "deposito", INDEX), encoding="utf-8") as f:
    idx = json.load(f)
see("O5", "una copia rimasta indietro pubblica: niente la ferma; la nota di B sparisce dal deposito; "
    "i file fuori da conoscenza/arco restano; il campo in più dell'indice si perde",
    [any(DB in f for f in after), "layer.json" in after, ".gitattributes" in after,
     "conoscenza/layer.json" in after, "conoscenza/layer-chain.json" in after,
     "conoscenza/layer-handover-7.json" in after, "generazione" in idx],
    [False, True, True, True, True, True, False])
rca, ea, _ = take("A", "deposito", "merge")
see("O6", "tre copie: A, che aveva ritirato, importa la cartella di C: il nodo ritirato torna vivo e "
    "il documento torna «valida», con esito riuscito",
    [rca, ea.get("attenzione-sycl"), ea.get(D1), alive("A"), findings("A").get(D1)],
    [0, "cambiato_nel_file", "cambiato_nel_file", True, "valida"])

# --- cartella vecchia
rc2, _, _ = take("D", "deposito-gen2", "merge")
rc1, e1, _ = take("D", "deposito-gen1", "merge")
see("O7", "una cartella pubblicata prima di quella già importata viene applicata senza avviso",
    [rc2, rc1, e1.get(D1), findings("D").get(D1), alive("D")], [0, 0, "cambiato_nel_file", "valida", True])

# --- dove può stare un file in più
out = []
for rel in ("conoscenza/arco/layer.json", "conoscenza/layer.json", "conoscenza/layer-chain.json",
            "conoscenza/layer-handover-7.json", "layer.json", "layer.sig"):
    name = "extra-" + rel.replace("/", "_")
    shutil.copytree(os.path.join(WORK, "deposito-gen2"), os.path.join(WORK, name))
    write(name, rel, '{"layer":"hw-intel-b60","generation":2}\n')
    rc, _, resp = take("E", name, "preview")
    out.append([rel, rc, isinstance(resp, str) and "does not name" in resp])
shutil.copytree(os.path.join(WORK, "deposito-gen2"), os.path.join(WORK, "extra-campo"))
with open(os.path.join(WORK, "extra-campo", INDEX), encoding="utf-8") as f:
    idx = json.load(f)
idx["generazione"] = 2
write("extra-campo", INDEX, json.dumps(idx, ensure_ascii=False))
rc, _, _ = take("E", "extra-campo", "preview")
out.append(["campo nell'indice", rc, False])
see("O8", "file accanto all'indice: rifiutato; in conoscenza/ o nella radice: ignorato; "
    "campo sconosciuto nell'indice: ignorato", out,
    [["conoscenza/arco/layer.json", 1, True], ["conoscenza/layer.json", 0, False],
     ["conoscenza/layer-chain.json", 0, False], ["conoscenza/layer-handover-7.json", 0, False], ["layer.json", 0, False],
     ["layer.sig", 0, False], ["campo nell'indice", 0, False]])

# --- proposta da un vault a parte, respinta con un motivo
rc, j = call("B", "vault_set_project", {"vault": "proposte", "project": P}); assert rc == 0, j
doc("B", "b60-x1-drv1-m3-sycl-qwen-win-da-pcb", "m3: 47 token/s", dict(F, motore="m3", macchina="pcb", tps="47"),
    vault="proposte")
doc("B", "b60-x1-drv1-m4-sycl-qwen-win-da-pcb", "m4: 12 token/s", dict(F, motore="m4", macchina="pcb", tps="12"),
    vault="proposte")
rc, o = run("B", "export-conoscenza", "proposte", os.path.join(WORK, "proposta-b")); assert rc == 0, o
before = files("proposta-b")
prima = findings("A")
rc, ep, resp = take("A", "proposta-b", "branch")
ramo = resp.get("ramo_attesa") if isinstance(resp, dict) else None
rcd, _ = call("A", "branch_control", {"vault": "strato", "action": "discard", "branch": ramo,
                                      "outcome": "m4: manca il registro della prova"})
rcl, rami = call("A", "branch_control", {"vault": "strato", "action": "list"})
mine = [b for b in rami if b.get("branch_id") == ramo] if isinstance(rami, list) else []
see("O9", "proposta: va su un ramo in attesa, main non cambia; si respinge il ramo intero; "
    "il motivo resta nell'elenco dei rami del proprietario, accanto alla proposta non torna niente",
    [rc, sorted(set(ep.values())), ramo is not None, rcd, findings("A") == prima,
     mine[0].get("state") if mine else None, mine[0].get("outcome_note") if mine else None,
     files("proposta-b") == before],
    [0, ["nuovo"], True, 0, True, "Discarded", "m4: manca il registro della prova", True])

# --- ricevuta
rd = os.path.join(WORK, "A", "receipts", "strato")
last = sorted(os.listdir(rd))[-1]
with open(os.path.join(rd, last), encoding="utf-8") as f:
    rj = json.load(f)
see("O10", "ogni importazione lascia una ricevuta con modo, esito, backup e impronta dell'indice; "
    "non c'è un numero di generazione",
    [sorted(rj.keys()), "index_blake3" in rj.get("source", {}), "generation" in json.dumps(rj)],
    [["applied", "backup", "choices", "mode", "source", "waiting_branch"], True, False])

print("fine / end:", time.strftime("%H:%M:%S"), "| casi diversi dal capitolo 13:", DIVERSI or "nessuno")
sys.exit(1 if DIVERSI else 0)
