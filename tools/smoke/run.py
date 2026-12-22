#!/usr/bin/env python3
"""run.py <nexus executable> <work dir>: plays the test pages of pages.py in the real window and reports how smooth it
was. Uses a throwaway profile and no network besides a local server. On GitHub the report is also written as notices."""
import functools
import http.server
import os
import re
import subprocess
import sys
import threading
import time

exe, work = os.path.abspath(sys.argv[1]), os.path.abspath(sys.argv[2])
pages = os.path.join(work, 'pages')
subprocess.run([sys.executable, os.path.join(os.path.dirname(os.path.abspath(__file__)), 'pages.py'), pages], check=True)


class Quiet(http.server.SimpleHTTPRequestHandler):
    def log_message(self, *args):
        pass


server = http.server.ThreadingHTTPServer(('127.0.0.1', 0), functools.partial(Quiet, directory=pages))
threading.Thread(target=server.serve_forever, daemon=True).start()
base = f'http://127.0.0.1:{server.server_port}'


def cpu_seconds(process):
    """Processor time of a process that has ended."""
    if os.name == 'nt':
        import ctypes
        from ctypes import wintypes
        times = [wintypes.FILETIME() for _ in range(4)]
        if not ctypes.windll.kernel32.GetProcessTimes(wintypes.HANDLE(int(process._handle)), *[ctypes.byref(t) for t in times]):
            return 0.0
        return sum((t.dwHighDateTime << 32 | t.dwLowDateTime) for t in times[2:]) / 1e7
    return 0.0


def run(name, drive, engine='v8', limit=90, extra=None):
    profile = os.path.join(work, 'profile', name)
    os.makedirs(profile, exist_ok=True)
    drive_file = os.path.join(work, f'{name}.drive')
    with open(drive_file, 'w', encoding='utf-8') as f:
        f.write(drive)
    env = dict(os.environ, APPDATA=profile, LOCALAPPDATA=profile, XDG_CONFIG_HOME=profile, NEXUS_PERF='1',
               NEXUS_ENGINE=engine, NEXUS_DRIVE=drive_file, NEXUS_JS_CONSOLE='1', NEXUS_MAXIMIZED='1', **(extra or {}))
    log_path = os.path.join(work, f'{name}.log')
    began = time.time()
    with open(log_path, 'wb') as log:
        process = subprocess.Popen([exe, f'{base}/{name.split("-")[0]}.html'], env=env, stdout=log, stderr=subprocess.STDOUT)
        try:
            code = process.wait(limit)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait()
            code = 'hung'
        cpu = cpu_seconds(process)
    with open(log_path, encoding='utf-8', errors='replace') as log:
        return code, time.time() - began, cpu, log.read()


def quantile(values, f):
    values = sorted(values)
    return values[min(len(values) - 1, int(len(values) * f))] if values else 0.0


def report(name, result):
    code, wall, cpu, log = result
    pictures, draws, frames, loads, other, slow, copies, presents = [], [], [], [], [], [], [], []
    shown = []
    recent = []
    for line in log.splitlines():
        m = re.match(r'perf:\s+([\d.]+) s\s+([\d.]+) ms\s+(.*)', line)
        if not m:
            if re.search(r'error|panic|console|^js:|^media', line, re.I) and len(other) < 8:
                other.append(line[:200])
            continue
        at, ms, what = float(m[1]), float(m[2]), m[3]
        # What a freeze of the window was made of: its line and the ones before it.
        if ms > 500 and len(slow) < 12:
            slow += [x for x in recent[-6:] + [line] if x not in slow]
        recent.append(line)
        picture = re.match(r'media: picture ([\d.]+) late ([\d.]+) ms skipped (\d+)', what)
        if picture:
            pictures.append((at, float(picture[1]), float(picture[2]), int(picture[3])))
        elif what == 'window bar' and ms > 100:
            other.append(f'window bar took {ms:.0f} ms')
        elif what.startswith('copy page'):
            copies.append(ms)
        elif what == 'present':
            presents.append(ms)
        elif what.startswith('video on screen'):
            s = re.match(r'video on screen at ([\d.]+) refresh ([\d.]+)', what)
            shown.append((float(s[1]), float(s[2])))
        elif what.startswith('display refresh'):
            other.append(what)
        elif what.startswith('frame'):
            frames.append(ms)
        elif what.startswith('draw page') and 'rows=0 ' not in what:
            draws.append(ms)
        elif re.match(r'(parse|styles|layout|paint|load|boxes and styles)', what) and len(loads) < 10:
            loads.append(f'{what}={ms:.0f}')
    lines = [f'exit={code} wall={wall:.1f}s cpu={cpu:.1f}s']
    if pictures:
        # The first second is the start: decoders and caches warm up.
        steady = [p for p in pictures if p[0] - pictures[0][0] >= 1.0]
        gaps = [(b[0] - a[0]) * 1000 for a, b in zip(steady, steady[1:])]
        frame = quantile([(b[1] - a[1]) * 1000 for a, b in zip(steady, steady[1:]) if b[1] > a[1]], 0.5) or 33.3
        lines.append(f'video: pictures={len(pictures)} skipped={sum(p[3] for p in pictures)} last={pictures[-1][1]:.2f}s '
                     f'late med={quantile([p[2] for p in steady], .5):.1f} p95={quantile([p[2] for p in steady], .95):.1f} ms')
        lines.append(f'pace: frame={frame:.1f} ms gap med={quantile(gaps, .5):.1f} p95={quantile(gaps, .95):.1f} max={max(gaps, default=0):.0f} ms '
                     f'stutters={sum(g > frame * 1.5 for g in gaps)}/{len(gaps)}')
    if pictures and len(shown) > 40:
        # How many refreshes of the display each picture stays on the screen, after the first second. 0: replaced
        # before it was ever seen. A display shows an even video as a mix of two neighbouring counts only.
        period = shown[-1][1]
        times = [t for t, _ in shown if t - shown[0][0] >= 1000]
        counts = [round((b - a) / period) for a, b in zip(times, times[1:])]
        fit = frame / period
        low, high = int(fit + 0.02), int(fit + 0.98)
        odd = sum(c < low or c > high for c in counts)
        histogram = ' '.join(f'{c}x{counts.count(c)}' for c in sorted(set(counts)))
        lines.append(f'on screen: refresh={period:.2f} ms, ideal {low} or {high} refreshes a picture, odd={odd}/{len(counts)} ({histogram})')
    lines.append(f'window: frames={len(frames)} total={sum(frames):.0f} ms med={quantile(frames, .5):.1f} p95={quantile(frames, .95):.1f} '
                 f'max={max(frames, default=0):.0f} | page draw med={quantile(draws, .5):.1f} p95={quantile(draws, .95):.1f} ms')
    if presents:
        lines.append(f'screen: copy med={quantile(copies, .5):.1f} present med={quantile(presents, .5):.1f} p95={quantile(presents, .95):.1f} ms')
    if loads:
        lines.append('load: ' + ', '.join(loads))
    lines += [x.replace('perf: ', 'slow: ')[:160] for x in slow]
    lines += other
    return lines


def notice(title, lines):
    print(f'== {title}\n' + '\n'.join(lines), flush=True)
    if os.environ.get('GITHUB_ACTIONS'):
        text = '\n'.join(lines)[:3800].replace('%', '%25').replace('\r', '').replace('\n', '%0A')
        print(f'::notice title={title}::{text}', flush=True)


shot = os.path.join(work, 'watch.png')
scroll = ''.join(f'{3 + i * 0.05:.2f} scroll 120\n' for i in range(60))
notice('watch', report('watch', run('watch', f'12 shot {shot}\n13 quit\n')))
notice('watch with sound', report('watch_sound', run('watch_sound', '13 quit\n')))
notice('watch 60 pictures a second', report('watch_60', run('watch_60', '13 quit\n')))
notice('watch 1080p', report('watch_1080', run('watch_1080', '13 quit\n')))
notice('watch 1080p (Windows decoder)', report('watch_1080-windows', run('watch_1080-windows', '13 quit\n', extra={'NEXUS_WINDOWS_VIDEO': '1'})))
notice('watch 1080p60', report('watch_1080p60', run('watch_1080p60', '13 quit\n')))
notice('watch 1080p60 (Windows decoder)', report('watch_1080p60-windows', run('watch_1080p60-windows', '13 quit\n', extra={'NEXUS_WINDOWS_VIDEO': '1'})))
# The same without keeping step with the display.
notice('watch with sound (no vsync)', report('watch_sound-novsync', run('watch_sound-novsync', '13 quit\n', extra={'NEXUS_VSYNC': '0'})))
notice('watch 60 pictures a second (no vsync)', report('watch_60-novsync', run('watch_60-novsync', '13 quit\n', extra={'NEXUS_VSYNC': '0'})))
notice('scroll while playing', report('watch-scroll', run('watch-scroll', scroll + '9 quit\n')))
notice('start page scroll', report('home', run('home', scroll + '8 quit\n')))
notice('start page (own engine)', report('home-own', run('home-own', scroll + '8 quit\n', engine='')))
notice('media source', report('mse', run('mse', '8 quit\n')))
server.shutdown()
