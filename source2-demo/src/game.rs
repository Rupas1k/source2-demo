/// Source 2 game that recorded a replay or broadcast.
///
/// Detected from the game directory in `CSVCMsg_ServerInfo`, which every
/// replay and broadcast sends during sign-on. Game-specific user messages and
/// game events are only dispatched once the game is known.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Game {
    /// Dota 2
    Dota,
    /// Deadlock
    Deadlock,
    /// Counter-Strike 2
    CS2,
}

impl Game {
    /// Detects the game from a server game directory.
    ///
    /// Uses the last path component, such as `citadel` in
    /// `/opt/srcds/deadlock/citadel_v6913/citadel`. Returns `None` for a game
    /// this crate has no handlers for.
    pub fn from_game_dir(game_dir: &str) -> Option<Self> {
        match game_dir.rsplit(['/', '\\']).next() {
            Some("dota") => Some(Game::Dota),
            Some("citadel") => Some(Game::Deadlock),
            Some("csgo") => Some(Game::CS2),
            _ => None,
        }
    }

    /// Prefix of the build number in the game directory, if the build is read
    /// for this game.
    pub(crate) fn build_prefix(self) -> Option<&'static str> {
        match self {
            Game::Dota => Some("dota_v"),
            Game::Deadlock => Some("citadel_v"),
            Game::CS2 => None,
        }
    }
}
