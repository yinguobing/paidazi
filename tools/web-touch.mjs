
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
// 触屏探针：用 CDP 的手指事件（不是鼠标）验证"点牌"这条链路。
//
//   node tools/web-touch.mjs [url]
//
// 手机上没有鼠标，`touch_as_pointer` 那段翻译是唯一入口；它在桌面 Chrome 里
// 也能用 `hasTouch` 模拟，所以真机之前先在这儿跑一遍。
import puppeteer from 'puppeteer-core';

const url = process.argv[2] || 'http://127.0.0.1:8099/';

const browser = await puppeteer.launch({
  executablePath: '/usr/bin/google-chrome',
  headless: 'new',
  args: ['--no-sandbox', '--enable-gpu', '--use-gl=angle', '--use-angle=vulkan', '--window-size=1280,800'],
});
const page = await browser.newPage();
await page.setViewport({ width: 1280, height: 720, hasTouch: true, isMobile: true, deviceScaleFactor: 1 });

// 开局先开门（Idle）再发牌（Dealing）再开门 —— 要等**发完牌**那一次。
const waitDealt = async (hud) => {
  const t0 = Date.now();
  let seenDeal = false;
  while (Date.now() - t0 < 120000) {
    const t = (await hud()) ?? '';
    if (/stage=Dealing/.test(t)) seenDeal = true;
    if (seenDeal && /stage=Idle/.test(t)) return true;
    await new Promise((r) => setTimeout(r, 200));
  }
  return false;
};

const logs = [];
page.on('console', (m) => logs.push(m.text()));
page.on('pageerror', (e) => logs.push('PAGE ERROR: ' + e.message));

await page.goto(url, { waitUntil: 'load', timeout: 120000 });
await page.waitForSelector('#start', { timeout: 120000 });
await page.touchscreen.tap(640, 400); // 点"点击开始"
try {
  await page.waitForFunction(() => document.title === 'paidazi-ready', { timeout: 180000 });
} catch {
  logs.push('TIMEOUT: 没等到 paidazi-ready');
}
const read = () => page.evaluate(() => document.getElementById('dbg')?.textContent ?? null);
await waitDealt(read);
await new Promise((r) => setTimeout(r, 300));

const before = await read();
const taps = [];
for (const y of [520, 570, 610, 650, 680]) {
  for (let x = 300; x <= 980; x += 40) {
    await page.touchscreen.tap(x, y);
    await new Promise((r) => setTimeout(r, 350));
    const t = await read();
    if (t && /hov=Some/.test(t)) taps.push({ x, y });
    if (taps.length >= 3) break;
  }
  if (taps.length >= 3) break;
}

await page.screenshot({ path: '/tmp/web-touch.png' });
const after = await read();
console.log(JSON.stringify({ url, before, taps, after, logs: logs.slice(-8) }, null, 1));
await browser.close();
