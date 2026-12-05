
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
// 用本机 PulseAudio 把网页版的声音录下来：有波形就是真在出声。
import puppeteer from 'puppeteer-core';
const url = process.argv[2] || 'http://127.0.0.1:8101/?dbg=1';
const b = await puppeteer.launch({ executablePath:'/usr/bin/google-chrome', headless:'new',
  args:['--no-sandbox','--enable-gpu','--use-gl=angle','--use-angle=vulkan','--window-size=1280,800',
        '--autoplay-policy=no-user-gesture-required',
        '--use-fake-ui-for-media-stream','--alsa-output-device=default']});
const p = await b.newPage();
await p.setViewport({width:1280,height:720});
const logs=[]; p.on('console',m=>logs.push(m.text()));
await p.goto(url,{waitUntil:'load',timeout:180000});
await clickStart(p);
await p.mouse.click(640,600);            // 一次真实手势
await p.waitForFunction(()=>document.title==='paidazi-ready',{timeout:180000});
await new Promise(r=>setTimeout(r,20000));
const hud = await p.evaluate(()=>({
  top: document.getElementById('dbg')?.textContent,
  ctx: document.getElementById('dbg2')?.textContent,
}));
console.log(JSON.stringify({hud, audio: logs.filter(l=>/audio|念牌|混音|device/i.test(l)).map(l=>l.replace(/%c/g,'').replace(/color:[^ ]+/g,'').trim().slice(0,120)).slice(0,6)}, null, 1));
await b.close();
