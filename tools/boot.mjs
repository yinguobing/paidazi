import puppeteer from 'puppeteer-core';
const b = await puppeteer.launch({ executablePath:'/usr/bin/google-chrome', headless:'new',
  args:['--no-sandbox','--enable-gpu','--use-gl=angle','--use-angle=vulkan','--window-size=1280,800']});
const p = await b.newPage();
await p.setViewport({width:1280,height:720});
const logs=[]; p.on('console',m=>logs.push('[console] '+m.text())); p.on('pageerror',e=>logs.push('[pageerror] '+e.message));
p.on('requestfailed', r=>logs.push('[reqfail] '+r.url()));
await p.goto('http://127.0.0.1:8107/?wins=3',{waitUntil:'load',timeout:180000});
const box = await p.evaluate(()=>{const b=document.getElementById('start');const r=b.getBoundingClientRect();return {x:r.x+r.width/2,y:r.y+r.height/2};});
await p.mouse.click(box.x, box.y);
await new Promise(r=>setTimeout(r,15000));
const st = await p.evaluate(()=>({
  title: document.title,
  dbg: document.getElementById('dbg')?.textContent ?? null,
  err: document.getElementById('err')?.textContent ?? null,
  canvas: (()=>{const c=document.getElementById('bevy'); const r=c.getBoundingClientRect();
    return {rect:[Math.round(r.width),Math.round(r.height)], attr:[c.width,c.height], style:c.getAttribute('style')};})(),
}));
await p.screenshot({path:'/tmp/boot.png'});
console.log(JSON.stringify(st,null,1));
console.log(logs.filter(l=>/error|Error|faile|context|audio|Audio/i.test(l)).slice(0,10).join('\n'));
await b.close();
