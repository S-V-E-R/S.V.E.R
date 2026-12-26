use chrono::{DateTime, Utc};
use serde::Deserialize;

/// Demo values only. Production must provide its private file; never expose it in API responses.
#[derive(Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Tuning {
    pub starts_at: Option<DateTime<Utc>>,
    pub points_per_second: [i64; 2],
    pub chat_points: i64,
    pub supporter_points: i64,
    pub daily_caps: [i64; 4],
    pub chat_hourly_cap: i64,
    /// A raid's influence and the raiding streamer's daily raid cap. Missing from an older private
    /// file, they take the demo values below.
    pub raid_points: i64,
    pub raid_daily_cap: i64,
    /// Influence for Discord chat or a voice minute in a channel mapped to a genre, and its daily
    /// cap (docs/DISCORD_BOT.md "Influence"). Missing from an older private file, they take the
    /// demo values below.
    pub discord_points: i64,
    pub discord_daily_cap: i64,
    pub minimum_divisor: i64,
    pub flip_margin_bps: i64,
    pub neutral_minimum: i64,
    pub board_slow_seconds: i64,
    /// Bonus Valor for each member rewarded at a season's end (100: Joe, December 25, 2026). It is
    /// real money: S.V.E.R pays the creators it is spent on. 0 leaves rewards owed.
    pub season_valor: i64,
}
impl Default for Tuning {
    fn default() -> Self {
        Self {
            starts_at: None,
            points_per_second: [10, 10],
            chat_points: 1,
            supporter_points: 2,
            daily_caps: [1000, 1000, 10, 10],
            chat_hourly_cap: 3,
            raid_points: 5,
            raid_daily_cap: 10,
            discord_points: 1,
            discord_daily_cap: 10,
            minimum_divisor: 2,
            flip_margin_bps: 100,
            neutral_minimum: 10,
            board_slow_seconds: 30,
            season_valor: 100,
        }
    }
}
impl Tuning {
    /// The season influence a winner needs for the bonus Valor: what 10 hours of watching gives
    /// (Joe, December 25, 2026), counted as an hour a day so the daily cap can't put it out of
    /// reach, and before any bonus.
    pub(super) fn season_valor_minimum(&self) -> i64 {
        10 * (3600 * self.points_per_second[1]).min(self.daily_caps[1])
    }
    pub fn from_env(production: bool) -> Result<Self, String> {
        let value = match std::env::var("FACTIONS_TUNING_FILE") {
            Ok(path) if !path.is_empty() => serde_json::from_str::<Self>(
                &std::fs::read_to_string(path).map_err(|_| "FACTIONS_TUNING_FILE is unreadable")?,
            )
            .map_err(|_| "FACTIONS_TUNING_FILE is invalid")?,
            _ if production => return Err("FACTIONS_TUNING_FILE is required in production".into()),
            _ => Self::default(),
        };
        if value
            .points_per_second
            .iter()
            .chain(value.daily_caps.iter())
            .any(|n| !(1..=1_000_000_000).contains(n))
            || !(1..=1_000_000).contains(&value.chat_points)
            || !(1..=1_000_000).contains(&value.supporter_points)
            || !(1..=1_000_000_000).contains(&value.chat_hourly_cap)
            || !(1..=1_000_000).contains(&value.raid_points)
            || !(1..=1_000_000_000).contains(&value.raid_daily_cap)
            || !(1..=1_000_000).contains(&value.discord_points)
            || !(1..=1_000_000_000).contains(&value.discord_daily_cap)
            || !(1..=1_000_000).contains(&value.minimum_divisor)
            || !(0..=10_000).contains(&value.flip_margin_bps)
            || !(1..=1_000_000_000).contains(&value.neutral_minimum)
            || !(1..=3600).contains(&value.board_slow_seconds)
            || !(0..=10_000).contains(&value.season_valor)
            || (production && value.starts_at.is_none())
        {
            return Err("Invalid faction tuning bounds or season start".into());
        }
        Ok(value)
    }
}
