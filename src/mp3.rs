//! An MP3 file's length from its headers, without decoding it: the frame
//! count of a Xing or Info header when there is one, else the size divided
//! by the first frame's bit rate. Subtitles timed against a recording split
//! into page files need where each file starts.

use std::io::Read;
use std::path::Path;

const BITRATES_V1: [u32; 16] = [0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 0];
const BITRATES_V2: [u32; 16] = [0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160, 0];

/// The length in seconds of the MP3 data in `bytes`, the first part of a
/// file `size` bytes long.
pub fn length(bytes: &[u8], size: u64) -> Option<f64> {
    let mut at = 0usize;
    if bytes.len() >= 10 && &bytes[..3] == b"ID3" {
        let n = bytes[6..10].iter().fold(0usize, |n, &b| (n << 7) | (b & 0x7f) as usize);
        at = 10 + n + if bytes[5] & 0x10 != 0 { 10 } else { 0 };
    }
    while at + 4 <= bytes.len() {
        let h = &bytes[at..at + 4];
        if h[0] == 0xff && h[1] & 0xe0 == 0xe0 {
            let version = (h[1] >> 3) & 3;
            let layer = (h[1] >> 1) & 3;
            let rate_index = (h[2] >> 4) as usize;
            let sr_index = ((h[2] >> 2) & 3) as usize;
            if version != 1 && layer == 1 && rate_index != 0 && rate_index != 15 && sr_index != 3 {
                let v1 = version == 3;
                let kbps = if v1 { BITRATES_V1[rate_index] } else { BITRATES_V2[rate_index] };
                let base = [44100, 48000, 32000][sr_index];
                let rate = match version {
                    3 => base,
                    2 => base / 2,
                    _ => base / 4,
                } as f64;
                let samples = if v1 { 1152.0 } else { 576.0 };
                let mono = h[3] >> 6 == 3;
                let side = match (v1, mono) {
                    (true, false) => 32,
                    (true, true) => 17,
                    (false, false) => 17,
                    (false, true) => 9,
                };
                let tag = at + 4 + side;
                if let Some(t) = bytes.get(tag..tag + 12) {
                    if (&t[..4] == b"Xing" || &t[..4] == b"Info") && t[7] & 1 != 0 {
                        let frames = u32::from_be_bytes([t[8], t[9], t[10], t[11]]);
                        return Some(frames as f64 * samples / rate);
                    }
                }
                let audio = size.saturating_sub(at as u64) as f64;
                return Some(audio * 8.0 / (kbps as f64 * 1000.0));
            }
        }
        at += 1;
    }
    None
}

/// The length of the MP3 file at `path`, in seconds.
pub fn duration(path: &Path) -> Option<f64> {
    let file = std::fs::File::open(path).ok()?;
    let size = file.metadata().ok()?.len();
    let mut head = Vec::new();
    file.take(256 * 1024).read_to_end(&mut head).ok()?;
    length(&head, size)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_info_frames_and_constant_rates() {
        let mut info = vec![0xff, 0xfb, 0x70, 0x44];
        info.extend([0u8; 32]);
        info.extend(b"Info");
        info.extend([0, 0, 0, 1]);
        info.extend(4593u32.to_be_bytes());
        let secs = length(&info, 1_000_000).unwrap();
        assert!((secs - 4593.0 * 1152.0 / 44100.0).abs() < 1e-6);
        let mut plain = b"ID3\x04\x00\x00\x00\x00\x00\x02xx".to_vec();
        plain.extend([0xff, 0xfb, 0x70, 0x44]);
        plain.extend([0u8; 60]);
        let secs = length(&plain, 12 + 96_000 * 10 / 8).unwrap();
        assert!((secs - 10.0).abs() < 1e-6, "96 kb/s for ten seconds: {secs}");
        assert_eq!(length(b"not an mp3", 10), None);
    }
}
