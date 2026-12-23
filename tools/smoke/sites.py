#!/usr/bin/env python3
"""sites.py <nexus executable> <work dir> [list]: opens real sites in the real window, each with an empty throwaway
profile, and reports how much text they show, whether the picture is nearly empty, the script errors and crashes. On
GitHub the report is also written as notices. The network and the sites decide a lot here: the script only fails when
nexus itself crashed or hung. Bot checks are named, never worked around. Needs Pillow for the pictures."""
import concurrent.futures
import json
import os
import re
import subprocess
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
exe, work = os.path.abspath(sys.argv[1]), os.path.abspath(sys.argv[2])
listed = sys.argv[3] if len(sys.argv) > 3 else os.path.join(HERE, 'sites.txt')
os.makedirs(work, exist_ok=True)
WAIT = float(os.environ.get('SITES_WAIT', '14'))
JOBS = int(os.environ.get('SITES_JOBS', '2'))

# Runs on the shown page: what a reader would see. Text without a box (menus that are closed, scripts) does not count.
PROBE = r'''(function () {
  var seen = 0, sample = '', w = [document.body], n;
  while ((n = w.pop())) {
    for (var c = n.firstChild; c; c = c.nextSibling) {
      if (c.nodeType === 1) { if (!/^(script|style|noscript|template)$/.test(c.localName)) w.push(c); }
      else if (c.nodeType === 3) {
        var t = c.nodeValue.replace(/\s+/g, ' ').trim();
        if (!t) continue;
        var r = n.getBoundingClientRect();
        if (r.width > 1 && r.height > 1) { seen += t.length; if (sample.length < 160) sample += t + ' '; }
      }
    }
  }
  console.log('SITE ' + JSON.stringify({ title: document.title, url: location.href, text: seen, sample: sample.slice(0, 160),
    height: Math.round(document.documentElement.getBoundingClientRect().height), elements: document.querySelectorAll('*').length }));
})();
'''
probe_file = os.path.join(work, 'probe.js')
with open(probe_file, 'w', encoding='utf-8') as f:
    f.write(PROBE)

BLOCKED = re.compile(r'captcha|complete the following challenge|absolviere die folgende challenge|just a moment|nur einen moment|are you a (?:human|robot)|not a (?:robot|bot)|kein (?:roboter|bot)|unusual traffic|'
                     r'ungewöhnlichen datenverkehr|access denied|zugriff verweigert|attention required|verify (?:that )?you are (?:a )?human|'
                     r'security verification|blocked by network security|bots use duckduckgo|enable javascript and cookies to continue', re.I)
# What pages log themselves about their own state is not a fault of the browser.
ERROR = re.compile(r'(?:\b(?:Type|Reference|Syntax|Range)Error\b|uncaught|unhandled rejection|script error|custom element .*: )', re.I)


def ink(path):
    """Share of the picture that differs from its most common colour; None without a picture."""
    try:
        from PIL import Image
        with Image.open(path) as im:
            im = im.convert('RGB').resize((320, 200), Image.BOX)
            pixels = [im.getpixel((x, y)) for y in range(200) for x in range(320)]
    except (OSError, ImportError):
        return None
    counts = {}
    for p in pixels:
        k = tuple(c >> 4 for c in p)
        counts[k] = counts.get(k, 0) + 1
    most = max(counts, key=counts.get)
    far = sum(1 for p in pixels if sum(abs((c >> 4) - m) for c, m in zip(p, most)) > 1)
    return far / len(pixels)


def parse(line):
    parts = [p.strip() for p in line.split(' | ')]
    if len(parts) == 1:
        name = re.sub(r'[^A-Za-z0-9]+', '_', re.sub(r'^https?://(www\.)?', '', line)).strip('_')[:40]
        return name, line, None
    return parts[0], parts[1], parts[2] if len(parts) > 2 else None


def visit(site):
    name, url, tap = site
    profile = os.path.join(work, 'profile', name)
    os.makedirs(profile, exist_ok=True)
    shots = [os.path.join(work, f'{name}.png')]
    steps = [(WAIT, f'eval {probe_file}'), (WAIT + 0.5, f'shot {shots[0]}')]
    end = WAIT + 1
    if tap:
        shots.append(os.path.join(work, f'{name}-after.png'))
        steps += [(WAIT + 1, tap), (2 * WAIT + 1, f'eval {probe_file}'), (2 * WAIT + 1.5, f'shot {shots[1]}')]
        end = 2 * WAIT + 2
    steps.append((end, 'quit'))
    drive = os.path.join(work, f'{name}.drive')
    with open(drive, 'w', encoding='utf-8') as f:
        f.write(''.join(f'{at} {what}\n' for at, what in steps))
    for shot in shots:
        if os.path.exists(shot):
            os.remove(shot)
    env = dict(os.environ, APPDATA=profile, LOCALAPPDATA=profile, XDG_CONFIG_HOME=profile, XDG_DATA_HOME=profile,
               NEXUS_ENGINE='v8', NEXUS_JS_CONSOLE='1', NEXUS_DRIVE=drive, NEXUS_PERF='1', NEXUS_MAXIMIZED='1', RUST_BACKTRACE='1')
    log_path = os.path.join(work, f'{name}.log')
    began = time.time()
    with open(log_path, 'wb') as log:
        process = subprocess.Popen([exe, url], env=env, stdout=log, stderr=subprocess.STDOUT)
        try:
            code = process.wait(end + 45)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait()
            code = 'hung'
    with open(log_path, encoding='utf-8', errors='replace') as log:
        text = log.read()
    return report(name, url, code, time.time() - began, text, shots, tap)


def report(name, url, code, wall, log, shots, tap):
    pages = [json.loads(m) for m in re.findall(r'^eval: SITE (\{.*\})\s*$', log, re.M)]
    errors, order = {}, []
    for line in log.splitlines():
        if not line.startswith('js: ') or not ERROR.search(line):
            continue
        # The same fault again and again counts once.
        key = re.sub(r'\d+', '0', re.sub(r'https?://\S+', 'URL', line))[4:140]
        if key not in errors:
            order.append((key, line[4:300]))
        errors[key] = errors.get(key, 0) + 1
    panics = re.findall(r'^.*panicked at .*(?:\n.*)?', log, re.M)
    crashed = code not in (0, 'hung') or bool(panics)
    lines, verdicts = [], []
    for i, shot in enumerate(shots):
        page = pages[i] if i < len(pages) else None
        filled = ink(shot)
        blocked = page and BLOCKED.search(page['title'] + ' ' + page['sample'])
        if blocked:
            verdict = f'bot check of the site ({blocked[0]!r})'
        elif page is None or filled is None:
            verdict = 'no page'
        elif filled < 0.01 or page['text'] < 40:
            verdict = 'nearly empty'
        else:
            verdict = 'ok'
        if i and page and pages and page['url'] == pages[0]['url']:
            verdict = 'the click led nowhere'
        verdicts.append(verdict)
        what = 'after the click: ' if i else ''
        lines.append(what + verdict + (f" | text={page['text']} elements={page['elements']} height={page['height']} ink={100 * (filled or 0):.0f}% "
                                       f"title={page['title'][:60]!r} at {page['url'][:100]}\n  {page['sample'][:140]}" if page else ''))
    if tap and 'nothing to click' in log:
        lines.append('nothing to click on: ' + tap)
    for m in re.findall(r'^(?:nexus: )?(?:error|load failed).*$', log, re.M | re.I)[:3]:
        lines.append(m[:200])
    lines.append(f'exit={code} wall={wall:.0f}s script errors: {len(order)} kinds, {sum(errors.values())} in all')
    lines += [f'  {errors[k]}x {text}' for k, text in order[:10]]
    lines += ['CRASH: ' + ' '.join(p.split())[:400] for p in panics[:3]]
    return dict(name=name, url=url, verdicts=verdicts, errors=len(order), text=[p['text'] for p in pages],
                bad=crashed or code == 'hung', code=code, lines=lines)


def notice(title, lines, kind='notice'):
    print(f'== {title}\n' + '\n'.join(lines), flush=True)
    if os.environ.get('GITHUB_ACTIONS'):
        text = '\n'.join(lines)[:3800].replace('%', '%25').replace('\r', '').replace('\n', '%0A')
        print(f'::{kind} title={title}::{text}', flush=True)


with open(listed, encoding='utf-8') as f:
    sites = [parse(line.strip()) for line in f if line.strip() and not line.startswith('#')]
# Windows would write the notices in a code page of its own.
sys.stdout.reconfigure(encoding='utf-8', errors='replace')
only = os.environ.get('SITES_ONLY')
if only:
    sites = [s for s in sites if re.search(only, s[0])]
with concurrent.futures.ThreadPoolExecutor(JOBS) as pool:
    results = list(pool.map(visit, sites))
with open(os.path.join(work, 'sites.json'), 'w', encoding='utf-8') as f:
    json.dump(results, f, ensure_ascii=False, indent=1)
notice('sites', [f"{r['name']}: {' -> '.join(r['verdicts'])}, text {' -> '.join(map(str, r['text'])) or '-'}, {r['errors']} kinds of script errors"
                 + (f" CRASH/HANG exit={r['code']}" if r['bad'] else '') for r in results])
# GitHub shows ten notices of a step: several sites share one.
size = max(1, -(-len(results) // 6))
for i in range(0, len(results), size):
    part = results[i:i + size]
    budget = 3700 // len(part)
    notice('sites: ' + ', '.join(r['name'] for r in part), ['\n'.join([f"## {r['name']}"] + r['lines'])[:budget] for r in part])
bad = [r['name'] for r in results if r['bad']]
if bad:
    notice('sites: crashed or hung', bad, 'error')
    sys.exit(1)
