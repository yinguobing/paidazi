//! 开局前问一句"你叫什么"。
//!
//! 用户 2026-11-26："玩家名字在游戏开始时输入。" 名字进提示词（三个人各按自己的
//! 关系称呼玩家），所以它得在**建牌局之前**就有。
//!
//! 做成菜单上的浮层而不是设置页里的一项：第一次打开游戏的人不会去翻设置。
//! 输入期间菜单的上下选择暂停（`menu_input` 看到 `active` 直接 return）。

use bevy::prelude::*;

use crate::menu::MenuAct;

/// 名字输入的状态。
#[derive(Resource, Default)]
pub struct NameEntry {
    /// 正在输入（菜单这会儿不接受上下选择）
    pub active: bool,
    /// 已经打进去的字
    pub text: String,
    /// 打完字要执行哪个菜单动作（`Start` / `NewGame`）
    pub pending: Option<MenuAct>,
    /// 输入完成，把动作交回给菜单（下一帧执行）
    pub replay: Option<MenuAct>,
    /// 组字期间已经漏进正文字段的那些字母（选字后要把它们抹掉）。
    pub typed_while_composing: String,
    /// 输入法正在组字（拼音已经敲了几个字母，还没选字）。
    ///
    /// 2026-11-26 用户："输入法明明是中文，按键英文直出，不出拼音候选面板" ——
    /// winit 即使开着 IME，也会把物理按键照常发过来。组字期间如果照单全收，
    /// 拼音字母就直出成英文了。所以：**有 preedit 就不收字符**，只等 Commit。
    pub preedit: String,
    /// 刚打开的这一帧要把缓冲清掉：打开浮层那一下按的回车还在消息里，
    /// 不清就会"一打开就确认"。
    pub just_opened: bool,
}

impl NameEntry {
    /// 打开浮层，预填上次用的名字。
    pub fn begin(&mut self, act: MenuAct) {
        self.active = true;
        self.text = crate::player::name().to_string();
        self.pending = Some(act);
        self.replay = None;
        self.just_opened = true;
        self.preedit.clear();
        self.typed_while_composing.clear();
    }

    /// 确认：写盘 + 生效 + 把动作交回去。
    pub fn confirm(&mut self) {
        let name = crate::player::clean_name(&self.text);
        crate::player::set_name(&name);
        crate::settings::save_player_name(&name);
        self.active = false;
        self.replay = self.pending.take();
        self.text.clear();
        self.preedit.clear();
        self.typed_while_composing.clear();
    }

    /// 从设置页进来改名：不接菜单动作，确认后留在原地。
    pub fn begin_rename(&mut self) {
        self.active = true;
        self.text = crate::player::name().to_string();
        self.pending = None;
        self.replay = None;
        self.just_opened = true;
        self.preedit.clear();
    }

    /// 取消（Esc）：名字不变，动作丢掉。
    pub fn cancel(&mut self) {
        self.active = false;
        self.pending = None;
        self.text.clear();
        self.preedit.clear();
        self.typed_while_composing.clear();
    }
}

/// 浮层里的那行字（换字时只改它）。
#[cfg(test)]
mod tests {
    use super::*;

    /// 确认：写进全局 + 记住 + 把菜单动作交回去。
    #[test]
    fn 确认后名字生效并交回动作() {
        use std::sync::Mutex;
        static LOCK: Mutex<()> = Mutex::new(());
        let _g = LOCK.lock().unwrap();
        let mut e = NameEntry::default();
        e.begin(MenuAct::NewGame);
        e.text = "  尹 国冰 ".to_string();
        e.confirm();
        assert_eq!(crate::player::name(), "尹国冰");
        assert_eq!(e.replay, Some(MenuAct::NewGame));
        assert!(!e.active);
    }

    /// 取消：名字一个字都不改。
    #[test]
    fn 取消不动名字() {
        let mut e = NameEntry::default();
        e.begin(MenuAct::Start);
        e.text = "张三".to_string();
        e.cancel();
        assert!(!e.active);
        assert_eq!(e.replay, None);
    }
}
