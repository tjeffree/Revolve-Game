//! Title, strata select, pause, death and clear screens.

use crate::config::{Progress, Tally, ascent_name};
use crate::engine::audio::Cue;
use crate::engine::ui::{Align, FontId, Rect, Rgba, UiBatch};
use crate::ui::lessons::{self, KeyCap, Move};
use crate::ui::{
    AMBER, CYAN, DIM, GOLD, INK, IRON, MUTED, Menu, PALE_GOLD, PLATE_LOW, PLATE_TOP, PadHint, RED,
    TEXT, UiInput, button, clock, heading, hints, metres, plate, rule,
};

/// What the player chose this frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    Continue,
    NewClimb,
    OpenStrata,
    CloseStrata,
    Start(usize),
    /// The layout of a best time, against its ghost.
    Race(usize),
    Daily,
    /// Give up a place at the Warden and climb the stratum again.
    FromFoot,
    /// Climb from the ground floor against everything the tower has left.
    Ascend,
    Settings,
    Resume,
    Restart,
    NextStratum,
    Title,
    Quit,
}

const MENU_HINTS: [(&str, PadHint, &str); 2] = [
    ("W/S", PadHint::Stick, "Navigate"),
    ("Enter", PadHint::Confirm, "Select"),
];

/// Vertical list of choices; returns the activated one.
#[allow(clippy::too_many_arguments)]
fn list(
    ui: &mut UiBatch,
    m: &mut Menu,
    input: &UiInput,
    dt: f32,
    items: &[(&str, Choice, bool)],
    (x, y): (f32, f32),
    size: f32,
    centred: bool,
) -> Option<Choice> {
    let enabled: Vec<bool> = items.iter().map(|i| i.2).collect();
    m.begin(input, &enabled, dt);
    let mut chosen = None;
    for (i, (label, choice, on)) in items.iter().enumerate() {
        let at = (x, y + i as f32 * size * 1.72);
        if button(ui, m, input, i, at, size, centred, label, *on) {
            chosen = Some(*choice);
        }
    }
    chosen
}

/// The wordmark, with a turning gear for its O.
pub fn wordmark(ui: &mut UiBatch, x: f32, y: f32, size: f32, time: f32, alpha: f32) {
    let gap = size * 0.12;
    let put = |ui: &mut UiBatch, x: f32, s: &str| {
        let c = PALE_GOLD.alpha(alpha);
        ui.text_shadow(FontId::Title, size, gap, x, y, Align::Left, c, s) + gap
    };
    let mut at = x;
    at += put(ui, at, "REV");
    let r = size * 0.37;
    let cy = y - size * 0.35;
    let cx = at + r * 1.02;
    ui.gear(
        cx + 4.0,
        cy + 5.0,
        r * 1.05,
        14.0,
        0.60,
        time * 0.4,
        INK.alpha(0.8 * alpha),
    );
    ui.gear(cx, cy, r * 1.05, 14.0, 0.60, time * 0.4, GOLD.alpha(alpha));
    ui.ring(
        cx,
        cy,
        r * 0.52,
        size * 0.018,
        0.0,
        1.0,
        PALE_GOLD.alpha(alpha),
    );
    let k = r * 0.30;
    let pulse = 0.75 + 0.25 * (time * 2.0).sin();
    ui.glow(
        Rect::new(cx - r, cy - r, r * 2.0, r * 2.0),
        AMBER.alpha(0.55 * pulse * alpha),
    );
    ui.diamond(
        cx,
        cy,
        k * 0.7,
        k * 1.2,
        AMBER.alpha(alpha),
        PALE_GOLD.alpha(alpha),
        1.5,
    );
    at += r * 2.12 + gap;
    put(ui, at, "LVE");
}

/// Today's tower, for the title screen.
#[derive(Debug, Clone, Default)]
pub struct DailyCard {
    pub date: String,
    pub stratum: String,
    pub twists: [&'static str; 2],
    pub best: Option<f32>,
}

#[allow(clippy::too_many_arguments)]
pub fn main_menu(
    ui: &mut UiBatch,
    m: &mut Menu,
    input: &UiInput,
    p: &Progress,
    run_name: Option<&str>,
    daily: &DailyCard,
    time: f32,
    dt: f32,
) -> Option<Choice> {
    // A shadowed margin on the left keeps text legible over any palette.
    for (w, a) in [(980.0, 0.45), (700.0, 0.40)] {
        ui.glow(Rect::new(-w, -340.0, w * 2.0, 1760.0), INK.alpha(a * 1.6));
    }
    wordmark(ui, 128.0, 300.0, 138.0, time, 1.0);
    let tag = "THE TOWER TURNS FOR THOSE WHO CLIMB";
    ui.text(
        FontId::Body,
        25.0,
        6.4,
        136.0,
        352.0,
        Align::Left,
        MUTED,
        tag,
    );
    ui.line(136.0, 380.0, 700.0, 380.0, 1.5, GOLD.alpha(0.45));

    let again = ascent_name(p.ascent);
    let mut items = vec![
        ("Continue", Choice::Continue, p.run.is_some()),
        ("New Climb", Choice::NewClimb, true),
        ("Strata Select", Choice::OpenStrata, true),
        ("Daily Tower", Choice::Daily, true),
        ("Settings", Choice::Settings, true),
        ("Quit", Choice::Quit, true),
    ];
    if p.ascent > 0 {
        // Below the rest of the game, above the housekeeping.
        items.insert(4, (again.as_str(), Choice::Ascend, true));
    }
    let y = if p.ascent > 0 { 455.0 } else { 470.0 };
    let out = list(ui, m, input, dt, &items, (150.0, y), 40.0, false);
    if p.ascent > 0 && m.focus == 4 {
        let s = "The same tower, with everything it has left.";
        let c = CYAN.alpha(0.85);
        ui.text(FontId::Body, 25.0, 0.5, 150.0, 940.0, Align::Left, c, s);
    }
    if m.focus == 3 {
        let best = daily.best.map_or("Not climbed yet".to_string(), |t| {
            format!("Best {}", clock(t))
        });
        let [a, b] = daily.twists;
        let lines = [
            (format!("{}  -  {}", daily.date, daily.stratum), CYAN),
            (format!("{a}, {b}.  {best}"), TEXT),
        ];
        for (i, (s, c)) in lines.iter().enumerate() {
            let (y, c) = (916.0 + 32.0 * i as f32, c.alpha(0.85));
            ui.text(FontId::Body, 25.0, 0.5, 150.0, y, Align::Left, c, s);
        }
    }
    if let Some(name) = run_name
        && m.focus == 0
    {
        let s = format!("Resume at {name}");
        ui.text(
            FontId::Body,
            25.0,
            0.5,
            150.0,
            920.0,
            Align::Left,
            CYAN.alpha(0.85),
            &s,
        );
    }
    if p.ascended {
        let s = "ASCENDED";
        ui.text(FontId::Title, 24.0, 6.0, 136.0, 180.0, Align::Left, GOLD, s);
    }
    hints(ui, input, &MENU_HINTS);
    out
}

/// `strata` is `(numeral, name, altitude band)`.
pub fn strata_select(
    ui: &mut UiBatch,
    m: &mut Menu,
    input: &UiInput,
    p: &Progress,
    strata: &[(String, String, (f32, f32))],
    dt: f32,
) -> Option<Choice> {
    let n = strata.len();
    let mut nav = *input;
    // Cards run left to right.
    nav.up = input.left || input.up;
    nav.down = input.right || input.down;
    let mut enabled: Vec<bool> = (0..n).map(|i| i <= p.unlocked).collect();
    enabled.push(true);
    m.begin(&nav, &enabled, dt);

    ui.rect(Rect::new(0.0, 0.0, ui.width, 1080.0), INK.alpha(0.66));
    let cx = ui.width * 0.5;
    heading(ui, cx, 170.0, 54.0, "STRATA", 1.0);
    rule(ui, cx, 206.0, 380.0, 1.0);

    let mut out = None;
    let (w, gap) = (268.0, 22.0);
    let x0 = cx - (w * n as f32 + gap * (n as f32 - 1.0)) * 0.5;
    for (i, (numeral, name, band)) in strata.iter().enumerate() {
        let (h, e) = (m.heat(i), m.enter(i));
        let open = enabled[i];
        let r = Rect::new(
            x0 + i as f32 * (w + gap),
            290.0 - 14.0 * h + (1.0 - e) * 40.0,
            w,
            520.0,
        );
        if m.hit(input, i, &r, open) {
            out = Some(Choice::Start(i));
        }
        let ghost = open && p.best_seeds.get(i).copied().flatten().is_some();
        if ghost && input.other && m.focus == i {
            m.sounds.push(Cue::UiConfirm);
            out = Some(Choice::Race(i));
        }
        let mid = r.x + w * 0.5;
        if h > 0.02 {
            ui.glow(
                Rect::new(r.x - 70.0, r.y - 60.0, w + 140.0, r.h + 120.0),
                AMBER.alpha(0.22 * h),
            );
        }
        let edge = if open {
            IRON.mix(GOLD, h)
        } else {
            DIM.alpha(0.7)
        };
        ui.panel(
            r,
            PLATE_TOP.alpha(0.96 * e),
            PLATE_LOW.alpha(0.97 * e),
            edge.alpha(e),
            2.0 + h,
            20.0,
        );
        let ink = if open { PALE_GOLD } else { DIM };
        ui.ring(mid, r.y + 130.0, 78.0, 2.0, 0.0, 1.0, edge.alpha(0.8 * e));
        let spin = m.age * (0.15 + 0.5 * h) + i as f32;
        ui.gear(
            mid,
            r.y + 130.0,
            74.0,
            16.0,
            0.82,
            spin,
            edge.alpha(0.45 * e),
        );
        ui.text(
            FontId::Title,
            60.0,
            1.0,
            mid,
            r.y + 151.0,
            Align::Center,
            ink.alpha(e),
            numeral,
        );
        for (k, line) in ui
            .wrap(FontId::Title, 28.0, w - 40.0, name)
            .iter()
            .enumerate()
        {
            let y = r.y + 268.0 + k as f32 * 35.0;
            ui.text(
                FontId::Title,
                28.0,
                1.0,
                mid,
                y,
                Align::Center,
                ink.alpha(e),
                line,
            );
        }
        let alt = format!("{} - {}", metres(band.0), metres(band.1));
        let c = if open { TEXT } else { DIM };
        ui.text(
            FontId::Body,
            23.0,
            0.5,
            mid,
            r.y + 366.0,
            Align::Center,
            c.alpha(e),
            &alt,
        );
        ui.line(
            r.x + 40.0,
            r.y + 394.0,
            r.x + w - 40.0,
            r.y + 394.0,
            1.2,
            edge.alpha(0.6 * e),
        );
        let best = p.best_times.get(i).copied().flatten();
        let (label, value, vc) = match (open, best) {
            (false, _) => ("SEALED", "Clear the stratum below".to_string(), DIM),
            (true, Some(t)) => ("BEST CLIMB", clock(t), CYAN),
            (true, None) => ("BEST CLIMB", "--:--".to_string(), MUTED),
        };
        ui.text(
            FontId::Body,
            19.0,
            3.0,
            mid,
            r.y + 428.0,
            Align::Center,
            MUTED.alpha(e),
            label,
        );
        let size = if open { 32.0 } else { 20.0 };
        ui.text(
            FontId::Body,
            size,
            0.5,
            mid,
            r.y + 466.0,
            Align::Center,
            vc.alpha(e),
            &value,
        );
        if ghost {
            let c = CYAN.alpha(e * (0.45 + 0.4 * h));
            ui.text(
                FontId::Body,
                18.0,
                2.0,
                mid,
                r.y + 496.0,
                Align::Center,
                c,
                "GHOST KEPT",
            );
        }
    }
    let races = p.best_seeds.get(m.focus).copied().flatten().is_some();
    if button(ui, m, input, n, (cx, 920.0), 34.0, true, "Back", true) || input.back {
        m.sounds.push(Cue::UiBack);
        out = Some(Choice::CloseStrata);
    }
    let mut keys = vec![
        ("A/D", PadHint::Stick, "Choose"),
        ("Enter", PadHint::Confirm, "Climb"),
        ("Esc", PadHint::Back, "Back"),
    ];
    if races {
        keys.insert(2, ("E", PadHint::Other, "Race your ghost"));
    }
    hints(ui, input, &keys);
    out
}

/// Every move the player owns, with the control for the device in hand.
fn move_list(ui: &mut UiBatch, r: Rect, (list, cap): (&[Move], &KeyCap), e: f32) {
    const SCALE: f32 = 0.78;
    plate(ui, r, e);
    let (cx, c) = (r.x + r.w * 0.5, GOLD.alpha(e));
    ui.text_shadow(
        FontId::Title,
        34.0,
        5.0,
        cx,
        r.y + 74.0,
        Align::Center,
        c,
        "MOVES",
    );
    rule(ui, cx, r.y + 98.0, 170.0, e);
    let pitch = ((r.h - 160.0) / list.len().max(1) as f32).min(50.0);
    for (i, (name, tokens)) in list.iter().enumerate() {
        let y = r.y + 148.0 + pitch * i as f32;
        let c = TEXT.alpha(e);
        ui.text(FontId::Body, 25.0, 0.5, r.x + 40.0, y, Align::Left, c, name);
        let w = lessons::measure(ui, tokens, cap, SCALE);
        lessons::tokens(ui, tokens, cap, (r.x + r.w - 40.0 - w, y), SCALE, e);
    }
}

pub fn pause(
    ui: &mut UiBatch,
    m: &mut Menu,
    input: &UiInput,
    stratum: &str,
    known: (&[Move], &KeyCap),
    dt: f32,
) -> Option<Choice> {
    /// Gap between the two plates, and the width of the move list.
    const GAP: f32 = 34.0;
    const LIST: f32 = 540.0;
    let e = m.enter(0);
    ui.rect(Rect::new(0.0, 0.0, ui.width, 1080.0), INK.alpha(0.62 * e));
    // Side by side when the screen is wide enough for both.
    let both = !known.0.is_empty() && ui.width >= 660.0 + GAP + LIST + 60.0;
    let shift = if both { (LIST + GAP) * 0.5 } else { 0.0 };
    let cx = ui.width * 0.5 - shift;
    if both {
        let r = Rect::new(cx + 330.0 + GAP, 190.0, LIST, 700.0);
        move_list(ui, r, known, m.enter(2));
    }
    plate(ui, Rect::new(cx - 330.0, 190.0, 660.0, 700.0), e);
    heading(ui, cx, 290.0, 58.0, "PAUSED", e);
    let name = stratum.to_uppercase();
    ui.text(
        FontId::Body,
        24.0,
        5.0,
        cx,
        332.0,
        Align::Center,
        MUTED.alpha(e),
        &name,
    );
    rule(ui, cx, 362.0, 230.0, e);
    let items = [
        ("Resume", Choice::Resume, true),
        ("Restart Stratum", Choice::Restart, true),
        ("Settings", Choice::Settings, true),
        ("Return to Title", Choice::Title, true),
        ("Quit", Choice::Quit, true),
    ];
    let out = list(ui, m, input, dt, &items, (cx, 466.0), 38.0, true);
    if input.back && m.age > 0.12 {
        m.sounds.push(Cue::UiBack);
        return Some(Choice::Resume);
    }
    hints(ui, input, &MENU_HINTS);
    out
}

/// Numbers shown when a climb ends.
#[derive(Debug, Clone, Default)]
pub struct Summary {
    pub stratum: String,
    pub time: f32,
    pub altitude: f32,
    pub slain: u32,
    pub relics: Vec<String>,
    pub new_best: bool,
    pub last_stratum: bool,
    /// Fell to a Warden, and may face it again directly.
    pub at_warden: bool,
    /// What dealt the last blow.
    pub felled: Option<&'static str>,
    /// The whole climb, once it reaches the top, and which ascent it was.
    pub whole: Option<(Tally, u32)>,
    /// Time of the ghost that was raced.
    pub ghost: Option<f32>,
    /// What starting again is called, away from the climb proper.
    pub again: Option<&'static str>,
}

fn stats(ui: &mut UiBatch, cx: f32, y: f32, s: &Summary, e: f32) {
    let rows = [
        ("Climb Time", clock(s.time)),
        ("Altitude Reached", metres(s.altitude)),
        ("Automatons Slain", s.slain.to_string()),
    ];
    for (i, (k, v)) in rows.iter().enumerate() {
        let y = y + i as f32 * 46.0;
        ui.text(
            FontId::Body,
            28.0,
            1.0,
            cx - 290.0,
            y,
            Align::Left,
            MUTED.alpha(e),
            k,
        );
        ui.text(
            FontId::Body,
            32.0,
            0.5,
            cx + 290.0,
            y,
            Align::Right,
            PALE_GOLD.alpha(e),
            v,
        );
        let ly = y + 13.0;
        ui.line(cx - 290.0, ly, cx + 290.0, ly, 1.0, IRON.alpha(0.35 * e));
    }
    if s.new_best {
        let c = CYAN.alpha(e);
        ui.text(
            FontId::Body,
            21.0,
            3.0,
            cx + 60.0,
            y,
            Align::Center,
            c,
            "NEW BEST",
        );
    }
    let relics = match (s.ghost, s.relics.is_empty()) {
        (Some(g), _) => {
            let (gap, word) = (s.time - g, if s.time <= g { "ahead of" } else { "behind" });
            format!("{:.2} seconds {word} your ghost", gap.abs())
        }
        (None, true) => "No relics carried".to_string(),
        (None, false) => s.relics.join("   "),
    };
    for (i, line) in ui
        .wrap(FontId::Body, 24.0, 600.0, &relics)
        .iter()
        .enumerate()
    {
        let y = y + 148.0 + i as f32 * 30.0;
        ui.text(
            FontId::Body,
            24.0,
            0.5,
            cx,
            y,
            Align::Center,
            TEXT.alpha(0.85 * e),
            line,
        );
    }
}

pub fn death(
    ui: &mut UiBatch,
    m: &mut Menu,
    input: &UiInput,
    s: &Summary,
    dt: f32,
) -> Option<Choice> {
    let e = m.enter(0);
    let cx = ui.width * 0.5;
    ui.gradient(
        Rect::new(0.0, 0.0, ui.width, 1080.0),
        INK.alpha(0.72 * e),
        Rgba::hex(0x1a0504).alpha(0.86 * e),
    );
    plate(ui, Rect::new(cx - 400.0, 150.0, 800.0, 770.0), e);
    let c = RED.mix(PALE_GOLD, 0.25).alpha(e);
    ui.text_shadow(
        FontId::Title,
        62.0,
        8.0,
        cx,
        258.0,
        Align::Center,
        c,
        "HULL BREACHED",
    );
    let line = match s.felled {
        Some(by) => format!("Felled by {by}. {} keeps what it catches.", s.stratum),
        None => format!("{} keeps what it catches.", s.stratum),
    };
    ui.text(
        FontId::Body,
        26.0,
        0.8,
        cx,
        304.0,
        Align::Center,
        MUTED.alpha(e),
        &line,
    );
    rule(ui, cx, 340.0, 300.0, e);
    stats(ui, cx, 404.0, s, e);
    let mut items = vec![(s.again.unwrap_or("Climb Again"), Choice::Restart, true)];
    if s.at_warden {
        items[0].0 = "Face the Warden Again";
        items.push(("Climb from the Foot", Choice::FromFoot, true));
    }
    items.push(("Return to Title", Choice::Title, true));
    let y = if s.at_warden { 710.0 } else { 740.0 };
    let out = list(ui, m, input, dt, &items, (cx, y), 38.0, true);
    hints(ui, input, &MENU_HINTS);
    out
}

pub fn clear(
    ui: &mut UiBatch,
    m: &mut Menu,
    input: &UiInput,
    s: &Summary,
    dt: f32,
) -> Option<Choice> {
    let e = m.enter(0);
    let cx = ui.width * 0.5;
    ui.rect(Rect::new(0.0, 0.0, ui.width, 1080.0), INK.alpha(0.66 * e));
    plate(ui, Rect::new(cx - 400.0, 150.0, 800.0, 770.0), e);
    let (title, line) = if s.last_stratum {
        (
            "ASCENSION",
            "The crown is lighter than it looked from below.".to_string(),
        )
    } else {
        (
            "STRATUM CLEARED",
            format!("{} falls silent beneath you.", s.stratum),
        )
    };
    heading(ui, cx, 258.0, 58.0, title, e);
    ui.text(
        FontId::Body,
        26.0,
        0.8,
        cx,
        304.0,
        Align::Center,
        MUTED.alpha(e),
        &line,
    );
    rule(ui, cx, 340.0, 300.0, e);
    stats(ui, cx, 404.0, s, e);
    let first = match s.again {
        Some(again) => (again, Choice::Restart, true),
        None if s.last_stratum => ("Begin Again", Choice::NewClimb, true),
        None => ("Ascend", Choice::NextStratum, true),
    };
    let items = [first, ("Return to Title", Choice::Title, true)];
    let out = list(ui, m, input, dt, &items, (cx, 740.0), 40.0, true);
    hints(ui, input, &MENU_HINTS);
    out
}

/// When each line of the ending comes up, and when the last page does.
const LINES: [(f32, &str); 3] = [
    (1.4, "The crown is lighter than it looked from below."),
    (
        6.6,
        "Far beneath you, for the first time anyone remembers, the slag is going down.",
    ),
    (
        12.2,
        "The bells have stopped arguing. One by one, the lamps on the other towers answer.",
    ),
];
const LINE_TIME: f32 = 4.8;
pub const LAST_PAGE: f32 = 17.8;

/// The top of the tower, `t` seconds after the last gate opened. Any press
/// goes straight to the last page.
pub fn ending(
    ui: &mut UiBatch,
    m: &mut Menu,
    input: &UiInput,
    s: &Summary,
    t: &mut f32,
    dt: f32,
) -> Option<Choice> {
    *t += dt;
    let cx = ui.width * 0.5;
    if *t < LAST_PAGE {
        if (input.confirm || input.back || input.clicked) && *t > 1.0 {
            *t = LAST_PAGE;
            m.open(0);
        }
        for (at, line) in LINES {
            let age = *t - at;
            if !(0.0..LINE_TIME).contains(&age) {
                continue;
            }
            let e = (age / 0.9).min((LINE_TIME - age) / 0.9).min(1.0);
            ui.glow(
                Rect::new(cx - 1000.0, 760.0, 2000.0, 260.0),
                INK.alpha(0.85 * e),
            );
            let c = PALE_GOLD.alpha(e);
            ui.text_shadow(FontId::Title, 34.0, 1.5, cx, 900.0, Align::Center, c, line);
        }
        if *t >= LAST_PAGE {
            m.open(0);
        }
        return None;
    }
    let e = ((*t - LAST_PAGE) / 1.4).min(1.0);
    ui.rect(Rect::new(0.0, 0.0, ui.width, 1080.0), INK.alpha(0.40 * e));
    ui.glow(
        Rect::new(cx - 900.0, -120.0, 1800.0, 1320.0),
        INK.alpha(0.85 * e),
    );
    wordmark(ui, cx - 388.0, 300.0, 138.0, *t, e);
    let (all, n) = s.whole.unwrap_or_default();
    let line = match n {
        0 => "THE TOWER HAS BEEN CLIMBED".to_string(),
        n => format!("{} COMPLETE", ascent_name(n).to_uppercase()),
    };
    ui.text(
        FontId::Body,
        27.0,
        6.0,
        cx,
        366.0,
        Align::Center,
        TEXT.alpha(e),
        &line,
    );
    rule(ui, cx, 404.0, 340.0, e);
    let rows = [
        ("Whole Climb", clock(all.time)),
        ("Blows Taken", all.hits.to_string()),
        ("Automatons Slain", all.slain.to_string()),
        ("Deaths", all.deaths.to_string()),
    ];
    for (i, (k, v)) in rows.iter().enumerate() {
        let y = 462.0 + 46.0 * i as f32;
        for (x, align, c, s) in [
            (cx - 280.0, Align::Left, MUTED, *k),
            (cx + 280.0, Align::Right, PALE_GOLD, v.as_str()),
        ] {
            ui.text(FontId::Body, 29.0, 1.0, x, y, align, c.alpha(e), s);
        }
    }
    if !s.relics.is_empty() {
        let list = s.relics.join("   ");
        for (i, l) in ui
            .wrap(FontId::Body, 23.0, 900.0, &list)
            .iter()
            .take(2)
            .enumerate()
        {
            let (y, c) = (664.0 + 30.0 * i as f32, MUTED.alpha(e));
            ui.text(FontId::Body, 23.0, 0.5, cx, y, Align::Center, c, l);
        }
    }
    let next = format!("Begin the {}", ascent_name(n + 1));
    let items = [
        (next.as_str(), Choice::Ascend, true),
        ("Return to Title", Choice::Title, true),
    ];
    let out = list(ui, m, input, dt, &items, (cx, 800.0), 40.0, true);
    if m.focus == 0 {
        let s = "The same tower, with everything it has left. Your relics stay behind.";
        ui.text(
            FontId::Body,
            24.0,
            0.5,
            cx,
            950.0,
            Align::Center,
            CYAN.alpha(0.8 * e),
            s,
        );
    }
    hints(ui, input, &MENU_HINTS);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::RunSave;

    fn confirm() -> UiInput {
        UiInput {
            confirm: true,
            mouse: (-9.0, -9.0),
            ..Default::default()
        }
    }

    fn drive(p: &Progress, downs: usize) -> Option<Choice> {
        let (mut ui, mut m) = (UiBatch::default(), Menu::default());
        ui.begin(1920, 1080);
        let d = &DailyCard::default();
        main_menu(&mut ui, &mut m, &UiInput::default(), p, None, d, 0.0, 0.3);
        for _ in 0..downs {
            let down = UiInput {
                down: true,
                ..Default::default()
            };
            main_menu(&mut ui, &mut m, &down, p, None, d, 0.0, 0.3);
        }
        main_menu(&mut ui, &mut m, &confirm(), p, None, d, 0.0, 0.3)
    }

    #[test]
    fn title_menu_offers_every_choice() {
        let mut p = Progress::default();
        assert_eq!(drive(&p, 0), Some(Choice::NewClimb), "no run to continue");
        p.run = Some(RunSave::fresh(2, 1));
        let all = [
            Choice::Continue,
            Choice::NewClimb,
            Choice::OpenStrata,
            Choice::Daily,
            Choice::Settings,
            Choice::Quit,
        ];
        for (i, want) in all.into_iter().enumerate() {
            // With a run saved, focus starts on Continue.
            assert_eq!(drive(&p, i), Some(want));
        }
        // Once the tower has been climbed there is more to do.
        p.ascent = 1;
        assert_eq!(drive(&p, 4), Some(Choice::Ascend));
        assert_eq!(drive(&p, 5), Some(Choice::Settings));
    }

    #[test]
    fn the_ending_can_be_hurried_but_not_missed() {
        let (mut ui, mut m) = (UiBatch::default(), Menu::default());
        let s = Summary {
            whole: Some((Tally::default(), 0)),
            relics: vec!["Stormglass".into()],
            ..Default::default()
        };
        let mut t = 0.0;
        let mut frame = |t: &mut f32, i: &UiInput| {
            ui.begin(1920, 1080);
            ending(&mut ui, &mut m, i, &s, t, 0.1)
        };
        // A press as the gate opens does not throw it all away.
        assert_eq!(frame(&mut t, &confirm()), None);
        assert!(t < 1.0);
        while t < 3.0 {
            assert_eq!(frame(&mut t, &UiInput::default()), None);
        }
        assert_eq!(frame(&mut t, &confirm()), None, "only skips the lines");
        for _ in 0..12 {
            frame(&mut t, &UiInput::default());
        }
        assert_eq!(frame(&mut t, &confirm()), Some(Choice::Ascend));
    }

    #[test]
    fn sealed_strata_cannot_be_started() {
        let strata: Vec<_> = (0..6)
            .map(|i| (i.to_string(), "Name".to_string(), (0.0, 1.0)))
            .collect();
        let p = Progress {
            unlocked: 1,
            ..Default::default()
        };
        let (mut ui, mut m) = (UiBatch::default(), Menu::default());
        ui.begin(1920, 1080);
        let mut seen = Vec::new();
        for _ in 0..8 {
            strata_select(&mut ui, &mut m, &UiInput::default(), &p, &strata, 0.3);
            seen.push(strata_select(&mut ui, &mut m, &confirm(), &p, &strata, 0.3));
            let right = UiInput {
                right: true,
                ..Default::default()
            };
            strata_select(&mut ui, &mut m, &right, &p, &strata, 0.3);
        }
        assert!(seen.contains(&Some(Choice::Start(0))));
        assert!(seen.contains(&Some(Choice::Start(1))));
        assert!(seen.contains(&Some(Choice::CloseStrata)));
        assert!(
            !seen
                .iter()
                .any(|c| matches!(c, Some(Choice::Start(i)) if *i > 1))
        );
        // Clicking a sealed card does nothing either.
        let click = UiInput {
            clicked: true,
            mouse_moved: true,
            mouse: (1600.0, 500.0),
            ..Default::default()
        };
        assert_eq!(
            strata_select(&mut ui, &mut m, &click, &p, &strata, 0.3),
            None
        );
    }

    #[test]
    fn escape_resumes_from_pause() {
        let (mut ui, mut m) = (UiBatch::default(), Menu::default());
        ui.begin(1920, 1080);
        let known = lessons::moves(&crate::game::stage::tech_through(5));
        let cap = |a: crate::engine::input::Action| format!("{a:?}");
        let known = (known.as_slice(), &cap as &KeyCap);
        pause(&mut ui, &mut m, &UiInput::default(), "X", known, 0.3);
        let esc = UiInput {
            back: true,
            ..Default::default()
        };
        let out = pause(&mut ui, &mut m, &esc, "X", known, 0.3);
        assert_eq!(out, Some(Choice::Resume));
    }
}
