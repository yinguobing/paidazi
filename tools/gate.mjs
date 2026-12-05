import puppeteer from 'puppeteer-core';
const b = await puppeteer.launch({ executablePath:'/usr/bin/google-chrome', headless:'new',
  args:['--no-sandbox','--enable-gpu','--use-gl=angle','--use-angle=vulkan','--window-size=900,600']});
const p = await b.newPage();
await p.setViewport({width:900,height:506,hasTouch:true,deviceScaleFactor:2});
await p.goto('http://127.0.0.1:8101/',{waitUntil:'load',timeout:120000});
await new Promise(r=>setTimeout(r,1200));
await p.screenshot({path:'/tmp/gate.png'});
console.log('title:', await p.title());
await b.close();
