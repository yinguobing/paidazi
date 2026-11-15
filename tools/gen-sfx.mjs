/**
 * 生成牌桌音效（WAV）。不联网、不引依赖、不需要素材授权 —— 全是算出来的。
 *
 * 这一版先做四个最常用的：
 *   tile.wav     牌落桌（短促的"啪"，噪声 + 低频撞击）
 *   draw.wav     摸牌（比落桌轻、短）
 *   shuffle.wav  洗牌（1.2 秒的哗啦声）
 *   win.wav      胡牌（两声上行）
 *
 * 用法（在 majiang-3d 根目录）：
 *   node tools/gen-sfx.mjs
 *
 * 音色目标是"听着像那么回事"，不是录音级。真要更好听，换成 CC0 实录即可 ——
 * 文件名和用途不变，代码不用动。
 */
import { writeFileSync, mkdirSync, statSync } from 'node:fs';
import { basename, join, resolve } from 'node:path';

const OUT = join(resolve('.'), 'assets/sfx');
const RATE = 44100;

function wav(samples) {
  const n = samples.length;
  const buf = Buffer.alloc(44 + n * 2);
  buf.write('RIFF', 0);
  buf.writeUInt32LE(36 + n * 2, 4);
  buf.write('WAVE', 8);
  buf.write('fmt ', 12);
  buf.writeUInt32LE(16, 16); // PCM 头长度
  buf.writeUInt16LE(1, 20); // PCM
  buf.writeUInt16LE(1, 22); // 单声道
  buf.writeUInt32LE(RATE, 24);
  buf.writeUInt32LE(RATE * 2, 28);
  buf.writeUInt16LE(2, 32);
  buf.writeUInt16LE(16, 34);
  buf.write('data', 36);
  buf.writeUInt32LE(n * 2, 40);
  for (let i = 0; i < n; i++) {
    const s = Math.max(-1, Math.min(1, samples[i]));
    buf.writeInt16LE(Math.round(s * 32767), 44 + i * 2);
  }
  return buf;
}

/** 简易可复现噪声。 */
function makeRng(seed) {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) | 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

const env = (t, attack, decay) =>
  t < attack ? t / attack : Math.exp(-(t - attack) / decay);

/** 牌落桌：低频"咚" + 高频"啪"，尾巴 30 ms 内收干。 */
function tileHit(seed, gain = 1, decay = 0.035, pitch = 190) {
  const r = makeRng(seed);
  const len = Math.round(RATE * 0.16);
  const out = new Float32Array(len);
  for (let i = 0; i < len; i++) {
    const t = i / RATE;
    const thump = Math.sin(2 * Math.PI * pitch * t) * Math.exp(-t / decay);
    const click = (r() * 2 - 1) * Math.exp(-t / 0.006) * 0.5;
    const body = Math.sin(2 * Math.PI * pitch * 2.6 * t) * Math.exp(-t / (decay * 0.5)) * 0.25;
    out[i] = (thump * 0.7 + click * 0.6 + body) * gain * 0.8;
  }
  return out;
}

/** 洗牌：一堆短促碰撞叠在一起。 */
function shuffle() {
  const len = Math.round(RATE * 1.25);
  const out = new Float32Array(len);
  const r = makeRng(4242);
  // 每隔 12~45 ms 掷一次"牌碰牌"
  let next = 0;
  while (next < len) {
    const hit = tileHit(Math.floor(r() * 1e9), 0.25 + r() * 0.25, 0.012, 240 + r() * 260);
    const offset = next;
    for (let i = 0; i < hit.length && offset + i < len; i++) out[offset + i] += hit[i];
    next += Math.round(RATE * (0.012 + r() * 0.033));
  }
  // 整体淡出，别硬切
  for (let i = 0; i < len; i++) {
    const tail = Math.min(1, (len - i) / (RATE * 0.15));
    out[i] *= tail;
  }
  return out;
}

/** 胡牌：两个上行音，带一点泛音。 */
function win() {
  const len = Math.round(RATE * 1.1);
  const out = new Float32Array(len);
  const notes = [
    { f: 587.33, at: 0.0, dur: 0.5 },
    { f: 880.0, at: 0.18, dur: 0.8 },
  ];
  for (const note of notes) {
    const start = Math.round(note.at * RATE);
    for (let i = start; i < len; i++) {
      const t = (i - start) / RATE;
      if (t < 0) continue;
      const a = env(t, 0.01, note.dur * 0.35);
      const s =
        Math.sin(2 * Math.PI * note.f * t) * 0.6 +
        Math.sin(2 * Math.PI * note.f * 2 * t) * 0.2 +
        Math.sin(2 * Math.PI * note.f * 3 * t) * 0.08;
      out[i] += s * a * 0.5;
    }
  }
  return out;
}

function stats(x) {
  let peak = 0;
  let sum = 0;
  for (const v of x) {
    peak = Math.max(peak, Math.abs(v));
    sum += v * v;
  }
  return { peak, rms: Math.sqrt(sum / x.length) };
}

mkdirSync(OUT, { recursive: true });
const files = {
  'tile.wav': tileHit(1, 0.9),
  'draw.wav': tileHit(2, 0.55, 0.022, 230),
  'shuffle.wav': shuffle(),
  'win.wav': win(),
};

// Bevy 默认只带 vorbis 解码器（wav 要开 feature）。所以 WAV 只当中间产物，
// 由 ffmpeg 转成 OGG 给运行时用 —— 这也是为什么代码里引用的是 .ogg。
const { execFileSync } = await import('node:child_process');

for (const [name, samples] of Object.entries(files)) {
  const data = wav(samples);
  writeFileSync(join(OUT, name), data);
  const s = stats(samples);
  if (s.peak < 0.05 || s.peak > 0.99) throw new Error(`${name} 电平不对：${JSON.stringify(s)}`);
  console.log(
    `${name.padEnd(12)} ${(data.length / 1024).toFixed(1)} KB  peak ${s.peak.toFixed(2)}  rms ${s.rms.toFixed(3)}`,
  );
  const ogg = join(OUT, name.replace(/\.wav$/, '.ogg'));
  execFileSync('ffmpeg', ['-y', '-loglevel', 'error', '-i', join(OUT, name), '-c:a', 'libvorbis', '-q:a', '4', ogg]);
  console.log(`  → ${basename(ogg)} ${(statSync(ogg).size / 1024).toFixed(1)} KB`);
}
console.log(`→ ${OUT}`);
