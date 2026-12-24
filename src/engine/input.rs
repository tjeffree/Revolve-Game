//! Input: keyboard, mouse and gamepad mapped to actions.
//!
//! Presses are latched until a simulation step consumes them, so a tap that
//! falls between two 120 Hz steps (or during a slow frame) is never lost.

use crate::engine::pad::{DpadUse, Layout, PadButton, PadSettings};
use gilrs::{Axis, Button, EventType, Gilrs};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use winit::event::{ElementState, MouseButton};
use winit::keyboard::KeyCode;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Action {
    Left,
    Right,
    Up,
    Down,
    Jump,
    Dash,
    Attack,
    Shoot,
    Grapple,
    Interact,
    TurnLeft,
    TurnRight,
    // Menu-only actions; fixed bindings.
    Confirm,
    Back,
    Pause,
}

pub const ACTION_COUNT: usize = 15;

impl Action {
    /// Actions the player may rebind, in menu order.
    pub const REBINDABLE: [Action; 12] = [
        Action::Left,
        Action::Right,
        Action::Up,
        Action::Down,
        Action::Jump,
        Action::Dash,
        Action::Attack,
        Action::Shoot,
        Action::Grapple,
        Action::Interact,
        Action::TurnLeft,
        Action::TurnRight,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Action::Left => "Move Left",
            Action::Right => "Move Right",
            Action::Up => "Look Up",
            Action::Down => "Look Down",
            Action::Jump => "Jump",
            Action::Dash => "Dash",
            Action::Attack => "Strike",
            Action::Shoot => "Fire Relic",
            Action::Grapple => "Grapple",
            Action::Interact => "Interact",
            Action::TurnLeft => "Turn Tower Left",
            Action::TurnRight => "Turn Tower Right",
            Action::Confirm => "Confirm",
            Action::Back => "Back",
            Action::Pause => "Pause",
        }
    }

    /// Secondary keyboard/mouse input that always works alongside bindings.
    fn fixed_keys(self) -> &'static [KeyCode] {
        match self {
            Action::Left => &[KeyCode::ArrowLeft],
            Action::Right => &[KeyCode::ArrowRight],
            Action::Up => &[KeyCode::ArrowUp],
            Action::Down => &[KeyCode::ArrowDown],
            Action::Confirm => &[KeyCode::Enter, KeyCode::NumpadEnter, KeyCode::Space],
            Action::Back | Action::Pause => &[KeyCode::Escape],
            _ => &[],
        }
    }
}

/// Primary key for each rebindable action.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Bindings(pub BTreeMap<Action, KeyCode>);

impl Default for Bindings {
    fn default() -> Self {
        Self(BTreeMap::from([
            (Action::Left, KeyCode::KeyA),
            (Action::Right, KeyCode::KeyD),
            (Action::Up, KeyCode::KeyW),
            (Action::Down, KeyCode::KeyS),
            (Action::Jump, KeyCode::Space),
            (Action::Dash, KeyCode::ShiftLeft),
            (Action::Attack, KeyCode::KeyJ),
            (Action::Shoot, KeyCode::KeyK),
            (Action::Grapple, KeyCode::KeyL),
            (Action::Interact, KeyCode::KeyE),
            (Action::TurnLeft, KeyCode::KeyQ),
            (Action::TurnRight, KeyCode::KeyR),
        ]))
    }
}

impl Bindings {
    /// Bind `key` to `action`; if another action used it, the two swap so no
    /// action is ever left without a key.
    pub fn rebind(&mut self, action: Action, key: KeyCode) {
        let old = self.0.get(&action).copied();
        if let Some(other) = self
            .0
            .iter()
            .find(|(a, k)| **k == key && **a != action)
            .map(|(a, _)| *a)
        {
            match old {
                Some(k) => self.0.insert(other, k),
                None => self.0.remove(&other),
            };
        }
        self.0.insert(action, key);
    }

    pub fn key_name(&self, action: Action) -> String {
        self.0.get(&action).map_or("-".into(), |k| key_name(*k))
    }

    /// Fill in anything missing (e.g. from an older settings file).
    pub fn complete(&mut self) {
        for (a, k) in Self::default().0 {
            // A key the player has already given to something else stays put.
            if !self.0.contains_key(&a) && !self.0.values().any(|x| *x == k) {
                self.0.insert(a, k);
            }
        }
    }
}

pub fn key_name(k: KeyCode) -> String {
    let raw = format!("{k:?}");
    match raw.as_str() {
        "Space" => "Space".into(),
        "ShiftLeft" => "L-Shift".into(),
        "ShiftRight" => "R-Shift".into(),
        "ControlLeft" => "L-Ctrl".into(),
        "ControlRight" => "R-Ctrl".into(),
        "AltLeft" => "L-Alt".into(),
        "AltRight" => "R-Alt".into(),
        _ => raw
            .strip_prefix("Key")
            .or(raw.strip_prefix("Digit"))
            .or(raw.strip_prefix("Arrow"))
            .unwrap_or(&raw)
            .to_string(),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Device {
    Keyboard,
    Pad,
}

pub struct Input {
    pub bindings: Bindings,
    keys: Vec<KeyCode>,
    mouse_buttons: [bool; 2],
    pub pad: PadSettings,
    /// Layout of the pad that spoke last, as detected.
    detected: Layout,
    pad_buttons: Vec<PadButton>,
    /// D-pad: left, right, down, up.
    dpad: [bool; 4],
    pad_stick: (f32, f32),
    /// Right stick, which always turns the tower.
    pad_turn: f32,
    /// The left stick has been used, so the D-pad is free for turning.
    has_stick: bool,
    /// Last button pressed this frame, for rebinding.
    pub last_pad: Option<PadButton>,
    /// Name of a controller that has just connected.
    pub connected: Option<String>,
    /// The controller in use vanished.
    pub lost: bool,
    pressed: [bool; ACTION_COUNT],
    /// Presses seen since the last frame, for menus.
    pub last_key: Option<KeyCode>,
    pub mouse: (f32, f32),
    pub mouse_moved: bool,
    pub mouse_held: bool,
    pub clicked: bool,
    pub device: Device,
    gilrs: Option<Gilrs>,
}

const STICK_ON: f32 = 0.35;

impl Input {
    pub fn new(bindings: Bindings, pad: PadSettings, with_gamepads: bool) -> Self {
        let gilrs = if with_gamepads {
            Gilrs::new()
                .map_err(|e| log::warn!("gamepads unavailable: {e}"))
                .ok()
        } else {
            None
        };
        Self {
            bindings,
            keys: Vec::new(),
            mouse_buttons: [false; 2],
            pad,
            detected: Layout::default(),
            pad_buttons: Vec::new(),
            dpad: [false; 4],
            pad_stick: (0.0, 0.0),
            pad_turn: 0.0,
            has_stick: false,
            last_pad: None,
            connected: None,
            lost: false,
            pressed: [false; ACTION_COUNT],
            last_key: None,
            mouse: (0.0, 0.0),
            mouse_moved: false,
            mouse_held: false,
            clicked: false,
            device: Device::Keyboard,
            gilrs,
        }
        .greet()
    }

    /// Notice pads that were already plugged in at start-up.
    fn greet(mut self) -> Self {
        let first = self.gilrs.as_ref().and_then(|g| {
            let p = g.gamepads().next()?.1;
            Some((p.vendor_id(), p.name().to_string(), p.os_name().to_string()))
        });
        if let Some((vendor, name, os)) = first {
            self.meet(vendor, &name, &os);
        }
        self
    }

    fn meet(&mut self, vendor: Option<u16>, name: &str, os_name: &str) {
        self.detected = Layout::detect(vendor, &format!("{name} {os_name}"));
        log::info!("controller: {name} ({} layout)", self.layout().name());
        self.connected = Some(name.to_string());
    }

    /// Button labels in force: the player's choice, or the detected pad.
    pub fn layout(&self) -> Layout {
        self.pad.layout.resolve(self.detected)
    }

    pub fn detected_layout(&self) -> Layout {
        self.detected
    }

    /// Like [`Self::label`], but names the direction on a controller, where
    /// every direction shares the one stick.
    pub fn cap(&self, a: Action) -> String {
        let direction = matches!(a, Action::Up | Action::Down | Action::Left | Action::Right);
        match self.device {
            Device::Pad if direction => format!("{a:?}"),
            Device::Pad if matches!(a, Action::TurnLeft | Action::TurnRight) => {
                let with = if self.dpad_turns() {
                    "D-Pad"
                } else {
                    "Right Stick"
                };
                let way = if a == Action::TurnLeft {
                    "Left"
                } else {
                    "Right"
                };
                format!("{with} {way}")
            }
            _ => self.label(a),
        }
    }

    /// Whether left and right on the D-pad turn the tower rather than walk.
    /// Left to itself, that begins once the stick has been used for walking.
    pub fn dpad_turns(&self) -> bool {
        match self.pad.dpad {
            DpadUse::Auto => self.has_stick,
            DpadUse::Turn => true,
            DpadUse::Walk => false,
        }
    }

    /// Which way the tower is being turned: positive is to the right.
    pub fn turn_axis(&self) -> f32 {
        let d = self.held(Action::TurnRight) as i32 - self.held(Action::TurnLeft) as i32;
        if d != 0 {
            d as f32
        } else if self.pad_turn.abs() > STICK_ON {
            self.pad_turn.signum() * ((self.pad_turn.abs() - 0.25) / 0.6).min(1.0)
        } else {
            0.0
        }
    }

    /// Name of the control for `a` on whichever device was used last.
    pub fn label(&self, a: Action) -> String {
        match self.device {
            Device::Pad => self.pad.label(a, self.layout()),
            Device::Keyboard => self.bindings.key_name(a),
        }
    }

    fn actions_for(&self, key: KeyCode) -> Vec<Action> {
        let mut out: Vec<Action> = self
            .bindings
            .0
            .iter()
            .filter(|(_, k)| **k == key)
            .map(|(a, _)| *a)
            .collect();
        for a in
            Action::REBINDABLE
                .into_iter()
                .chain([Action::Confirm, Action::Back, Action::Pause])
        {
            if a.fixed_keys().contains(&key) && !out.contains(&a) {
                out.push(a);
            }
        }
        out
    }

    pub fn key(&mut self, key: KeyCode, state: ElementState, repeat: bool) {
        self.device = Device::Keyboard;
        match state {
            ElementState::Pressed => {
                if !repeat && !self.keys.contains(&key) {
                    self.keys.push(key);
                    self.last_key = Some(key);
                    for a in self.actions_for(key) {
                        self.pressed[a as usize] = true;
                    }
                }
            }
            ElementState::Released => self.keys.retain(|k| *k != key),
        }
    }

    pub fn mouse_button(&mut self, b: MouseButton, state: ElementState) {
        let down = state == ElementState::Pressed;
        let (i, action) = match b {
            MouseButton::Left => (0, Action::Attack),
            MouseButton::Right => (1, Action::Shoot),
            _ => return,
        };
        self.device = Device::Keyboard;
        self.mouse_buttons[i] = down;
        if i == 0 {
            self.mouse_held = down;
            self.clicked |= down;
        }
        if down {
            self.pressed[action as usize] = true;
        }
    }

    pub fn mouse_move(&mut self, x: f32, y: f32) {
        self.mouse_moved |= (x - self.mouse.0).abs() + (y - self.mouse.1).abs() > 0.5;
        self.mouse = (x, y);
    }

    /// Release everything, e.g. when the window loses focus.
    pub fn release_all(&mut self) {
        self.keys.clear();
        self.mouse_buttons = [false; 2];
        self.mouse_held = false;
        self.release_pad();
    }

    fn release_pad(&mut self) {
        self.pad_buttons.clear();
        self.dpad = [false; 4];
        self.pad_stick = (0.0, 0.0);
    }

    pub fn poll_pads(&mut self) {
        let Some(mut g) = self.gilrs.take() else {
            return;
        };
        while let Some(ev) = g.next_event() {
            match ev.event {
                EventType::Connected => {
                    let p = g.gamepad(ev.id);
                    let (name, os) = (p.name().to_string(), p.os_name().to_string());
                    self.meet(p.vendor_id(), &name, &os);
                }
                EventType::ButtonPressed(b, code) | EventType::ButtonReleased(b, code) => {
                    let down = matches!(ev.event, EventType::ButtonPressed(..));
                    if down {
                        // Prompts follow whichever pad is actually in use.
                        let p = g.gamepad(ev.id);
                        let full = format!("{} {}", p.name(), p.os_name());
                        self.detected = Layout::detect(p.vendor_id(), &full);
                    }
                    let dir = match b {
                        Button::DPadLeft => Some(0),
                        Button::DPadRight => Some(1),
                        Button::DPadDown => Some(2),
                        Button::DPadUp => Some(3),
                        _ => None,
                    };
                    if let Some(i) = dir {
                        self.pad_direction(i, down);
                    } else if let Some(b) = PadButton::from_gilrs(b, code.into_u32()) {
                        self.pad_button(b, down);
                    }
                }
                EventType::AxisChanged(axis, v, _) => {
                    let before = self.pad_stick;
                    match axis {
                        Axis::LeftStickX => self.pad_stick.0 = v,
                        Axis::LeftStickY => self.pad_stick.1 = v,
                        Axis::RightStickX => {
                            self.pad_turn = v;
                            continue;
                        }
                        _ => continue,
                    }
                    if v.abs() > STICK_ON {
                        self.device = Device::Pad;
                        self.has_stick = true;
                    }
                    // Stick flicks navigate menus like D-pad presses.
                    let now = self.pad_stick;
                    for (was, is, neg, pos) in [
                        (before.0, now.0, Action::Left, Action::Right),
                        (before.1, now.1, Action::Down, Action::Up),
                    ] {
                        if is > STICK_ON && was <= STICK_ON {
                            self.pressed[pos as usize] = true;
                        }
                        if is < -STICK_ON && was >= -STICK_ON {
                            self.pressed[neg as usize] = true;
                        }
                    }
                }
                EventType::Disconnected => {
                    self.release_pad();
                    self.lost |= self.device == Device::Pad;
                }
                _ => {}
            }
        }
        self.gilrs = Some(g);
    }

    fn pad_direction(&mut self, i: usize, down: bool) {
        const DIRS: [Action; 4] = [Action::Left, Action::Right, Action::Down, Action::Up];
        self.device = Device::Pad;
        self.dpad[i] = down;
        if down {
            self.pressed[DIRS[i] as usize] = true;
        }
    }

    pub fn pad_button(&mut self, b: PadButton, down: bool) {
        self.device = Device::Pad;
        self.pad_buttons.retain(|x| *x != b);
        if down {
            self.pad_buttons.push(b);
            self.last_pad = Some(b);
            for a in self.pad.actions(b, self.layout()) {
                self.pressed[a as usize] = true;
            }
        }
    }

    pub fn held(&self, a: Action) -> bool {
        let key = self
            .bindings
            .0
            .get(&a)
            .is_some_and(|k| self.keys.contains(k))
            || a.fixed_keys().iter().any(|k| self.keys.contains(k));
        let mouse = match a {
            Action::Attack => self.mouse_buttons[0],
            Action::Shoot => self.mouse_buttons[1],
            _ => false,
        };
        let layout = self.layout();
        let turning = self.dpad_turns();
        let pad = match a {
            Action::Left => self.dpad[0] && !turning,
            Action::Right => self.dpad[1] && !turning,
            Action::TurnLeft => self.dpad[0] && turning,
            Action::TurnRight => self.dpad[1] && turning,
            Action::Down => self.dpad[2],
            Action::Up => self.dpad[3],
            _ => self
                .pad_buttons
                .iter()
                .any(|b| self.pad.actions(*b, layout).contains(&a)),
        };
        key || mouse || pad
    }

    /// Consume a latched press.
    pub fn take(&mut self, a: Action) -> bool {
        std::mem::take(&mut self.pressed[a as usize])
    }

    pub fn clear_presses(&mut self) {
        self.pressed = [false; ACTION_COUNT];
    }

    /// Forget per-frame state once the frame has been processed.
    pub fn end_frame(&mut self) {
        self.last_key = None;
        self.last_pad = None;
        self.connected = None;
        self.lost = false;
        self.clicked = false;
        self.mouse_moved = false;
    }

    /// Movement axis: digital keys win over an idle stick.
    pub fn axis(&self) -> (f32, f32) {
        let d = |neg, pos| (self.held(pos) as i32 - self.held(neg) as i32) as f32;
        let (x, y) = (d(Action::Left, Action::Right), d(Action::Down, Action::Up));
        let s = |v: f32| {
            if v.abs() < 0.25 {
                0.0
            } else {
                ((v.abs() - 0.25) / 0.6).min(1.0) * v.signum()
            }
        };
        (
            if x != 0.0 { x } else { s(self.pad_stick.0) },
            if y != 0.0 { y } else { s(self.pad_stick.1) },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input() -> Input {
        Input::new(Bindings::default(), PadSettings::default(), false)
    }

    #[test]
    fn taps_are_latched_until_consumed() {
        let mut i = input();
        i.key(KeyCode::Space, ElementState::Pressed, false);
        i.key(KeyCode::Space, ElementState::Released, false);
        assert!(!i.held(Action::Jump));
        assert!(i.take(Action::Jump), "tap was lost");
        assert!(!i.take(Action::Jump), "tap was delivered twice");
    }

    #[test]
    fn key_repeat_does_not_retrigger() {
        let mut i = input();
        i.key(KeyCode::Space, ElementState::Pressed, false);
        i.take(Action::Jump);
        i.key(KeyCode::Space, ElementState::Pressed, true);
        assert!(!i.take(Action::Jump));
        assert!(i.held(Action::Jump));
    }

    #[test]
    fn opposite_keys_cancel() {
        let mut i = input();
        i.key(KeyCode::KeyA, ElementState::Pressed, false);
        assert_eq!(i.axis().0, -1.0);
        i.key(KeyCode::ArrowRight, ElementState::Pressed, false);
        assert_eq!(i.axis().0, 0.0);
    }

    #[test]
    fn the_dpad_walks_until_the_stick_does_then_turns_the_tower() {
        let mut i = input();
        i.pad_direction(1, true);
        assert_eq!((i.axis().0, i.turn_axis()), (1.0, 0.0));
        i.has_stick = true;
        assert_eq!((i.axis().0, i.turn_axis()), (0.0, 1.0));
        assert_eq!(i.cap(Action::TurnLeft), "D-Pad Left");
        // Menus still move with it, whatever it does in play.
        i.pad_direction(1, false);
        i.clear_presses();
        i.pad_direction(1, true);
        assert!(i.take(Action::Right));
        i.pad.dpad = DpadUse::Walk;
        assert_eq!((i.axis().0, i.turn_axis()), (1.0, 0.0));
        assert_eq!(i.cap(Action::TurnLeft), "Right Stick Left");
        i.pad_direction(1, false);
        i.pad_turn = -1.0;
        assert_eq!(i.turn_axis(), -1.0);
        i.key(KeyCode::KeyR, ElementState::Pressed, false);
        assert_eq!(i.turn_axis(), 1.0, "keys win over an idle thumb");
    }

    #[test]
    fn new_actions_never_steal_a_key_already_in_use() {
        let mut b = Bindings::default();
        b.0.remove(&Action::TurnLeft);
        b.0.remove(&Action::TurnRight);
        b.0.insert(Action::Dash, KeyCode::KeyQ);
        b.complete();
        assert_eq!(b.0[&Action::Dash], KeyCode::KeyQ);
        assert_eq!(b.key_name(Action::TurnLeft), "-", "left for the player");
        assert_eq!(b.0[&Action::TurnRight], KeyCode::KeyR);
    }

    #[test]
    fn rebinding_swaps_conflicts() {
        let mut b = Bindings::default();
        b.rebind(Action::Dash, KeyCode::Space);
        assert_eq!(b.0[&Action::Dash], KeyCode::Space);
        assert_eq!(b.0[&Action::Jump], KeyCode::ShiftLeft);
        let mut keys: Vec<_> = b.0.values().map(|k| format!("{k:?}")).collect();
        keys.sort();
        keys.dedup();
        assert_eq!(keys.len(), Action::REBINDABLE.len());
    }

    #[test]
    fn pad_buttons_act_by_position_and_menus_by_label() {
        use crate::engine::pad::LayoutChoice;
        for (choice, confirm, back) in [
            (LayoutChoice::Xbox, PadButton::South, PadButton::East),
            (LayoutChoice::Nintendo, PadButton::East, PadButton::South),
        ] {
            let mut i = input();
            i.pad.layout = choice;
            i.pad_button(confirm, true);
            assert!(
                i.take(Action::Confirm) && !i.take(Action::Back),
                "{choice:?}"
            );
            i.pad_button(confirm, false);
            i.clear_presses();
            i.pad_button(back, true);
            assert!(
                i.take(Action::Back) && !i.take(Action::Confirm),
                "{choice:?}"
            );
            i.pad_button(back, false);
            i.clear_presses();
            // The bottom button jumps either way.
            i.pad_button(PadButton::South, true);
            assert!(i.take(Action::Jump) && i.held(Action::Jump));
            i.pad_button(PadButton::South, false);
            assert!(!i.held(Action::Jump));
        }
    }

    #[test]
    fn labels_follow_the_last_used_device() {
        use crate::engine::pad::LayoutChoice;
        let mut i = input();
        i.pad.layout = LayoutChoice::Nintendo;
        assert_eq!(i.label(Action::Interact), "E");
        i.pad_button(PadButton::West, true);
        assert_eq!(i.label(Action::Interact), "X");
        i.key(KeyCode::KeyA, ElementState::Pressed, false);
        assert_eq!(i.label(Action::Interact), "E");
    }

    #[test]
    fn focus_loss_releases_keys() {
        let mut i = input();
        i.key(KeyCode::KeyD, ElementState::Pressed, false);
        i.release_all();
        assert_eq!(i.axis(), (0.0, 0.0));
    }
}
