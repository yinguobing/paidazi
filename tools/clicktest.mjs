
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
import puppeteer from 'puppeteer-core';
const b = await puppeteer.launch({ executablePath:'/usr/bin/google-chrome', headless:'new',
  args:['--no-sandbox','--enable-gpu','--use-gl=angle','--use-angle=vulkan','--window-size=1280,800']});
const p = await b.newPage();
await p.setViewport({width:1280,height:720});

// 开局先开门（Idle）再发牌（Dealing）再开门 —— 要等**发完牌**那一次，
// 不是页面刚起来那次。踩过一次：早到的 gate=1 是空的。
const waitDealt = async (hud) => {
  const t0 = Date.now();
  let seenDeal = false;
  while (Date.now() - t0 < 120000) {
    const t = (await hud()) ?? '';
    if (/stage=Dealing/.test(t)) seenDeal = true;
    if (seenDeal && /stage=Idle/.test(t)) return true;
    await new Promise((r) => setTimeout(r, 200));
  }
  return false;
};

const logs=[]; p.on('console',m=>logs.push(m.text())); p.on('pageerror',e=>logs.push('ERR '+e.message));
const url = process.argv[2] || 'http://127.0.0.1:8099/?dbg=1';
await p.goto(url,{waitUntil:'load',timeout:120000});
await clickStart(p);
const hud = () => p.evaluate(()=>document.getElementById('dbg')?.textContent);
await waitDealt(hud);
await new Promise(r=>setTimeout(r,300));
// 找一张能悬停的牌
let spot=null;
for (const y of [600,640,680]) { for (let x=400;x<=900;x+=40) {
  await p.mouse.move(x,y); await new Promise(r=>setTimeout(r,40));
  const t = await hud(); if (/hov=Some/.test(t)) { spot={x,y,t}; break; } } if (spot) break; }
if (!spot) { console.log('NO HOVER'); await b.close(); process.exit(1); }
await new Promise(r=>setTimeout(r,300));
const before = await hud();
await p.mouse.down(); await new Promise(r=>setTimeout(r,120)); await p.mouse.up();
await new Promise(r=>setTimeout(r,900));
const after = await hud();
console.log(JSON.stringify({spot:{x:spot.x,y:spot.y}, before, after,
  clicks: logs.filter(l=>l.includes('web点击')), logs: logs.filter(l=>/打出|打牌|panic|ERROR/.test(l)).slice(-5)}, null, 1));
await p.screenshot({path:'/tmp/click.png'});
await b.close();
