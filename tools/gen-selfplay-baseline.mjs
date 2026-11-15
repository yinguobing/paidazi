/**
 * 生成"自播体检"的基线数字：JS 版连打 N 局，把关键计数存成 JSON。
 *
 * PLAN §2 要求两条数值基线（荒庄率、AI 成牌率）对得上，靠人眼看百分比不算数。
 * 这里记的是**原始计数**（整数），Rust 版自播同样 N 局后逐项比对，差一局都能发现。
 *
 * 用法（在 majiang-3d 根目录）：
 *   node tools/gen-selfplay-baseline.mjs [局数] [旧仓库路径]
 *
 * 口径与旧仓库 tools/stats.mjs 一致：默认山西规则、四家都按"老陈"打
 * （autoPlay 的默认性格）、seed = i * 2654435761 mod 2^32。
 */
import { writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';

const GAMES = Number(process.argv[2] || 100);
const JS_REPO = resolve(process.argv[3] || '../majiang');
const OUT = join(resolve('.'), 'crates/majiang-ai/tests/fixtures/selfplay-baseline.json');

const { Game } = await import(`${JS_REPO}/src/engine.mjs`);
const { autoPlay } = await import(`${JS_REPO}/src/ai.mjs`);
const { isQuemen, SHANXI_DEFAULT } = await import(`${JS_REPO}/src/rules.mjs`);

function makeRng(seed) {
  let a = seed >>> 0;
  return () => {
    a |= 0;
    a = (a + 0x6d2b79f5) | 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

const SEATS = ['A', 'B', 'C', 'D'].map((name) => ({ name }));

const stats = {
  games: GAMES,
  draws: 0,
  wins: 0,
  selfDraws: 0,
  quemen: 0,
  qinglong: 0,
  baseSum: 0,
  declaredSeats: 0,
  declaredWon: 0,
  declaredDealtIn: 0,
  events: 0,
};

for (let seed = 1; seed <= GAMES; seed++) {
  const mixed = (seed * 2654435761) % 2 ** 32;
  const g = new Game({ rng: makeRng(mixed), seats: SEATS, rules: SHANXI_DEFAULT });
  const r = autoPlay(g);
  stats.events += g.log.length;

  const declared = new Set(g.players.filter((p) => p.declared).map((p) => p.seat));
  stats.declaredSeats += declared.size;

  if (r.type === 'draw') {
    stats.draws++;
    continue;
  }
  stats.wins++;
  stats.baseSum += r.base;
  if (r.selfDraw) stats.selfDraws++;
  if (declared.has(r.seat)) stats.declaredWon++;
  if (!r.selfDraw && r.from != null && declared.has(r.from)) stats.declaredDealtIn++;
  const p = g.players[r.seat];
  if (isQuemen(p.hand, p.melds)) stats.quemen++;
  for (const f of r.fan) if (f.name === '青龙') stats.qinglong++;
}

writeFileSync(OUT, JSON.stringify(stats, null, 1) + '\n');
console.log(`生成 ${GAMES} 局基线 → ${OUT}`);
console.log(JSON.stringify(stats));
