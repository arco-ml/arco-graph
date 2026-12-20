#!/usr/bin/env python3
"""K4 real CLI bank, stdlib only. Creates new own work/log folders; never cleans others.

python knowledge_text.py --graphd BIN --work NEW_FOLDER --log-root NEW_LOG_FOLDER
"""
import argparse
import hashlib
import json
from pathlib import Path
import shutil
import subprocess


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument('--graphd', type=Path, required=True)
    ap.add_argument('--work', type=Path, required=True)
    ap.add_argument('--log-root', type=Path, required=True)
    args = ap.parse_args()
    binary = args.graphd.resolve(strict=True)
    work = args.work.resolve()
    logs = args.log_root.resolve()
    work.mkdir(parents=True, exist_ok=False)
    logs.mkdir(parents=True, exist_ok=False)
    checks = []
    calls = logs / 'chiamate.jsonl'

    def run(*tail, refusal=None, session='s'):
        command = ['cli', 'config.json', session, *map(str, tail)]
        p = subprocess.run([str(binary), *command], cwd=work, capture_output=True,
                           encoding='utf-8', timeout=60)
        def relative(text):
            return text.replace(str(work), '.').replace(str(work).replace('\\', '/'), '.')
        with calls.open('a', encoding='utf-8', newline='\n') as f:
            f.write(json.dumps({'comando': ['arco-graphd', *command], 'exit': p.returncode,
                                'stdout': relative(p.stdout), 'stderr': relative(p.stderr)}, ensure_ascii=False) + '\n')
        if refusal:
            assert p.returncode != 0 and refusal in p.stderr, (command, p.returncode, p.stderr)
            return None
        assert p.returncode == 0, (command, p.stderr)
        return json.loads(p.stdout)

    def call(method, value):
        return run('call', method, json.dumps(value, ensure_ascii=False))

    def files(repo, fmt):
        root = work / repo / 'conoscenza' / fmt
        return {p.relative_to(root).as_posix(): p.read_bytes() for p in root.rglob('*') if p.is_file()}

    def check(name, condition):
        assert condition, name
        checks.append(name)

    vaults = {v: {'path': v, 'durability': 'buffer', 'create': True} for v in ['m', 'n', 'p']}
    rights = {v: {'write': True, 'manage': True} for v in vaults}
    config = {'vaults': vaults, 'sessions': {'s': {'vaults': rights}, 'reader': {'vaults': {'m': {}}}}}
    (work / 'config.json').write_text(json.dumps(config), encoding='utf-8')
    call('vault_set_project', {'vault': 'm', 'project': 'arco-graph'})
    literal = '---\n# Città\nquoted:: [[no-relation]]\n---\nfine'
    nodes = [{'kind': 'nota', 'key': f'arco-graph:nota/{key}', 'original': list(text),
              'access_ring': 'Public', 'scope_id': 0} for key, text in
             [('a', literal.encode()), ('b', b'other'), ('binary', bytes([255, 0]))]]
    call('graph_put_batch', {'vault': 'm', 'batch': {'nodes': nodes, 'edges': [
        {'source': {'New': 0}, 'target': {'New': 1}, 'predicate': 'dipende_da'}]}})
    for fmt in ['arco', 'testo']:
        run('export-conoscenza', 'm', 'a', '--formato', fmt)
    baseline = files('a', 'testo')
    run('export-conoscenza', 'm', 'a', '--formato', 'testo')
    check('due export E2 identici', baseline == files('a', 'testo'))
    run('import-conoscenza', 'n', 'a', '--formato', 'testo')
    for fmt in ['arco', 'testo']:
        run('export-conoscenza', 'n', 'b', '--formato', fmt)
        check(f'round trip {fmt} stessi byte', files('a', fmt) == files('b', fmt))
    check('nessun LF aggiunto al corpo', baseline['nota/a.md'].decode().endswith(literal))
    file = work / 'a/conoscenza/testo/nota/a.md'
    edited = file.read_text(encoding='utf-8').replace('nota/b]]', 'nota/binary]]').replace('---\nfine', '---\nmodificata\n')
    file.write_text(edited, encoding='utf-8', newline='\n')
    before = call('vault_status', {'vault': 'p'})
    run('import-conoscenza', 'p', 'a', '--formato', 'testo', refusal='E1/E2 conflict')
    check('conflitto senza scritture', before == call('vault_status', {'vault': 'p'}))
    shutil.copytree(work / 'a/conoscenza/testo', work / 'only/conoscenza/testo')
    only = work / 'only/conoscenza/testo/nota/a.md'
    only.write_text(edited.replace('chiave: ', 'chiave: null\nchiave: ', 1), encoding='utf-8', newline='\n')
    run('import-conoscenza', 'p', 'only', '--formato', 'testo', refusal='duplicate front matter')
    check('intestazione malformata senza scritture', before == call('vault_status', {'vault': 'p'}))
    only.write_text(edited, encoding='utf-8', newline='\n')
    run('import-conoscenza', 'p', 'only', '--formato', 'testo')
    run('export-conoscenza', 'p', 'c', '--formato', 'testo')
    check('corpo e relazione editati reimportati', files('only', 'testo') == files('c', 'testo'))
    run('export-conoscenza', 'm', 'forbidden', '--formato', 'testo', session='reader', refusal='management permission required')
    check('permesso negato senza cartella', not (work / 'forbidden').exists())
    run('export-conoscenza', 'm', 'invalid', '--formato', 'yaml', refusal='arco or testo')
    check('formato errato senza cartella', not (work / 'invalid').exists())
    result = {'ok': True, 'prove': checks, 'n': len(checks),
              'binary_sha256': hashlib.sha256(binary.read_bytes()).hexdigest(),
              'file_e2': sorted(baseline), 'non_provato': ['editor Obsidian/Logseq', 'Mac', 'Linux', 'vault non vuoto/K5']}
    (logs / 'esito.json').write_text(json.dumps(result, indent=2, ensure_ascii=False) + '\n', encoding='utf-8')
    print(json.dumps(result, ensure_ascii=False))


if __name__ == '__main__':
    main()
