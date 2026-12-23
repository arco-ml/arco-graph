#!/usr/bin/env python3
"""Passaggio del publisher con tre copie: modello delle REGOLE del contratto.

Uso:  python -I docs/prova-strati/passaggio.py

Non usa arco-graphd: i comandi layer-* non esistono ancora. E' un modello in
memoria delle regole dei capitoli 2, 4, 5 e 9 di contratto-strati-distribuiti.md,
scritto per controllare che non si contraddicano quando le copie sono tre e il
publisher cambia. Ogni riga stampata dice lo scenario, il comando, l'esito del
modello e quello atteso dal contratto. Uscita 0 se coincidono tutti.

Che cosa NON e': una prova del programma. Le firme non sono modellate (la prova
di un passaggio e' la presenza del manifesto del vecchio publisher). I casi
L25 e L29-L36 del capitolo 14 chiedono le stesse cose al programma vero.

EN: an in-memory model of the publisher hand-over rules (chapters 2, 4, 5, 9),
three copies, no arco-graphd involved. Exit code 0 when every outcome matches.
"""
import copy
import hashlib
import json
import sys

ALIVE, RETIRED = "viva", "ritirata"


def index_of(state):
    """Impronta dello stato: sta al posto dell'impronta di indice.json."""
    raw = json.dumps(sorted(state.items())).encode()
    return "h:" + hashlib.sha256(raw).hexdigest()[:12]


def entry(chain, generation):
    for e in chain:
        if e["generation"] == generation:
            return e
    return None


class Deposit:
    """La radice dello strato: conoscenza/ (folder) e proposals/."""

    def __init__(self):
        self.folder = None      # None: radice senza manifesto
        self.proposals = []     # (nodo, azione, chiave)


class Copy:
    def __init__(self, name):
        self.name = name
        self.subscribed = False
        self.right = None       # read | propose | publish
        self.expected = None    # il publisher atteso per la prossima generazione
        self.base = None        # (generazione, impronta) applicata o pubblicata per ultima
        self.chain = []         # layer-chain.json come ricevuto
        self.manifest = None    # layer.json come ricevuto
        self.handover = {}      # conoscenza/handover/<T>/ come ricevuto
        self.state = {}
        self.adopted = set()    # layer-adopt <strato> <computer>
        self.takeover = None    # da scrivere nella prossima voce di catena
        self.unpublished = []   # scritture del publisher non ancora pubblicate
        self.receipts = []

    def is_publisher(self):
        return self.right == "publish" and self.expected == self.name


def subscribe(c, right):
    c.subscribed, c.right = True, right
    return "ok"


def layer_init(c):
    c.subscribed, c.right, c.expected = True, "publish", c.name
    return "ok"


def write(c, key, status):
    """Scrittura diretta nella copia dello strato."""
    if not c.is_publisher():
        return "layer_read_only"
    action = "retire" if status == RETIRED else ("restore" if key in c.state else "add")
    c.state[key] = status
    c.unpublished.append((action, key))
    return "ok"


def _take(c, dep, kind):
    """Applica lo stato della radice alla copia. Prima salva cio' che andrebbe perso."""
    f = dep.folder
    m = f["manifest"]
    lost = [k for k, v in sorted(c.state.items()) if v == RETIRED and f["state"].get(k) != RETIRED]
    receipt = {"kind": kind, "from": c.base[0] if c.base else None, "to": m["generation"]}
    mine = []
    if kind == "rollback":
        receipt["lostRetirements"] = lost
        receipt["droppedNotes"] = [k for k in sorted(c.state) if k not in f["state"]]
        if c.right in ("propose", "publish"):
            mine += [(c.name, "retire", k) for k in lost]
    if c.unpublished:
        mine += [(c.name, a, k) for a, k in c.unpublished]
        receipt["unpublishedProposed"] = len(c.unpublished)
        c.unpublished = []
    for proposal in mine:
        if proposal not in dep.proposals:
            dep.proposals.append(proposal)
    c.state = copy.deepcopy(f["state"])
    c.chain = copy.deepcopy(f["chain"])
    c.manifest = copy.deepcopy(m)
    c.handover = copy.deepcopy(f["handover"])
    c.base = (m["generation"], m["index"])
    c.expected = m.get("successor") or m["publisher"]
    if m.get("successor") == c.name:
        c.takeover = "transfer"
    c.receipts.append(receipt)


def sync(c, dep, rollback=None):
    """layer-sync: la tabella del capitolo 4, nello stesso ordine."""
    if not c.subscribed:
        return "not_subscribed"
    f = dep.folder
    if f is None:
        return "manifest_missing"
    m = f["manifest"]
    G, I, q = m["generation"], m["index"], m["publisher"]
    last = f["chain"][-1]
    if index_of(f["state"]) != I or (last["generation"], last["index"], last["publisher"]) != (G, I, q):
        return "manifest_mismatch"
    if c.base is None:
        _take(c, dep, "first_sync")
        return "applied first_sync"
    g, i = c.base
    if (G, I) == (g, i):
        return "up_to_date"
    mine, offered = entry(c.chain, g), entry(f["chain"], g)
    descends = (G > g and offered is not None and offered["index"] == i
                and offered["publisher"] == mine["publisher"])
    if not descends:
        own = entry(c.chain, G)
        ancestor = G < g and own is not None and own["index"] == I and own["publisher"] == q
        code = "layer_stale %d>%d" % (g, G) if ancestor else "layer_fork"
        if rollback != G:
            return code
        if not ancestor and q != c.expected and q not in c.adopted:
            return "publisher_changed %s" % q
        expected = c.expected
        _take(c, dep, "rollback")
        if ancestor:
            c.expected = expected   # tornare indietro non cambia chi pubblica oggi
        return "applied rollback"
    prev = offered
    for e in f["chain"]:
        if e["generation"] <= g:
            continue
        named = prev.get("successor")
        if e["publisher"] != prev["publisher"]:
            h = f["handover"].get(prev["generation"])
            declared = (named == e["publisher"] and e.get("takeover") == "transfer"
                        and h is not None and h["successor"] == e["publisher"]
                        and h["index"] == prev["index"] and h["publisher"] == prev["publisher"])
            adopted = e.get("takeover") == "adopt" and e["publisher"] in c.adopted
            if not (declared or adopted):
                return "publisher_changed %s@%d" % (e["publisher"], e["generation"])
        elif named:
            return "publisher_changed %s@%d" % (e["publisher"], e["generation"])
        prev = e
    _take(c, dep, "sync")
    return "applied %d" % G


def _position(c, dep):
    """Dove sta la radice rispetto alla base della copia."""
    m = dep.folder["manifest"]
    G, I = m["generation"], m["index"]
    g, i = c.base
    if (G, I) == (g, i):
        return "same"
    offered, own = entry(dep.folder["chain"], g), entry(c.chain, G)
    if G > g and offered is not None and offered["index"] == i:
        return "ahead"      # la radice discende dalla copia
    if G < g and own is not None and own["index"] == I:
        return "behind"     # la copia discende dalla radice
    return "fork"


def publish(c, dep, successor=None):
    """layer-publish, e layer-transfer quando c'e' il successore."""
    if not c.is_publisher():
        return "not_publisher"
    if dep.folder is None:
        if c.base is not None:
            return "manifest_missing"       # rimedio: layer-reseed
        generation, handover = 1, {}
    else:
        where = _position(c, dep)
        if where == "ahead":
            return "publish_behind sync"
        if where == "behind":
            return "publish_behind reseed"
        if where == "fork":
            return "layer_fork"
        generation, handover = c.base[0] + 1, copy.deepcopy(c.handover)
    e = {"generation": generation, "index": index_of(c.state), "publisher": c.name}
    if c.takeover:
        e["takeover"] = c.takeover
        if c.takeover == "transfer":
            handover[c.base[0]] = copy.deepcopy(c.manifest)
        c.takeover = None
    if successor:
        e["successor"] = successor
    chain = copy.deepcopy(c.chain) + [e]
    manifest = {"publisher": c.name, "generation": generation, "index": e["index"]}
    if successor:
        manifest["successor"] = successor
    dep.folder = {"manifest": manifest, "chain": chain, "handover": handover,
                  "state": copy.deepcopy(c.state)}
    c.chain, c.manifest, c.handover = copy.deepcopy(chain), copy.deepcopy(manifest), handover
    c.base, c.unpublished = (generation, e["index"]), []
    if successor:
        c.expected = successor
    return "published %d" % generation


def transfer(c, dep, successor):
    return publish(c, dep, successor=successor)


def adopt_self(c, dep):
    """layer-adopt <strato> --self: prendere il posto di un publisher perso."""
    if not c.subscribed or c.base is None:
        return "not_subscribed"
    if dep.folder is None:
        return "manifest_missing"
    where = _position(c, dep)
    if where == "ahead":
        return "takeover_behind %d<%d" % (c.base[0], dep.folder["manifest"]["generation"])
    if where == "behind":
        return "publish_behind reseed"
    if where == "fork":
        return "layer_fork"
    c.right, c.expected, c.takeover = "publish", c.name, "adopt"
    return "ok"


def adopt(c, who):
    """layer-adopt <strato> <computer>: accettare chi e' subentrato senza passaggio."""
    c.adopted.add(who)
    if c.expected == c.name:
        c.expected = who        # chi era publisher smette di esserlo
    return "ok"


def reseed(c, dep):
    """layer-reseed: riportare nella radice la generazione che la copia ha, byte per byte."""
    if not c.subscribed or c.base is None:
        return "not_subscribed"
    if dep.folder is not None:
        where = _position(c, dep)
        if where == "same":
            return "up_to_date"
        if where != "behind":
            return "layer_fork" if where == "fork" else "layer_stale"
    dep.folder = {"manifest": copy.deepcopy(c.manifest), "chain": copy.deepcopy(c.chain),
                  "handover": copy.deepcopy(c.handover), "state": copy.deepcopy(c.state)}
    return "reseeded %d" % c.base[0]


def accept_all(c, dep):
    """layer-review: il publisher accetta le proposte in attesa."""
    if not c.is_publisher():
        return "not_publisher"
    n = len(dep.proposals)
    for _node, action, key in dep.proposals:
        c.state[key] = RETIRED if action == "retire" else ALIVE
        c.unpublished.append((action, key))
    dep.proposals = []
    return "accepted %d" % n


# ---------------------------------------------------------------- scenari

FAILED = []
LINES = 0


def see(case, what, observed, expected):
    global LINES
    LINES += 1
    ok = str(observed) == str(expected)
    if not ok:
        FAILED.append(case)
    print("%-6s %-58s %-26s atteso %-26s %s" % (case, what, observed, expected, "SI" if ok else "NO"))


def base():
    """A pubblica sette generazioni; il ritiro di n1 e' nella quinta.
    B e' alla 7, C e' rimasta alla 3 (n1 viva)."""
    a, b, c, dep = Copy("pca"), Copy("pcb"), Copy("pcc"), Deposit()
    layer_init(a)
    subscribe(b, "propose")
    subscribe(c, "propose")
    for generation in range(1, 8):
        if generation == 5:
            write(a, "n1", RETIRED)
        else:
            write(a, "n%d" % generation, ALIVE)
        publish(a, dep)
        if generation == 3:
            sync(c, dep)
    sync(b, dep)
    assert a.base[0] == 7 and b.base[0] == 7 and c.base[0] == 3
    assert b.state["n1"] == RETIRED and c.state["n1"] == ALIVE
    return a, b, c, dep


def p1():
    """Publisher perso, radice rimasta: subentra C, che era indietro."""
    a, b, c, dep = base()
    see("P1.1", "C alla 3: layer-adopt --self", adopt_self(c, dep), "takeover_behind 3<7")
    see("P1.2", "C: layer-publish senza essere subentrata", publish(c, dep), "not_publisher")
    see("P1.3", "C: layer-sync (publisher ancora pca)", sync(c, dep), "applied 7")
    see("P1.4", "C alla 7: layer-adopt --self", adopt_self(c, dep), "ok")
    see("P1.5", "C: prima pubblicazione della sua vita", publish(c, dep), "published 8")
    see("P1.6", "B: layer-sync senza layer-adopt", sync(b, dep), "publisher_changed pcc@8")
    adopt(b, "pcc")
    see("P1.7", "B: layer-adopt pcc, poi layer-sync", sync(b, dep), "applied 8")
    d = Copy("pcd")
    subscribe(d, "read")
    see("P1.8", "D appena iscritta: layer-sync", sync(d, dep), "applied first_sync")
    see("P1.9", "n1 su B, C, D", (b.state["n1"], c.state["n1"], d.state["n1"]), (RETIRED,) * 3)
    return a, b, c, dep


def p2():
    """Publisher perso insieme alla radice; l'operatore sbaglia e riparte da C (alla 3)."""
    a, b, c, _ = base()
    dep = Deposit()
    see("P2.1", "C: layer-adopt --self, radice vuota", adopt_self(c, dep), "manifest_missing")
    see("P2.2", "C: layer-reseed (la sua generazione 3)", reseed(c, dep), "reseeded 3")
    see("P2.3", "C: layer-adopt --self", adopt_self(c, dep), "ok")
    for generation in range(4, 9):
        write(c, "c%d" % generation, ALIVE)
        publish(c, dep)
    see("P2.4", "C ha pubblicato fino alla", c.base[0], 8)
    adopt(b, "pcc")
    see("P2.5", "B alla 7 di pca: layer-adopt pcc, layer-sync", sync(b, dep), "layer_fork")
    see("P2.6", "n1 su B dopo il rifiuto", b.state["n1"], RETIRED)
    see("P2.7", "B: layer-sync --rollback 8", sync(b, dep, rollback=8), "applied rollback")
    see("P2.8", "ricevuta di B: ritiri persi", b.receipts[-1]["lostRetirements"], ["n1"])
    see("P2.8b", "ricevuta di B: note che aveva e non ci sono piu'", b.receipts[-1]["droppedNotes"], ["n4", "n6", "n7"])
    see("P2.9", "proposta scritta da B", dep.proposals, [("pcb", "retire", "n1")])
    see("P2.10", "C: layer-review, accetta", accept_all(c, dep), "accepted 1")
    see("P2.11", "C: layer-publish", publish(c, dep), "published 9")
    see("P2.12", "B: layer-sync", sync(b, dep), "applied 9")
    see("P2.13", "n1 su B e C", (b.state["n1"], c.state["n1"]), (RETIRED, RETIRED))


def p3():
    """Publisher perso insieme alla radice; strada giusta: la radice rinasce dalla copia piu' avanti."""
    a, b, c, _ = base()
    dep = Deposit()
    see("P3.1", "B (la piu' avanti): layer-reseed", reseed(b, dep), "reseeded 7")
    see("P3.2", "radice uguale a quella pubblicata da pca", dep.folder["manifest"], a.manifest)
    see("P3.3", "C: layer-sync", sync(c, dep), "applied 7")
    see("P3.4", "C: layer-adopt --self", adopt_self(c, dep), "ok")
    see("P3.5", "C: layer-publish", publish(c, dep), "published 8")
    adopt(b, "pcc")
    see("P3.6", "B: layer-adopt pcc, layer-sync", sync(b, dep), "applied 8")
    see("P3.7", "n1 su B e C", (b.state["n1"], c.state["n1"]), (RETIRED, RETIRED))
    see("P3.8", "C alla 8 tenta layer-reseed sulla radice alla 8", reseed(c, dep), "up_to_date")


def p4():
    """Passaggio dichiarato da A a C; B salta la generazione del passaggio."""
    a, b, c, dep = base()
    subscribe(c, "publish")
    see("P4.1", "C con diritto publish, prima del passaggio", publish(c, dep), "not_publisher")
    see("P4.2", "A: layer-transfer pcc", transfer(a, dep, "pcc"), "published 8")
    see("P4.3", "A: layer-publish dopo il passaggio", publish(a, dep), "not_publisher")
    see("P4.4", "A: scrittura diretta dopo il passaggio", write(a, "x", ALIVE), "layer_read_only")
    see("P4.5", "C dalla 3: layer-sync", sync(c, dep), "applied 8")
    write(c, "c9", ALIVE)
    see("P4.6", "C: prima pubblicazione della sua vita", publish(c, dep), "published 9")
    see("P4.7", "B dalla 7 (salta la 8): layer-sync, nessun comando locale", sync(b, dep), "applied 9")
    see("P4.8", "A: layer-sync", sync(a, dep), "applied 9")
    see("P4.9", "n1 su A, B, C", (a.state["n1"], b.state["n1"], c.state["n1"]), (RETIRED,) * 3)
    forged = copy.deepcopy(dep)
    forged.folder["handover"] = {}
    e = Copy("pce")
    subscribe(e, "read")
    e.base, e.chain, e.expected = (7, entry(dep.folder["chain"], 7)["index"]), dep.folder["chain"][:7], "pca"
    see("P4.10", "copia alla 7, radice senza il manifesto del passaggio", sync(e, forged), "publisher_changed pcc@9")
    return a, b, c, dep


def p5():
    """Dopo P1 (C subentrata per adozione) il vecchio publisher A torna."""
    a, b, c, dep = p1()
    old = Deposit()
    reseed(a, old)                      # la vecchia radice, rimasta sul disco di A alla 7
    write(a, "n3", RETIRED)             # A ha un ritiro non ancora pubblicato
    see("P5.1", "A torna: layer-publish sulla radice vera", publish(a, dep), "publish_behind sync")
    see("P5.2", "A: layer-sync", sync(a, dep), "publisher_changed pcc@8")
    see("P5.3", "A: layer-publish sulla sua vecchia radice", publish(a, old), "published 8")
    see("P5.4", "B (ha adottato pcc) riceve la cartella di A", sync(b, old), "layer_fork")
    see("P5.5", "B con --rollback 8 verso A", sync(b, old, rollback=8), "publisher_changed pca")
    write(c, "c9", ALIVE)
    publish(c, dep)
    write(a, "n4", RETIRED)             # un altro ritiro, non pubblicato
    adopt(a, "pcc")
    see("P5.6", "A: layer-adopt pcc, poi layer-publish", publish(a, old), "not_publisher")
    see("P5.7", "A (alla sua 8): layer-sync", sync(a, dep), "layer_fork")
    see("P5.8", "A: layer-sync --rollback 9", sync(a, dep, rollback=9), "applied rollback")
    see("P5.9", "proposte di A: ritiro perso e scrittura non pubblicata",
        sorted(dep.proposals), [("pca", "retire", "n3"), ("pca", "retire", "n4")])
    see("P5.10", "n1 su A, B, C", (a.state["n1"], b.state["n1"], c.state["n1"]), (RETIRED,) * 3)


def p6():
    """Dopo P4 (passaggio dichiarato) A viene ripristinato da un backup della generazione 5."""
    a, b, c, dep = p4()
    old = Copy("pca")
    layer_init(old)
    old.base, old.chain = (5, entry(dep.folder["chain"], 5)["index"]), dep.folder["chain"][:5]
    old.state = {"n1": RETIRED, "n2": ALIVE, "n3": ALIVE, "n4": ALIVE}
    old.manifest = {"publisher": "pca", "generation": 5, "index": old.base[1]}
    assert index_of(old.state) == old.base[1]
    see("P6.1", "A dal backup (si crede publisher): layer-publish", publish(old, dep), "publish_behind sync")
    see("P6.2", "A: layer-sync, il passaggio e' il suo", sync(old, dep), "applied 9")
    see("P6.3", "A: layer-publish", publish(old, dep), "not_publisher")
    fresh = Deposit()
    old2 = Copy("pca")
    layer_init(old2)
    old2.base, old2.chain, old2.state, old2.manifest = (5, entry(dep.folder["chain"], 5)["index"]), dep.folder["chain"][:5], {"n1": RETIRED, "n2": ALIVE, "n3": ALIVE, "n4": ALIVE}, {"publisher": "pca", "generation": 5, "index": entry(dep.folder["chain"], 5)["index"]}
    see("P6.4", "A dal backup, radice nuova vuota: layer-publish", publish(old2, fresh), "manifest_missing")
    reseed(old2, fresh)
    for k in ("y6", "y7", "y8", "y9", "y10"):
        write(old2, k, ALIVE)
        publish(old2, fresh)
    see("P6.5", "B alla 9 riceve la 10 del ramo di A", sync(b, fresh), "layer_fork")
    see("P6.6", "n1 su B", b.state["n1"], RETIRED)


def p7():
    """Cartella vecchia, senza cambio di publisher."""
    a, b, c, dep = base()
    old = Deposit()
    reseed(c, old)                       # la cartella della generazione 3
    see("P7.1", "B alla 7 riceve la cartella della 3", sync(b, old), "layer_stale 7>3")
    see("P7.2", "n1 su B", b.state["n1"], RETIRED)
    see("P7.3", "B: layer-sync --rollback 2 (numero sbagliato)", sync(b, old, rollback=2), "layer_stale 7>3")
    see("P7.4", "B: layer-sync --rollback 3", sync(b, old, rollback=3), "applied rollback")
    see("P7.5", "ricevuta di B: ritiri persi", b.receipts[-1]["lostRetirements"], ["n1"])
    see("P7.6", "B dopo il ritorno: layer-sync sulla radice vera", sync(b, dep), "applied 7")
    see("P7.7", "n1 su B", b.state["n1"], RETIRED)
    see("P7.8", "C alla 3: layer-reseed sulla radice alla 7", reseed(c, dep), "layer_stale")
    see("P7.9", "A: layer-publish su una radice rimasta alla 3", publish(a, old), "publish_behind reseed")
    see("P7.10", "A: layer-reseed, poi layer-publish", (reseed(a, old), publish(a, old)), ("reseeded 7", "published 8"))


def p8():
    """Dopo P1 il vecchio publisher A torna alla 7 con una scrittura mai pubblicata."""
    a, b, c, dep = p1()
    write(a, "n3", RETIRED)
    adopt(a, "pcc")
    see("P8.1", "A: layer-adopt pcc, layer-sync", sync(a, dep), "applied 8")
    see("P8.2", "la scrittura non pubblicata di A e' una proposta", dep.proposals, [("pca", "retire", "n3")])
    see("P8.3", "A: scrittura diretta", write(a, "x", ALIVE), "layer_read_only")
    see("P8.4", "C: layer-review, layer-publish", (accept_all(c, dep), publish(c, dep)), ("accepted 1", "published 9"))
    see("P8.5", "A e B: layer-sync", (sync(a, dep), sync(b, dep)), ("applied 9", "applied 9"))
    see("P8.6", "n1 e n3 su A, B, C", [x.state[k] for x in (a, b, c) for k in ("n1", "n3")], [RETIRED] * 6)


def p9():
    """Cartelle costruite a mano: catena che non giustifica il cambio, catena che non corrisponde."""
    a, b, c, dep = base()
    forged = copy.deepcopy(dep)
    state = dict(forged.folder["state"], n1=ALIVE)
    e = {"generation": 8, "index": index_of(state), "publisher": "pcx"}
    forged.folder["chain"].append(e)
    forged.folder["state"] = state
    forged.folder["manifest"] = {"publisher": "pcx", "generation": 8, "index": e["index"]}
    see("P9.1", "B: generazione 8 di un altro computer, senza takeover", sync(b, forged), "publisher_changed pcx@8")
    e["takeover"] = "adopt"
    see("P9.2", "lo stesso con takeover adopt, senza layer-adopt locale", sync(b, forged), "publisher_changed pcx@8")
    e["takeover"] = "transfer"
    see("P9.3", "lo stesso con takeover transfer, senza successor ne' manifesto", sync(b, forged), "publisher_changed pcx@8")
    broken = copy.deepcopy(dep)
    broken.folder["chain"][-1]["index"] = "h:000000000000"
    see("P9.4", "ultima voce della catena diversa dal manifesto", sync(b, broken), "manifest_mismatch")
    see("P9.5", "n1 su B dopo i quattro rifiuti", (b.state["n1"], b.base[0]), (RETIRED, 7))
    transfer(a, dep, "pcc")
    again = copy.deepcopy(dep)
    state = dict(again.folder["state"], z=ALIVE)
    e = {"generation": 9, "index": index_of(state), "publisher": "pca"}
    again.folder["chain"].append(e)
    again.folder["state"] = state
    again.folder["manifest"] = {"publisher": "pca", "generation": 9, "index": e["index"]}
    see("P9.6", "dopo il passaggio, una generazione 9 ancora di pca", sync(b, again), "publisher_changed pca@9")
    see("P9.7", "B si allinea al deposito vero (la 8 del passaggio)", sync(b, dep), "applied 8")
    see("P9.8", "B dopo la 8 si aspetta", b.expected, "pcc")


if __name__ == "__main__":
    for scenario in (p1, p2, p3, p4, p5, p6, p7, p8, p9):
        print("--- %s: %s" % (scenario.__name__.upper(), scenario.__doc__.strip().splitlines()[0]))
        scenario()
    print("=== %d esiti, %d diversi dall'atteso%s" % (LINES, len(FAILED), ": " + ", ".join(FAILED) if FAILED else ""))
    sys.exit(1 if FAILED else 0)
