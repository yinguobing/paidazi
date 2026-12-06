import puppeteer from 'puppeteer-core';
const b = await puppeteer.launch({ executablePath:'/usr/bin/google-chrome', headless:'new',
  args:['--no-sandbox','--enable-gpu','--use-gl=angle','--use-angle=vulkan','--window-size=900,600']});
const ctx = b.defaultBrowserContext();
await ctx.overridePermissions('http://127.0.0.1:8107', ['clipboard-read','clipboard-write']);
const p = await b.newPage();
await p.setViewport({width:900,height:506,hasTouch:true,deviceScaleFactor:2});
const logs=[]; p.on('console',m=>logs.push(m.text()));
await p.goto('http://127.0.0.1:8107/?wins=7',{waitUntil:'load',timeout:120000});
await p.evaluate(()=>{ localStorage.setItem('paidazi.wins','7'); });
// 让按钮露出来
await p.evaluate(()=>{ if (window.__showShare) window.__showShare(); });
await new Promise(r=>setTimeout(r,300));
await p.evaluate(()=>document.getElementById('shareBtn').click());
await new Promise(r=>setTimeout(r,1200));
const out = await p.evaluate(async () => {
  let clip = null;
  try { clip = await navigator.clipboard.readText(); } catch (e) { clip = 'ERR ' + e.message; }
  const toast = [...document.querySelectorAll('div')]
    .filter(d => d.style && d.style.zIndex === '60')
    .map(d => d.textContent).join(' | ') || null;
  return { clip, toast, hasNavigatorShare: !!navigator.share };
});
console.log(JSON.stringify(out, null, 1));
await b.close();
