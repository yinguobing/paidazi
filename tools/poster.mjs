// 出一张干净的封面图（不带调试条）：1280×720，进牌局后等动画停稳再拍。
import puppeteer from 'puppeteer-core';
const b = await puppeteer.launch({ executablePath:'/usr/bin/google-chrome', headless:'new',
  args:['--no-sandbox','--enable-gpu','--use-gl=angle','--use-angle=vulkan','--window-size=1280,800']});
const p = await b.newPage();
await p.setViewport({width:1280,height:720});
await p.goto('http://127.0.0.1:8101/',{waitUntil:'load',timeout:180000});
const box = await p.evaluate(()=>{const b=document.getElementById('start');const r=b.getBoundingClientRect();return {x:r.x+r.width/2,y:r.y+r.height/2};});
await p.mouse.click(box.x, box.y);
await p.waitForFunction(()=>document.title==='扣点子',{timeout:180000});
await new Promise(r=>setTimeout(r,14000));   // 等发牌和开局动画走完
await p.screenshot({path:process.argv[2] || '/tmp/poster.png'});
console.log('ok');
await b.close();
