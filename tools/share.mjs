import puppeteer from 'puppeteer-core';
const b = await puppeteer.launch({ executablePath:'/usr/bin/google-chrome', headless:'new',
  args:['--no-sandbox','--enable-gpu','--use-gl=angle','--use-angle=vulkan','--window-size=900,600']});
const p = await b.newPage();
await p.setViewport({width:900,height:506,hasTouch:true,deviceScaleFactor:2});
await p.goto('http://127.0.0.1:8107/?wins=7',{waitUntil:'load',timeout:120000});
await new Promise(r=>setTimeout(r,800));
const out = await p.evaluate(() => ({
  welcome: document.getElementById('welcome')?.textContent ?? null,
  shareBtn: !!document.getElementById('shareBtn'),
  boardBtn: !!document.getElementById('boardBtn'),
}));
await p.screenshot({path:'/tmp/share-gate.png'});
console.log(JSON.stringify(out, null, 1));
await b.close();
