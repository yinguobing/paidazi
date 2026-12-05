// 按住手指不动 5 秒：数一下 winit 那条"设不了光标"的错误打了几条，帧率掉多少。
//
// 2026-12-05 用户报："手指触摸的时候声音一卡一卡，松开就不卡"。怀疑点：按住期间
// 每帧都调 `set_cursor_position`，而 web 上 winit 不支持，每次都打一条 ERROR。
import puppeteer from 'puppeteer-core';

const url = process.argv[2] || 'http://127.0.0.1:8101/?dbg=1';
const b = await puppeteer.launch({
  executablePath: '/usr/bin/google-chrome',
  headless: 'new',
  args: ['--no-sandbox', '--enable-gpu', '--use-gl=angle', '--use-angle=vulkan', '--window-size=900,500'],
});
const p = await b.newPage();
await p.setViewport({ width: 780, height: 360, hasTouch: true, isMobile: true, deviceScaleFactor: 2.75 });
const logs = [];
p.on('console', (m) => logs.push(m.text()));

await p.goto(url, { waitUntil: 'load', timeout: 180000 });
const box = await p.evaluate(() => {
  const b = document.getElementById('start');
  const r = b.getBoundingClientRect();
  return { x: r.x + r.width / 2, y: r.y + r.height / 2 };
});
await p.mouse.click(box.x, box.y);

const hud = () => p.evaluate(() => document.getElementById('dbg')?.textContent ?? '');
let seen = false;
const t0 = Date.now();
while (Date.now() - t0 < 180000) {
  const t = await hud();
  if (/stage=Dealing/.test(t)) seen = true;
  if (seen && /stage=Idle/.test(t)) break;
  await new Promise((r) => setTimeout(r, 200));
}

const before = await hud();
const errBefore = logs.filter((l) => l.includes('could not set cursor')).length;

await p.touchscreen.touchStart(400, 330);
await new Promise((r) => setTimeout(r, 5000));
const during = await hud();
await p.touchscreen.touchEnd();
const errDuring = logs.filter((l) => l.includes('could not set cursor')).length;

console.log(JSON.stringify({ before, during, cursorErrors: errDuring - errBefore, total: errDuring }, null, 1));
await b.close();
