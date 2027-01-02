"""yt_probe.py <lazuli.exe> [video-id ...]: woher die Werbedaten von YouTube kommen. Wegwerf-Profil, eigene Listenkopie;
liest aus dem echten Profil nur den Ordner lists."""
import os, shutil, subprocess, sys, tempfile, threading
SECS = 80
PRE = r"""// Stumm, was auch immer die Seite will: jedes Element beginnt stumm und mit Lautstaerke 0 und bleibt es.
(function(){function find(k){var e=document.createElement('video');for(var o=e;o;o=Object.getPrototypeOf(o)){var d=Object.getOwnPropertyDescriptor(o,k);if(d&&d.set)return[o,d]}}
var M=find('muted'),V=find('volume'),S=find('src'),A=Element.prototype.setAttribute,C=Document.prototype.createElement;
function still(e){if(e&&/^(video|audio)$/i.test(e.localName||'')){M[1].set.call(e,true);V[1].set.call(e,0)}}
function force(f,v){Object.defineProperty(f[0],f[2],{configurable:true,enumerable:f[1].enumerable,get:f[1].get,set:function(x){f[1].set.call(this,/^(video|audio)$/i.test(this.localName||'')?v:x)}})}
M[2]='muted';V[2]='volume';force(M,true);force(V,0);
Object.defineProperty(S[0],'src',{configurable:true,enumerable:S[1].enumerable,get:S[1].get,set:function(x){still(this);S[1].set.call(this,x)}});
Element.prototype.setAttribute=function(k){if(k==='src')still(this);return A.apply(this,arguments)};
var R=Element.prototype.removeAttribute;Element.prototype.removeAttribute=function(k){if(k==='muted'&&/^(video|audio)$/i.test(this.localName||''))return;return R.apply(this,arguments)};
document.createElement=function(){var e=C.apply(document,arguments);still(e);return e};
window.Audio=function(u){var e=document.createElement('audio');if(u)e.src=u;return e};
setInterval(function(){[].forEach.call(document.querySelectorAll('video,audio'),still)},50);
})();
(function(){
var say=function(){console.log('YTP '+[].slice.call(arguments).join(' '))};
var KEYS=['adPlacements','adSlots','playerAds'];
function has(d,n){var f=[];(function w(x,p,l){if(!x||typeof x!=='object'||l>4)return;KEYS.forEach(function(k){if(x[k]!==undefined)f.push(p+k)});
 Object.keys(x).slice(0,40).forEach(function(k){if(KEYS.indexOf(k)<0)w(x[k],p+k+'.',l+1)})})(d,'',0);return f.slice(0,6).join(',')}
var seen={},P=JSON.parse;JSON.parse=function(t){var d=P.apply(this,arguments);if(typeof t==='string'&&t.length>5000){var h=has(d);if(h){var k=t.length>200000?'gross':t.length;seen[k]=(seen[k]||0)+1;if(seen[k]===1)say('JSON.parse',t.length,h,'ANFANG',t.slice(0,160).replace(/\s+/g,' '),'VIDEO',(/"videoId":"([^"]+)/.exec(t)||[])[1],'AUFRUF',String(new Error().stack).split('\n').slice(2,5).join(' | ').replace(/\s+/g,' '))}}return d};
var F=window.fetch;window.fetch=function(a){var u=String(a&&a.url||a);var r=F.apply(this,arguments);
 if(/youtubei|watch\?|playlist/.test(u)){say('fetch',u.split('?')[0]);r.then(function(x){x.clone().text().then(function(t){say('antwort',u.split('?')[0],t.length,KEYS.filter(function(k){return t.indexOf('"'+k+'"')>=0}).join(',')||'keine')})})}return r};
var O=XMLHttpRequest.prototype.open;XMLHttpRequest.prototype.open=function(m,u){if(/youtubei|watch\?/.test(u))say('xhr',String(u).split('?')[0]);return O.apply(this,arguments)};
var d=Object.getOwnPropertyDescriptor(HTMLIFrameElement.prototype,'contentWindow');
if(d&&d.get)Object.defineProperty(HTMLIFrameElement.prototype,'contentWindow',{configurable:true,get:function(){var w=d.get.call(this);
 try{if(w&&!w.__ytp&&w.fetch){w.__ytp=1;say('rahmen',this.src||'about:blank');var f=w.fetch;w.fetch=function(a){say('RAHMEN-fetch',String(a&&a.url||a).split('?')[0]);return f.apply(this,arguments)}}}catch(e){}return w}});
var n=0,last='';setInterval(function(){n++;var p=document.querySelector('#movie_player'),s='kein player';
 if(p){var r=null;try{r=p.getPlayerResponse&&p.getPlayerResponse()}catch(e){}var v=p.querySelector('video');
  s='ad-showing='+p.classList.contains('ad-showing')+' daten='+(r?has(r)||'keine':'?')+' video='+(v?Math.floor(v.currentTime/5)*5+'/'+Math.round(v.duration):'-')+' fehler='+(!!p.querySelector('.ytp-error'))}
 if(document.querySelector('ytd-enforcement-message-view-model'))s+=' SPERRHINWEIS';
 if(document.querySelector('ytd-consent-bump-v2-lightbox')||/consent/.test(location.host))s+=' ZUSTIMMUNG';
 if(n>4&&!window.__no){var b=[].slice.call(document.querySelectorAll('ytd-consent-bump-v2-lightbox button,form button')).filter(function(b){return /Alle ablehnen|Reject all/i.test(b.textContent+(b.getAttribute('aria-label')||''))})[0];if(b){window.__no=1;say('klick ablehnen');b.click()}}
 if(n===40){var a=[].slice.call(document.querySelectorAll('#related a[href*="/watch?v="],ytd-watch-next-secondary-results-renderer a[href*="/watch?v="]'))[0];say('klick naechstes video',a?a.getAttribute('href').slice(0,24):'keins');if(a)a.click()}
 if(s!==last){last=s;say('stand',n,s)}},1000);
addEventListener('load',function(){say('inline',has(window.ytInitialPlayerResponse)||'keine')});
})()"""
real = os.path.join(os.environ['APPDATA'], 'Nexus', 'lists')
for vid in sys.argv[2:] or ['AfM4x4Bs2lA', '9bZkp7q19f0']:
    w = tempfile.mkdtemp(prefix='lazuli-yt-')
    shutil.copytree(real, os.path.join(w, 'Nexus', 'lists'))
    # Liegt own.txt neben dem Skript, kommen diese Regeln dazu, auch bei einer exe, die sie noch nicht hat.
    own = os.path.join(os.path.dirname(os.path.abspath(__file__)), 'own.txt')
    if os.path.exists(own):
        lists = os.path.join(w, 'Nexus', 'lists')
        for f in os.listdir(lists):
            if f.endswith('.dat'): os.remove(os.path.join(lists, f))
        open(lists + '/easylist.txt', 'a', encoding='utf-8').write('\n' + open(own, encoding='utf-8').read())
    open(w + '/p.js', 'w', encoding='utf-8').write(PRE)
    open(w + '/d', 'w').write('%.1f shot %s\n%.1f quit\n' % (SECS - 2, os.path.abspath('yt-%s.png' % vid), SECS))
    env = dict(os.environ, APPDATA=w, LOCALAPPDATA=w, NEXUS_ENGINE='v8', NEXUS_PLAYER='1', NEXUS_JS_CONSOLE='1', NEXUS_JS_PRELUDE=w + '/p.js', NEXUS_DRIVE=w + '/d')
    p = subprocess.Popen([sys.argv[1], 'https://www.youtube.com/watch?v=' + vid], env=env, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
    kill = threading.Timer(SECS + 15, p.kill); kill.start()
    print('=====', vid, flush=True)
    for raw in p.stderr:
        line = raw.decode('utf-8', 'replace').rstrip()
        if 'YTP ' in line or 'left out:' in line or ('load:' in line and ('youtubei' in line or '/watch?' in line)):
            print(line.split('?')[0][:300] if 'load:' in line else line[:900], flush=True)
    p.wait(); kill.cancel(); shutil.rmtree(w, ignore_errors=True)
