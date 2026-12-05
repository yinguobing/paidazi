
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
// 模拟手机：竖屏 → 横屏、dpr 2.75、手指事件。检查分辨率上限生效后拾取还对不对。
import puppeteer from 'puppeteer-core';
const url = process.argv[2] || 'http://127.0.0.1:8101/?dbg=1';
const b = await puppeteer.launch({ executablePath:'/usr/bin/google-chrome', headless:'new',
  args:['--no-sandbox','--enable-gpu','--use-gl=angle','--use-angle=vulkan','--window-size=900,500']});
const p = await b.newPage();
// 780x360 CSS × dpr 2.75 ≈ 2145x990 物理像素，跟麒麟机横屏一个量级
await p.setViewport({width:780,height:360,hasTouch:true,isMobile:true,deviceScaleFactor:2.75});
const logs=[]; p.on('console',m=>logs.push(m.text())); p.on('pageerror',e=>logs.push('PAGEERROR '+e.message));
await p.goto(url,{waitUntil:'load',timeout:180000});
await clickStart(p);
const hud = () => p.evaluate(()=>document.getElementById('dbg')?.textContent ?? '');
const t0=Date.now(); let seen=false;
while (Date.now()-t0 < 180000) { const t=await hud(); if (/stage=Dealing/.test(t)) seen=true;
  if (seen && /stage=Idle/.test(t)) break; await new Promise(r=>setTimeout(r,200)); }
await new Promise(r=>setTimeout(r,800));
const canvasBox = await p.evaluate(()=>{
  const c=document.getElementById('bevy'); const r=c.getBoundingClientRect();
  return {rect:[Math.round(r.width),Math.round(r.height)], attr:[c.width,c.height],
          style:c.getAttribute('style'), dpr:window.devicePixelRatio};
});
await p.screenshot({path:'/tmp/phone.png'});
// 点三张牌：手牌数要**当场**从 14 掉到 13（等 AI 摸牌就又变回 14，看不出差别）
const taps=[];
for (const [x,y] of [[300,330],[390,330],[470,330]]) {
  await p.touchscreen.tap(x,y);
  await new Promise(r=>setTimeout(r,120));
  const now = await hud();
  await new Promise(r=>setTimeout(r,900));
  const later = await hud();
  const n = (t) => (t.match(/h0=(\d+)/) || [])[1];
  taps.push({x,y,after120ms:n(now),after1s:n(later),hov:(now.match(/hov=(\S+)/)||[])[1]});
}
await p.screenshot({path:'/tmp/phone-after.png'});
console.log(JSON.stringify({canvasBox, taps, bad: logs.filter(l=>/ERROR|panic/i.test(l)).slice(0,4)},null,1));
await b.close();
