#!/usr/bin/env python3
"""tests.py <cargo test output>: writes what failed as GitHub notices."""
import os
import re
import sys

with open(sys.argv[1], encoding='utf-8', errors='replace') as f:
    text = f.read()
totals = [list(map(int, m)) for m in re.findall(r'test result: \w+\. (\d+) passed; (\d+) failed; (\d+) ignored', text)]
failed = re.findall(r'^test (\S+) \.\.\. FAILED', text, re.M) + re.findall(r'^    ([A-Za-z_]\w*(?:::\w+)*)$', text, re.M)
lines = [f'passed={sum(t[0] for t in totals)} failed={sum(t[1] for t in totals)} ignored={sum(t[2] for t in totals)}']
lines += sorted(set(failed))[:40]
for block in re.findall(r"^---- (\S+) stdout ----\n(.*?)(?=^---- |^failures:)", text, re.M | re.S)[:6]:
    lines.append(f'-- {block[0]}: ' + ' | '.join(block[1].strip().splitlines()[:4])[:400])
lines += [line[:300] for line in re.findall(r'^error.*(?:\n\s+-->.*)?', text, re.M)][:10]
print('\n'.join(lines))
if os.environ.get('GITHUB_ACTIONS'):
    body = '\n'.join(lines)[:3800].replace('%', '%25').replace('\r', '').replace('\n', '%0A')
    print(f'::notice title=tests::{body}')
