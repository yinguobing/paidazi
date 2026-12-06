import puppeteer from 'puppeteer-core';
const b = await puppeteer.launch({ executablePath:'/usr/bin/google-chrome', headless:'new',
  args:['--no-sandbox','--enable-gpu','--use-gl=angle','--use-angle=vulkan','--window-size=900,700']});
const p = await b.newPage();
await p.setViewport({width:780,height:360,hasTouch:true,isMobile:true,deviceScaleFactor:2.75});
const logs=[]; p.on('console',m=>logs.push(m.text())); p.on('pageerror',e=>logs.push('PAGEERROR '+e.message));
await p.goto('http://127.0.0.1:8107/?probe=1',{waitUntil:'load',timeout:180000});
// 模拟 App 的安全区：顶部胶囊 88px、底部互动条 34px
await p.evaluate(() => {
  const r = document.documentElement.style;
  r.setProperty('--safe-top', '88px');
  r.setProperty('--safe-bottom', '34px');
  r.setProperty('--safe-left', '0px');
  r.setProperty('--safe-right', '0px');
});
await new Promise(r=>setTimeout(r,800));
const box = await p.evaluate(()=>{const b=document.getElementById('start');const r=b.getBoundingClientRect();return {x:r.x+r.width/2,y:r.y+r.height/2};});
await p.mouse.click(box.x, box.y);
await new Promise(r=>setTimeout(r,15000));
const st = await p.evaluate(()=>({
  title: document.title,
  dbg: document.getElementById('dbg')?.textContent ?? null,
  canvas: (()=>{const c=document.getElementById('bevy'); const r=c.getBoundingClientRect();
    return {rect:[Math.round(r.width),Math.round(r.height)], attr:[c.width,c.height], style:c.getAttribute('style')};})(),
}));
await p.screenshot({path:'/tmp/safe.png'});
console.log(JSON.stringify(st,null,1));
console.log(logs.filter(l=>/error|Error|audio|Audio/i.test(l)).slice(0,6).join('\n'));
await b.close();
