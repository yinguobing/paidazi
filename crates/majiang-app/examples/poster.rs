//! 手工生成一张海报看效果（不启游戏）。用法：
//!   cargo run --release -p majiang-app --example poster -- 输入.png 输出.png
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let src = args.first().cloned().unwrap_or_else(|| "frame.png".into());
    let dst = args
        .get(1)
        .cloned()
        .unwrap_or_else(|| "/tmp/poster.png".into());
    let img = image::open(&src).expect("读不到输入图").to_rgba8();
    let (w, h) = img.dimensions();
    let rare = std::env::var("POSTER_RARE").is_ok();
    let honor = majiang_app::share::honor_for(&majiang_app::share::HonorFacts {
        you_won: true,
        self_draw: !rare,
        after_kong: rare,
        first_round: false,
        ..Default::default()
    });
    let round = "东 圈 · 第 三 局".to_string();
    let caption = "你 · 自 摸 · 4 番".to_string();
    let sheet = majiang_app::share::SheetText {
        round: &round,
        caption: &caption,
        fan_line: "缺门 · 杠上开花 · 自摸",
        note: if rare { "杠后补牌" } else { "自摸" },
        stats: [
            ("番", "4".into()),
            ("底分", "3".into()),
            ("座位", "你 · 东".into()),
            ("结果", "自摸".into()),
        ],
    };
    let poster = majiang_app::share::compose(img.as_raw(), w, h, &sheet, &honor);
    poster.save(&dst).expect("存不了");
    println!("{dst}（{w}x{h} → 1080x1440）");
}
