#!/usr/bin/env python3
"""pages.py <out dir>: writes the test pages and pictures of the smoke test (needs ffmpeg). No network."""
import os
import random
import shutil
import subprocess
import sys

out = sys.argv[1]
os.makedirs(out, exist_ok=True)
data = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', '..', 'crates', 'nexus-media', 'tests', 'data')


def ffmpeg(*args):
    subprocess.run(['ffmpeg', '-loglevel', 'error', '-y', *args], check=True)


ffmpeg('-f', 'lavfi', '-i', 'testsrc2=size=336x188', '-frames:v', '1', f'{out}/thumb.jpg')
for name, size, rate in [('v720.mp4', '1280x720', 30), ('v720p60.mp4', '1280x720', 60), ('v1080.mp4', '1920x1080', 30)]:
    ffmpeg('-f', 'lavfi', '-i', f'testsrc2=size={size}:rate={rate}', '-f', 'lavfi', '-i', 'sine=frequency=330:sample_rate=44100',
           '-t', '14', '-c:v', 'libx264', '-profile:v', 'high', '-pix_fmt', 'yuv420p', '-crf', '30', '-g', '60',
           '-c:a', 'aac', '-b:a', '64k', '-movflags', '+faststart', f'{out}/{name}')
# The hard case: 1080p at 60 pictures a second with as much to decode as a video site sends.
ffmpeg('-f', 'lavfi', '-i', 'mandelbrot=size=1920x1080:rate=60', '-t', '14', '-c:v', 'libx264', '-profile:v', 'high',
       '-pix_fmt', 'yuv420p', '-b:v', '6000k', '-maxrate', '6000k', '-bufsize', '12000k', '-g', '120', '-movflags', '+faststart',
       f'{out}/v1080p60.mp4')
for name in ['test_long_v.mp4', 'test_long_a.mp4']:
    shutil.copy(os.path.join(data, name), f'{out}/{name}')

random.seed(5)
words = 'video music live new best world official remix how to the of and you watch tutorial review 2026 full episode'.split()
def text(n): return ' '.join(random.choice(words) for _ in range(n)).capitalize()
css = ['body{margin:0;font:14px Arial,sans-serif;background:#fff;color:#0f0f0f}',
 'ytd-app,ytd-watch-flexy,ytd-compact-video-renderer,ytd-comment-thread-renderer,ytd-thumbnail,yt-image,yt-formatted-string,ytd-menu-renderer{display:block}',
 '#columns{display:flex;gap:24px;padding:16px 24px}#primary{flex:1;min-width:0}#secondary{width:402px}',
 '#movie_player{position:relative;border-radius:12px;overflow:hidden;background:#000;width:854px;height:480px}',
 '#movie_player video{display:block;width:854px;height:480px}',
 '.ytp-chrome-bottom{position:absolute;bottom:0;left:12px;width:830px;height:48px}',
 '.ytp-progress-list{position:relative;height:5px;background:rgba(255,255,255,.2)}',
 '.ytp-play-progress,.ytp-load-progress{position:absolute;left:0;top:0;width:100%;height:100%;transform-origin:0 0;background:#f00}',
 '.ytp-load-progress{background:rgba(255,255,255,.4)}.ytp-time-display{color:#ddd;display:inline-block;margin-top:8px}',
 '.ytp-scrubber-container{position:absolute;left:0;top:-5px}.ytp-scrubber-button{width:13px;height:13px;border-radius:50%;background:#f00}',
 '#thumbnail{position:relative;display:block;width:168px;height:94px;border-radius:8px;overflow:hidden}#thumbnail img{width:168px;height:94px;display:block}',
 '.dismissible{display:flex;gap:8px;margin-bottom:8px}.details{flex:1;min-width:0}',
 '#video-title{display:-webkit-box;font-weight:500;line-height:20px;max-height:40px;overflow:hidden}',
 '.metadata-line{display:flex;flex-wrap:wrap;color:#606060;font-size:12px}.metadata-line span{margin-right:8px}',
 '.badge{display:inline-flex;align-items:center;background:#f2f2f2;border-radius:2px;padding:1px 4px;font-size:12px}',
 '.overlay{position:absolute;right:4px;bottom:4px;background:rgba(0,0,0,.8);color:#fff;border-radius:4px;padding:1px 4px;font-size:12px}',
 '.comment{display:flex;gap:16px;margin:16px 0}.avatar{width:40px;height:40px;border-radius:50%;background:#888}',
 '.actions{display:flex;gap:8px}.button{display:inline-flex;height:32px;padding:0 12px;border-radius:16px;background:#f2f2f2;align-items:center}',
 '#owner{display:flex;gap:12px;align-items:center;margin:12px 0}#description{background:#f2f2f2;border-radius:12px;padding:12px}']
# Many rules that mostly do not match, like a big application's sheet.
for i in range(3500):
    k = random.choice(['.yt-spec-%d', 'ytd-thing-%d .inner', '#x%d > div', '.a%d[dir="rtl"] span', 'html[dark] .b%d', '.c%d:hover .d', '[is-%d] #video-title'])
    css.append(k % i + '{color:#%06x;margin-left:%dpx}' % (random.randrange(1 << 24), i % 9))
def rec(i):
    return f'''<ytd-compact-video-renderer class="style-scope ytd-watch-next" lockup="true"><div id="dismissible" class="dismissible style-scope"><ytd-thumbnail class="style-scope" use-hovered-property=""><a id="thumbnail" class="yt-simple-endpoint inline-block style-scope ytd-thumbnail" href="#v{i}"><yt-image class="style-scope"><img alt="" class="yt-core-image" src="thumb.jpg"></yt-image><div id="overlays" class="style-scope"><span class="overlay style-scope">{i%9+1}:{i*7%60:02}</span></div></a></ytd-thumbnail><div class="details style-scope"><div class="metadata style-scope"><h3 class="style-scope"><span id="video-title" class="style-scope" title="{text(8)}">{text(9)}</span></h3><div class="secondary-metadata style-scope"><div class="byline-container style-scope"><yt-formatted-string class="style-scope">{text(2)}</yt-formatted-string></div><div class="metadata-line style-scope"><span class="inline-metadata-item style-scope">{i*13%900} Aufrufe</span><span class="inline-metadata-item style-scope">vor {i%11+1} Monaten</span></div><div class="badges style-scope"><span class="badge style-scope">Neu</span></div></div></div><div class="menu style-scope"><ytd-menu-renderer class="style-scope"><div class="top-level-buttons style-scope"></div><button class="dropdown-trigger style-scope" aria-label="Aktionen">⋮</button></ytd-menu-renderer></div></div></div></ytd-compact-video-renderer>'''
def comment(i):
    return f'''<ytd-comment-thread-renderer class="style-scope"><div class="comment style-scope"><div class="avatar"></div><div class="main style-scope"><div class="header style-scope"><span class="author style-scope">@{text(1)}{i}</span> <span class="time style-scope">vor {i%7+1} Tagen</span></div><div class="content style-scope"><yt-formatted-string class="style-scope" slot="content">{text(30)}</yt-formatted-string></div><div class="actions style-scope"><div class="button">👍 {i*3}</div><div class="button">Antworten</div></div></div></div></ytd-comment-thread-renderer>'''
html = f'''<!doctype html><html><meta charset="utf-8"><style>{''.join(css)}</style><body><ytd-app class="style-scope"><div id="content" class="style-scope"><ytd-watch-flexy class="style-scope" role="main"><div id="columns" class="style-scope"><div id="primary" class="style-scope"><div id="movie_player" class="html5-video-player"><video src="VIDEO" autoplay MUTED></video><div class="ytp-chrome-bottom"><div class="ytp-progress-bar" role="slider" aria-valuemin="0" aria-valuemax="10" aria-valuenow="0"><div class="ytp-progress-list"><div class="ytp-load-progress" style="transform: scaleX(0.3)"></div><div class="ytp-play-progress" style="transform: scaleX(0)"></div><div class="ytp-scrubber-container" style="transform: translateX(0px)"><div class="ytp-scrubber-button"></div></div></div></div><div class="ytp-time-display"><span class="ytp-time-current">0:00</span> / <span class="ytp-time-duration">0:10</span></div></div></div><h1>{text(10)}</h1><div id="owner"><div class="avatar"></div><div><div>{text(2)}</div><div style="color:#606060">1,2 Mio. Abonnenten</div></div><div class="button">Abonnieren</div></div><div class="actions"><div class="button">👍 12.345</div><div class="button">Teilen</div><div class="button">Speichern</div></div><div id="description"><yt-formatted-string>{text(80)}</yt-formatted-string></div><div id="comments">{''.join(comment(i) for i in range(30))}</div></div><div id="secondary" class="style-scope">{''.join(rec(i) for i in range(40))}</div></div></ytd-watch-flexy></div></ytd-app>
<script>
const bar = document.querySelector('.ytp-play-progress'), slider = document.querySelector('.ytp-progress-bar'), cur = document.querySelector('.ytp-time-current');
const video = document.querySelector('video'), scrub = document.querySelector('.ytp-scrubber-container');
let last = '';
setInterval(() => {{
  const t = video.currentTime || 0;
  bar.style.transform = 'scaleX(' + (t / 14).toFixed(4) + ')';
  scrub.style.transform = 'translateX(' + (t * 83).toFixed(1) + 'px)';
  slider.setAttribute('aria-valuenow', t.toFixed(0));
  const s = '0:' + String(Math.floor(t)).padStart(2, '0');
  if (s !== last) {{ cur.textContent = last = s; }}
}}, 250);
</script></body></html>'''

for name, video, muted in [('watch', 'v720.mp4', 'muted'), ('watch_sound', 'v720.mp4', ''), ('watch_60', 'v720p60.mp4', ''),
                           ('watch_1080', 'v1080.mp4', ''), ('watch_1080p60', 'v1080p60.mp4', 'muted')]:
    with open(f'{out}/{name}.html', 'w', encoding='utf-8') as f:
        page = html.replace('src="VIDEO" autoplay MUTED', f'src="{video}" autoplay {muted}')
        # Sound never starts by itself: a script starts it, as a video site does after the click on the video.
        f.write(page if muted else page.replace("let last = '';", "let last = '';\nvideo.play();"))

# What a video site does while one scrolls: more comments come in, a few at a time.
GROW = """<script>
const list = document.getElementById('comments'), seed = Array.from(list.children).slice(0, 4).map(c => c.outerHTML).join('');
let lots = 0;
const more = setInterval(() => { const d = document.createElement('div'); d.innerHTML = seed; list.appendChild(d); if (++lots >= 14) clearInterval(more); }, 600);
</script></body></html>"""
with open(f'{out}/watch_sound.html', encoding='utf-8') as f:
    page = f.read()
with open(f'{out}/watch_grow.html', 'w', encoding='utf-8') as f:
    f.write(page.replace('</body></html>', GROW))

random.seed(7)
words = 'video music live new best world official remix how to the of and you watch tutorial review 2026 full episode'.split()
def text(n): return ' '.join(random.choice(words) for _ in range(n)).capitalize()
css = 'body{margin:0;font:14px Arial,sans-serif;color:#0f0f0f}#grid{display:flex;flex-wrap:wrap;gap:16px;padding:16px}.card{width:300px}.thumb{position:relative;border-radius:12px;overflow:hidden;width:300px;height:169px}.thumb img{width:300px;height:169px;display:block}.time{position:absolute;right:6px;bottom:6px;background:rgba(0,0,0,.8);color:#fff;border-radius:4px;padding:1px 4px;font-size:12px}.meta{display:flex;gap:12px;margin-top:8px}.avatar{width:36px;height:36px;border-radius:50%;background:#888;flex:none}h3{margin:0;font-size:14px;line-height:20px;max-height:40px;overflow:hidden}.sub{color:#606060;font-size:12px}'
cards = ''.join(f'<div class=card><a class=thumb href=#{i}><img src=thumb.jpg alt=""><span class=time>{i%9+1}:{i*7%60:02}</span></a><div class=meta><div class=avatar></div><div><h3>{text(9)}</h3><div class=sub>{text(2)}</div><div class=sub>{i*13%900} Aufrufe · vor {i%11+1} Monaten</div></div></div></div>' for i in range(120))
open(f'{out}/home.html', 'w', encoding='utf-8').write(f'<!doctype html><meta charset=utf-8><style>{css}</style><div id=grid>{cards}</div>')

with open(f'{out}/mse.html', 'w', encoding='utf-8') as f:
    f.write('''<!doctype html><video autoplay muted></video><script>
const video = document.querySelector('video');
const ms = new MediaSource();
video.src = URL.createObjectURL(ms);
const get = (url) => new Promise((res) => { const x = new XMLHttpRequest(); x.open('GET', url); x.responseType = 'arraybuffer'; x.onload = () => res(x.response); x.send(); });
ms.addEventListener('sourceopen', async () => {
  const v = ms.addSourceBuffer('video/mp4; codecs="avc1.64001f"'), a = ms.addSourceBuffer('audio/mp4; codecs="mp4a.40.2"');
  const [vb, ab] = await Promise.all([get('test_long_v.mp4'), get('test_long_a.mp4')]);
  const feed = (sb, buf) => { let at = 0; const step = () => { if (at >= buf.byteLength) return; sb.appendBuffer(new Uint8Array(buf, at, Math.min(20000, buf.byteLength - at))); at += 20000; }; sb.addEventListener('updateend', step); step(); };
  feed(v, vb); feed(a, ab);
});
setTimeout(() => console.log('t=' + video.currentTime.toFixed(2) + ' dur=' + video.duration + ' size=' + video.videoWidth + 'x' + video.videoHeight + ' paused=' + video.paused + ' buffered=' + (video.buffered.length ? video.buffered.end(0).toFixed(2) : '-')), 5000);
</script>
''')
