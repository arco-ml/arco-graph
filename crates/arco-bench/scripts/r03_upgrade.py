"""Check document/profile compatibility across two actual graphd releases on disposable Fjall vaults."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory
from xml.sax.saxutils import escape
from zipfile import ZipFile, ZipInfo


def write_pdf(path):
    # Minimal two-page text PDF, including explicit relations and a profile-only claim.
    pages = [["Master Chip ESP32-S3 (controller)", "The device works over I2C."],
             ["Subject | Predicate | Object", "part: Coupler | joins | part: Shaft"]]
    objects = [b"<< /Type /Catalog /Pages 2 0 R >>",
               b"<< /Type /Pages /Count 2 /Kids [4 0 R 6 0 R] >>",
               b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>"]
    for lines in pages:
        content_id = len(objects) + 2
        objects.append(f"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 600 800] "
                       f"/Resources << /Font << /F1 3 0 R >> >> /Contents {content_id} 0 R >>".encode())
        text = "BT /F1 11 Tf 50 750 Td 16 TL\n"
        for line in lines:
            literal = line.replace("(", r"\(").replace(")", r"\)")
            text += f"({literal}) Tj T*\n"
        stream = (text + "ET\n").encode()
        objects.append(f"<< /Length {len(stream)} >>\nstream\n".encode() + stream + b"endstream")
    pdf = bytearray(b"%PDF-1.4\n")
    offsets = []
    for i, obj in enumerate(objects, 1):
        offsets.append(len(pdf))
        pdf.extend(f"{i} 0 obj\n".encode() + obj + b"\nendobj\n")
    xref = len(pdf)
    pdf.extend(f"xref\n0 {len(objects)+1}\n0000000000 65535 f \n".encode())
    for offset in offsets:
        pdf.extend(f"{offset:010d} 00000 n \n".encode())
    pdf.extend(f"trailer << /Size {len(objects)+1} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n".encode())
    path.write_bytes(pdf)


def write_xlsx(path):
    ns = "http://schemas.openxmlformats.org"
    sheet_ns = ns + "/spreadsheetml/2006/main"
    rel_ns = ns + "/officeDocument/2006/relationships"
    pkg = ns + "/package/2006"
    mime = "application/vnd.openxmlformats-officedocument.spreadsheetml"
    rows = [["Pin #", "Pin/GPIO", "Funzioni/Protocolli"], ["1", "GPIO5", "clock"], [],
            ["Subject", "Predicate", "Object"], ["part: Drill", "uses", "part: Chuck"]]
    encoded = []
    for i, row in enumerate(rows, 1):
        cells = ''.join(f'<c r="{chr(65+j)}{i}" t="inlineStr"><is><t>{escape(s)}</t></is></c>'
                        for j, s in enumerate(row))
        encoded.append(f'<row r="{i}">{cells}</row>')
    files = {
        "[Content_Types].xml": f'<Types xmlns="{pkg}/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="{mime}.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="{mime}.worksheet+xml"/></Types>',
        "_rels/.rels": f'<Relationships xmlns="{pkg}/relationships"><Relationship Id="rId1" Type="{rel_ns}/officeDocument" Target="xl/workbook.xml"/></Relationships>',
        "xl/workbook.xml": f'<workbook xmlns="{sheet_ns}" xmlns:r="{rel_ns}"><sheets><sheet name="Assembly" sheetId="1" r:id="rId1"/></sheets></workbook>',
        "xl/_rels/workbook.xml.rels": f'<Relationships xmlns="{pkg}/relationships"><Relationship Id="rId1" Type="{rel_ns}/worksheet" Target="worksheets/sheet1.xml"/></Relationships>',
        "xl/worksheets/sheet1.xml": f'<worksheet xmlns="{sheet_ns}"><sheetData>{"".join(encoded)}</sheetData></worksheet>',
    }
    with ZipFile(path, "w") as archive:
        for name, body in files.items():
            archive.writestr(ZipInfo(name), body.encode())


def corpus(directory):
    docs = {
        "wiring.md": b"\xef\xbb\xbf# ESP32 DevKit and SH1106\r\n| MFRC522 | SPI |\r\n| Display OLED | I2C |\r\n\r\n| Subject | Predicate | Object |\r\n| part: Drill | uses | part: Chuck |\r\n",
        "rules.txt": ("Specifiche Ri.Ba. CBI\nrecord di testa codice fisso IB record di coda EF\n"
                      "La classe SettingsService implementa l'interfaccia ISettingsService.\n").encode(),
    }
    for name, data in docs.items():
        (directory / name).write_bytes(data)
    write_pdf(directory / "board.pdf")
    write_xlsx(directory / "example_38pin_sheet.xlsx")
    return [directory / name for name in [*docs, "board.pdf", "example_38pin_sheet.xlsx"]]


def exercise(old, new, directory):
    documents = corpus(directory)
    config_path = directory / "config.json"
    config = {"vaults": {"v": {"path": "v", "durability": "sync_all", "create": True}},
              "sessions": {"operator": {"vaults": {"v": {"manage": True, "write": True,
                                                         "context": {"max_ring": "Secret", "allowed_scopes": [2]}}}},
                           "reader": {"vaults": {"v": {}}}}}

    def configure(profile=None):
        if profile is not None:
            config["vaults"]["v"]["extraction_profile"] = profile
        config_path.write_text(json.dumps(config))

    def cli(binary, session, *args):
        process = subprocess.run([binary, "cli", config_path, session, *map(str, args)],
                                 capture_output=True, check=False)
        if process.returncode:
            raise RuntimeError(process.stderr.decode(errors="replace"))
        return json.loads(process.stdout)

    def call(binary, method, session="reader", **params):
        return cli(binary, session, "call", method, json.dumps({"vault": "v", **params}))

    def put(binary, src, key=None, ring="public", scope=0, branch=0):
        return cli(binary, "operator", "import", "v", branch, key or src.name, src, ring, scope)

    def relations(binary, session="reader", **params):
        return call(binary, "corpus_relations", session, limit=1000, **params)["relations"]

    configure()
    imported = [put(old, path) for path in documents]
    assert all(r["written"] and r["claims"] >= 2 for r in imported), imported
    before = relations(old)
    cut = imported[-1]["revision"]
    restricted = call(old, "branch_control", "operator", action="fork", branch=0, name="inspection",
                      premise="compartment for a private drawing", policy={"ring": "Secret", "scopes": [2]})["branch_id"]
    private = {"key": "scoped-wiring", "ring": "secret", "scope": 2, "branch": restricted}
    private_old = put(old, documents[0], **private)
    staff_before = relations(old, "operator", branch=restricted)
    assert private_old["claims"] == imported[0]["claims"]
    assert len(staff_before) > len(before) and relations(old) == before
    predicates = {row["predicate"] for row in before}
    assert {"comunica_via_spi", "pilota_via_i2c", "usa_chip", "ha_pin", "ha_record_testata",
            "ha_record_coda", "implementa_interfaccia", "uses", "joins"} <= predicates, predicates
    assert relations(new) == before
    assert relations(new, "operator", branch=restricted) == staff_before
    for explicit in [False, True]:
        if explicit:
            configure("compatibility")
        for path, first in zip(documents, imported):
            retry = put(new, path)
            assert not retry["written"] and retry["revision"] == first["revision"]
            assert retry["document"] == first["document"]
            assert bytes(call(new, "get_raw_blob", uid=first["document"])["bytes"]) == path.read_bytes()
        assert not put(new, documents[0], **private)["written"]
    fork = call(new, "branch_control", "operator", action="fork", branch=0, name="original-cut",
                premise="retain former derivations")["branch_id"]
    configure("structural")
    assert relations(new) == before
    replacement = [put(new, path) for path in documents]
    assert all(row["written"] for row in replacement)
    assert [row["claims"] for row in replacement] == [1, 0, 1, 1], replacement
    current = relations(new)
    assert {row["predicate"] for row in current} == {"uses", "joins"}
    private_new = put(new, documents[0], **private)
    assert private_new["written"] and private_new["claims"] == 1
    assert relations(new) == current
    assert relations(new, branch=fork) == relations(new, revision=cut) == before
    assert relations(new, "operator", branch=restricted, revision=private_old["revision"]) == staff_before
    staff_after = relations(new, "operator", branch=restricted)
    assert {r["predicate"] for r in staff_after if any(s["key"] == private["key"] for s in r["sources"])} == {"uses"}
    denied = subprocess.run([new, "cli", config_path, "reader", "call", "corpus_relations",
                             json.dumps({"vault": "v", "branch": restricted})], capture_output=True)
    assert denied.returncode and b"unknown branch" in denied.stderr
    for path, row in zip(documents, replacement):
        assert not put(new, path)["written"]
        assert bytes(call(new, "get_raw_blob", uid=row["document"])["bytes"]) == path.read_bytes()
    derived = cli(new, "operator", "derive", "v", 0, replacement[0]["document"], "derived", documents[0].name)
    assert derived["claims"] == 1
    state = directory / "sync.json"
    sync_args = ["sync", "v", 0, "sync", documents[0], state, "public", 0]
    assert cli(new, "operator", *sync_args) == "imported"
    assert cli(new, "operator", *sync_args) == "current"
    assert {row["predicate"] for row in relations(new)} == {"uses", "joins"}
    refused = subprocess.run([new, "cli", config_path, "reader", "import", "v", "0", "denied",
                              documents[0], "public", "0"], capture_output=True)
    assert refused.returncode and b"write permission required" in refused.stderr
    return {"formats": [p.suffix for p in documents], "compatibility_claims": [r["claims"] for r in imported],
            "structural_claims": [r["claims"] for r in replacement],
            "public_relations_before": len(before), "public_relations_after": len(current),
            "old_cut_and_fork_verified": True, "originals_byte_equal": True,
            "scoped_reimport_keeps_public_results_and_historical_citations": True,
            "default_and_explicit_reimports_idempotent": True, "derive_sync_permissions_verified": True,
            "old_sha256": hashlib.sha256(old.read_bytes()).hexdigest(),
            "new_sha256": hashlib.sha256(new.read_bytes()).hexdigest()}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("baseline", type=Path)
    parser.add_argument("candidate", type=Path)
    args = parser.parse_args()
    with TemporaryDirectory(prefix="arco-r03-upgrade-") as work:
        print(json.dumps(exercise(args.baseline.resolve(), args.candidate.resolve(), Path(work)), indent=2))
