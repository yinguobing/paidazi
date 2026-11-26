//! 三个人怎么说话：音色、语速、角色卡、预录台词。
//!
//! 音色只有两个（`tide` 男 / `stella` 女），三个角色分不过来 ——
//! 第三把嗓子靠**语速**造：老陈 0.9 倍（又慢又沉，正好是"五十二岁的语文老师"）。
//! JS 版当年用 ffmpeg 做"变调不变速"，Rust 版不引 ffmpeg：
//! `PlaybackSettings::with_speed` 同时降调降速，代价只是时长多 11%。
//!
//! 语速顺带决定字数上限：3 秒 ≈ 11 个字（实测 0.27 秒/字），
//! 0.9 倍速的人 3 秒只能说 9 个字。所以 [`Persona::chars`] 要乘语速。

use crate::BeatKind;

/// 一个角色的全部"嘴上"参数。
#[derive(Clone, Copy, Debug)]
pub struct Persona {
    pub seat: usize,
    pub name: &'static str,
    /// DeepSeek TTS 的 voice_id：`tide`（男）/ `stella`（女）
    pub voice: &'static str,
    /// 播放语速。1.0 是原声，0.9 = 降调 + 放慢。
    pub speed: f32,
    /// 方言提示（阿里云 `language_hints`）。老炮是太原话，其它人没有。
    pub hints: Option<&'static str>,
    /// 角色卡（拼进提示词）
    pub prompt: &'static str,
    /// 预录台词：每类节拍至少两句，烘成音频随包发（没 key / 没网时用）
    pub lines: &'static [(&'static str, &'static [&'static str])],
}

impl Persona {
    /// 这一类节拍，这句最多几个字。
    ///
    /// 局中（碰/杠/报听）8 字、局末（胡/荒庄）11 字 —— 都是量出来的：
    /// 两手之间只有 0.5~1.3 秒，局末有 2~4 秒结算停顿。
    /// 再乘语速（老陈慢，就得少说两个字）。
    pub fn chars(&self, kind: BeatKind) -> usize {
        let base = if kind.late() { 11.0 } else { 8.0 };
        ((base * self.speed).floor() as usize).max(1)
    }

    /// 这个节拍的预录台词（烘音频和兜底都用它）。
    pub fn lines_for(&self, kind: BeatKind) -> &'static [&'static str] {
        self.lines
            .iter()
            .find(|(k, _)| *k == kind.key())
            .map(|(_, lines)| *lines)
            .unwrap_or(&[])
    }

    /// 按桶名取台词（字幕用：`talk_manifest` 里存的是字符串键）。
    pub fn lines_by_key(&self, key: &str) -> &'static [&'static str] {
        self.lines
            .iter()
            .find(|(k, _)| *k == key)
            .map(|(_, lines)| *lines)
            .unwrap_or(&[])
    }

    /// 某个座位的人（0 是玩家自己，不说话 —— 玩家要说说他的，见 ASR）。
    pub fn of(seat: usize) -> Option<Persona> {
        SEATS.iter().copied().find(|p| p.seat == seat)
    }
}

/// 三个 AI 玩家的角色卡。顺序跟 `play::SEAT_NAMES` 一致（1 老炮、2 苏苏、3 老陈）。
///
/// 卡里只写"怎么说话"和"跟谁什么关系"，**不写牌力**：牌力在 `majiang-ai` 里，
/// 说话的模型不该反过来影响决策 —— 它连规则都不完全懂，凭什么出牌。
pub const SEATS: [Persona; 3] = [
    Persona {
        seat: 1,
        name: "老炮",
        voice: "xunanchuan_v3.1",
        // 太原话：用户 2026-11-24 听过对比，说"许南川 + 太原话更有沉浸感"
        hints: Some("zh-shan"),
        // 原声：不变调不变速（用户 2026-11-24）
        speed: 1.0,
        prompt: "你叫老炮，45岁，太原人，开出租的，打了二十多年麻将，说话带一股太原味。
今天在老陈家里打牌：老陈是你二十年的邻居，你平时叫他老陈；苏苏是老陈的姨外甥女，你总想教她打牌，每次都把她惹毛；{玩家}是你拉来的牌友，你叫他{名}，熟了就喊老{姓}。
你要面子：赢了显摆，输了赖手气；看见谁打错，你憋不住要点一句；没人接你的话，你就再补一句，把话往人跟前递。",
        lines: &[
            // —— 节拍（来源：docs/TALK-CONTENT.md §6）
            ("pong", &["拿来吧你", "等的就是这个", "不客气啊"]),
            ("kong", &["接着杠", "别抢啊", "杠上开花咯"]),
            ("declare", &["听了啊", "都小心点", "全给我收着"]),
            ("zimo", &["自摸，给钱吧", "说了跑不掉"]),
            ("win", &["谢谢啊", "等的就是你"]),
            ("lose", &["这张不该打", "你手气好"]),
            ("deadwall", &["荒了，白折腾", "牌墙见底了"]),
            ("bao", &["一包三？赔三家啊", "你这可真是送", "得，认了吧"]),
            // —— 出牌点评
            (
                "danger",
                &[
                    "生张也敢打",
                    "胆儿不小啊",
                    "这张你也敢扔",
                    "不怕点炮啊",
                    "心真大",
                    "你这也敢扔",
                ],
            ),
            (
                "safe",
                &[
                    "缩了吧",
                    "打安全牌了",
                    "缩着打吧",
                    "不冒头",
                    "老实牌",
                    "这也算打",
                ],
            ),
            (
                "late",
                &[
                    "牌墙见底了",
                    "都憋着吧",
                    "没几张了",
                    "抓紧点",
                    "要荒庄了",
                    "别磨蹭",
                ],
            ),
            // —— 关系
            (
                "hit",
                &[
                    "专挑我的碰",
                    "你盯上我了是吧",
                    "行，你拿",
                    "拿走吧",
                    "我留着",
                    "真会挑",
                ],
            ),
            (
                "listen",
                &[
                    "他听了，收着点",
                    "都小心点吧",
                    "都听牌了？",
                    "防着点",
                    "收着打",
                    "别人报听了",
                ],
            ),
            ("settle", &["这把输多少", "下把翻回来"]),
            // —— 情绪
            ("moan", &["手气真背", "摸的全是废牌", "今儿邪门了"]),
            ("brag", &["这把我胡定了", "都别打了"]),
            ("calc", &["牌墙还剩几张", "快没了啊"]),
            ("care", &["慢点，不急", "你手抖了"]),
            // —— 口癖 / 开局 / 接话兜底
            ("tic", &["这可咋整", "你说是不是", "我早说了", "你倒是打啊"]),
            ("open", &["三缺一，来啦", "今儿谁庄啊"]),
            ("reply", &["你说啥", "别打岔"]),
            // 答话：别人问一句，总得有人接 —— 用户 2026-11-24："你说是不是，说完没人回答他"
            ("ack", &["嗯哪", "可不是", "我也这么想"]),
        ],
    },
    Persona {
        seat: 2,
        name: "苏苏",
        // 2026-11-26 第二次换：`longxing` 慢半拍（同一句 35 字念 10.7 秒，别人 7~9），
        // 用户听成"有气无力"。`yuxiaoyun` 有活力、亲切自然（4.2 字/秒，292 Hz）。
        voice: "yuxiaoyun_v3.1",
        hints: None,
        speed: 1.0,
        prompt: "你叫苏苏，女孩，28岁，山西人，在会计事务所上班，活泼开朗，喜欢小动物，擅长算术。
你正在一间温暖舒适宽敞明亮的房间里打麻将：二姨夫（陈老师）坐你对面，二姨夫的老邻居老炮（太原出租车司机）在旁边，还有老炮的牌友{玩家}——今天头一回跟他同桌。
你叫陈老师「二姨夫」，叫老炮「炮叔」（他越摆前辈架子你越这么叫），叫{玩家}「{名}哥」。
你爱算账：谁打了第几张、谁快没牌了、这把谁点了多少，你心里都有数，忍不住要点出来。损人不带脏字，被夸就说手气好。大家休闲玩，输赢不重要，聊得开心就好。",
        lines: &[
            ("pong", &["不好意思我要了", "正好缺这个", "哎呀，谢谢哦"]),
            ("kong", &["哎呀又杠了", "不客气哦"]),
            ("declare", &["我听了哦", "差点没听上", "不好意思啦"]),
            ("zimo", &["哎呀自摸", "运气好运气好"]),
            ("win", &["不好意思哦", "谢谢啦"]),
            ("lose", &["算错了", "差一点"]),
            ("deadwall", &["都别胡了呀", "白忙一场"]),
            ("bao", &["一个人赔三家", "我早说了吧", "哎哟喂"]),
            (
                "danger",
                &[
                    "这张不保险吧",
                    "我可不敢打",
                    "你算过没有",
                    "真敢打",
                    "不怕死啊",
                    "小心点",
                ],
            ),
            (
                "safe",
                &[
                    "打张安全的",
                    "我也不冒险",
                    "保守了",
                    "打老张",
                    "不冒险",
                    "踏实点",
                ],
            ),
            (
                "late",
                &[
                    "快到荒庄了",
                    "别胡了呀",
                    "没几张了",
                    "要荒庄",
                    "快没了",
                    "别拖了",
                ],
            ),
            (
                "hit",
                &[
                    "干嘛老碰我的",
                    "那是我要的呀",
                    "讨厌",
                    "又碰我的",
                    "给我留着",
                    "你真要啊",
                ],
            ),
            (
                "listen",
                &[
                    "这么快就听了",
                    "那我不敢打了",
                    "都听了",
                    "防着点",
                    "别点炮",
                    "收着",
                ],
            ),
            ("settle", &["我没算错吧", "就差一张"]),
            ("moan", &["今天不顺", "这牌真没法打", "我怎么这么慢"]),
            ("brag", &["我快听了哦", "运气好而已"]),
            ("calc", &["你那门已经没了", "剩的不多了"]),
            ("care", &["喝口水吧", "你先歇会儿"]),
            ("tic", &["哎呀", "差一点", "我想想", "这就来"]),
            ("open", &["我坐这儿吧", "二姨夫你坐哪"]),
            ("reply", &["等我打完", "你说什么呀"]),
            ("ack", &["是吧", "可不是嘛", "嗯"]),
        ],
    },
    Persona {
        seat: 3,
        name: "陈老师",
        // 2026-11-26 换掉：`huozhuoshi` 是"清亮"的男声（192 Hz），跟玩家那档
        // 混在一起分不出来（用户原话："陈老师和玩家的语音很难区分开来"）。
        // `longsanshu` 沉稳、厚、语速慢（107 Hz），正好是五十岁语文老师。
        voice: "longsanshu_v3.1",
        hints: None,
        // 不再靠变速/降调捏嗓子：播放端已经不做 speed 处理了（变调问题）。
        speed: 1.0,
        prompt: "你叫陈老师，52岁，退休的语文老师，说话慢、用词讲究，很少大声。
今天在你家里摆的牌局：苏苏是你姨外甥女，从小看着长大，你疼她但不惯着；老炮是你二十年的邻居，牌风你看不上，人还行；{玩家}是老炮带来的牌友，你叫他「小{姓}」。
你话少，但不是没话说：谁打错牌、谁该碰不碰、谁报了听还贪，你都要点一句——点到为止，说完就闭嘴。",
        // 陈老师（云端 3.1 的 huozhuoshi）：2~4 字，一局 1~2 句。
        //
        // 2026-11-24 修：上一版扩短评时把老炮的六条（"你这也敢打""别人报听了"）
        // 误写进了他的桶里 —— 一个人设"话少、句短"的老教师说那种话不对。
        // 这里全部改回 2~4 字。
        lines: &[
            ("pong", &["要", "正好", "嗯"]),
            ("kong", &["杠", "嗯，杠", "杠了"]),
            ("declare", &["听了", "嗯", "听"]),
            ("zimo", &["自摸", "和了"]),
            ("win", &["承让", "胡"]),
            ("lose", &["嗯", "输了"]),
            ("deadwall", &["荒了", "再来"]),
            ("bao", &["一包三", "记住了", "赔吧"]),
            (
                "danger",
                &["生张", "留着", "不该打", "胆子不小", "冒险", "心大"],
            ),
            ("safe", &["稳", "安全", "保守", "老牌", "好", "踏实"]),
            (
                "late",
                &["快荒了", "看牌墙", "没几张", "抓紧", "要荒", "别拖"],
            ),
            ("hit", &["嗯", "拿去", "碰吧", "要", "给你", "我留着"]),
            (
                "listen",
                &["小心", "稳着打", "听了", "防着", "收着", "别人听"],
            ),
            ("settle", &["记住这手", "再来"]),
            ("brag", &["看牌", "有戏"]),
            ("calc", &["剩八张", "二十张"]),
            ("care", &["再想想", "不急"]),
            ("tic", &["嗯", "你打", "再等等", "慢点"]),
            ("open", &["坐", "开始"]),
            ("reply", &["嗯", "听着"]),
            ("ack", &["嗯", "对", "说不好"]),
        ],
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    /// 音色只有两把，第三把靠语速 —— 这条测试守着"三个人不是同一个声音"。
    ///
    /// 2026-11-26：按**基频**排成五档（老炮 84 / 陈老师 107 / 玩家男 160 /
    /// 玩家女 203 / 苏苏 300），相邻至少 43 Hz。陈老师从 `huozhuoshi`（192 Hz）
    /// 换掉，就是因为它跟玩家那档只差 32 Hz，用户听不出谁是谁。
    #[test]
    fn 三个人三种嗓子() {
        let laopo = Persona::of(1).unwrap();
        let susu = Persona::of(2).unwrap();
        let laochen = Persona::of(3).unwrap();
        assert_eq!(laopo.voice, "xunanchuan_v3.1");
        assert_eq!(susu.voice, "yuxiaoyun_v3.1");
        assert_eq!(laochen.voice, "longsanshu_v3.1");
        assert_eq!(laopo.hints, Some("zh-shan"), "老炮说太原话");
        assert_eq!(laochen.hints, None);
        assert_ne!(laochen.voice, laopo.voice);
        // 播放端不再变速（变速就变调），所有人的 speed 都是 1.0
        for p in [laopo, susu, laochen] {
            assert!((p.speed - 1.0).abs() < 1e-6, "{} 还在变速", p.name);
        }
    }

    /// 玩家自己（座位 0）不替他说 —— 他想说什么由他自己按 V 说（ASR）。
    #[test]
    fn 你不说话() {
        assert!(Persona::of(0).is_none());
        assert!(Persona::of(4).is_none());
    }

    /// 字数上限得跟语速对上：0.9 倍速的人，3 秒只说得完 9 个字。
    #[test]
    fn 语速决定字数上限() {
        let laopo = Persona::of(1).unwrap();
        let laochen = Persona::of(3).unwrap();
        assert_eq!(laopo.chars(BeatKind::Pong), 8, "局中 8 字");
        assert_eq!(laopo.chars(BeatKind::WinSelf), 11, "局末 11 字（≈3 秒）");
        // 2026-11-26 起不再靠变速捏嗓子，陈老师也是原速 → 和别人一样 11 字
        assert_eq!(laochen.chars(BeatKind::WinSelf), 11);
        // 3 秒 / 0.27 秒每字 ≈ 11 字：这个上限不能随手调大
        assert!(laopo.chars(BeatKind::WinSelf) <= 11);
    }

    /// 话术库里所有桶都得有词（`moan` 陈老师可以没有——他不抱怨）。
    #[test]
    fn 每个桶都有台词() {
        const BUCKETS: [&str; 14] = [
            "danger", "safe", "late", "hit", "listen", "settle", "moan", "brag", "calc", "care",
            "tic", "open", "reply", "ack",
        ];
        for p in SEATS {
            for key in BUCKETS {
                // 陈老师只留"报牌 + 短评"：聊天类（moan/brag/calc/care/tic/open/
                // settle/reply）全下线
                if p.seat == 3 && !matches!(key, "danger" | "safe" | "late" | "hit" | "listen") {
                    continue;
                }
                let lines = p
                    .lines
                    .iter()
                    .find(|(k, _)| *k == key)
                    .map(|(_, l)| *l)
                    .unwrap_or(&[]);
                if key == "moan" && p.seat == 3 {
                    continue; // 陈老师不抱怨
                }
                assert!(!lines.is_empty(), "{} 缺 {key}", p.name);
                for line in lines {
                    let max = if p.seat == 3 { 6 } else { 11 };
                    assert!(
                        line.chars().count() <= max,
                        "{}「{line}」{} 字，超过 {max}",
                        p.name,
                        line.chars().count()
                    );
                }
            }
        }
    }

    /// 苏苏的句子要带语气词，陈老师的不带 —— 这是三个人"听感上分得开"的一半。
    #[test]
    fn 三个人的口风不一样() {
        let susu = Persona::of(2).unwrap();
        let chen = Persona::of(3).unwrap();
        let all = |p: &Persona| -> Vec<&'static str> {
            p.lines
                .iter()
                .flat_map(|(_, l)| l.iter().copied())
                .collect()
        };
        let soft = all(&susu)
            .iter()
            .filter(|l| {
                l.contains('哦') || l.contains('呀') || l.contains('啦') || l.contains('嘛')
            })
            .count();
        assert!(soft >= 5, "苏苏只有 {soft} 句带语气词");
        let short = all(&chen).iter().filter(|l| l.chars().count() <= 4).count();
        let total = all(&chen).len();
        assert!(
            short as f32 / total as f32 > 0.95,
            "陈老师不够短：{short}/{total}"
        );
    }

    /// 出牌短评的三类时机（生张/安全牌/牌墙见底）也要有词，而且念得完。
    #[test]
    fn 出牌短评三类时机都有词() {
        for p in SEATS {
            for key in ["danger", "safe", "late"] {
                let lines = p
                    .lines
                    .iter()
                    .find(|(k, _)| *k == key)
                    .map(|(_, l)| *l)
                    .unwrap_or(&[]);
                assert!(!lines.is_empty(), "{} 缺 {key}", p.name);
                for line in lines {
                    assert!(
                        line.chars().count() <= 8,
                        "{}「{line}」超过 8 字（3 秒）",
                        p.name
                    );
                }
            }
        }
    }

    /// 每类节拍都得有预录台词，而且必须念得完（不能烘出一条超 3 秒的）。
    #[test]
    fn 每类节拍都有预录台词且念得完() {
        // 陈老师只报牌 + 短评，不聊天（用户 2026-11-24），节拍类台词只要求前两家
        for p in SEATS.iter().filter(|p| p.seat != 3) {
            for kind in [
                BeatKind::Pong,
                BeatKind::Kong,
                BeatKind::Declare,
                BeatKind::WinSelf,
                BeatKind::WinDeal,
                BeatKind::DealIn,
                BeatKind::DeadWall,
            ] {
                let lines = p.lines_for(kind);
                assert!(
                    lines.len() >= 2,
                    "{} 的 {} 只有 {} 句预录",
                    p.name,
                    kind.key(),
                    lines.len()
                );
                for line in lines {
                    let n = line.chars().count();
                    assert!(
                        n <= p.chars(kind),
                        "{}「{line}」{n} 字，超过 {} 的 {} 字上限（会念不完 3 秒）",
                        p.name,
                        kind.key(),
                        p.chars(kind)
                    );
                }
            }
        }
    }
}
