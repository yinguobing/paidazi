/**
 * 生成"手牌分析"的对照数据：拿旧引擎（JS）算一遍，存成 JSON，让 Rust 版逐条对上。
 *
 * 十几个移植过来的测试只能挡住"明显写错"，挡不住"看着一样、细处不一样"。
 * 规则引擎最贵的就是这个细处，所以这里用随机的、成型的、差一张的牌型成百上千条地比。
 *
 * 用法（在 majiang-3d 根目录）：
 *   node tools/gen-hand-golden.mjs [case数] [旧仓库路径]
 * 默认 200 条，旧仓库默认 ../majiang。
 */
import { writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';

const CASES = Number(process.argv[2] || 200);
const JS_REPO = resolve(process.argv[3] || '../majiang');
const OUT = join(resolve('.'), 'crates/majiang-core/tests/fixtures/hand-golden.json');

const { TILE_TYPES, fullWall, shuffle, toCounts } = await import(`${JS_REPO}/src/tiles.mjs`);
const hand = await import(`${JS_REPO}/src/hand.mjs`);

function rng(seed) {
  let a = seed >>> 0;
  return () => {
    a |= 0;
    a = (a + 0x6d2b79f5) | 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

const pick = (r, arr) => arr[Math.floor(r() * arr.length)];
const int = (r, n) => Math.floor(r() * n);
const avail = (counts) => {
  const out = [];
  for (let t = 0; t < TILE_TYPES; t++) if (counts[t] < 4) out.push(t);
  return out;
};

/** 在 counts 里塞一组面子（刻子或顺子）。塞不下返回 false。 */
function addMeld(r, counts) {
  if (r() < 0.25) {
    const t = 27 + int(r, 7);
    if (counts[t] + 3 > 4) return false;
    counts[t] += 3;
    return true;
  }
  const suit = int(r, 3);
  const base = suit * 9;
  if (r() < 0.4) {
    const t = base + int(r, 9);
    if (counts[t] + 3 > 4) return false;
    counts[t] += 3;
    return true;
  }
  const start = base + int(r, 7);
  if (counts[start] >= 4 || counts[start + 1] >= 4 || counts[start + 2] >= 4) return false;
  counts[start] += 1;
  counts[start + 1] += 1;
  counts[start + 2] += 1;
  return true;
}

/** 造一手"快成了"的牌：几组面子 + 一对将，再随机打乱一两张。 */
function nearWin(r, mc) {
  for (let attempt = 0; attempt < 100; attempt++) {
    const counts = new Int8Array(TILE_TYPES);
    let need = 4 - mc;
    let guard = 0;
    while (need > 0 && guard++ < 50) if (addMeld(r, counts)) need--;
    if (need > 0) continue;
    const pairCandidates = avail(counts).filter((t) => counts[t] <= 2);
    if (!pairCandidates.length) continue;
    const pair = pick(r, pairCandidates);
    counts[pair] += 2;

    // 一半的牌型原样保留（正好是胡牌），另一半换掉 1~2 张
    const swaps = r() < 0.5 ? 0 : 1 + int(r, 2);
    for (let k = 0; k < swaps; k++) {
      const from = avail(counts).filter((t) => counts[t] > 0);
      if (!from.length) break;
      const a = pick(r, from);
      const to = pick(r, avail(counts));
      counts[a] -= 1;
      counts[to] += 1;
    }
    // 大致一半是 13 张（听牌态），一半是 14 张（胡牌/待打态）
    if (r() < 0.5) {
      const t = pick(r, avail(counts).filter((x) => counts[x] > 0));
      counts[t] -= 1;
    }
    return counts;
  }
  throw new Error('造不出牌型');
}

/** 从整副牌里随机摸 n 张（真实开局分布，多半没听牌）。 */
function randomHand(r, n) {
  const wall = shuffle(fullWall(), r);
  return toCounts(wall.slice(0, n));
}

const cases = [];
for (let i = 0; i < CASES; i++) {
  const r = rng(0x9e3779b9 ^ (i * 2654435761));
  const mc = i % 7 === 0 ? 1 + int(r, 3) : 0;
  const structured = i % 3 !== 0;
  const size = (4 - mc) * 3 + (i % 2 === 0 ? 1 : 2);
  let counts;
  if (structured) {
    counts = nearWin(r, mc);
    // 长度对不上（换牌时掉了一张）就补摸一张
    let total = 0;
    for (let t = 0; t < TILE_TYPES; t++) total += counts[t];
    while (total < size) {
      const t = pick(r, avail(counts));
      counts[t] += 1;
      total += 1;
    }
    while (total > size) {
      const t = pick(r, avail(counts).filter((x) => counts[x] > 0));
      counts[t] -= 1;
      total -= 1;
    }
  } else {
    counts = randomHand(r, size);
  }

  const seen = i % 5 === 0 ? toCounts(Array.from({ length: 4 }, () => 27 + int(r, 7))) : null;
  const opts = i % 4 === 0
    ? { sevenPairs: false, thirteenOrphans: false }
    : { sevenPairs: true, thirteenOrphans: true };

  const total = counts.reduce((a, b) => a + b, 0);
  const discards = [];
  if (total % 3 === 2) {
    for (let t = 0; t < TILE_TYPES; t++) {
      if (!counts[t]) continue;
      const ev = hand.evaluateDiscard(counts, t, mc, opts, seen, { ukeire: true });
      discards.push({
        tile: t,
        shanten: ev.shanten,
        waits: ev.waits,
        effective: ev.effective,
        ukeire: ev.ukeire,
      });
    }
  }

  const waits = [];
  if (hand.isWinning(counts, mc, opts)) {
    const distinct = [];
    for (let t = 0; t < TILE_TYPES; t++) if (counts[t]) distinct.push(t);
    for (const t of distinct) {
      waits.push({ tile: t, wait: hand.analyzeWait(counts, t, mc, opts) ?? null });
    }
  }

  cases.push({
    mc,
    counts: Array.from(counts),
    opts,
    seen: seen ? Array.from(seen) : null,
    expect: {
      shantenStandard: hand.shantenStandard(counts, mc),
      shanten: hand.shanten(counts, mc, opts),
      winningTiles: hand.winningTiles(counts, mc, opts, seen ?? undefined),
      isWinning: hand.isWinning(counts, mc, opts),
      discards,
      waits,
    },
  });
}

writeFileSync(OUT, JSON.stringify({ jsEngine: 'majiang (JS)', cases }, null, 1) + '\n');
console.log(`生成 ${cases.length} 条对照数据 → ${OUT}`);
