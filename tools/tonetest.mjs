import puppeteer from 'puppeteer-core';
const b = await puppeteer.launch({ executablePath:'/usr/bin/google-chrome', headless:'new',
  args:['--no-sandbox','--enable-gpu','--use-gl=angle','--use-angle=vulkan','--window-size=800,600',
        '--autoplay-policy=no-user-gesture-required']});
const p = await b.newPage();
await p.setViewport({width:800,height:600});
await p.goto('http://127.0.0.1:8101/?dbg=1&tone=1',{waitUntil:'load',timeout:120000});
await new Promise(r=>setTimeout(r,3000));
await p.mouse.click(400,300);
await new Promise(r=>setTimeout(r,4000));
console.log('clicked');
await b.close();
