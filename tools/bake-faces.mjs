/**
 * 【旧管线，2026-11-19 起不再使用】现在的牌面由 `tools/gen-faces.py` 从
 * I.Mahjong-CAN 的线稿上色生成。这个脚本留着做对照（能重新烘出立直版那套）。
 *
 * 把 34 个牌面 SVG 烘成正面贴图。
 *
 * 为什么不在 3D 里直接画 SVG：字体/矢量在 3D 里又慢又糊。
 * 烘成 PNG 之后 Rust 那边只认图集。
 *
 *   node tools/bake-faces.mjs [--size 512x768]
 *
 * 依赖：本机装了 Chrome。没有网络依赖 —— SVG 已经在 assets/faces/svg 里。
 */
import { readdir, mkdir, writeFile } from 'node:fs/promises';
import { spawn } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { dirname, join, basename } from 'node:path';
import net from 'node:net';

const ROOT = join(dirname(fileURLToPath(import.meta.url)), '..');
const SRC = join(ROOT, 'assets/faces/svg');
const OUT = join(ROOT, 'assets/faces/png');

// 素材命名 → 引擎里的牌编号（见 docs/ASSETS.md）
const INDEX = {};
for (let i = 1; i <= 9; i++) {
  INDEX[`Man${i}`] = i - 1;
  INDEX[`Pin${i}`] = 8 + i;
  INDEX[`Sou${i}`] = 17 + i;
}
Object.assign(INDEX, { Ton: 27, Nan: 28, Shaa: 29, Pei: 30, Haku: 31, Hatsu: 32, Chun: 33 });

const size = (() => {
  const i = process.argv.indexOf('--size');
  const raw = i > 0 ? process.argv[i + 1] : '512x768';
  const [w, h] = raw.split('x').map(Number);
  return { w: w || 512, h: h || 768 };
})();

function freePort() {
  return new Promise((res, rej) => {
    const s = net.createServer();
    s.once('error', rej);
    s.listen(0, '127.0.0.1', () => { const { port } = s.address(); s.close(() => res(port)); });
  });
}

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

async function main() {
  await mkdir(OUT, { recursive: true });
  const files = (await readdir(SRC)).filter((f) => f.endsWith('.svg'));
  const names = files.map((f) => basename(f, '.svg')).filter((n) => n in INDEX);
  const missing = Object.keys(INDEX).filter((n) => !names.includes(n));
  if (missing.length) throw new Error(`缺牌面：${missing.join(', ')}`);

  const port = await freePort();
  const chrome = spawn('google-chrome', [
    '--headless=new', '--disable-gpu', '--no-sandbox',
    `--remote-debugging-port=${port}`, 'about:blank',
  ], { stdio: 'ignore' });

  let targets = null;
  for (let i = 0; i < 60; i++) {
    try { targets = await (await fetch(`http://127.0.0.1:${port}/json/list`)).json(); if (targets.length) break; } catch {}
    await sleep(200);
  }
  if (!targets?.length) throw new Error('Chrome 没起来');

  const ws = new WebSocket(targets.find((t) => t.type === 'page').webSocketDebuggerUrl);
  await new Promise((res, rej) => { ws.onopen = res; ws.onerror = rej; });
  let id = 0;
  const pending = new Map();
  ws.onmessage = (e) => {
    const m = JSON.parse(e.data);
    if (m.id && pending.has(m.id)) { pending.get(m.id)(m); pending.delete(m.id); }
  };
  const send = (method, params = {}) => {
    const mid = ++id;
    ws.send(JSON.stringify({ id: mid, method, params }));
    return new Promise((r) => pending.set(mid, r));
  };
  await send('Page.enable');
  await send('Emulation.setDeviceMetricsOverride', {
    width: size.w, height: size.h, deviceScaleFactor: 1, mobile: false,
  });

  for (const name of names) {
    const html = `<!DOCTYPE html><html><head><meta charset="utf-8"><style>
      html,body{margin:0;width:${size.w}px;height:${size.h}px;background:#f6f1e3}
      .wrap{width:100%;height:100%;display:grid;place-items:center}
      img{width:84%;height:84%;object-fit:contain}
    </style></head><body><div class="wrap"><img src="file://${join(SRC, name + '.svg')}"></div></body></html>`;
    const tmp = join(OUT, `.tmp-${name}.html`);
    await writeFile(tmp, html);
    await send('Page.navigate', { url: `file://${tmp}` });
    await sleep(220);
    const shot = await send('Page.captureScreenshot', { format: 'png' });
    const buf = Buffer.from(shot.result.data, 'base64');
    const out = join(OUT, `${String(INDEX[name]).padStart(2, '0')}-${name}.png`);
    await writeFile(out, buf);
    process.stdout.write(`  ${name.padEnd(6)} → ${basename(out)} (${Math.round(buf.length / 1024)}KB)\n`);
  }

  ws.close();
  chrome.kill();
  console.log(`\n烘完 ${names.length} 张，输出在 assets/faces/png/`);
}

main().catch((e) => { console.error(e.message); process.exit(1); });
