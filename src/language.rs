//! 画面の言語。パソコンごとに1つの設定で、同じホストで開いている全部の画面に効く（docs/DESIGN.md 7章）
//!
//! パラメータにしないのは、二度押しやプリセットの読み込みで初期値の英語に戻ってしまうため。
//! GUIスレッドだけで使う。オーディオスレッドからは呼ばない

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

static JAPANESE: AtomicBool = AtomicBool::new(false);
/// 最後の切り替えを保存できなかった。ファイルは古いままなので、もう読まない
static UNSAVED: AtomicBool = AtomicBool::new(false);

pub fn is_japanese() -> bool {
    JAPANESE.load(Relaxed)
}
pub fn set(japanese: bool) {
    JAPANESE.store(japanese, Relaxed);
}
/// いまの言語の文
pub fn pick<T>(english: T, japanese: T) -> T {
    if is_japanese() { japanese } else { english }
}

/// 設定を入れるファイル。テストでは、使っている人の設定に触らない
fn file() -> Option<PathBuf> {
    if cfg!(test) {
        return None;
    }
    let folder = |name| std::env::var_os(name).map(PathBuf::from).filter(|path| path.is_absolute());
    let base = if cfg!(windows) {
        folder("APPDATA")
    } else if cfg!(target_os = "macos") {
        folder("HOME").map(|home| home.join("Library/Application Support"))
    } else {
        folder("XDG_CONFIG_HOME").or_else(|| folder("HOME").map(|home| home.join(".config")))
    };
    base.map(|base| base.join("kajisho5").join("Ultra Feedback Suppressor").join("language.txt"))
}

pub fn parse(text: &str) -> Option<bool> {
    match text.trim() {
        "ja" => Some(true),
        "en" => Some(false),
        _ => None,
    }
}

/// 画面を開くときに読む。ファイルがないか読めなければ、いまの言語のまま
pub fn recall() {
    if let Some(file) = file() {
        recall_from(&file);
    }
}
pub fn recall_from(file: &Path) {
    if !UNSAVED.load(Relaxed)
        && let Some(japanese) = std::fs::read_to_string(file).ok().as_deref().and_then(parse)
    {
        set(japanese);
    }
}

/// 切り替えて保存する。保存できない環境でも、ホストを閉じるまでは切り替わったままになる
pub fn choose(japanese: bool) {
    set(japanese);
    if let Some(file) = file() {
        save_to(&file);
    }
}
pub fn save_to(file: &Path) {
    let saved = file.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(file, pick("en\n", "ja\n")));
    UNSAVED.store(saved.is_err(), Relaxed);
}

/// 言語が変わったら、1度だけ描き直しを頼む
pub struct Seen(bool);

impl Default for Seen {
    fn default() -> Self {
        Seen(is_japanese())
    }
}
impl Seen {
    pub fn turned(&mut self) -> bool {
        std::mem::replace(&mut self.0, is_japanese()) != self.0
    }
}
