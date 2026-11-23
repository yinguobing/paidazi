//! 手牌分析：胡牌判定、向听数、听牌枚举。
//!
//! 这里只处理"牌形"，不碰规则。规则（能不能吃、要不要报听、算几番）
//! 在 rules 层，调用这里的纯函数。
//!
//! 术语：
//!   counts   —— 暗牌（不含副露）的 34 长度计数数组
//!   meldCount—— 已副露的组数（碰、杠都算 1 组，杠牌多出来的那张不占手牌）
//!   一组     —— 面子（刻子/顺子）
//!
//! 这份实现与旧引擎 `src/hand.mjs` 一一对应。改算法之前先看那边有没有测试——
//! 规则引擎最贵的地方就是"看着一样、细处不一样"。

use crate::tile::{Counts, HONOR_BASE, TILE_TYPES, Tile, total};

/// 胡牌时认哪些特殊牌型。旧引擎里是 `{sevenPairs, thirteenOrphans}`。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WinOpts {
    pub seven_pairs: bool,
    pub thirteen_orphans: bool,
}

/// 幺九牌（十三幺用的 13 种）。
pub const ORPHANS: [u8; 13] = [0, 8, 9, 17, 18, 26, 27, 28, 29, 30, 31, 32, 33];

/// 判断暗牌能否拆成 need_melds 组面子。
///
/// 会原地修改 c，但保证返回前恢复。
fn decompose_melds(c: &mut Counts, need_melds: usize) -> bool {
    if need_melds == 0 {
        return c.iter().all(|&n| n == 0);
    }

    let mut i = 0;
    while i < TILE_TYPES && c[i] == 0 {
        i += 1;
    }
    if i == TILE_TYPES {
        return false;
    }

    // 刻子
    if c[i] >= 3 {
        c[i] -= 3;
        let ok = decompose_melds(c, need_melds - 1);
        c[i] += 3;
        if ok {
            return true;
        }
    }

    // 顺子（只有数牌能成顺）
    if i < HONOR_BASE && i % 9 <= 6 && c[i + 1] > 0 && c[i + 2] > 0 {
        c[i] -= 1;
        c[i + 1] -= 1;
        c[i + 2] -= 1;
        let ok = decompose_melds(c, need_melds - 1);
        c[i] += 1;
        c[i + 1] += 1;
        c[i + 2] += 1;
        if ok {
            return true;
        }
    }

    false
}

/// 标准胡牌形：4 组面子 + 一对将。副露占掉的组从 4 里扣。
pub fn can_win_standard(counts: &Counts, meld_count: usize) -> bool {
    let need_melds = match 4usize.checked_sub(meld_count) {
        Some(n) => n,
        None => return false,
    };

    if total(counts) != need_melds * 3 + 2 {
        return false;
    }

    let mut c = *counts;
    for i in 0..TILE_TYPES {
        if c[i] >= 2 {
            c[i] -= 2;
            let ok = decompose_melds(&mut c, need_melds);
            c[i] += 2;
            if ok {
                return true;
            }
        }
    }
    false
}

/// 七对：7 个对子。四张同样的牌算两对（各地一般认）。
/// 副露过就不是七对了，必须门清。
pub fn can_win_seven_pairs(counts: &Counts, meld_count: usize) -> bool {
    if meld_count > 0 {
        return false;
    }
    let mut t = 0usize;
    let mut pairs = 0usize;
    for &n in counts.iter() {
        if n == 0 {
            continue;
        }
        t += n as usize;
        if n % 2 != 0 {
            return false;
        }
        pairs += (n / 2) as usize;
    }
    t == 14 && pairs == 7
}

/// 十三幺：13 种幺九字牌各一张，其中一种成对。
pub fn can_win_thirteen_orphans(counts: &Counts, meld_count: usize) -> bool {
    if meld_count > 0 {
        return false;
    }
    if total(counts) != 14 {
        return false;
    }
    let mut pair = 0;
    for &t in ORPHANS.iter() {
        let n = counts[t as usize];
        if n == 0 {
            return false;
        }
        if n == 2 {
            pair += 1;
        }
        if n > 2 {
            return false;
        }
    }
    // 其余牌（非幺九）必须为 0 —— 幺九牌自己加起来正好 14 张才算。
    let used: u32 = ORPHANS.iter().map(|&t| counts[t as usize] as u32).sum();
    used == 14 && pair == 1
}

/// 综合胡牌判定。
pub fn is_winning(counts: &Counts, meld_count: usize, opts: WinOpts) -> bool {
    if can_win_standard(counts, meld_count) {
        return true;
    }
    if opts.seven_pairs && can_win_seven_pairs(counts, meld_count) {
        return true;
    }
    if opts.thirteen_orphans && can_win_thirteen_orphans(counts, meld_count) {
        return true;
    }
    false
}

/// 返回所有能胡的牌（听牌张），不含已经 4 张用尽的。
///
/// `seen` 是已经可见的牌计数（弃牌 + 副露），用来剔除绝张；`None` 表示不剔除。
pub fn winning_tiles(
    counts: &Counts,
    meld_count: usize,
    opts: WinOpts,
    seen: Option<&Counts>,
) -> Vec<Tile> {
    let mut c = *counts;
    let mut out = Vec::new();
    for t in 0..TILE_TYPES {
        // **"见过的" + "我手里有的" 加起来满 4 张，这门牌就是绝张。**
        //
        // 以前分成两个独立的 `>= 4`：`seen` 里 4 张、或者手里 4 张。
        // 手里 3 张 + 场上一张（四张全露）这种必定漏掉 —— 听牌提示会报一张
        // 根本不存在的牌，`is_tenpai` 跟着错。`effective_tiles` 用的正是相加。
        if let Some(seen) = seen
            && seen[t] + c[t] >= 4
        {
            continue;
        }
        if c[t] >= 4 {
            continue;
        }
        c[t] += 1;
        if is_winning(&c, meld_count, opts) {
            out.push(Tile::new(t as u8));
        }
        c[t] -= 1;
    }
    out
}

/// 是否听牌。
pub fn is_tenpai(counts: &Counts, meld_count: usize, opts: WinOpts, seen: Option<&Counts>) -> bool {
    !winning_tiles(counts, meld_count, opts, seen).is_empty()
}

/// 向听数：还差几张有效牌就能听牌。0 = 听牌，-1 = 已胡。
///
/// 用的是标准的"面子 + 搭子"对拆公式：
///   shanten = 8 - 2*面子 - 搭子
/// 约束：面子 + 搭子 <= 5（4 组面子 + 1 将），
///       满 5 组但其中没有对子时 +1（得拆一组当将）。
///
/// 对 13 张手牌来说 8 是上限（一张都搭不上）。
///
/// 旧引擎在这里挂了一个 40 万条的全局缓存，因为 AI 会把同一手牌反复算很多遍。
/// Rust 版先不做缓存：DFS 一次几十微秒，等 AI 跑起来 profiler 说要再加。
pub fn shanten_standard(counts: &Counts, meld_count: usize) -> i32 {
    let expected = match 4usize.checked_sub(meld_count) {
        Some(n) => n * 3 + 1,
        None => return 8,
    };
    let t = total(counts);
    // 允许 13 张（标准）和 14 张（多一张，等价于"打掉一张之后的最优向听"）。
    // 14 张的情形靠 DFS 里的丢弃分支自然消化，不需要额外枚举弃牌。
    if t != expected && t != expected + 1 {
        return 8;
    }

    let mut c = *counts;
    let mut best = 8i32;
    dfs_shanten(&mut c, 0, 0, 0, false, meld_count, &mut best);
    best
}

fn dfs_shanten(
    c: &mut Counts,
    i: usize,
    melds: usize,
    partials: usize,
    has_pair: bool,
    meld_count: usize,
    best: &mut i32,
) {
    if melds + meld_count + partials > 5 {
        return;
    }
    if i >= TILE_TYPES {
        let m = melds + meld_count;
        let blocks = m + partials;
        let mut sh = 8 - 2 * m as i32 - partials as i32;
        if blocks == 5 && !has_pair {
            sh += 1;
        }
        if sh < *best {
            *best = sh;
        }
        return;
    }
    if c[i] == 0 {
        dfs_shanten(c, i + 1, melds, partials, has_pair, meld_count, best);
        return;
    }

    // 1. 刻子
    if c[i] >= 3 {
        c[i] -= 3;
        dfs_shanten(c, i, melds + 1, partials, has_pair, meld_count, best);
        c[i] += 3;
    }
    // 2. 顺子
    if i < HONOR_BASE && i % 9 <= 6 && c[i + 1] > 0 && c[i + 2] > 0 {
        c[i] -= 1;
        c[i + 1] -= 1;
        c[i + 2] -= 1;
        dfs_shanten(c, i, melds + 1, partials, has_pair, meld_count, best);
        c[i] += 1;
        c[i + 1] += 1;
        c[i + 2] += 1;
    }
    // 3. 对子当搭子（也可能是最终的将）
    if c[i] >= 2 {
        c[i] -= 2;
        dfs_shanten(c, i, melds, partials + 1, true, meld_count, best);
        c[i] += 2;
    }
    // 4. 两面/嵌张搭子
    if i < HONOR_BASE && i % 9 <= 7 && c[i + 1] > 0 {
        c[i] -= 1;
        c[i + 1] -= 1;
        dfs_shanten(c, i, melds, partials + 1, has_pair, meld_count, best);
        c[i] += 1;
        c[i + 1] += 1;
    }
    // 5. 嵌张搭子（1 和 3，等 2）。
    //
    // 这条以前**根本没有**：注释写着"两面/嵌张搭子"，代码只处理 `c[i]`+`c[i+1]`。
    // 于是 `123m456m789m55p 1s3s` 这种明显已经是听牌的牌被算成 1 向听 ——
    // AI 每手牌都拿这个数做决策，听牌提示也跟着错。
    if i < HONOR_BASE && i % 9 <= 6 && c[i + 2] > 0 {
        c[i] -= 1;
        c[i + 2] -= 1;
        dfs_shanten(c, i, melds, partials + 1, has_pair, meld_count, best);
        c[i] += 1;
        c[i + 2] += 1;
    }
    // 6. 丢掉这一张（孤张）
    c[i] -= 1;
    dfs_shanten(c, i, melds, partials, has_pair, meld_count, best);
    c[i] += 1;
}

/// 有效牌：摸到它就能让向听数下降的牌。
///
/// 这是 AI 牌力的核心。早先旧引擎这里错用了 `winning_tiles` —— 那只有听牌时才有值，
/// 非听牌状态下恒为空，导致所有同向听数的打法在 AI 眼里完全等价。
pub fn effective_tiles(
    counts13: &Counts,
    meld_count: usize,
    opts: WinOpts,
    seen: Option<&Counts>,
) -> (Vec<Tile>, usize) {
    let base = shanten(counts13, meld_count, opts);
    let mut c = *counts13;
    let mut tiles = Vec::new();
    let mut count = 0usize;

    for t in 0..TILE_TYPES {
        if c[t] >= 4 {
            continue;
        }
        if let Some(seen) = seen
            && seen[t] + c[t] >= 4
        {
            continue;
        }
        c[t] += 1;
        let after = shanten(&c, meld_count, opts);
        c[t] -= 1;
        if after < base {
            tiles.push(Tile::new(t as u8));
            let seen_n = seen.map(|s| s[t]).unwrap_or(0) as usize;
            count += (4usize).saturating_sub(seen_n + c[t] as usize);
        }
    }
    (tiles, count)
}

/// 综合向听数，含七对/十三幺作候选。0 表示听牌，-1 表示已胡。
pub fn shanten(counts: &Counts, meld_count: usize, opts: WinOpts) -> i32 {
    let mut best = shanten_standard(counts, meld_count);
    let t = total(counts);

    if opts.seven_pairs && meld_count == 0 {
        let mut pairs = 0i32;
        for &n in counts.iter() {
            pairs += (n / 2) as i32;
        }
        // 七对：6 对 + 1 单 = 听牌；缺 (7 - pairs) 张。
        let mut sp = 6 - pairs;
        if sp < 0 && t == 14 {
            sp = -1;
        }
        if sp < best {
            best = sp;
        }
    }

    if opts.thirteen_orphans && meld_count == 0 {
        let mut kinds = 0i32;
        let mut has_pair = false;
        for &tile in ORPHANS.iter() {
            if counts[tile as usize] > 0 {
                kinds += 1;
            }
            if counts[tile as usize] >= 2 {
                has_pair = true;
            }
        }
        let so = 13 - kinds - if has_pair { 1 } else { 0 };
        if so < best {
            best = so;
        }
    }

    best
}

/// 打出一张之后的手牌分析结果。AI 决策的核心输入。
#[derive(Clone, Debug)]
pub struct DiscardEval {
    pub discard: Tile,
    pub shanten: i32,
    /// 打完之后能胡的牌（没听牌时为��）。
    pub waits: Vec<Tile>,
    /// 能让向听下降的牌（听牌时就是听张）。
    pub effective: Vec<Tile>,
    /// 有效张数（已扣除场上可见与手里已有的张数）。-1 表示没算。
    pub ukeire: i32,
}

/// 打出一张之后，剩下 13 张的手牌分析结果。
pub fn evaluate_discard(
    counts: &Counts,
    tile: Tile,
    meld_count: usize,
    opts: WinOpts,
    seen: Option<&Counts>,
    want_ukeire: bool,
) -> DiscardEval {
    let mut c = *counts;
    assert!(c[tile.id()] > 0, "手里没有 {}，不能评估打出", tile);
    c[tile.id()] -= 1;

    let sh = shanten(&c, meld_count, opts);
    let waits = if sh == 0 {
        winning_tiles(&c, meld_count, opts, seen)
    } else {
        Vec::new()
    };

    if !want_ukeire {
        return DiscardEval {
            discard: tile,
            shanten: sh,
            waits,
            effective: Vec::new(),
            ukeire: -1,
        };
    }

    // 听牌时有效牌就是听张；没听牌时才算真正能降向听的牌
    let (effective, ukeire) = if sh == 0 {
        let mut n = 0i32;
        for &t in &waits {
            let seen_n = seen.map(|s| s[t.id()]).unwrap_or(0) as i32;
            n += (4 - seen_n - c[t.id()] as i32).max(0);
        }
        (waits.clone(), n)
    } else {
        let (tiles, n) = effective_tiles(&c, meld_count, opts, seen);
        (tiles, n as i32)
    };

    DiscardEval {
        discard: tile,
        shanten: sh,
        waits,
        effective,
        ukeire,
    }
}

/// 听牌型。用来算夹张/边张/吊张那点番。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wait {
    /// 单钓，等一张给自己做将
    Pung,
    /// 12 等 3，或 89 等 7
    Edge,
    /// 24 等 3 这种嵌张
    Closed,
}

impl Wait {
    /// 番种名，直接进结算面板。
    pub fn label(self) -> &'static str {
        match self {
            Wait::Pung => "吊张",
            Wait::Edge => "边张",
            Wait::Closed => "夹张",
        }
    }
}

/// 判断胡牌那张牌是哪种听牌型。两面（23 等 1/4）不算番，返回 None。
///
/// `counts` 是胡牌后的 14 张暗牌。
pub fn analyze_wait(
    counts: &Counts,
    win_tile: Tile,
    meld_count: usize,
    _opts: WinOpts,
) -> Option<Wait> {
    let need_melds = 4usize.checked_sub(meld_count)?;
    let w = win_tile.id();

    // 吊张：这张牌做将
    if counts[w] >= 2 {
        let mut c = *counts;
        c[w] -= 2;
        if decompose_melds(&mut c, need_melds) {
            return Some(Wait::Pung);
        }
    }

    // 顺子里的位置
    if win_tile.is_honor() {
        return None;
    }
    let suit_base = (w / 9) * 9;

    // 一个等张可能有**好几种拆法**（`123345m` 胡三万：既是 12 等 3 的边张，
    // 也是 45 等 3 的两面）。边张/嵌张这两番只在该张**非这么拆不可**时才算 ——
    // 以前这里是"先匹配到哪个就返回哪个"，同样的牌按顺子扫描顺序变来变去。
    // 用户 2026-11-23 拍板按国标：有歧义就算两面，不吃边/嵌张的番。
    let mut best: Option<Wait> = None;
    for start in w.saturating_sub(2)..=w {
        // 顺子不能跨花色：7m 8m 9p 不是什么面子
        if start < suit_base || start + 2 > suit_base + 8 {
            continue;
        }
        let mut c = *counts;
        if c[start] < 1 || c[start + 1] < 1 || c[start + 2] < 1 {
            continue;
        }
        c[start] -= 1;
        c[start + 1] -= 1;
        c[start + 2] -= 1;
        if !can_win_standard(&c, meld_count + 1) {
            continue;
        }

        if w == start + 1 {
            best = Some(Wait::Closed); // 嵌在中间
            continue;
        }
        if start == suit_base && w == suit_base + 2 {
            best = Some(Wait::Edge); // 12 等 3
            continue;
        }
        if start == suit_base + 6 && w == suit_base + 6 {
            best = Some(Wait::Edge); // 89 等 7
            continue;
        }
        // 两面：有这一种拆法就够了，边张/嵌张的番不能算
        return None;
    }

    best
}
