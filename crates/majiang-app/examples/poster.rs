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
    let poster = majiang_app::share::compose(img.as_raw(), w, h, "东圈 第 3 局 · 自摸 · 4 番");
    poster.save(&dst).expect("存不了");
    println!("{dst}（{w}x{h} → 1080x1440）");
}
