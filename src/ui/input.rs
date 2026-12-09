//! Controls from `gizlet-device-input`: the handheld's own evdev devices on
//! Gizlet OS, raylib's gamepads, and the keyboard, following
//! `GIZLET_INPUT_CONFIG`, the defaults, and `GIZLET_SWAP_AB`. Besides the
//! Gizlet buttons, the handheld's volume and power keys (and desktop `-`/`=`
//! when unbound) are read, and any newly pressed non-volume button is reported
//! so the locked screen lights up.

use gizlet_device_input::{self as device, Button as G, Frame, InputConfig};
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

/// Left-stick threshold (after `gizlet-device-input` applies the dead zone)
/// for directional navigation.
const STICK: f32 = 0.5;
const REPEAT_DELAY: f32 = 0.35;
const REPEAT_EVERY: f32 = 0.125;

pub struct Controls {
    input: device::Input,
    held: [f32; 13],
    pressed: [bool; 13],
    /// Gizlet buttons down on the previous frame, to spot newly pressed ones
    /// that My Pocket Library does not map directly (Start, Select, L2…).
    prev_gizlet: [bool; device::BUTTONS],
    prev_guide: bool,
    /// Some button other than volume was pressed this frame, including ones
    /// My Pocket Library does not use.
    any: bool,
    /// Desktop text input collected while a text field is open (`text_mode`).
    typed: Vec<char>,
    typed_backspace: bool,
    typed_enter: bool,
    was_text_mode: bool,
    scripted: bool,
    script: Script,
}

/// Presses read from `SHELF_SCRIPT`, for screenshots and checks without a
/// person: button names (`A`, `Up`, `VolUp`…) separated by spaces, each
/// pressed for 0.1 s or for `*SECONDS`, then 0.5 s apart; `wait:SECONDS`
/// pauses. The script starts one second after launch. Presses come one at a
/// time, in order, with a released frame between them: a press that a slow
/// frame held up comes late, and everything after it moves later with it.
/// While a script runs the keyboard and gamepads are not read.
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

fn repeats(b: Button) -> bool {
    matches!(
        b,
        Button::Up
            | Button::Down
            | Button::Left
            | Button::Right
            | Button::L
            | Button::R
            | Button::VolUp
            | Button::VolDown
    )
}

fn is_reserved_key(key: i32) -> bool {
    device::reserved().iter().any(|&k| device::raylib::raylib_key(k) as i32 == key)
}

impl Default for Controls {
    fn default() -> Self {
        Self::new()
    }
}

impl Controls {
    pub fn new() -> Controls {
        let script_env = std::env::var("SHELF_SCRIPT").ok();
        let scripted = script_env.is_some();
        let script = script_env.as_deref().map(Script::parse).unwrap_or_default();
        Controls { scripted, script, ..Controls::with_config(InputConfig::load()) }
    }

    fn with_config(config: InputConfig) -> Controls {
        Controls {
            input: device::Input::new(config),
            held: [0.0; 13],
            pressed: [false; 13],
            prev_gizlet: [false; device::BUTTONS],
            prev_guide: false,
            any: false,
            typed: Vec::new(),
            typed_backspace: false,
            typed_enter: false,
            was_text_mode: false,
            scripted: false,
            script: Script::default(),
        }
    }

    /// When the scripted presses are over; none without a script.
    pub fn script_end(&self) -> Option<f64> {
        self.scripted.then_some(self.script.end + self.script.late)
    }

    /// Whether `name` (a W3C `KeyboardEvent.code`) is bound to any target in the
    /// active `gizlet-device-input` configuration.
    fn key_bound(&self, name: &str) -> bool {
        device::key_index(name).is_some_and(|k| self.input.config.keyboard.iter().any(|keys| keys.contains(&k)))
    }

    fn desktop_volume(&self) -> (bool, bool) {
        let down = |k: K| unsafe { ffi::IsKeyDown(k as i32) };
        let vol_up = (!self.key_bound("Equal") && down(K::KEY_EQUAL)) || down(K::KEY_KP_ADD);
        let vol_down = (!self.key_bound("Minus") && down(K::KEY_MINUS)) || down(K::KEY_KP_SUBTRACT);
        (vol_up, vol_down)
    }

    fn is_desktop_volume_key(&self, key: i32) -> bool {
        (!self.key_bound("Equal") && key == K::KEY_EQUAL as i32)
            || key == K::KEY_KP_ADD as i32
            || (!self.key_bound("Minus") && key == K::KEY_MINUS as i32)
            || key == K::KEY_KP_SUBTRACT as i32
    }

    fn step_button(&mut self, i: usize, b: Button, down: bool, tap: bool, step: f32) {
        let was = self.held[i];
        let (held, pressed, fresh) = if tap {
            (if down { step } else { 0.0 }, true, true)
        } else if down {
            let now = was + step;
            let first = was == 0.0;
            let repeat = repeats(b)
                && was > REPEAT_DELAY
                && ((was - REPEAT_DELAY) / REPEAT_EVERY).floor() != ((now - REPEAT_DELAY) / REPEAT_EVERY).floor();
            (now, first || repeat, first)
        } else {
            (0.0, false, false)
        };
        self.held[i] = held;
        self.pressed[i] = pressed;
        if fresh && !matches!(b, Button::VolUp | Button::VolDown) {
            self.any = true;
        }
    }

    fn apply_frame(&mut self, frame: &Frame, dt: f32, desktop_vol: (bool, bool), extra_key: bool) {
        let step = dt.max(1e-4);
        self.any = extra_key;
        for idx in 0..device::BUTTONS {
            if frame.presses[idx] || (frame.mapped.buttons[idx] && !self.prev_gizlet[idx]) {
                self.any = true;
            }
        }
        if frame.guide && !self.prev_guide {
            self.any = true;
        }
        self.prev_gizlet = frame.mapped.buttons;
        self.prev_guide = frame.guide;

        let (lx, ly) = frame.mapped.sticks[0];
        for (i, &b) in ALL.iter().enumerate() {
            let (down, tap) = match b {
                Button::Up => (frame.mapped.down(G::Up) || ly < -STICK, frame.presses[G::Up as usize]),
                Button::Down => (frame.mapped.down(G::Down) || ly > STICK, frame.presses[G::Down as usize]),
                Button::Left => (frame.mapped.down(G::Left) || lx < -STICK, frame.presses[G::Left as usize]),
                Button::Right => (frame.mapped.down(G::Right) || lx > STICK, frame.presses[G::Right as usize]),
                Button::A => (frame.mapped.down(G::A), frame.presses[G::A as usize]),
                Button::B => (frame.mapped.down(G::B), frame.presses[G::B as usize]),
                Button::X => (frame.mapped.down(G::X), frame.presses[G::X as usize]),
                Button::Y => (frame.mapped.down(G::Y), frame.presses[G::Y as usize]),
                Button::L => (frame.mapped.down(G::L1), frame.presses[G::L1 as usize]),
                Button::R => (frame.mapped.down(G::R1), frame.presses[G::R1 as usize]),
                Button::VolUp => {
                    (frame.extras.held[device::VOLUME_UP] || desktop_vol.0, frame.extras.presses[device::VOLUME_UP])
                }
                Button::VolDown => {
                    (frame.extras.held[device::VOLUME_DOWN] || desktop_vol.1, frame.extras.presses[device::VOLUME_DOWN])
                }
                Button::Power => (frame.extras.held[device::POWER], frame.extras.presses[device::POWER]),
            };
            self.step_button(i, b, down, tap, step);
        }
    }

    /// Reads the controls once per frame. When `text_mode` is true, desktop
    /// keyboard letters/digits type into [`Controls::typed`] instead of
    /// triggering mapped Gizlet buttons, while arrows and controllers still work.
    pub fn poll(&mut self, dt: f32, time: f64, text_mode: bool) {
        let step = dt.max(1e-4);
        self.typed.clear();
        self.typed_backspace = false;
        self.typed_enter = false;
        if self.scripted {
            self.script.tick(time);
            while unsafe { ffi::GetKeyPressed() } != 0 {}
            while unsafe { ffi::GetCharPressed() } != 0 {}
            self.prev_gizlet = [false; device::BUTTONS];
            self.prev_guide = false;
            self.any = false;
            for (i, &b) in ALL.iter().enumerate() {
                let down = self.script.down(b);
                self.step_button(i, b, down, false, step);
            }
            return;
        }
        let entered_text = text_mode && !self.was_text_mode;
        self.was_text_mode = text_mode;
        let mut extra_key = false;
        loop {
            let key = unsafe { ffi::GetKeyPressed() };
            if key == 0 {
                break;
            }
            if text_mode && !entered_text {
                if key == K::KEY_BACKSPACE as i32 {
                    self.typed_backspace = true;
                } else if key == K::KEY_ENTER as i32 || key == K::KEY_KP_ENTER as i32 {
                    self.typed_enter = true;
                }
            }
            if !self.is_desktop_volume_key(key) && !is_reserved_key(key) {
                extra_key = true;
            }
        }
        loop {
            let ch = unsafe { ffi::GetCharPressed() };
            if ch == 0 {
                break;
            }
            if text_mode && !entered_text {
                if let Some(c) = char::from_u32(ch as u32) {
                    if !c.is_control() {
                        self.typed.push(c);
                    }
                }
            }
        }
        let frame = self.input.read(time, text_mode);
        let desktop_vol = if text_mode { (false, false) } else { self.desktop_volume() };
        self.apply_frame(&frame, step, desktop_vol, extra_key);
    }

    pub fn typed(&self) -> &[char] {
        &self.typed
    }

    pub fn typed_backspace(&self) -> bool {
        self.typed_backspace
    }

    pub fn typed_enter(&self) -> bool {
        self.typed_enter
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
        self.held.iter().any(|&h| h > 0.0) || self.prev_gizlet.iter().any(|&d| d) || self.prev_guide
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gizlet_device_input::{Pad, Raw};

    fn frame(config: &InputConfig, keys: &[&str], pad: Option<Pad>) -> Frame {
        let mut raw = Raw::default();
        for k in keys {
            raw.set_key(k);
        }
        raw.pads.extend(pad);
        Frame { mapped: config.resolve(&raw), ..Frame::default() }
    }

    #[test]
    fn defaults_follow_device_input_and_ignore_reserved_keys() {
        let config = InputConfig::default();
        let mut c = Controls::with_config(config.clone());
        c.apply_frame(
            &frame(&config, &["Space", "KeyJ", "KeyI", "KeyU", "KeyQ", "KeyE"], None),
            0.016,
            (false, false),
            false,
        );
        assert!(c.pressed(Button::A));
        assert!(c.pressed(Button::B));
        assert!(c.pressed(Button::X));
        assert!(c.pressed(Button::Y));
        assert!(c.pressed(Button::L));
        assert!(c.pressed(Button::R));
        assert!(c.any());

        let mut c = Controls::with_config(config.clone());
        c.apply_frame(&frame(&config, &["Escape", "Tab"], None), 0.016, (false, false), false);
        assert!(!c.pressed(Button::B));
        assert!(!c.pressed(Button::X));
        assert!(!c.any());
        assert!(is_reserved_key(K::KEY_ESCAPE as i32));
        assert!(is_reserved_key(K::KEY_TAB as i32));
    }

    #[test]
    fn custom_config_rebinds_and_suppresses_desktop_volume_conflict() {
        let config =
            InputConfig::parse(r#"{"version":1,"keyboard":{"a":["Equal"],"b":["Minus"],"x":["KeyM"]}}"#).unwrap();
        let mut c = Controls::with_config(config.clone());
        assert!(!c.is_desktop_volume_key(K::KEY_EQUAL as i32));
        assert!(!c.is_desktop_volume_key(K::KEY_MINUS as i32));
        c.apply_frame(&frame(&config, &["Equal", "KeyM"], None), 0.016, (false, false), false);
        assert!(c.pressed(Button::A));
        assert!(c.pressed(Button::X));
        assert!(!c.pressed(Button::VolUp));

        let mut c = Controls::with_config(config.clone());
        c.apply_frame(&frame(&config, &["Space", "KeyI"], None), 0.016, (false, false), false);
        assert!(!c.pressed(Button::A));
        assert!(!c.pressed(Button::X));
    }

    #[test]
    fn swap_ab_swaps_gamepad_only_and_respects_file_config() {
        let mut config = InputConfig::default();
        config.swap_ab(true);
        let mut east = Pad::default();
        east.buttons[device::position_index("east").unwrap()] = true;
        let mut c = Controls::with_config(config.clone());
        c.apply_frame(&frame(&config, &[], Some(east)), 0.016, (false, false), false);
        assert!(c.pressed(Button::B) && !c.pressed(Button::A));

        let mut c = Controls::with_config(config.clone());
        c.apply_frame(&frame(&config, &["Space"], None), 0.016, (false, false), false);
        assert!(c.pressed(Button::A) && !c.pressed(Button::B));

        let mut from_file = InputConfig::parse(r#"{"version":1,"gamepad":{"a":["east"],"b":["south"]}}"#).unwrap();
        from_file.swap_ab(true);
        let mut c = Controls::with_config(from_file.clone());
        c.apply_frame(&frame(&from_file, &[], Some(east)), 0.016, (false, false), false);
        assert!(c.pressed(Button::A) && !c.pressed(Button::B));
    }

    #[test]
    fn stick_drives_directions_past_threshold() {
        let config = InputConfig::default();
        let mut c = Controls::with_config(config.clone());
        let mut pad = Pad::default();
        pad.axes[1] = -0.3;
        c.apply_frame(&frame(&config, &[], Some(pad)), 0.016, (false, false), false);
        assert!(!c.pressed(Button::Up));

        pad.axes[1] = -0.9;
        c.apply_frame(&frame(&config, &[], Some(pad)), 0.016, (false, false), false);
        assert!(c.pressed(Button::Up) && c.any());
    }

    #[test]
    fn quick_tap_and_hold_for_unlock_both_work() {
        let config = InputConfig::default();
        let mut c = Controls::with_config(config);
        let mut tap = Frame::default();
        tap.presses[G::A as usize] = true;
        c.apply_frame(&tap, 0.016, (false, false), false);
        assert!(c.pressed(Button::A) && c.any() && c.held(Button::A) == 0.0);

        let mut first = Frame::default();
        first.presses[G::A as usize] = true;
        first.mapped.buttons[G::A as usize] = true;
        c.apply_frame(&first, 0.5, (false, false), false);
        assert!(c.pressed(Button::A) && c.held(Button::A) > 0.4);

        let mut held = Frame::default();
        held.mapped.buttons[G::A as usize] = true;
        for _ in 0..4 {
            c.apply_frame(&held, 0.5, (false, false), false);
        }
        assert!(!c.pressed(Button::A) && c.held(Button::A) >= 2.0);
    }

    #[test]
    fn start_power_wake_lock_while_volume_and_system_volume_do_not() {
        let config = InputConfig::default();
        let mut c = Controls::with_config(config.clone());
        c.apply_frame(&frame(&config, &["KeyP"], None), 0.016, (false, false), false);
        assert!(c.any() && c.any_down());

        let mut c = Controls::with_config(config.clone());
        let mut vol = Frame::default();
        vol.extras.held[device::VOLUME_UP] = true;
        vol.extras.presses[device::VOLUME_UP] = true;
        c.apply_frame(&vol, 0.016, (false, false), false);
        assert!(c.pressed(Button::VolUp) && !c.any());

        let mut c = Controls::with_config(config.clone());
        let mut sys_vol = Frame::default();
        sys_vol.extras.system[device::VOLUME_UP] = true;
        c.apply_frame(&sys_vol, 0.016, (false, false), false);
        assert!(!c.pressed(Button::VolUp) && !c.any());

        let mut c = Controls::with_config(config);
        let mut pwr = Frame::default();
        pwr.extras.presses[device::POWER] = true;
        c.apply_frame(&pwr, 0.016, (false, false), false);
        assert!(c.pressed(Button::Power) && c.any());
    }
}
