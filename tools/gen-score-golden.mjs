/**
 * 生成"算番"的对照数据：拿旧引擎（JS）算一遍存成 JSON，让 Rust 版逐条对上。
 *
 * corpus 重放能验状态机，但终局只比底分 —— 番种明细（缺门、杠、庄家、听牌型、
 * 青龙、杠上开花、自摸翻倍）还是得单独对照，不然"底分碰巧一样、番种全错"也能过。
 *
 * 用法（在 majiang-3d 根目录）：
 *   node tools/gen-score-golden.mjs [case数] [旧仓库路径]
 */
import { writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';

const CASES = Number(process.argv[2] || 120);
const JS_REPO = resolve(process.argv[3] || '../majiang');
const OUT = join(resolve('.'), 'crates/majiang-core/tests/fixtures/score-golden.json');

const { TILE_TYPES } = await import(`${JS_REPO}/src/tiles.mjs`);
const { isWinning } = await import(`${JS_REPO}/src/hand.mjs`);
const { scoreWin } = await import(`${JS_REPO}/src/score.mjs`);
const rules = await import(`${JS_REPO}/src/rules.mjs`);

const PRESETS = {
  shanxi: rules.SHANXI_DEFAULT,
  taiyuan: rules.TAIYUAN_LISI,
  yuci: rules.YUCI,
  changzhi: rules.CHANGZHI,
};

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
const avail = (g) => Array.from({ length: TILE_TYPES }, (_, t) => t).filter((t) => g[t] < 4);

const MELD_KINDS = ['pong', 'kong', 'ankong', 'added'];
const meldSize = (kind) => (kind === 'pong' ? 3 : 4);

/** 造一手能胡的牌：外面几组副露 + 手里剩下几组面子 + 一对将。 */
function build(r) {
  const g = new Int8Array(TILE_TYPES); // 全局张数，守 4 张上限
  const c = new Int8Array(TILE_TYPES); // 暗牌
  const melds = [];
  const mc = int(r, 4);

  for (let i = 0; i < mc; i++) {
    const kind = pick(r, MELD_KINDS);
    const need = meldSize(kind);
    const cands = avail(g).filter((t) => g[t] + need <= 4);
    if (!cands.length) return null;
    const t = pick(r, cands);
    g[t] += need;
    melds.push({ type: kind, tile: t });
  }

  const addTo = (t, n) => {
    c[t] += n;
    g[t] += n;
  };

  let need = 4 - mc;
  let guard = 0;
  while (need > 0 && guard++ < 80) {
    const roll = r();
    if (roll < 0.22) {
      const t = 27 + int(r, 7);
      if (g[t] + 3 > 4) continue;
      addTo(t, 3);
      need--;
    } else if (roll < 0.4) {
      const t = int(r, 3) * 9 + int(r, 9);
      if (g[t] + 3 > 4) continue;
      addTo(t, 3);
      need--;
    } else {
      const base = int(r, 3) * 9;
      const s = base + int(r, 7);
      if (g[s] >= 4 || g[s + 1] >= 4 || g[s + 2] >= 4) continue;
      addTo(s, 1);
      addTo(s + 1, 1);
      addTo(s + 2, 1);
      need--;
    }
  }
  if (need > 0) return null;

  const pairs = avail(g).filter((t) => g[t] <= 2);
  if (!pairs.length) return null;
  addTo(pick(r, pairs), 2);

  const present = Array.from({ length: TILE_TYPES }, (_, t) => t).filter((t) => c[t] > 0);
  if (!present.length) return null;
  return { mc, melds, counts: c, winTile: pick(r, present) };
}

const cases = [];
let i = 0;
while (cases.length < CASES && i < CASES * 50) {
  i++;
  const r = rng(0xc0ffee ^ (i * 2654435761));
  const built = build(r);
  if (!built) continue;
  const { mc, melds, counts, winTile } = built;
  const ruleKey = ['shanxi', 'taiyuan', 'yuci', 'changzhi'][i % 4];
  const preset = PRESETS[ruleKey];
  const opts = { sevenPairs: preset.sevenPairs, thirteenOrphans: preset.thirteenOrphans };
  if (!isWinning(counts, mc, opts)) continue;

  const selfDraw = r() < 0.5;
  const seat = int(r, 4);
  const dealer = r() < 0.3 ? seat : (seat + 1 + int(r, 3)) % 4;
  const afterKong = r() < 0.25;

  const got = scoreWin({
    counts,
    melds,
    winTile,
    selfDraw,
    seat,
    dealer,
    afterKong,
    rules: preset,
  });

  cases.push({
    rule: ruleKey,
    mc,
    counts: Array.from(counts),
    melds,
    winTile,
    selfDraw,
    seat,
    dealer,
    afterKong,
    expect: {
      base: got.base,
      fan: got.fan.map((f) => ({ name: f.name, value: f.value })),
    },
  });
}

if (cases.length < CASES) throw new Error(`只造出 ${cases.length}/${CASES} 条`);
writeFileSync(OUT, JSON.stringify({ jsEngine: 'majiang (JS)', cases }, null, 1) + '\n');
console.log(`生成 ${cases.length} 条算番对照数据 → ${OUT}`);
