//! 可复现的随机数。
//!
//! 这是旧引擎 `export-corpus.mjs` 里的 mulberry32 逐行搬过来的 —— 位级一致，
//! 所以同 seed 洗出来的牌墙跟 JS 版一模一样。corpus 重放测试全靠这一点：
//! 它不需要知道 AI 怎么想，只要牌墙对得上，动作序列就是同一个局面。

/// 旧引擎的 mulberry32。
#[derive(Clone, Debug)]
pub struct Rng {
    state: u32,
}

impl Rng {
    pub const fn new(seed: u32) -> Self {
        Rng { state: seed }
    }

    /// 返回 [0, 1) 的浮点数。与 JS 版逐位一致（JS 里是 `(t ^ t>>>14) >>> 0 / 2^32`）。
    pub fn next_f64(&mut self) -> f64 {
        self.state = self.state.wrapping_add(0x6d2b_79f5);
        let a = self.state;
        let mut t = (a ^ (a >> 15)).wrapping_mul(a | 1);
        t = t.wrapping_add((t ^ (t >> 7)).wrapping_mul(t | 61)) ^ t;
        (f64::from(t ^ (t >> 14))) / 4_294_967_296.0
    }
}

/// Fisher-Yates 洗牌，与旧引擎同一个循环方向（从尾往头），所以同 seed 同结果。
pub fn shuffle<T>(arr: &mut [T], rng: &mut Rng) {
    for i in (1..arr.len()).rev() {
        let j = (rng.next_f64() * (i as f64 + 1.0)) as usize;
        arr.swap(i, j);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 同_seed_同序列() {
        let mut a = Rng::new(1000);
        let mut b = Rng::new(1000);
        for _ in 0..1000 {
            assert_eq!(a.next_f64(), b.next_f64());
        }
    }

    #[test]
    fn 洗牌是确定的() {
        let mut a: Vec<u8> = (0..136).collect();
        let mut b: Vec<u8> = (0..136).collect();
        shuffle(&mut a, &mut Rng::new(42));
        shuffle(&mut b, &mut Rng::new(42));
        assert_eq!(a, b);
        assert_ne!(a, (0..136).collect::<Vec<u8>>()); // 不会恰好顺序不变
    }
}
