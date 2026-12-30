"""Run with Python 3 and an explicit path to Open Ontologies 3.0.0 on Linux."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time

PREFIX = """@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
"""


def trial(binary, name, child, parent, target, relation, match="exactMatch"):
    with tempfile.TemporaryDirectory() as directory:
        root = Path(directory)
        for side, term, predicate in [('s', child, 'rdfs:subClassOf'), ('t', target, relation)]:
            edge = f' ; {predicate} :{parent}' if predicate else ''
            (root / f'{side}.ttl').write_text(
                PREFIX + f'@prefix : <https://{side}.example/> .\n'
                f':{term} a owl:Class ; rdfs:subClassOf :Record{edge} .\n'
                f':{parent} a owl:Class ; rdfs:subClassOf :Record .\n:Record a owl:Class .\n')
        rows = [(child, match, target), (parent, 'exactMatch', parent),
                ('Record', 'exactMatch', 'Record')]
        (root / 'map.tsv').write_text('subject_id\tpredicate_id\tobject_id\n' + ''.join(
            f'https://s.example/{s}\tskos:{p}\thttps://t.example/{t}\n' for s, p, t in rows))
        (root / 'batch.txt').write_text('crosswalk-certify s.ttl t.ttl map.tsv\n')
        for args in [['batch', 'batch.txt'], ['crosswalk-probe', 's.ttl', 't.ttl', 'map.tsv']]:
            start = time.monotonic()
            run = subprocess.run(['/usr/bin/time', '-f', '%M', '-o', 'rss', binary,
                                  '--data-dir', 'store', *args], cwd=root,
                                 env={'HOME': directory, 'PATH': os.defpath},
                                 capture_output=True, text=True, timeout=60)
            ms = round(1000 * (time.monotonic() - start))
            if run.returncode not in ([0] if args[0] == 'batch' else [0, 1]):
                raise RuntimeError(run.stderr + run.stdout)
            report = json.loads(next(x for x in run.stdout.splitlines() if x.startswith('{')))
            # A direct comparison for these single-edge cases, independent of OWL.
            # The probe treats even relatedMatch as a substitution. Pin that limit.
            if args[0] == 'batch':
                expected = int(match == 'exactMatch' and relation != 'rdfs:subClassOf')
                observed = report['result']['downgraded']
            else:
                expected = int(relation == 'owl:disjointWith')
                observed = report['clashes_added_by_the_mapping']
                if run.returncode != expected:
                    raise RuntimeError((name, run.returncode, report))
            if observed != expected:
                raise ValueError((name, expected, observed))
            print(json.dumps(dict(case=name, verb=args[0], ms=ms, exit=run.returncode,
                                  KiB=int((root / 'rss').read_text().splitlines()[-1]), report=report)))


if __name__ == '__main__':
    binary = str(Path(sys.argv[1]).resolve(strict=True))
    trial(binary, 'translation', 'Contribution', 'Event', 'Work', 'rdfs:subClassOf')
    trial(binary, 'unwritten-exception', 'Member', 'Participant', 'Member', 'rdfs:subClassOf')
    trial(binary, 'partial', 'Contribution', 'Accepted', 'Work', None)
    trial(binary, 'precedent', 'Member', 'Eligible', 'Member', 'owl:disjointWith')
    trial(binary, 'weak', 'Member', 'Eligible', 'Member', 'owl:disjointWith', 'relatedMatch')
    trial(binary, 'legacy', 'Landed', 'Verified', 'Landed', None)
    trial(binary, 'counterexample', 'Landed', 'Verified', 'MissingCheck', 'owl:disjointWith')
    trial(binary, 'cached', 'Member', 'Eligible', 'Member', 'rdfs:subClassOf')
    trial(binary, 'reconnected', 'Member', 'Eligible', 'Member', 'owl:disjointWith')
    trial(binary, 'public', 'Work', 'Event', 'Contribution', 'rdfs:subClassOf')
