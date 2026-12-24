//! Top-level game state machine. Every screen change goes through
//! [`StateMachine::go`], which refuses transitions that make no sense, so a
//! stray input can never, say, pause the title screen.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GameState {
    MainMenu,
    Loading,
    Playing,
    Paused,
    Settings,
    Death,
    StratumClear,
}

impl GameState {
    pub fn can_go(self, to: GameState) -> bool {
        use GameState::*;
        matches!(
            (self, to),
            (MainMenu, Loading | Settings)
                | (Loading, Playing | MainMenu)
                // Straight to Loading only by riding out to a sister tower.
                | (Playing, Paused | Death | StratumClear | Loading)
                | (Paused, Playing | Settings | Loading | MainMenu)
                | (Settings, MainMenu | Paused)
                | (Death, Loading | MainMenu)
                | (StratumClear, Loading | MainMenu)
        )
    }
}

#[derive(Debug)]
pub struct StateMachine {
    current: GameState,
    /// Where Settings was opened from.
    opened_from: GameState,
    /// Seconds spent in the current state.
    pub elapsed: f32,
}

impl StateMachine {
    /// The game boots by loading the tower behind the title screen.
    pub fn new() -> Self {
        Self {
            current: GameState::Loading,
            opened_from: GameState::MainMenu,
            elapsed: 0.0,
        }
    }

    pub fn current(&self) -> GameState {
        self.current
    }

    /// Returns false, changing nothing, if the transition is not allowed.
    pub fn go(&mut self, to: GameState) -> bool {
        let settings_exit = self.current == GameState::Settings && to != self.opened_from;
        if !self.current.can_go(to) || settings_exit {
            log::warn!("ignored transition {:?} -> {to:?}", self.current);
            return false;
        }
        if to == GameState::Settings {
            self.opened_from = self.current;
        }
        log::debug!("{:?} -> {to:?}", self.current);
        self.current = to;
        self.elapsed = 0.0;
        true
    }

    /// Leave Settings for whichever screen opened it.
    pub fn close_settings(&mut self) -> bool {
        self.current == GameState::Settings && self.go(self.opened_from)
    }
}

#[cfg(test)]
mod tests {
    use super::GameState::*;
    use super::*;

    const ALL: [GameState; 7] = [
        MainMenu,
        Loading,
        Playing,
        Paused,
        Settings,
        Death,
        StratumClear,
    ];

    fn walk(path: &[GameState]) -> bool {
        let mut m = StateMachine::new();
        path.iter().all(|s| m.go(*s))
    }

    #[test]
    fn normal_play_flows() {
        assert!(walk(&[MainMenu, Loading, Playing, Paused, Playing]));
        assert!(walk(&[MainMenu, Loading, Playing, Death, Loading, Playing]));
        assert!(walk(&[
            MainMenu,
            Loading,
            Playing,
            StratumClear,
            Loading,
            Playing
        ]));
        assert!(walk(&[MainMenu, Loading, Playing, Paused, MainMenu]));
        assert!(walk(&[
            MainMenu, Loading, Playing, Paused, Loading, Playing
        ]));
    }

    #[test]
    fn nonsense_is_refused_and_leaves_state_alone() {
        for (from, to) in [
            (MainMenu, Playing),
            (MainMenu, Paused),
            (Loading, Paused),
            (Loading, Death),
            (Playing, MainMenu),
            (Playing, Settings),
            (Death, Playing),
            (Death, Paused),
            (StratumClear, Playing),
        ] {
            assert!(!from.can_go(to), "{from:?} -> {to:?}");
        }
        let mut m = StateMachine::new();
        assert!(!m.go(Paused));
        assert_eq!(m.current(), Loading);
    }

    #[test]
    fn no_state_transitions_to_itself() {
        assert!(ALL.iter().all(|s| !s.can_go(*s)));
    }

    #[test]
    fn every_state_is_reachable_and_escapable() {
        for s in ALL {
            assert!(ALL.iter().any(|a| a.can_go(s)), "{s:?} unreachable");
            assert!(ALL.iter().any(|b| s.can_go(*b)), "{s:?} is a trap");
        }
    }

    #[test]
    fn settings_returns_to_whoever_opened_it() {
        let mut m = StateMachine::new();
        m.go(MainMenu);
        m.go(Settings);
        assert!(!m.go(Paused), "came from the title, not from pause");
        assert!(m.close_settings());
        assert_eq!(m.current(), MainMenu);

        m.go(Loading);
        m.go(Playing);
        m.go(Paused);
        m.go(Settings);
        assert!(m.close_settings());
        assert_eq!(m.current(), Paused);
        assert!(!m.close_settings(), "only valid inside settings");
    }
}
