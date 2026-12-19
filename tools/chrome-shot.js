// chrome-shot.js <url> <out.png>: the reference picture (Chromium, 1280x800) for tools/compare-sites.sh
const { chromium } = require('playwright');
(async () => {
  const [url, out] = process.argv.slice(2);
  const b = await chromium.launch();
  const p = await b.newPage({ viewport: { width: 1280, height: 800 } });
  try { await p.goto(url, { waitUntil: 'load', timeout: 25000 }); } catch (e) { console.error('goto:', e.message.split('\n')[0]); }
  await p.waitForTimeout(3000);
  await p.screenshot({ path: out });
  await b.close();
})();
