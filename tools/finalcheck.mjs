
// 页面把 wasm 的导入推迟到第一次手势之后（音频要靠它解锁），探针得先真点一下按钮。
const clickStart = async (pg) => {
  const box = await pg.evaluate(() => {
    const b = document.getElementById('start');
    if (!b) return null;
    const r = b.getBoundingClientRect();
    return { x: r.x + r.width / 2, y: r.y + r.height / 2 };
  });
  if (!box) return false;
  await pg.mouse.click(box.x, box.y);
  return true;
};
// 出包前的最后一道自检：优化过的 dist 能不能起来、点牌能不能打出、有没有缺资源。
import puppeteer from 'puppeteer-core';
const url = process.argv[2] || 'http://127.0.0.1:8100/?dbg=1';
const b = await puppeteer.launch({ executablePath:'/usr/bin/google-chrome', headless:'new',
  args:['--no-sandbox','--enable-gpu','--use-gl=angle','--use-angle=vulkan','--window-size=1280,800']});
const p = await b.newPage();
await p.setViewport({width:1280,height:720});
const logs=[]; p.on('console',m=>logs.push(m.text())); p.on('pageerror',e=>logs.push('PAGEERROR '+e.message));
p.on('requestfailed', r=>logs.push('REQFAIL '+r.url()));
p.on('response', r=>{ if (r.status()>=400) logs.push(`HTTP ${r.status()} ${r.url()}`); });
await p.goto(url,{waitUntil:'load',timeout:180000});
const hud = () => p.evaluate(()=>document.getElementById('dbg')?.textContent ?? '');
let seen=false; const t0=Date.now();
while (Date.now()-t0 < 180000) { const t=await hud(); if (/stage=Dealing/.test(t)) seen=true;
  if (seen && /stage=Idle/.test(t)) break; await new Promise(r=>setTimeout(r,200)); }
await new Promise(r=>setTimeout(r,400));
// 找一张手牌，点下去
let spot=null;
for (const y of [620,650,680]) { for (let x=380;x<=900;x+=40) {
  await p.mouse.move(x,y); await new Promise(r=>setTimeout(r,40));
  if (/hov=Some/.test(await hud())) { spot={x,y}; break; } } if (spot) break; }
await new Promise(r=>setTimeout(r,300));
const before = await hud();
if (spot) { await p.mouse.down(); await new Promise(r=>setTimeout(r,100)); await p.mouse.up(); }
await new Promise(r=>setTimeout(r,900));
const after = await hud();
await p.screenshot({path:'/tmp/final.png'});
const bad = logs.filter(l=>/ERROR|PAGEERROR|REQFAIL|HTTP [45]|读不到|panic/i.test(l))
  .map(l=>l.replace(/%c/g,'').replace(/color:[^ ]+/g,'').trim()).slice(0,10);
console.log(JSON.stringify({spot, before, after, badLogs: bad, logCount: logs.length}, null, 1));
await b.close();
