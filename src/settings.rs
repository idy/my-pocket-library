//! The profile's settings, in `settings.ini` in the save folder: how soon
//! listening locks the screen, the bedtime timer and, when not the official
//! one, the online catalogue's address.

use std::path::Path;

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    /// Seconds before listening turns the screen off.
    pub lock_after: u32,
    /// Minutes of listening before it fades out and the handheld sleeps; 0 is off.
    pub bedtime: u32,
    /// The online catalogue, when not the official one.
    pub catalog: Option<String>,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings { lock_after: 5, bedtime: 0, catalog: None }
    }
}

pub const LOCK_CHOICES: [u32; 4] = [5, 10, 30, 60];
pub const BEDTIME_CHOICES: [u32; 5] = [0, 15, 30, 45, 60];

impl Settings {
    pub fn load(save: &Path) -> Settings {
        let text = std::fs::read_to_string(save.join("settings.ini")).unwrap_or_default();
        let mut s = Settings::default();
        for (key, value) in text.lines().filter_map(|l| l.split_once('=')) {
            let value = value.strip_suffix('\r').unwrap_or(value);
            match key.trim() {
                "lock_after" => s.lock_after = value.trim().parse().ok().filter(|v| (3..=600).contains(v)).unwrap_or(5),
                "bedtime" => s.bedtime = value.trim().parse().ok().filter(|v| *v <= 240).unwrap_or(0),
                "catalog" if value.trim().starts_with("http") => s.catalog = Some(value.trim().to_string()),
                _ => {}
            }
        }
        s
    }

    pub fn store(&self, save: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(save)?;
        let mut text = format!("lock_after={}\nbedtime={}\n", self.lock_after, self.bedtime);
        if let Some(catalog) = &self.catalog {
            text.push_str(&format!("catalog={catalog}\n"));
        }
        let tmp = save.join("settings.ini.new");
        std::fs::write(&tmp, text)?;
        crate::replace_file(&tmp, &save.join("settings.ini"))
    }
}

/// The next value after `current` in `choices`, wrapping around.
pub fn next_choice(choices: &[u32], current: u32, step: i32) -> u32 {
    let i = choices.iter().position(|&c| c == current).unwrap_or(0) as i32;
    choices[(i + step).rem_euclid(choices.len() as i32) as usize]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_timers_and_ignores_legacy_folder() {
        let save = std::env::temp_dir().join(format!("shelf-settings-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&save);
        assert_eq!(Settings::load(&save), Settings::default());
        let chosen =
            Settings { lock_after: 10, bedtime: 30, catalog: Some("http://127.0.0.1:8765/pocket-dir.json".into()) };
        chosen.store(&save).unwrap();
        let stored = std::fs::read_to_string(save.join("settings.ini")).unwrap();
        assert!(!stored.contains("folder="));
        assert_eq!(Settings::load(&save), chosen);

        // Legacy `folder=tf2` or `folder=/media/...` lines are ignored without losing other settings.
        std::fs::write(save.join("settings.ini"), "folder=/media/tf2\nlock_after=30\nbedtime=15\n").unwrap();
        assert_eq!(Settings::load(&save), Settings { lock_after: 30, bedtime: 15, catalog: None });

        std::fs::write(save.join("settings.ini"), "folder=tf2\nlock_after=1\nbedtime=x\n").unwrap();
        assert_eq!(Settings::load(&save), Settings::default());
        std::fs::remove_dir_all(save).unwrap();
        assert_eq!(next_choice(&BEDTIME_CHOICES, 60, 1), 0);
        assert_eq!(next_choice(&BEDTIME_CHOICES, 0, -1), 60);
    }
}
