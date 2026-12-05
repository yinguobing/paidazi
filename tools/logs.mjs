import puppeteer from 'puppeteer-core';
const b = await puppeteer.launch({ executablePath:'/usr/bin/google-chrome', headless:'new',
  args:['--no-sandbox','--enable-gpu','--use-gl=angle','--use-angle=vulkan','--window-size=1280,800']});
const p = await b.newPage();
await p.setViewport({width:1280,height:720});
const logs=[]; p.on('console',m=>logs.push(m.text()));
await p.goto('http://127.0.0.1:8104/',{waitUntil:'load',timeout:180000});
const box = await p.evaluate(()=>{const b=document.getElementById('start');const r=b.getBoundingClientRect();return {x:r.x+r.width/2,y:r.y+r.height/2};});
await p.mouse.click(box.x,box.y);
await p.waitForFunction(()=>document.title==='扣点子',{timeout:180000});
await new Promise(r=>setTimeout(r,8000));
console.log(logs.filter(l=>l.includes('贴图设置')).map(l=>l.replace(/%c/g,'').replace(/color:[^ ]+/g,'').trim().slice(0,150)).join('\n'));
await b.close();
