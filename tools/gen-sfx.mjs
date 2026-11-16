/**
 * 生成"非叙事"音效（WAV → OGG）。不联网、不引依赖、不需要素材授权 —— 全是算出来的。
 *
 * 只做三件牌桌上没有对应实物的事：
 *   win.wav        胡牌（两声上行）
 *   ting.wav       报听（一声清亮的"叮"）
 *   deadwall.wav   荒庄（低沉的一下，不带胜利感）
 *
 * 牌本身的声音（落桌、摸牌、碰、杠、洗牌）**不在这里** —— 那些用实录，
 * 见 `tools/sfx-import.py`。合成和实录的分界线很清楚：牌和桌是实物，要真的；
 * 提示音是游戏语言，要可控、可复现。
 *
 * 用法（在 majiang-3d 根目录）：
 *   node tools/gen-sfx.mjs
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

const env = (t, attack, decay) => (t < attack ? t / attack : Math.exp(-(t - attack) / decay));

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

/** 报听：一声清亮的"叮"。干净的正弦系，不要噪声 —— 这是语言层的提示，不是牌声。 */
function ting() {
  const len = Math.round(RATE * 0.45);
  const out = new Float32Array(len);
  const f = 1760.0; // A6
  for (let i = 0; i < len; i++) {
    const t = i / RATE;
    const a = env(t, 0.004, 0.11);
    // 基音 + 五度上方一点泛音，听起来像小铃
    out[i] = (Math.sin(2 * Math.PI * f * t) * 0.7 + Math.sin(2 * Math.PI * f * 2.76 * t) * 0.18) * a * 0.55;
  }
  return out;
}

/** 荒庄：低沉的一下。音高往下掉一点，像"泄了口气"，不是胜利。 */
function deadwall() {
  const len = Math.round(RATE * 0.8);
  const out = new Float32Array(len);
  const rng = makeRng(97);
  let phase = 0;
  for (let i = 0; i < len; i++) {
    const t = i / RATE;
    const f = 78 - 22 * Math.min(1, t / 0.35); // 78 → 56 Hz
    phase += (2 * Math.PI * f) / RATE;
    const a = env(t, 0.006, 0.16);
    const noise = (rng() * 2 - 1) * Math.exp(-t / 0.02) * 0.12;
    out[i] = (Math.sin(phase) * 0.8 + Math.sin(phase * 2) * 0.12 + noise) * a * 0.6;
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

/** 把整个音按 RMS 拉到 targetDb（合成的是"乐音"，整个时长都算）。 */
function toRms(x, targetDb) {
  const { rms } = stats(x);
  const g = 10 ** (targetDb / 20) / Math.max(rms, 1e-9);
  const out = new Float32Array(x.length);
  for (let i = 0; i < x.length; i++) out[i] = x[i] * g;
  return out;
}

mkdirSync(OUT, { recursive: true });
// 目标响度（整体 RMS）。念牌音约 -18 dB：提示音比它低一档，不许盖住人声。
const files = {
  'win.wav': toRms(win(), -20.0),
  'ting.wav': toRms(ting(), -24.0),
  'deadwall.wav': toRms(deadwall(), -21.0),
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
