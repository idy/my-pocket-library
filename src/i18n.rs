//! My Pocket Library's text in English and Simplified Chinese, chosen from `GIZLET_LANG`.

use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    En,
    Zh,
}

static LANG: OnceLock<Lang> = OnceLock::new();

pub fn lang_from(value: Option<&str>) -> Lang {
    match value {
        Some(v) if v.to_ascii_lowercase().starts_with("zh") => Lang::Zh,
        Some(v) if !v.is_empty() => Lang::En,
        _ => {
            let system = std::env::var("LANG").unwrap_or_default();
            if system.to_ascii_lowercase().starts_with("zh") {
                Lang::Zh
            } else {
                Lang::En
            }
        }
    }
}

pub fn lang() -> Lang {
    *LANG.get_or_init(|| lang_from(std::env::var("GIZLET_LANG").ok().as_deref()))
}

/// The current language as the code library folders use: `zh` or `en`.
pub fn code() -> &'static str {
    match lang() {
        Lang::En => "en",
        Lang::Zh => "zh",
    }
}

/// The text for `key` in the current language; the key itself when unknown.
pub fn t(key: &'static str) -> &'static str {
    text(lang(), key)
}

pub fn text(lang: Lang, key: &'static str) -> &'static str {
    let (en, zh) = match key {
        "app" => ("My Pocket Library", "我的口袋图书馆"),
        "shelf" => ("Shelf", "书架"),
        "recent" => ("Recent", "最近"),
        "settings" => ("Settings", "设置"),
        "book" => ("Book", "书"),
        "album" => ("Audio", "音频"),
        "video" => ("Video", "视频"),
        "folder" => ("Folder", "文件夹"),
        "items" => ("items", "项"),
        "pages" => ("pages", "页"),
        "tracks" => ("tracks", "首"),
        "episodes" => ("videos", "集"),
        "empty" => ("Nothing here yet", "这里还没有内容"),
        "empty_hint" => ("Copy books, audio or videos into the library folder", "把绘本、音频或视频拷进书库文件夹"),
        "offline" => ("The library card is not inserted", "书库所在的卡没有插入"),
        "offline_hint" => {
            ("Insert the card, or choose another folder in Settings", "插入存储卡，或在设置里换一个文件夹")
        }
        "no_folder" => ("Choose a library folder in Settings", "请在设置里选择书库文件夹"),
        "scanning" => ("Updating the library…", "正在更新书库…"),
        "missing" => ("File not found", "文件不在了"),
        "finished" => ("Finished", "已读完"),
        "never" => ("Nothing read yet", "还没有阅读记录"),
        "continue" => ("Continue", "继续"),
        "read" => ("Read", "看读"),
        "listen" => ("Listen", "纯听"),
        "read_along" => ("Read along", "听读"),
        "watch" => ("Watch", "观看"),
        "play" => ("Play", "播放"),
        "pause" => ("Pause", "暂停"),
        "back" => ("Back", "返回"),
        "open" => ("Open", "打开"),
        "choose" => ("Choose", "选择"),
        "menu" => ("Menu", "菜单"),
        "search" => ("Search", "搜索"),
        "search_hint" => ("Title, tag or level", "书名、标签或分级"),
        "results" => ("found", "个结果"),
        "not_found" => ("Nothing found", "没有找到"),
        "type" => ("Type", "输入"),
        "done" => ("Done", "完成"),
        "delete" => ("Delete", "删除"),
        "space" => ("Space", "空格"),
        "jump" => ("10 at a time", "跳 10 个"),
        "page_turn" => ("Page", "翻页"),
        "k_picture" => ("Picture book", "绘本"),
        "k_story" => ("Story", "故事"),
        "k_podcast" => ("Podcast", "播客"),
        "k_song" => ("Song", "儿歌"),
        "k_textbook" => ("Textbook", "教材"),
        "screen_off" => ("Lock", "熄屏"),
        "prev_next" => ("Track", "上下首"),
        "line" => ("Line", "上下句"),
        "scroll" => ("Scroll", "滚动"),
        "page" => ("Page", "第"),
        "page_suffix" => ("", "页"),
        "prev" => ("Previous", "上一首"),
        "next" => ("Next", "下一首"),
        "fit" => ("Display", "显示方式"),
        "fit_page" => ("Whole page", "整页"),
        "fit_width" => ("Fit width", "适应宽度"),
        "speed" => ("Speed", "语速"),
        "repeat" => ("Repeat", "单段循环"),
        "on" => ("On", "开"),
        "off" => ("Off", "关"),
        "auto_turn" => ("Turn pages", "自动翻页"),
        "no_audio" => ("No audio on this page", "这一页没有音频"),
        "unlock_hint" => ("Hold A to unlock", "长按 A 解锁"),
        "locked" => ("Listening", "正在听"),
        "bedtime" => ("Bedtime timer", "睡前定时"),
        "minutes" => ("min", "分钟"),
        "seconds" => ("s", "秒"),
        "lock_after" => ("Screen off after", "纯听熄屏"),
        "library_folder" => ("Library folder", "书库文件夹"),
        "tf2_card" => ("TF2 card", "TF2 存储卡"),
        "local_library" => ("Local library", "本地书库"),
        "home_folder" => ("Home", "主目录"),
        "quick_scan" => ("Update library", "更新书库"),
        "full_scan" => ("Rebuild library", "重建书库"),
        "today" => ("Today", "今天"),
        "this_week" => ("This week", "本周"),
        "study_time" => ("Time spent", "学习时长"),
        "use_folder" => ("Use this folder", "使用这个文件夹"),
        "up" => ("Up", "上一级"),
        "card_missing" => ("Card not inserted", "存储卡未插入"),
        "cannot_open" => ("Cannot open this file", "无法打开这个文件"),
        "no_player" => ("Audio and video need GStreamer", "播放音视频需要 GStreamer"),
        "no_pdf" => ("PDF pages need PDFium", "显示 PDF 需要 PDFium"),
        "volume" => ("Volume", "音量"),
        "no_power" => ("This system cannot keep playing with the screen off", "当前系统不支持熄屏继续播放"),
        "battery_low" => ("Battery low", "电量不足"),
        "goodnight" => ("Good night", "晚安"),
        "added" => ("found", "找到"),
        "switch" => ("Switch", "切换"),
        "kinds" => ("groups", "个分类"),
        "books" => ("items", "本"),
        "recent_sub" => ("Continue", "继续读"),
        "recent_none" => ("Nothing read yet", "还没有阅读记录"),
        "start_reading" => ("Pick something to read", "挑一本开始读吧"),
        "update_catalog" => ("Update catalogue", "更新目录"),
        "syncing" => ("Updating the catalogue…", "正在更新目录…"),
        "synced" => ("Catalogue updated", "目录已更新"),
        "download" => ("Download", "下载"),
        "download_all" => ("Download all", "全部下载"),
        "not_downloaded" => ("Not downloaded", "未下载"),
        "n_not_downloaded" => ("not downloaded", "本未下载"),
        "waiting" => ("Waiting to download", "等待下载"),
        "downloading" => ("Downloading", "正在下载"),
        "download_started" => ("Downloading in the background", "已开始下载，可以接着逛"),
        "downloaded" => ("Downloaded", "下载完成"),
        "no_space" => ("Not enough space, short by", "空间不够，还差"),
        "net_failed" => ("Cannot reach the library server", "连不上图书馆服务器"),
        "bad_file" => ("A download did not check out", "下载的文件校验没通过"),
        "parts" => ("episodes", "集"),
        "parts_downloaded" => ("downloaded", "集已下载"),
        "settings_sub" => ("Library, screen off, bedtime", "书库、熄屏、睡前定时"),
        _ => (key, key),
    };
    match lang {
        Lang::En => en,
        Lang::Zh => zh,
    }
}

/// A size in bytes, as `85 MB` or `1.2 GB`.
pub fn size(bytes: u64) -> String {
    const MB: f64 = 1_000_000.0;
    let mb = bytes as f64 / MB;
    if mb >= 1000.0 {
        format!("{:.1} GB", mb / 1000.0)
    } else {
        format!("{} MB", mb.ceil().max(1.0) as u64)
    }
}

/// Minutes as `1 h 5 min` or `1小时5分钟`.
pub fn duration(lang: Lang, seconds: f64) -> String {
    let minutes = (seconds / 60.0).round() as u64;
    let (h, m) = (minutes / 60, minutes % 60);
    match (lang, h) {
        (Lang::En, 0) => format!("{m} min"),
        (Lang::En, _) => format!("{h} h {m} min"),
        (Lang::Zh, 0) => format!("{m}分钟"),
        (Lang::Zh, _) => format!("{h}小时{m}分钟"),
    }
}

/// Playback time as `m:ss`, or `h:mm:ss` from an hour.
pub fn clock(seconds: f64) -> String {
    let s = seconds.max(0.0) as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

/// A track's label: its title, after its page and part when it has them,
/// such as `Page 12 · part 2 · Let's talk` or `第12页 · 第2段`.
pub fn track_label(lang: Lang, page: Option<u32>, part: Option<u32>, title: &str) -> String {
    let mut parts = Vec::new();
    if let Some(p) = page {
        parts.push(match lang {
            Lang::En => format!("Page {p}"),
            Lang::Zh => format!("第{p}页"),
        });
    }
    if let Some(k) = part {
        parts.push(match lang {
            Lang::En => format!("part {k}"),
            Lang::Zh => format!("第{k}段"),
        });
    }
    if !title.is_empty() {
        parts.push(title.to_string());
    }
    parts.join(" · ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chooses_and_formats() {
        assert_eq!(lang_from(Some("zh-CN")), Lang::Zh);
        assert_eq!(lang_from(Some("en")), Lang::En);
        assert_eq!(text(Lang::Zh, "unlock_hint"), "长按 A 解锁");
        assert_eq!(text(Lang::En, "nope"), "nope");
        assert_eq!(duration(Lang::Zh, 3900.0), "1小时5分钟");
        assert_eq!(duration(Lang::En, 90.0), "2 min");
        assert_eq!(clock(75.4), "1:15");
        assert_eq!(clock(3725.0), "1:02:05");
        assert_eq!(track_label(Lang::Zh, Some(12), Some(2), ""), "第12页 · 第2段");
        assert_eq!(track_label(Lang::En, Some(3), None, "Hello"), "Page 3 · Hello");
        assert_eq!(track_label(Lang::En, None, None, "Song"), "Song");
    }
}
