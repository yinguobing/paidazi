
// 页面把 wasm 的导入推迟到第一次手势之后（音频要靠它解锁），探针得先真点一下按钮。
const clickStart = async (pg) => {
  const box = await pg.evaluate(() => {
    const b = document.getElementById('start');
    if (!b) return null;
    const r = b.getBoundingClientRect();
    return { x: r.x + r.width / 2, y: r.y + r.height / 2 };
  });
  if (!box) return false;
  await pg.mouse.click(box.x, box.y);
  return true;
};
// 本地探针：用真 GPU 的 headless Chrome 打开 web 构建，扫一遍屏幕看拾取成不成立。
//
//   node tools/web-probe.mjs [url] [--shot out.png]
//
// 依赖 spike-toy 里的 puppeteer-core（NODE_PATH 指过去，不往仓库里塞 node_modules）。
import puppeteer from 'puppeteer-core';

const url = process.argv[2] || 'http://127.0.0.1:8099/';
const shotIdx = process.argv.indexOf('--shot');
const shot = shotIdx > 0 ? process.argv[shotIdx + 1] : '/tmp/web-probe.png';

const browser = await puppeteer.launch({
  executablePath: '/usr/bin/google-chrome',
  headless: 'new',
  args: [
    '--no-sandbox',
    '--enable-gpu',
    '--use-gl=angle',
    '--use-angle=vulkan',
    '--window-size=1280,800',
  ],
});
const page = await browser.newPage();
await page.setViewport({ width: 1280, height: 720 });
const logs = [];
page.on('console', (m) => logs.push(m.text()));
page.on('pageerror', (e) => logs.push('PAGE ERROR: ' + e.message));
page.on('requestfailed', (r) => logs.push('REQ FAIL: ' + r.url()));

await page.goto(url, { waitUntil: 'load', timeout: 120000 });

// 点开始：撤盖板（用 JS 点，盖板可能已经被 title 那一路撤掉了，puppeteer 会挑不中）
await page.evaluate(() => document.getElementById('start')?.click());

// 等 Rust 把 title 改成 paidazi-ready（= 第一帧真画出来了）
const t0 = Date.now();
try {
  await page.waitForFunction(() => document.title === 'paidazi-ready', { timeout: 180000 });
} catch {
  logs.push('TIMEOUT: title 没变成 paidazi-ready');
}
// 发牌/掷骰子那段门禁是关着的（`gate=0 stage=Dealing`，约 10 秒），
// 这时候点牌本来就不该有反应 —— 要等 `gate=1` 再扫。
try {
  await page.waitForFunction(
    () => (document.getElementById('dbg')?.textContent ?? '').includes('gate=1'),
    { timeout: 120000 },
  );
} catch {
  logs.push('TIMEOUT: 门禁一直没开（gate 停在 0）');
}
const bootMs = Date.now() - t0;
await new Promise((r) => setTimeout(r, 1500));

const read = () =>
  page.evaluate(() => ({
    dbg: document.getElementById('dbg')?.textContent ?? null,
    title: document.title,
  }));

const hud0 = await read();
await page.screenshot({ path: shot.replace(/\.png$/, '-idle.png') });

// 扫一遍下半屏，找哪里能悬停到自己的手牌
const probes = [];
for (const y of [500, 560, 600, 640, 680]) {
  for (let x = 320; x <= 960; x += 40) {
    await page.mouse.move(x, y);
    await new Promise((r) => setTimeout(r, 30));
    const h = await read();
    const m = h.dbg && h.dbg.match(/hov=Some/);
    if (m) probes.push({ x, y });
  }
}

let shotTaken = false;
if (probes.length) {
  const { x, y } = probes[Math.floor(probes.length / 2)];
  await page.mouse.move(x, y);
  await new Promise((r) => setTimeout(r, 300));
  await page.screenshot({ path: shot });
  shotTaken = true;
  await page.mouse.click(x, y);
  await new Promise((r) => setTimeout(r, 1200));
}

const hudPreClick = await page.evaluate(() => document.getElementById('dbg')?.textContent ?? null);
const hud1 = await read();
const clean = logs
  .map((l) => l.replace(/%c/g, '').replace(/color:[^\s]+/g, '').trim())
  .filter((l) => /panic|ERROR|WARN|FAIL|TIMEOUT|打出|打牌/.test(l));

console.log(
  JSON.stringify(
    { url, bootMs, hudIdle: hud0, hoverCount: probes.length, firstHovers: probes.slice(0, 4), hudAtClickSpot: hudPreClick, hudAfterClick: hud1, shot: shotTaken ? shot : null, logs: clean.slice(0, 15) },
    null,
    1,
  ),
);
await browser.close();
