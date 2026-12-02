//! Buttons from the handheld's own evdev devices on Gizlet OS (raylib's DRM
//! platform only knows a fixed gamepad mapping), and from the keyboard on a
//! computer. Linux's gamepad codes: BTN_EAST is A, BTN_SOUTH B, BTN_NORTH X,
//! BTN_WEST Y. `GIZLET_SWAP_AB=1` swaps A and B, as the Launcher does.
//! Besides the gamepad, the volume keys and the power key are read, and any
//! newly pressed button is reported, to wake the locked screen.
//!
//! Adapted from Emulation Center (https://github.com/gizlet/emulation-center),
//! Copyright (c) 2026 gizlet, under the MIT License; see NOTICE.md.

use raylib_sys::{self as ffi, KeyboardKey as K};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Button {
    Up,
    Down,
    Left,
    Right,
    A,
    B,
    X,
    Y,
    L,
    R,
    VolUp,
    VolDown,
    Power,
}

const ALL: [Button; 13] = [
    Button::Up,
    Button::Down,
    Button::Left,
    Button::Right,
    Button::A,
    Button::B,
    Button::X,
    Button::Y,
    Button::L,
    Button::R,
    Button::VolUp,
    Button::VolDown,
    Button::Power,
];

pub struct Controls {
    swap_ab: bool,
    held: [f32; 13],
    pressed: [bool; 13],
    /// Some button other than volume was pressed this frame, including ones
    /// My Pocket Library does not use.
    any: bool,
    script: Script,
    #[cfg(all(target_os = "linux", feature = "gizlet-os"))]
    evdev: evdev::Evdev,
}

/// Presses read from `SHELF_SCRIPT`, for screenshots and checks without a
/// person: button names (`A`, `Up`, `VolUp`…) separated by spaces, each
/// pressed for 0.1 s or for `*SECONDS`, then 0.5 s apart; `wait:SECONDS`
/// pauses. The script starts one second after launch. Presses come one at a
/// time, in order, with a released frame between them: a press that a slow
/// frame held up comes late, and everything after it moves later with it.
/// While a script runs the keyboard is not read.
#[derive(Default)]
pub struct Script {
    steps: Vec<(f64, f64, Button)>,
    end: f64,
    next: usize,
    /// The press being held, and until when.
    active: Option<(f64, Button)>,
    /// How late the script runs, after slow frames.
    late: f64,
}

impl Script {
    pub fn parse(text: &str) -> Script {
        let mut at = 1.0;
        let mut steps = Vec::new();
        for token in text.split_whitespace() {
            if let Some(wait) = token.strip_prefix("wait:") {
                at += wait.parse::<f64>().unwrap_or(0.0);
                continue;
            }
            let (name, hold) = token.split_once('*').map_or((token, 0.1), |(n, h)| (n, h.parse().unwrap_or(0.1)));
            let Some(&b) = ALL.iter().find(|b| format!("{b:?}").eq_ignore_ascii_case(name)) else { continue };
            steps.push((at, at + hold, b));
            at += hold + 0.5;
        }
        Script { steps, end: at, next: 0, active: None, late: 0.0 }
    }

    /// Moves the script on to `time`, once a frame.
    fn tick(&mut self, time: f64) {
        if let Some((until, _)) = self.active {
            if time >= until {
                self.active = None;
            }
            return;
        }
        if let Some(&(from, to, b)) = self.steps.get(self.next) {
            if time >= from + self.late {
                self.late = time - from;
                self.active = Some((time + (to - from), b));
                self.next += 1;
            }
        }
    }

    fn down(&self, b: Button) -> bool {
        self.active.is_some_and(|(_, s)| s == b)
    }
}

fn index(b: Button) -> usize {
    ALL.iter().position(|&x| x == b).unwrap()
}

impl Controls {
    pub fn new() -> Controls {
        Controls {
            swap_ab: std::env::var("GIZLET_SWAP_AB").is_ok_and(|v| v == "1"),
            held: [0.0; 13],
            pressed: [false; 13],
            any: false,
            script: Script::parse(&std::env::var("SHELF_SCRIPT").unwrap_or_default()),
            #[cfg(all(target_os = "linux", feature = "gizlet-os"))]
            evdev: evdev::Evdev::default(),
        }
    }

    /// When the scripted presses are over; none without a script.
    pub fn script_end(&self) -> Option<f64> {
        (!self.script.steps.is_empty() || std::env::var_os("SHELF_SCRIPT").is_some())
            .then_some(self.script.end + self.script.late)
    }

    fn keyboard(b: Button) -> bool {
        let keys: &[K] = match b {
            Button::Up => &[K::KEY_UP, K::KEY_W],
            Button::Down => &[K::KEY_DOWN, K::KEY_S],
            Button::Left => &[K::KEY_LEFT, K::KEY_A],
            Button::Right => &[K::KEY_RIGHT, K::KEY_D],
            Button::A => &[K::KEY_ENTER, K::KEY_K, K::KEY_SPACE],
            Button::B => &[K::KEY_ESCAPE, K::KEY_J, K::KEY_BACKSPACE],
            Button::X => &[K::KEY_I, K::KEY_TAB],
            Button::Y => &[K::KEY_U],
            Button::L => &[K::KEY_Q, K::KEY_PAGE_UP],
            Button::R => &[K::KEY_E, K::KEY_PAGE_DOWN],
            Button::VolUp => &[K::KEY_EQUAL, K::KEY_KP_ADD],
            Button::VolDown => &[K::KEY_MINUS, K::KEY_KP_SUBTRACT],
            Button::Power => &[K::KEY_P],
        };
        keys.iter().any(|&k| unsafe { ffi::IsKeyDown(k as i32) })
    }

    /// Reads the controls once per frame.
    pub fn poll(&mut self, dt: f32, time: f64) {
        self.any = false;
        let scripted = self.script_end().is_some();
        self.script.tick(time);
        #[cfg(all(target_os = "linux", feature = "gizlet-os"))]
        {
            self.evdev.poll(time);
            self.any |= self.evdev.take_fresh();
        }
        loop {
            let key = unsafe { ffi::GetKeyPressed() };
            if key == 0 {
                break;
            }
            let volume =
                [K::KEY_EQUAL, K::KEY_MINUS, K::KEY_KP_ADD, K::KEY_KP_SUBTRACT].iter().any(|&k| k as i32 == key);
            self.any |= !volume && !scripted;
        }
        for (i, &b) in ALL.iter().enumerate() {
            let physical = match (b, self.swap_ab) {
                (Button::A, true) => Button::B,
                (Button::B, true) => Button::A,
                _ => b,
            };
            #[allow(unused_mut)]
            let mut down = if scripted { self.script.down(b) } else { Self::keyboard(b) };
            #[cfg(all(target_os = "linux", feature = "gizlet-os"))]
            {
                down |= self.evdev.down(physical);
            }
            let _ = physical;
            let was = self.held[i];
            self.held[i] = if down { was + dt.max(1e-4) } else { 0.0 };
            let first = down && was == 0.0;
            let repeat = matches!(
                b,
                Button::Up
                    | Button::Down
                    | Button::Left
                    | Button::Right
                    | Button::L
                    | Button::R
                    | Button::VolUp
                    | Button::VolDown
            ) && was > 0.35
                && ((was - 0.35) / 0.125).floor() != ((self.held[i] - 0.35) / 0.125).floor();
            self.pressed[i] = first || repeat;
        }
        self.any |= ALL.iter().enumerate().any(|(i, b)| {
            !matches!(b, Button::VolUp | Button::VolDown) && self.pressed[i] && self.held[i] <= dt.max(1e-4) * 1.5
        });
    }

    pub fn pressed(&self, b: Button) -> bool {
        self.pressed[index(b)]
    }

    /// How long `b` has been held, in seconds; 0 when it is up.
    pub fn held(&self, b: Button) -> f32 {
        self.held[index(b)]
    }

    /// Whether any button but volume was newly pressed this frame.
    pub fn any(&self) -> bool {
        self.any
    }

    /// Whether any button is down at all.
    pub fn any_down(&self) -> bool {
        self.held.iter().any(|&h| h > 0.0)
    }
}

#[cfg(all(target_os = "linux", feature = "gizlet-os"))]
mod evdev {
    use super::Button;
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};

    const EV_KEY: u16 = 0x01;
    const EV_ABS: u16 = 0x03;
    const KEY_CNT: usize = 0x300;
    const KEY_A: usize = 30;
    const KEY_VOLUMEDOWN: usize = 114;
    const KEY_VOLUMEUP: usize = 115;
    const KEY_POWER: usize = 116;
    const BTN_SOUTH: usize = 0x130;
    const BTN_EAST: usize = 0x131;
    const BTN_NORTH: usize = 0x133;
    const BTN_WEST: usize = 0x134;
    const BTN_TL: usize = 0x136;
    const BTN_TR: usize = 0x137;
    const BTN_THUMBR: usize = 0x13e;
    const BTN_DPAD_UP: usize = 0x220;
    const BTN_DPAD_DOWN: usize = 0x221;
    const BTN_DPAD_LEFT: usize = 0x222;
    const BTN_DPAD_RIGHT: usize = 0x223;
    const ABS_X: usize = 0x00;
    const ABS_Y: usize = 0x01;
    const ABS_HAT0X: usize = 0x10;
    const ABS_HAT0Y: usize = 0x11;
    const ABS_CNT: usize = 0x40;

    /// `_IOC(_IOC_READ, 'E', nr, size)`.
    fn eviocg(nr: u64, size: usize) -> u64 {
        (2 << 30) | ((size as u64) << 16) | ((b'E' as u64) << 8) | nr
    }

    fn bit(bits: &[u8], n: usize) -> bool {
        bits.get(n / 8).is_some_and(|b| b & (1 << (n % 8)) != 0)
    }

    #[derive(Clone, Copy, Default)]
    struct Abs {
        value: i32,
        min: i32,
        max: i32,
    }

    impl Abs {
        fn direction(self) -> i32 {
            let half = (self.max - self.min) / 2;
            if half <= 0 {
                return 0;
            }
            let v = self.value - (self.min + half);
            if v < -half / 2 {
                -1
            } else if v > half / 2 {
                1
            } else {
                0
            }
        }
    }

    struct Device {
        path: String,
        fd: OwnedFd,
        keys: Vec<bool>,
        abs: [Abs; ABS_CNT],
        has_abs: [bool; ABS_CNT],
        fresh: bool,
    }

    impl Device {
        fn open(path: &str) -> Option<Device> {
            let c = std::ffi::CString::new(path).ok()?;
            let raw = unsafe { libc::open(c.as_ptr(), libc::O_RDONLY | libc::O_NONBLOCK | libc::O_CLOEXEC) };
            if raw < 0 {
                return None;
            }
            let fd = unsafe { OwnedFd::from_raw_fd(raw) };
            let mut keys = [0u8; KEY_CNT / 8];
            if unsafe { libc::ioctl(raw, eviocg(0x20 + EV_KEY as u64, keys.len()) as _, keys.as_mut_ptr()) } < 0 {
                return None;
            }
            let gamepad = (BTN_SOUTH..=BTN_THUMBR).any(|b| bit(&keys, b))
                || (BTN_DPAD_UP..=BTN_DPAD_RIGHT).any(|b| bit(&keys, b));
            let system = [KEY_POWER, KEY_VOLUMEUP, KEY_VOLUMEDOWN].iter().any(|&k| bit(&keys, k));
            // Keyboards are raylib's.
            if bit(&keys, KEY_A) || !(gamepad || system) {
                return None;
            }
            let mut abs_bits = [0u8; ABS_CNT / 8];
            unsafe { libc::ioctl(raw, eviocg(0x20 + EV_ABS as u64, abs_bits.len()) as _, abs_bits.as_mut_ptr()) };
            let mut abs = [Abs::default(); ABS_CNT];
            let mut has_abs = [false; ABS_CNT];
            for code in [ABS_X, ABS_Y, ABS_HAT0X, ABS_HAT0Y] {
                if !bit(&abs_bits, code) {
                    continue;
                }
                let mut info: libc::input_absinfo = unsafe { std::mem::zeroed() };
                let size = std::mem::size_of::<libc::input_absinfo>();
                if unsafe { libc::ioctl(raw, eviocg(0x40 + code as u64, size) as _, &mut info) } == 0 {
                    abs[code] = Abs { value: info.value, min: info.minimum, max: info.maximum };
                    has_abs[code] = true;
                }
            }
            Some(Device { path: path.to_string(), fd, keys: vec![false; KEY_CNT], abs, has_abs, fresh: false })
        }

        /// Applies pending events. False when the device is gone.
        fn read(&mut self) -> bool {
            let mut events: [libc::input_event; 64] = unsafe { std::mem::zeroed() };
            loop {
                let size = std::mem::size_of_val(&events);
                let n = unsafe { libc::read(self.fd.as_raw_fd(), events.as_mut_ptr().cast(), size) };
                if n < 0 {
                    return std::io::Error::last_os_error().raw_os_error() == Some(libc::EAGAIN);
                }
                if n == 0 {
                    return false;
                }
                let count = n as usize / std::mem::size_of::<libc::input_event>();
                for e in &events[..count] {
                    let code = e.code as usize;
                    match e.type_ {
                        EV_KEY if code < KEY_CNT && e.value != 2 => {
                            self.keys[code] = e.value != 0;
                            if e.value == 1 && code != KEY_VOLUMEUP && code != KEY_VOLUMEDOWN {
                                self.fresh = true;
                            }
                        }
                        EV_ABS if code < ABS_CNT => {
                            let before = self.abs[code];
                            self.abs[code].value = e.value;
                            let hat = code == ABS_HAT0X || code == ABS_HAT0Y;
                            if hat && before.value == 0 && e.value != 0 {
                                self.fresh = true;
                            }
                        }
                        _ => {}
                    }
                }
                if count < events.len() {
                    return true;
                }
            }
        }

        fn down(&self, b: Button) -> bool {
            let key = |code: usize| self.keys[code];
            let axis = |code: usize, sign: i32| {
                if !self.has_abs[code] {
                    return false;
                }
                if code == ABS_HAT0X || code == ABS_HAT0Y {
                    self.abs[code].value.signum() == sign
                } else {
                    self.abs[code].direction() == sign
                }
            };
            match b {
                Button::Up => key(BTN_DPAD_UP) || axis(ABS_HAT0Y, -1) || axis(ABS_Y, -1),
                Button::Down => key(BTN_DPAD_DOWN) || axis(ABS_HAT0Y, 1) || axis(ABS_Y, 1),
                Button::Left => key(BTN_DPAD_LEFT) || axis(ABS_HAT0X, -1) || axis(ABS_X, -1),
                Button::Right => key(BTN_DPAD_RIGHT) || axis(ABS_HAT0X, 1) || axis(ABS_X, 1),
                Button::A => key(BTN_EAST),
                Button::B => key(BTN_SOUTH),
                Button::X => key(BTN_NORTH),
                Button::Y => key(BTN_WEST),
                Button::L => key(BTN_TL),
                Button::R => key(BTN_TR),
                Button::VolUp => key(KEY_VOLUMEUP),
                Button::VolDown => key(KEY_VOLUMEDOWN),
                Button::Power => key(KEY_POWER),
            }
        }
    }

    #[derive(Default)]
    pub struct Evdev {
        devices: Vec<Device>,
        scanned: Option<f64>,
    }

    impl Evdev {
        pub fn poll(&mut self, time: f64) {
            if self.scanned.is_none_or(|t| time - t > 2.0) {
                self.scanned = Some(time);
                self.scan();
            }
            self.devices.retain_mut(Device::read);
        }

        fn scan(&mut self) {
            let Ok(dir) = std::fs::read_dir("/dev/input") else { return };
            let mut paths: Vec<String> = dir
                .flatten()
                .map(|e| e.path().to_string_lossy().into_owned())
                .filter(|p| p.rsplit('/').next().is_some_and(|n| n.starts_with("event")))
                .collect();
            paths.sort();
            for path in paths {
                if !self.devices.iter().any(|d| d.path == path) {
                    if let Some(d) = Device::open(&path) {
                        self.devices.push(d);
                    }
                }
            }
        }

        pub fn down(&self, b: Button) -> bool {
            self.devices.iter().any(|d| d.down(b))
        }

        /// Whether a button was newly pressed since the last call.
        pub fn take_fresh(&mut self) -> bool {
            let mut any = false;
            for d in &mut self.devices {
                any |= std::mem::take(&mut d.fresh);
            }
            any
        }
    }
}
