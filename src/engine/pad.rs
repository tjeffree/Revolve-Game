//! Controllers: button positions, printed labels and layout detection.
//!
//! Buttons are always tracked by **physical position** (`South` is the lowest
//! face button on every pad), so the default controls sit under the same
//! fingers everywhere. The [`Layout`] only decides what is printed on each
//! button and which one means "confirm": on Nintendo pads that is the right
//! button, labelled A; everywhere else it is the bottom one.

use crate::engine::input::Action;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum PadButton {
    South,
    East,
    West,
    North,
    L1,
    R1,
    L2,
    R2,
    L3,
    R3,
    Select,
    Start,
    /// A button the mapping database does not know, by hardware code. Lets
    /// even unrecognised pads be bound by pressing them.
    Raw(u32),
}

impl PadButton {
    pub fn from_gilrs(b: gilrs::Button, code: u32) -> Option<Self> {
        use gilrs::Button as B;
        Some(match b {
            B::South => Self::South,
            B::East => Self::East,
            B::West => Self::West,
            B::North => Self::North,
            B::LeftTrigger => Self::L1,
            B::RightTrigger => Self::R1,
            B::LeftTrigger2 => Self::L2,
            B::RightTrigger2 => Self::R2,
            B::LeftThumb => Self::L3,
            B::RightThumb => Self::R3,
            B::Select => Self::Select,
            B::Start => Self::Start,
            B::Unknown | B::C | B::Z => Self::Raw(code),
            // The D-pad is handled as directions; the guide button belongs to
            // the operating system.
            _ => return None,
        })
    }
}

/// What the buttons are called on the pad in hand.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Layout {
    #[default]
    Xbox,
    Nintendo,
    PlayStation,
}

const NINTENDO: u16 = 0x057E;
const SONY: u16 = 0x054C;
const EIGHTBITDO: u16 = 0x2DC8;

impl Layout {
    /// Best guess from what the operating system tells us.
    pub fn detect(vendor: Option<u16>, name: &str) -> Self {
        let n = name.to_lowercase();
        let has = |words: &[&str]| words.iter().any(|w| n.contains(w));
        if vendor == Some(NINTENDO)
            || has(&["nintendo", "switch", "joy-con", "joycon", "snes", "nso "])
        {
            return Self::Nintendo;
        }
        let sony = ["playstation", "dualsense", "dualshock", "ps3", "ps4", "ps5"];
        if vendor == Some(SONY) || has(&sony) {
            return Self::PlayStation;
        }
        // 8BitDo prints Nintendo labels on everything except its Xbox and
        // Ultimate lines.
        if (vendor == Some(EIGHTBITDO) || has(&["8bitdo"])) && !has(&["xbox", "ultimate"]) {
            return Self::Nintendo;
        }
        Self::Xbox
    }

    pub fn confirm(self) -> PadButton {
        match self {
            Self::Nintendo => PadButton::East,
            _ => PadButton::South,
        }
    }

    pub fn back(self) -> PadButton {
        match self {
            Self::Nintendo => PadButton::South,
            _ => PadButton::East,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Xbox => "Xbox",
            Self::Nintendo => "Nintendo",
            Self::PlayStation => "PlayStation",
        }
    }

    pub fn label(self, b: PadButton) -> String {
        use PadButton::*;
        let pick = |x: &'static str, n: &'static str, p: &'static str| match self {
            Self::Xbox => x,
            Self::Nintendo => n,
            Self::PlayStation => p,
        };
        match b {
            South => pick("A", "B", "Cross"),
            East => pick("B", "A", "Circle"),
            West => pick("X", "Y", "Square"),
            North => pick("Y", "X", "Triangle"),
            L1 => pick("LB", "L", "L1"),
            R1 => pick("RB", "R", "R1"),
            L2 => pick("LT", "ZL", "L2"),
            R2 => pick("RT", "ZR", "R2"),
            L3 => "L-Stick Press",
            R3 => "R-Stick Press",
            Select => pick("View", "-", "Create"),
            Start => pick("Menu", "+", "Options"),
            Raw(code) => return format!("Button {}", code & 0xFFFF),
        }
        .to_string()
    }
}

/// The player's choice in Settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum LayoutChoice {
    #[default]
    Auto,
    Xbox,
    Nintendo,
    PlayStation,
}

impl LayoutChoice {
    pub const ALL: [Self; 4] = [Self::Auto, Self::Xbox, Self::Nintendo, Self::PlayStation];

    pub fn resolve(self, detected: Layout) -> Layout {
        match self {
            Self::Auto => detected,
            Self::Xbox => Layout::Xbox,
            Self::Nintendo => Layout::Nintendo,
            Self::PlayStation => Layout::PlayStation,
        }
    }
}

/// What left and right on the D-pad do in play.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum DpadUse {
    /// Walk, until the stick is used for that; then turn the tower.
    #[default]
    Auto,
    Turn,
    Walk,
}

impl DpadUse {
    pub const ALL: [Self; 3] = [Self::Auto, Self::Turn, Self::Walk];

    pub fn name(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::Turn => "Turns the tower",
            Self::Walk => "Walks",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PadSettings {
    pub layout: LayoutChoice,
    pub dpad: DpadUse,
    pub buttons: BTreeMap<Action, PadButton>,
}

impl Default for PadSettings {
    fn default() -> Self {
        Self {
            layout: LayoutChoice::Auto,
            dpad: DpadUse::Auto,
            buttons: BTreeMap::from([
                (Action::Jump, PadButton::South),
                (Action::Attack, PadButton::West),
                (Action::Interact, PadButton::North),
                (Action::Shoot, PadButton::R1),
                (Action::Dash, PadButton::R2),
                (Action::Grapple, PadButton::L2),
            ]),
        }
    }
}

/// Convenient extras that work until the player binds these buttons.
const SPARE: [(PadButton, Action); 2] = [
    (PadButton::East, Action::Dash),
    (PadButton::L1, Action::Grapple),
];

impl PadSettings {
    pub fn is_rebindable(a: Action) -> bool {
        Self::default().buttons.contains_key(&a)
    }

    /// Bind `b` to `a`, swapping with whatever used it. Pause stays on Start.
    pub fn rebind(&mut self, a: Action, b: PadButton) -> bool {
        if !Self::is_rebindable(a) || b == PadButton::Start {
            return false;
        }
        let old = self.buttons.get(&a).copied();
        let other = self
            .buttons
            .iter()
            .find(|(k, v)| **v == b && **k != a)
            .map(|(k, _)| *k);
        if let (Some(o), Some(prev)) = (other, old) {
            self.buttons.insert(o, prev);
        }
        self.buttons.insert(a, b);
        true
    }

    /// Fill in actions missing from an older or hand-edited file.
    pub fn complete(&mut self) {
        for (a, b) in Self::default().buttons {
            self.buttons.entry(a).or_insert(b);
        }
    }

    /// Everything `b` does, in game and in menus.
    pub fn actions(&self, b: PadButton, layout: Layout) -> Vec<Action> {
        let mut out: Vec<Action> = self
            .buttons
            .iter()
            .filter(|(_, v)| **v == b)
            .map(|(a, _)| *a)
            .collect();
        if out.is_empty() {
            out.extend(SPARE.iter().filter(|s| s.0 == b).map(|s| s.1));
        }
        if b == layout.confirm() {
            out.push(Action::Confirm);
        }
        if b == layout.back() || b == PadButton::Select {
            out.push(Action::Back);
        }
        if b == PadButton::Start {
            out.push(Action::Pause);
        }
        out
    }

    pub fn label(&self, a: Action, layout: Layout) -> String {
        match a {
            Action::Left | Action::Right | Action::Up | Action::Down => "Stick / D-Pad".into(),
            Action::TurnLeft | Action::TurnRight => "D-Pad / R-Stick".into(),
            Action::Confirm => layout.label(layout.confirm()),
            Action::Back => layout.label(layout.back()),
            Action::Pause => layout.label(PadButton::Start),
            _ => self
                .buttons
                .get(&a)
                .map_or("-".into(), |b| layout.label(*b)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_common_pads() {
        use Layout::*;
        for (vendor, name, want) in [
            (Some(0x057E), "Wireless Gamepad", Nintendo),
            (None, "Nintendo Switch Pro Controller", Nintendo),
            (Some(0x057E), "Nintendo Switch 2 Pro Controller", Nintendo),
            (None, "Joy-Con (L)", Nintendo),
            (
                Some(0x0E6F),
                "Faceoff Deluxe Nintendo Switch Controller",
                Nintendo,
            ),
            (Some(0x2DC8), "8BitDo SN30 Pro", Nintendo),
            (Some(0x2DC8), "8BitDo Pro 2", Nintendo),
            (Some(0x2DC8), "8BitDo Ultimate Wireless", Xbox),
            (Some(0x2DC8), "8BitDo Xbox One SN30 Pro", Xbox),
            (Some(0x054C), "Wireless Controller", PlayStation),
            (None, "PS5 Controller", PlayStation),
            (Some(0x045E), "Xbox Wireless Controller", Xbox),
            (None, "Controller (XBOX 360 For Windows)", Xbox),
            (None, "Mystery Pad", Xbox),
        ] {
            assert_eq!(Layout::detect(vendor, name), want, "{name}");
        }
    }

    #[test]
    fn nintendo_confirms_with_the_button_labelled_a() {
        for l in [Layout::Xbox, Layout::Nintendo] {
            assert_eq!(l.label(l.confirm()), "A");
            assert_eq!(l.label(l.back()), "B");
        }
        // Same label, opposite sides of the pad.
        assert_eq!(Layout::Xbox.confirm(), PadButton::South);
        assert_eq!(Layout::Nintendo.confirm(), PadButton::East);
        assert_eq!(Layout::PlayStation.label(PadButton::South), "Cross");
    }

    #[test]
    fn jump_stays_under_the_same_finger_on_every_layout() {
        let p = PadSettings::default();
        for l in [Layout::Xbox, Layout::Nintendo, Layout::PlayStation] {
            assert!(p.actions(PadButton::South, l).contains(&Action::Jump));
            assert!(p.actions(PadButton::West, l).contains(&Action::Attack));
        }
        assert_eq!(p.label(Action::Jump, Layout::Xbox), "A");
        assert_eq!(p.label(Action::Jump, Layout::Nintendo), "B");
        assert_eq!(p.label(Action::Dash, Layout::Nintendo), "ZR");
    }

    #[test]
    fn rebinding_swaps_and_frees_spare_buttons() {
        let mut p = PadSettings::default();
        let l = Layout::Nintendo;
        assert!(
            p.actions(PadButton::East, l).contains(&Action::Dash),
            "spare"
        );
        assert!(p.rebind(Action::Jump, PadButton::East));
        let east = p.actions(PadButton::East, l);
        assert!(east.contains(&Action::Jump) && !east.contains(&Action::Dash));
        // Taking a used button hands the old one over.
        assert!(p.rebind(Action::Attack, PadButton::R1));
        assert_eq!(p.buttons[&Action::Shoot], PadButton::West);
        assert!(
            !p.rebind(Action::Jump, PadButton::Start),
            "Start is reserved"
        );
        assert!(
            !p.rebind(Action::Left, PadButton::West),
            "directions are fixed"
        );
    }

    #[test]
    fn unknown_buttons_can_be_bound() {
        let mut p = PadSettings::default();
        let odd = PadButton::Raw(0x1_0007);
        assert!(p.rebind(Action::Jump, odd));
        assert_eq!(p.actions(odd, Layout::Xbox), [Action::Jump]);
        assert_eq!(p.label(Action::Jump, Layout::Xbox), "Button 7");
        let text = ron::to_string(&p).unwrap();
        assert_eq!(ron::from_str::<PadSettings>(&text).unwrap(), p);
    }
}
