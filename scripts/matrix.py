"""Expand the review ledger without treating adjacent features as passing."""
from pathlib import Path
import json, sys
state=json.loads(Path('state.json').read_text())
lines=['# Acceptance ledger','','IDs use the phase number and criterion. P26 tracks the cross-cutting performance targets. Grouped criteria require every named behavior to pass. Unchecked platforms carry no support claim. See BLOCKERS.md and module notes for test boundaries.','','ID | Feature | Status | Module | Tests | Platform verification | Remaining work','---|---|---|---|---|---|---']
left=set(state['coverage'])
for phase,raw in enumerate(Path('docs/scope.txt').read_text().splitlines()):
    group,*features=raw.split('|')
    for i,feature in enumerate(features,1):
        key=f'P{phase:02}.{i:02}'
        row=state['coverage'].get(key,['PENDING','—','—','—','Implement and validate all listed criteria'])
        assert row[0] in {'PENDING','IN_PROGRESS','IMPLEMENTED','VERIFIED','BLOCKED'}
        assert len(row)==5 and (row[0]!='VERIFIED' or row[2]!='—' and row[3]!='—')
        lines.append(' | '.join([key,group+' · '+feature]+row))
        left.discard(key)
assert not left,left
p=Path('FEATURE_MATRIX.md')
content='\n'.join(lines)+'\n'
if '--check' in sys.argv:
    assert p.read_text()==content
else: p.write_text(content)
