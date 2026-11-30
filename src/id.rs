//! Content IDs: a file keeps its ID when it is renamed or moved, so its
//! reading progress follows it. The ID hashes the file's size with its first
//! and last 64 KiB, which reads at most 128 KiB of even a long video.

use sha2::{Digest, Sha256};
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

pub const CHUNK: u64 = 64 * 1024;

pub fn file_id(path: &Path) -> std::io::Result<String> {
    let mut file = std::fs::File::open(path)?;
    let size = file.metadata()?.len();
    let mut hash = Sha256::new();
    hash.update(b"shelf-id-1");
    hash.update(size.to_le_bytes());
    let mut head = Vec::with_capacity(CHUNK.min(size) as usize);
    (&mut file).take(CHUNK).read_to_end(&mut head)?;
    hash.update(&head);
    if size > CHUNK {
        let start = (size - CHUNK).max(CHUNK);
        file.seek(SeekFrom::Start(start))?;
        let mut tail = Vec::with_capacity((size - start) as usize);
        file.take(CHUNK).read_to_end(&mut tail)?;
        hash.update(&tail);
    }
    Ok(hash.finalize()[..16].iter().map(|b| format!("{b:02x}")).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_content_not_name() {
        let dir = std::env::temp_dir().join(format!("shelf-id-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let big: Vec<u8> = (0..300_000u32).map(|i| (i % 251) as u8).collect();
        std::fs::write(dir.join("a.mp3"), &big).unwrap();
        std::fs::write(dir.join("renamed.mp3"), &big).unwrap();
        let a = file_id(&dir.join("a.mp3")).unwrap();
        assert_eq!(a.len(), 32);
        assert_eq!(a, file_id(&dir.join("renamed.mp3")).unwrap());

        let mut tail_changed = big.clone();
        *tail_changed.last_mut().unwrap() ^= 1;
        std::fs::write(dir.join("b.mp3"), &tail_changed).unwrap();
        assert_ne!(a, file_id(&dir.join("b.mp3")).unwrap());

        let mut middle_changed = big.clone();
        middle_changed[CHUNK as usize + 10] ^= 1;
        std::fs::write(dir.join("c.mp3"), &middle_changed).unwrap();
        assert_eq!(a, file_id(&dir.join("c.mp3")).unwrap(), "only the ends and the size are read");

        std::fs::write(dir.join("small.mp3"), b"tiny").unwrap();
        std::fs::write(dir.join("small2.mp3"), b"tinz").unwrap();
        assert_ne!(file_id(&dir.join("small.mp3")).unwrap(), file_id(&dir.join("small2.mp3")).unwrap());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
