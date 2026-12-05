import puppeteer from 'puppeteer-core';
const b = await puppeteer.launch({ executablePath:'/usr/bin/google-chrome', headless:'new',
  args:['--no-sandbox','--enable-gpu','--use-gl=angle','--use-angle=vulkan','--window-size=1280,800']});
const p = await b.newPage();
await p.setViewport({width:1280,height:720});
const logs=[]; p.on('console',m=>logs.push(m.text()));
await p.goto('http://127.0.0.1:8103/?dbg=1',{waitUntil:'load',timeout:180000});
await p.waitForFunction(()=>document.title==='paidazi-ready',{timeout:180000});
await new Promise(r=>setTimeout(r,15000));
const audio = logs.filter(l=>/audio|Audio|声音|念牌|混音|sink|device/i.test(l)).slice(0,10)
  .map(l=>l.replace(/%c/g,'').replace(/color:[^ ]+/g,'').trim().slice(0,160));
const hud = await p.evaluate(()=>document.getElementById('dbg')?.textContent);
console.log(JSON.stringify({hud, audio}, null, 1));
await b.close();
