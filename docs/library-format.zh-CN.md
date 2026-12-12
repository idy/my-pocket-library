# 书库格式

[English](library-format.md)

「我的口袋图书馆」将官方书库和下载内容保存在 `$GIZLET_SHARED_DIR/library/`，供同一设备上的各个档案共用。使用自定义书库，或启动器未设置 `GIZLET_SHARED_DIR` 时，书库保存在 `$GIZLET_SAVE_DIR/library/`。目录树即书架上看到的层级结构，通常按孩子浏览的方式整理，例如「类别 / 系列 / 级别」。本文说明该目录格式及用于制作、发布在线目录的工具规范。

## 条目

直接包含媒体文件的文件夹就是一个**条目**。条目上层的文件夹只负责分组；条目内部的子文件夹不会被读取；直接放在书库根目录的文件也不会被读取。

| 条目 | 包含 | 打开后 |
| --- | --- | --- |
| 书 | 一个 PDF，或按数字命名的图片：`001.jpg`、`002.jpg`……（`.jpg`、`.jpeg`、`.png`） | 翻页阅读，每页配对应的音频 |
| 专辑 | 只有音频文件 | 音轨列表 |
| 视频集 | 视频文件，且没有页面 | 视频列表，按顺序连播 |

`cover.jpg` 或 `cover.png` 是封面；文件夹自己的封面就是它在书架上的卡片。书架按封面原本的形状完整显示，最适合 3:4 的竖版、不带文字的图，书名会写在下方。没有封面时，书显示第一页；专辑、视频集和按文字显示的条目借用上层最近一个有封面的文件夹的封面，都没有时显示图标。没有封面的文件夹会叠放显示里面前几本书的封面。

## 页面音频

文件名以 `pNNN` 开头的音频属于第 NNN 页。页码按 **PDF 文件里的顺序** 计算（文件的第一页就是第 1 页），不是书上印的页码。

| 文件名 | 含义 |
| --- | --- |
| `p001.mp3` | 第 1 页 |
| `p012-1.mp3`、`p012-2.mp3` | 第 12 页的第 1、2 段，按顺序播放 |
| `p012-1 Let's talk.mp3` | 第 12 页第 1 段，标题「Let's talk」 |
| `01 Hello song.mp3` | 普通音轨，标题「Hello song」 |

`p` 大小写都可以，页码 1 到 4 位数字。普通音轨按自然顺序（`2` 在 `10` 前面）排在页面音轨之后。

- **绘本**：每个有音频的页面只有一段，并且没有普通音轨时，按绘本处理：打开就朗读当前页，读完自动翻到下一页。
- **教材**：其他情况按 A 播放当前页的音频，只能手动翻页。

## 文字

条目可以带上文字：`subtitles.srt` 是对着音频计时的字幕，条目的音频按顺序连起来算作一段录音（所以 `p001.mp3` … `p004.mp3` 共用一条时间轴）；`article.txt` 是 UTF-8 的全文。两个文件名前面都可以加一个点。

- **有字幕**：书或专辑打开后显示字幕而不是页面，正在读的一句放大，前后几句缩小；方向键左右跳到上一句、下一句。PDF 留着打印用。
- **只有全文**：`.material.json` 的 `kind` 不是 `picture-book` 或 `textbook`（例如 `story`、`podcast`）时，打开显示全文，跟着音频滚动；否则仍然显示页面。

按文字显示的条目如果没有自己的 `cover.jpg`，不会用第一页当封面，而是借用文件夹的封面。

## book.json

可选，放在条目文件夹里：

```json
{
  "title": "三年级上册 Unit 1",
  "series": "人教PEP",
  "level": "三年级",
  "kind": "textbook",
  "auto_turn": false
}
```

| 字段 | 作用 |
| --- | --- |
| `title` | 显示的名字，代替文件夹名 |
| `series`、`level` | 随条目保存 |
| `kind` | `picture` 跟着音频自动翻页；`textbook` 不自动翻页 |
| `auto_turn` | `true` 或 `false`，覆盖上面的推断规则 |

## 格式

| 类型 | 支持 | 推荐 |
| --- | --- | --- |
| 音频 | MP3、AAC/ALAC（`.m4a`、`.aac`）、Vorbis 和 Opus（`.ogg`、`.opus`）、FLAC、WAV | MP3 128 kb/s，响度 -16 LUFS |
| 视频 | MP4、MKV、WebM、MOV 封装的 H.264、HEVC、VP8、VP9 | H.264，不超过 854×480，AAC 音频，MP4 带 faststart |
| 页面 | PDF、JPEG、PNG | 扫描版教材建议转成宽约 1280 像素的 JPEG 页 |

不支持 WMA、WMV、RMVB、AVI、FLV。掌机用 CPU 解码视频：480p 流畅，720p 可能卡顿，1080p 跟不上。

## 工具

用 [rebuild-library.py](../tools/README.md) 扫描混杂的下载目录并生成新的「我的口袋图书馆」书库。支持预览整理计划，也可以用 JSON 指定文件归属和页码。

在电脑上运行，需要 Python 3；转码还需要 ffmpeg。

```sh
python3 tools/check-library.py ./samples/library
python3 tools/normalize.py ~/Downloads/English ~/Library-ready
```

`check-library.py` 按「我的口袋图书馆」的规则列出每个条目，并报告问题，例如音频对应的页码超出了书的页数。装了 ffprobe 时还会检查编码和视频尺寸。`normalize.py` 复制整个目录树，把音频转成 -16 LUFS 的 MP3，视频转成 480p 的 H.264 MP4，PDF、图片和 `book.json` 原样复制。

## 示例

```text
English/
├─ 绘本/RAZ/Level A/Big and Small/
│  ├─ book.pdf
│  ├─ p001.mp3 … p010.mp3
│  └─ cover.jpg
├─ 教材/人教PEP/三年级上册/Unit 1/
│  ├─ book.pdf
│  ├─ p002 Let's talk.mp3
│  ├─ p003-1 Let's learn.mp3
│  ├─ p003-2 Let's chant.mp3
│  └─ book.json             {"kind": "textbook"}
├─ 儿歌/Super Simple/
│  ├─ 01 Hello.mp3 …
│  └─ cover.jpg
└─ 视频/Peppa/
   ├─ S01E01.mp4 …
   └─ cover.jpg
```

## 阅读进度

阅读进度保存在掌机的 profile 里，不写进书库。每个条目按文件内容识别（大小加开头和结尾各 64 KiB），所以改名或移动后进度还在；删掉的书重新下载回来，会从上次的位置继续。「设置 → 重建书库」会重新扫描并校验所有已下载文件。
