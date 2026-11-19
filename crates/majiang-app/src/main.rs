//! 二进制入口：真正的应用在 `lib.rs`（这样 `cargo test` 能把整个 app 当库测）。
fn main() {
    majiang_app::run();
}
