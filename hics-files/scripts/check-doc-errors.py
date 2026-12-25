#!/usr/bin/env python3
"""REQ-ENG-098: public Result functions document their error section."""
from pathlib import Path
import re
ROOT = Path(__file__).resolve().parents[1]
PUBLIC = {'hics-fm-core','hics-fm-api','hics-fm-vfs','hics-fm-ops','hics-fm-meta','hics-fm-search','hics-fm-storage'}
bad=[]; total=0
for p in (ROOT/'crates').rglob('*.rs'):
    rel=p.relative_to(ROOT)
    if len(rel.parts)<4 or rel.parts[1] not in PUBLIC or rel.parts[2]!='src': continue
    if 'tests' in rel.parts or p.name.endswith('_tests.rs'): continue
    lines=p.read_text().splitlines()
    for i,l in enumerate(lines):
        if re.match(r'\s*pub\s+(?:async\s+)?fn\s+\w+', l):
            sig=l; j=i
            while '{' not in sig and ';' not in sig and j+1<len(lines):
                j+=1; sig+=' '+lines[j].strip()
            if 'Result' in sig:
                total+=1; k=i-1; docs=[]
                while k>=0 and lines[k].lstrip().startswith(('///','#[')):
                    if lines[k].lstrip().startswith('///'): docs.append(lines[k])
                    k-=1
                if not any('# Errors' in d for d in docs): bad.append(f"{p}:{i+1}")
if bad:
    print('\n'.join(bad[:20]), file=__import__('sys').stderr); raise SystemExit('missing Errors sections')
print(f"PASS doc errors public_result_functions={total}")
