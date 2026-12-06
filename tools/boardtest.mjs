import puppeteer from 'puppeteer-core';
const b = await puppeteer.launch({ executablePath:'/usr/bin/google-chrome', headless:'new',
  args:['--no-sandbox','--enable-gpu','--use-gl=angle','--use-angle=vulkan','--window-size=1280,800']});
const p = await b.newPage();
await p.setViewport({width:1280,height:720});
const logs=[]; p.on('console',m=>logs.push(m.text()));
await p.goto('http://127.0.0.1:8106/',{waitUntil:'load',timeout:180000});
const box = await p.evaluate(()=>{const b=document.getElementById('start');const r=b.getBoundingClientRect();return {x:r.x+r.width/2,y:r.y+r.height/2};});
await p.mouse.click(box.x,box.y);
await p.waitForFunction(()=>document.title==='扣点子',{timeout:180000});
// 模拟引擎回调：赢一局、输一局
const out = await p.evaluate(() => {
  const before = localStorage.getItem('paidazi.wins');
  window.paidaziRoundEnd(false);
  const afterLose = localStorage.getItem('paidazi.wins');
  window.paidaziRoundEnd(true);
  window.paidaziRoundEnd(true);
  const afterWin = localStorage.getItem('paidazi.wins');
  return { before, afterLose, afterWin, hasToy: !!window.toy, btn: !!document.getElementById('boardBtn') };
});
console.log(JSON.stringify(out, null, 1));
console.log('SDK 相关日志:', logs.filter(l=>/toy|榜单/i.test(l)).slice(0,5));
await b.close();
