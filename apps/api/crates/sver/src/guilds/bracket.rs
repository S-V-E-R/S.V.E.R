//! The bracket itself (docs/TOURNAMENTS.md "Formats"), with no database. An elimination match knows
//! where its winner and loser go. Swiss and round robin matches (stage TABLE) feed a standings table
//! instead, and the table can feed a playoff. A side is empty until it's known (`set`); a side set to
//! nobody is a bye. Everything automatic (byes, walkovers, the next Swiss round, the playoff) happens
//! in [`advance`].
use sqlx::FromRow;
use std::collections::{HashMap, HashSet};

/// How a tournament is played, from its settings.
#[derive(Clone, Default)]
pub(super) struct Plan {
    /// SINGLE, DOUBLE, SWISS or ROUND_ROBIN.
    pub format: String,
    /// Swiss: everyone plays this many rounds, or...
    pub rounds: Option<i16>,
    /// ...plays until this many wins (through) or losses (out).
    pub wins: Option<i16>,
    /// After Swiss or round robin: SINGLE or DOUBLE, for the top `advance` or everyone who got `wins`.
    pub playoff: Option<String>,
    pub advance: Option<i16>,
    pub third: bool,
    pub reset: bool,
}

#[derive(FromRow, Clone, Default, PartialEq)]
pub(super) struct Game {
    /// Its number in this bracket, from 1.
    pub n: i16,
    pub stage: String,
    pub round: i16,
    pub slot: i16,
    pub a_entry: Option<String>,
    pub b_entry: Option<String>,
    pub a_set: bool,
    pub b_set: bool,
    /// What each side's captain reported, always as (A's wins, B's wins).
    pub a_says_a: Option<i16>,
    pub a_says_b: Option<i16>,
    pub b_says_a: Option<i16>,
    pub b_says_b: Option<i16>,
    pub a_score: Option<i16>,
    pub b_score: Option<i16>,
    pub winner_entry: Option<String>,
    pub decided: bool,
    pub forfeit: bool,
    pub settled: bool,
    pub win_to: Option<i16>,
    pub win_b: bool,
    pub lose_to: Option<i16>,
    pub lose_b: bool,
    pub starts_at: Option<chrono::DateTime<chrono::Utc>>,
}
impl Game {
    pub fn state(&self) -> &'static str {
        if self.decided {
            return if self.winner_entry.is_some() {
                "done"
            } else {
                "void"
            };
        }
        if self.a_entry.is_none() || self.b_entry.is_none() {
            return "waiting";
        }
        match (self.reported(false), self.reported(true)) {
            (Some(a), Some(b)) if a != b => "disputed",
            (None, None) => "ready",
            _ => "reported",
        }
    }
    pub fn reported(&self, b: bool) -> Option<(i16, i16)> {
        if b {
            self.b_says_a.zip(self.b_says_b)
        } else {
            self.a_says_a.zip(self.a_says_b)
        }
    }
    /// Which side an entry is on: Some(true) for B.
    pub fn side(&self, entry: &str) -> Option<bool> {
        if self.a_entry.as_deref() == Some(entry) {
            Some(false)
        } else if self.b_entry.as_deref() == Some(entry) {
            Some(true)
        } else {
            None
        }
    }
    pub fn is_final(&self) -> bool {
        matches!(self.stage.as_str(), "FINAL" | "RESET")
    }
    fn put(&mut self, b: bool, entry: Option<String>, set: bool) {
        if b {
            (self.b_entry, self.b_set) = (entry, set);
        } else {
            (self.a_entry, self.a_set) = (entry, set);
        }
        self.a_says_a = None;
        self.a_says_b = None;
        self.b_says_a = None;
        self.b_says_b = None;
    }
    fn loser(&self) -> Option<&String> {
        let w = self.winner_entry.as_ref()?;
        [&self.a_entry, &self.b_entry]
            .into_iter()
            .flatten()
            .find(|e| *e != w)
    }
    fn clear(&mut self) {
        self.winner_entry = None;
        self.a_score = None;
        self.b_score = None;
        (self.decided, self.forfeit, self.settled) = (false, false, false);
    }
}

/// Seed numbers (from 1) in bracket order for `size` places, a power of two: 1 meets the last seed
/// in round one, and 1 and 2 can only meet at the end. Seeds past the number of entries are byes.
fn order(size: usize) -> Vec<usize> {
    let mut order = vec![1];
    while order.len() < size {
        let sum = order.len() * 2 + 1;
        order = order.into_iter().flat_map(|s| [s, sum - s]).collect();
    }
    order
}
/// A best-of-N score: one side has exactly the wins it takes, the other fewer.
pub(super) fn valid_score(best_of: i16, (a, b): (i16, i16)) -> bool {
    let need = best_of / 2 + 1;
    a.max(b) == need && a.min(b) >= 0 && a.min(b) < need
}

/// An elimination bracket for these entries, best seed first (two or more), numbered after `base`.
fn eliminate(entries: &[String], double: bool, plan: &Plan, base: i16) -> Vec<Game> {
    let (third, reset) = (plan.third, plan.reset);
    let size = entries.len().next_power_of_two();
    let rounds = size.trailing_zeros() as i16;
    let mut games: Vec<Game> = Vec::new();
    let mut add = |stage: &str, round: i16, count: usize| -> i16 {
        let first = base + games.len() as i16 + 1;
        for slot in 0..count as i16 {
            games.push(Game {
                n: first + slot,
                stage: stage.into(),
                round,
                slot,
                ..Game::default()
            });
        }
        first
    };
    // In double elimination the last upper round leads to the grand final; otherwise it is the final.
    let mut upper = Vec::new();
    for r in 1..=rounds {
        let stage = if r == rounds && !double {
            "FINAL"
        } else {
            "UPPER"
        };
        upper.push(add(stage, r, size >> r));
    }
    let mut lower = Vec::new();
    let mut last = None;
    if double {
        for r in 1..=(rounds - 1) * 2 {
            lower.push(add("LOWER", r, size >> (r as usize).div_ceil(2) >> 1));
        }
        last = Some(add("FINAL", rounds + 1, 1));
        if reset {
            add("RESET", rounds + 2, 1);
        }
    }
    let third = (third && !double && rounds > 1).then(|| add("THIRD", rounds, 1));

    let at = |n: i16| (n - base) as usize - 1;
    for (r, first) in upper.iter().enumerate() {
        for slot in 0..(size >> (r + 1)) as i16 {
            let g = &mut games[at(first + slot)];
            match (upper.get(r + 1), last) {
                (Some(next), _) => (g.win_to, g.win_b) = (Some(next + slot / 2), slot % 2 == 1),
                (None, Some(last)) => g.win_to = Some(last),
                _ => {}
            }
            if let Some(last) = last {
                (g.lose_to, g.lose_b) = if lower.is_empty() {
                    (Some(last), true)
                } else if r == 0 {
                    (Some(lower[0] + slot / 2), slot % 2 == 1)
                } else {
                    // Dropping in reversed, then half a bracket over, keeps people who already met
                    // apart for as long as possible.
                    let count = (size >> (r + 1)) as i16;
                    let slot = if r % 2 == 1 {
                        count - 1 - slot
                    } else {
                        (slot + count / 2) % count
                    };
                    (Some(lower[r * 2 - 1] + slot), true)
                };
            } else if let Some(third) = third.filter(|_| r as i16 == rounds - 2) {
                (g.lose_to, g.lose_b) = (Some(third), slot == 1);
            }
        }
    }
    for (r, first) in lower.iter().enumerate() {
        let count = (size >> (r + 1).div_ceil(2) >> 1) as i16;
        for slot in 0..count {
            let g = &mut games[at(first + slot)];
            (g.win_to, g.win_b) = match lower.get(r + 1) {
                // Odd rounds feed the round that takes the next losers; even ones halve the field.
                Some(next) if r % 2 == 0 => (Some(next + slot), false),
                Some(next) => (Some(next + slot / 2), slot % 2 == 1),
                None => (last, true),
            };
        }
    }
    for (slot, pair) in order(size).chunks(2).enumerate() {
        games[slot].put(false, entries.get(pair[0] - 1).cloned(), true);
        games[slot].put(true, entries.get(pair[1] - 1).cloned(), true);
    }
    games
}

/// One entry's line in the Swiss or round robin table.
#[derive(Clone, Default)]
pub(super) struct Line {
    pub entry: String,
    pub wins: i16,
    pub losses: i16,
    /// The opponents' wins added up: how hard the matches were.
    pub buchholz: i16,
    /// The same, counting only the opponents beaten.
    pub sonneborn: i16,
    /// Games won minus games lost inside the matches.
    pub games: i16,
    seed: usize,
    bye: bool,
    met: Vec<String>,
}
/// The table, best first: wins, losses, Buchholz, Sonneborn-Berger, game difference, then seed. A bye
/// is a win, with no opponent to count.
pub(super) fn table(games: &[Game], seeds: &[String]) -> Vec<Line> {
    let mut lines: Vec<Line> = seeds
        .iter()
        .enumerate()
        .map(|(seed, entry)| Line {
            entry: entry.clone(),
            seed,
            ..Line::default()
        })
        .collect();
    let index: HashMap<&String, usize> = seeds.iter().enumerate().map(|(i, e)| (e, i)).collect();
    let mut beat = vec![Vec::new(); seeds.len()];
    for g in games.iter().filter(|g| g.stage == "TABLE") {
        let find = |e: &Option<String>| e.as_ref().and_then(|e| index.get(e)).copied();
        let sides = (find(&g.a_entry), find(&g.b_entry));
        if let (Some(a), Some(b)) = sides {
            lines[a].met.push(seeds[b].clone());
            lines[b].met.push(seeds[a].clone());
        }
        let Some(won) = find(&g.winner_entry) else {
            // Both sides had left.
            for i in [sides.0, sides.1].into_iter().flatten() {
                lines[i].losses += i16::from(g.decided);
            }
            continue;
        };
        lines[won].wins += 1;
        let Some(lost) = [sides.0, sides.1].into_iter().flatten().find(|i| *i != won) else {
            lines[won].bye = true;
            continue;
        };
        lines[lost].losses += 1;
        beat[won].push(lost);
        let margin = g.a_score.zip(g.b_score).map_or(0, |(a, b)| (a - b).abs());
        lines[won].games += margin;
        lines[lost].games -= margin;
    }
    let wins: Vec<i16> = lines.iter().map(|l| l.wins).collect();
    for (i, line) in lines.iter_mut().enumerate() {
        line.buchholz = line.met.iter().map(|e| wins[index[e]]).sum();
        line.sonneborn = beat[i].iter().map(|o| wins[*o]).sum();
    }
    lines.sort_by_key(|l| {
        use std::cmp::Reverse as R;
        (
            R(l.wins),
            l.losses,
            R(l.buchholz),
            R(l.sonneborn),
            R(l.games),
            l.seed,
        )
    });
    lines
}
/// Pairs `lines` (sorted by record, then seed) so the same records meet, the top half of a group
/// against its bottom half. Up to `float` pairs may cross into a lower group. None when no such pairing
/// avoids a rematch, or none turns up within the budget.
fn pair(
    lines: &[&Line],
    rematch: bool,
    float: usize,
    budget: &mut u32,
) -> Option<Vec<(String, String)>> {
    let Some((first, rest)) = lines.split_first() else {
        return Some(Vec::new());
    };
    *budget = budget.checked_sub(1)?;
    let group = rest
        .iter()
        .take_while(|l| (l.wins, l.losses) == (first.wins, first.losses))
        .count();
    // The first of the bottom half, on down the group, then back up it, then the next groups.
    let half = group / 2;
    let lower = if float > 0 { rest.len() } else { group };
    let choices = (half..group).chain((0..half).rev()).chain(group..lower);
    for i in choices {
        if !rematch && first.met.contains(&rest[i].entry) {
            continue;
        }
        let mut left = rest.to_vec();
        let other = left.remove(i);
        if let Some(mut pairs) = pair(&left, rematch, float - usize::from(i >= group), budget) {
            pairs.insert(0, (first.entry.clone(), other.entry.clone()));
            return Some(pairs);
        }
        if *budget == 0 {
            return None;
        }
    }
    None
}
fn table_game(n: usize, round: i16, slot: usize, a: String, b: Option<String>) -> Game {
    Game {
        n: n as i16,
        stage: "TABLE".into(),
        round,
        slot: slot as i16,
        a_entry: Some(a),
        b_entry: b,
        a_set: true,
        b_set: true,
        ..Game::default()
    }
}
/// The next Swiss round, or empty when everyone who's left has finished.
fn swiss(games: &[Game], plan: &Plan, seeds: &[String], out: &HashSet<String>) -> Vec<Game> {
    let round = games.iter().map(|g| g.round).max().unwrap_or(0) + 1;
    let mut lines = table(games, seeds);
    lines.retain(|l| {
        !out.contains(&l.entry) && plan.wins.is_none_or(|w| l.wins < w && l.losses < w)
    });
    // More rounds than opponents would only be rematches.
    let most = (seeds.len() - 1 + seeds.len() % 2) as i16;
    if lines.is_empty() || plan.rounds.is_some_and(|r| round > r.min(most)) {
        return Vec::new();
    }
    lines.sort_by_key(|l| (std::cmp::Reverse(l.wins), l.losses, l.seed));
    // An odd one out: the lowest who hasn't had a bye yet.
    let bye = (lines.len() % 2 == 1).then(|| {
        let i = lines.iter().rposition(|l| !l.bye);
        lines.remove(i.unwrap_or(lines.len() - 1)).entry
    });
    let lines: Vec<&Line> = lines.iter().collect();
    // As few pairs across records as it takes. ponytail: a plain search with a step limit, which up to
    // 64 entries is far more than it needs; if a late round has no pairing left, records meet again.
    let search =
        |rematch| (0..=lines.len() / 2).find_map(|float| pair(&lines, rematch, float, &mut 20_000));
    let pairs = search(false).or_else(|| search(true)).unwrap_or_default();
    let base = games.len() + 1;
    pairs
        .into_iter()
        .map(|(a, b)| (a, Some(b)))
        .chain(bye.map(|b| (b, None)))
        .enumerate()
        .map(|(slot, (a, b))| table_game(base + slot, round, slot, a, b))
        .collect()
}
/// Everyone plays everyone once: one stays put and the rest turn around the table each round.
fn round_robin(seeds: &[String]) -> Vec<Game> {
    let mut ring: Vec<Option<&String>> = seeds.iter().map(Some).collect();
    if ring.len() % 2 == 1 {
        ring.push(None);
    }
    let count = ring.len();
    let mut games = Vec::new();
    for round in 1..count {
        let mut slot = 0;
        for i in 0..count / 2 {
            // A round off is just a rest here, not a free win: everyone gets the same number.
            if let (Some(a), Some(b)) = (ring[i], ring[count - 1 - i]) {
                let n = games.len() + 1;
                games.push(table_game(
                    n,
                    round as i16,
                    slot,
                    a.clone(),
                    Some(b.clone()),
                ));
                slot += 1;
            }
        }
        ring[1..].rotate_right(1);
    }
    games
}
/// Plays out what needs nobody, then adds what comes next: the first matches, the next Swiss round
/// once this one is over, or the playoff once the table is.
pub(super) fn advance(games: &mut Vec<Game>, plan: &Plan, seeds: &[String], out: &HashSet<String>) {
    loop {
        settle(games, out);
        let over = games.iter().all(|g| g.decided);
        if !over || games.iter().any(|g| g.stage != "TABLE") {
            return;
        }
        let mut next = match plan.format.as_str() {
            "SWISS" => swiss(games, plan, seeds, out),
            "ROUND_ROBIN" if games.is_empty() => round_robin(seeds),
            "ROUND_ROBIN" => Vec::new(),
            format => eliminate(seeds, format == "DOUBLE", plan, 0),
        };
        if next.is_empty()
            && let Some(playoff) = &plan.playoff
        {
            let through: Vec<String> = table(games, seeds)
                .into_iter()
                .filter(|l| !out.contains(&l.entry) && plan.wins.is_none_or(|w| l.wins >= w))
                .map(|l| l.entry)
                .take(plan.advance.map_or(usize::MAX, |n| n as usize))
                .collect();
            if through.len() > 1 {
                next = eliminate(&through, playoff == "DOUBLE", plan, games.len() as i16);
            }
        }
        if next.is_empty() {
            return;
        }
        games.extend(next);
    }
}

/// Matches waiting to be played, with both sides here.
pub(super) fn ready(games: &[Game]) -> HashSet<i16> {
    games
        .iter()
        .filter(|g| !g.decided && g.a_entry.is_some() && g.b_entry.is_some())
        .map(|g| g.n)
        .collect()
}
/// Records who won match `i` and sends both sides on. An entry that left goes no further.
fn finish(games: &mut [Game], i: usize, winner: Option<String>, out: &HashSet<String>) {
    games[i].winner_entry = winner.clone();
    games[i].decided = true;
    let g = games[i].clone();
    let loser = g.loser().filter(|l| !out.contains(*l)).cloned();
    if let Some(to) = g.win_to {
        games[to as usize - 1].put(g.win_b, winner.clone(), true);
    }
    if let Some(to) = g.lose_to {
        games[to as usize - 1].put(g.lose_b, loser.clone(), true);
    }
    if g.stage == "FINAL"
        && let Some(reset) = games.get_mut(i + 1).filter(|r| r.stage == "RESET")
    {
        // Only a first loss for the upper bracket's winner is worth another match.
        if winner.is_some() && winner == g.b_entry && loser.is_some() {
            reset.put(false, g.a_entry, true);
            reset.put(true, g.b_entry, true);
        } else {
            reset.decided = true;
        }
    }
}
/// Plays out everything that needs nobody: byes, and matches against someone who left.
fn settle(games: &mut [Game], out: &HashSet<String>) {
    while let Some(i) = games.iter().position(|g| {
        let here = |e: &Option<String>| e.as_ref().is_some_and(|e| !out.contains(e));
        !g.decided && g.a_set && g.b_set && !(here(&g.a_entry) && here(&g.b_entry))
    }) {
        let g = &mut games[i];
        g.forfeit = g.a_entry.is_some() && g.b_entry.is_some();
        let winner = [&g.a_entry, &g.b_entry]
            .into_iter()
            .flatten()
            .find(|e| !out.contains(*e))
            .cloned();
        finish(games, i, winner, out);
    }
}
/// A played or awarded result. [`advance`] follows.
pub(super) fn decide(
    games: &mut [Game],
    i: usize,
    winner: &str,
    score: Option<(i16, i16)>,
    settled: bool,
    out: &HashSet<String>,
) {
    let g = &mut games[i];
    (g.a_score, g.b_score) = (score.map(|s| s.0), score.map(|s| s.1));
    (g.forfeit, g.settled) = (score.is_none(), settled);
    finish(games, i, Some(winner.into()), out);
}
/// Takes a result back so it can be set again. Refused (false) once a later match that depends on it
/// has been played; later byes are undone with it, and so are later Swiss rounds and the playoff drawn
/// from this result, to be drawn again. On false, throw `games` away.
pub(super) fn reopen(games: &mut Vec<Game>, plan: &Plan, i: usize) -> bool {
    let g = games[i].clone();
    if g.stage == "TABLE" {
        let swiss = plan.format == "SWISS";
        let after = |x: &Game| x.stage != "TABLE" || swiss && x.round > g.round;
        let keep = games.iter().position(after).unwrap_or(games.len());
        let played = |x: &Game| {
            let touched = x.decided || x.reported(false).or(x.reported(true)).is_some();
            touched && x.a_entry.is_some() && x.b_entry.is_some()
        };
        if games[keep..].iter().any(played) {
            return false;
        }
        games.truncate(keep);
        games[i].clear();
        games[i].put(false, g.a_entry, true);
        return true;
    }
    for (to, b) in [(g.win_to, g.win_b), (g.lose_to, g.lose_b)] {
        let Some(to) = to.map(|n| n as usize - 1) else {
            continue;
        };
        if games[to].decided {
            let bye = games[to].a_entry.is_none() || games[to].b_entry.is_none();
            if !bye || !reopen(games, plan, to) {
                return false;
            }
        }
        games[to].put(b, None, false);
    }
    if g.stage == "FINAL"
        && let Some(reset) = games.get_mut(i + 1).filter(|r| r.stage == "RESET")
    {
        if reset.winner_entry.is_some() {
            return false;
        }
        reset.put(false, None, false);
        reset.put(true, None, false);
        reset.clear();
    }
    games[i].clear();
    true
}
/// Final places, once every match is decided: first and second from the last match played, third and
/// fourth from the third-place match or the end of the lower bracket. Without a bracket, the table's
/// top four who stayed to the end.
pub(super) fn places(
    games: &[Game],
    seeds: &[String],
    out: &HashSet<String>,
) -> Vec<(String, i16)> {
    if games.iter().any(|g| !g.decided) {
        return Vec::new();
    }
    if games.iter().all(|g| g.stage == "TABLE") {
        let stayed = table(games, seeds)
            .into_iter()
            .filter(|l| !out.contains(&l.entry));
        return stayed.map(|l| l.entry).take(4).zip(1..).collect();
    }
    let mut places = Vec::new();
    let won = |stage: &str| {
        games
            .iter()
            .rev()
            .find(|g| g.stage == stage && g.winner_entry.is_some())
    };
    if let Some(last) = won("RESET").or_else(|| won("FINAL")) {
        places.extend(last.winner_entry.clone().map(|w| (w, 1)));
        places.extend(last.loser().cloned().map(|l| (l, 2)));
    }
    if let Some(third) = won("THIRD") {
        places.extend(third.winner_entry.clone().map(|w| (w, 3)));
        places.extend(third.loser().cloned().map(|l| (l, 4)));
    }
    let deepest = games.iter().filter(|g| g.stage == "LOWER").map(|g| g.round);
    if let Some(deepest) = deepest.max() {
        for g in games.iter().filter(|g| g.stage == "LOWER") {
            if g.round > deepest - 2 {
                places.extend(g.loser().cloned().map(|l| (l, 3 + deepest - g.round)));
            }
        }
    }
    places
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(count: usize) -> Vec<String> {
        (1..=count).map(|n| n.to_string()).collect()
    }
    fn plan(format: &str) -> Plan {
        Plan {
            format: format.into(),
            ..Plan::default()
        }
    }
    fn seed(e: &Option<String>) -> usize {
        e.as_ref().unwrap().parse().unwrap()
    }
    /// The better seed wins.
    fn favorite(g: &Game) -> bool {
        seed(&g.b_entry) < seed(&g.a_entry)
    }
    /// Plays every match that's ready, `pick` choosing whether B wins, and returns each pairing.
    fn play(
        count: usize,
        plan: &Plan,
        pick: impl Fn(&Game) -> bool,
    ) -> (Vec<Game>, Vec<(usize, usize)>) {
        let (seeds, out) = (field(count), HashSet::new());
        let mut games = Vec::new();
        advance(&mut games, plan, &seeds, &out);
        let mut met = Vec::new();
        while let Some(n) = ready(&games).into_iter().min() {
            let g = games[n as usize - 1].clone();
            let b = pick(&g);
            let winner = if b { &g.b_entry } else { &g.a_entry };
            let score = if b { (0, 1) } else { (1, 0) };
            decide(
                &mut games,
                n as usize - 1,
                winner.as_ref().unwrap(),
                Some(score),
                false,
                &out,
            );
            advance(&mut games, plan, &seeds, &out);
            let (a, b) = (seed(&g.a_entry), seed(&g.b_entry));
            met.push((a.min(b), a.max(b)));
        }
        assert!(games.iter().all(|g| g.decided), "every match ends");
        assert!(games.iter().zip(1..).all(|(g, n)| g.n == n));
        (games, met)
    }
    fn placed(games: &[Game], count: usize) -> Vec<(usize, i16)> {
        places(games, &field(count), &HashSet::new())
            .into_iter()
            .map(|(e, p)| (e.parse().unwrap(), p))
            .collect()
    }
    fn unique(met: &[(usize, usize)]) -> bool {
        met.iter().collect::<HashSet<_>>().len() == met.len()
    }

    #[test]
    fn everyone_plays_to_one_winner() {
        assert_eq!(order(8), [1, 8, 4, 5, 2, 7, 3, 6]);
        for count in 2..=64 {
            // Single: one loss each but the winner's.
            let (games, met) = play(count, &plan("SINGLE"), favorite);
            assert_eq!(met.len(), count - 1);
            assert_eq!(placed(&games, count), [(1, 1), (2, 2)]);
            // Double: two losses each but the winner's.
            for reset in [false, true] {
                let plan = Plan {
                    reset,
                    ..plan("DOUBLE")
                };
                let (games, met) = play(count, &plan, favorite);
                assert_eq!(met.len(), 2 * count - 2, "{count}");
                let places = placed(&games, count);
                assert_eq!(places.len(), count.min(4), "{count}");
                assert!(places.iter().all(|(e, p)| *e == *p as usize), "{count}");
                // The lower bracket's winner takes the grand final: with a reset, one more match.
                let (_, met) = play(count, &plan, |g| g.stage == "FINAL");
                assert_eq!(met.len(), 2 * count - 2 + usize::from(reset), "{count}");
            }
        }
    }
    #[test]
    fn losers_dont_drop_onto_the_same_opponent() {
        for count in [8, 16, 32, 64] {
            let (games, _) = play(count, &plan("DOUBLE"), favorite);
            let pair = |g: &Game| {
                let (a, b) = (seed(&g.a_entry), seed(&g.b_entry));
                (a.min(b), a.max(b))
            };
            let upper = games.iter().filter(|g| g.stage == "UPPER");
            let met: HashSet<_> = upper.map(pair).collect();
            for g in games.iter().filter(|g| g.stage == "LOWER" && g.round <= 2) {
                assert!(!met.contains(&pair(g)), "{count}: {:?}", pair(g));
            }
        }
    }
    #[test]
    fn third_place_is_played_by_the_semifinal_losers() {
        let third = Plan {
            third: true,
            ..plan("SINGLE")
        };
        let (games, met) = play(8, &third, favorite);
        assert_eq!(met.len(), 8);
        assert_eq!(placed(&games, 8), [(1, 1), (2, 2), (3, 3), (4, 4)]);
        // Three entries: the bye's semifinal has no loser, so the other one is third unplayed.
        let (games, met) = play(3, &third, favorite);
        assert_eq!((met.len(), placed(&games, 3).len()), (2, 3));
    }
    #[test]
    fn swiss_pairs_equal_records() {
        // Sixteen teams, three wins through, three losses out: eight of each, in 33 matches.
        let majors = Plan {
            wins: Some(3),
            ..plan("SWISS")
        };
        for luck in 0..40 {
            let (games, met) = play(16, &majors, |g| match luck {
                0 => favorite(g),
                _ => (g.n * 7 + luck) % 5 < 2,
            });
            assert!(unique(&met), "no rematches");
            assert_eq!(met.len(), 33);
            let lines = table(&games, &field(16));
            assert_eq!(lines.iter().filter(|l| l.wins == 3).count(), 8);
            assert_eq!(lines.iter().filter(|l| l.losses == 3).count(), 8);
            assert!(
                games[..8]
                    .iter()
                    .zip(1..)
                    .all(|(g, n)| { (seed(&g.a_entry), seed(&g.b_entry)) == (n, n + 8) })
            );
            for g in &games {
                let before: Vec<Game> = games
                    .iter()
                    .filter(|x| x.round < g.round)
                    .cloned()
                    .collect();
                let lines = table(&before, &field(16));
                let record = |e: &Option<String>| {
                    let l = lines.iter().find(|l| Some(&l.entry) == e.as_ref()).unwrap();
                    (l.wins, l.losses)
                };
                assert_eq!(record(&g.a_entry), record(&g.b_entry), "match {}", g.n);
            }
        }
        // Any turnout ends, with no rematch while there's still someone new to play.
        for count in 2..=64 {
            play(count, &majors, favorite);
            let rounds = Plan {
                rounds: Some(5),
                ..plan("SWISS")
            };
            let (games, met) = play(count, &rounds, |g| g.n % 3 == 0);
            assert!(count < 12 || unique(&met), "{count}");
            let byes = games.iter().filter_map(|g| match g.b_entry {
                None => g.a_entry.clone(),
                _ => None,
            });
            let byes: Vec<_> = byes.collect();
            let once: HashSet<_> = byes.iter().collect();
            assert_eq!(byes.len(), once.len(), "{count}: one bye each");
        }
    }
    #[test]
    fn round_robin_meets_everyone_once() {
        for count in 2..=16 {
            let (games, met) = play(count, &plan("ROUND_ROBIN"), favorite);
            assert!(unique(&met));
            assert_eq!(met.len(), count * (count - 1) / 2);
            assert_eq!(placed(&games, count)[0], (1, 1));
        }
    }
    #[test]
    fn the_table_feeds_a_playoff() {
        let both = Plan {
            rounds: Some(3),
            playoff: Some("DOUBLE".into()),
            advance: Some(4),
            reset: true,
            ..plan("SWISS")
        };
        let (games, _) = play(10, &both, favorite);
        let playoff: Vec<_> = games.iter().filter(|g| g.stage != "TABLE").collect();
        assert_eq!(playoff.len(), 7);
        let top = table(&games, &field(10));
        assert_eq!(playoff[0].a_entry.as_ref(), Some(&top[0].entry));
        assert_eq!(playoff[0].b_entry.as_ref(), Some(&top[3].entry));
        assert_eq!(placed(&games, 10).len(), 4);
    }
    #[test]
    fn tiebreakers_count_the_opponents() {
        let game = |n, a: &str, b: &str| Game {
            winner_entry: Some(a.into()),
            decided: true,
            a_score: Some(2),
            b_score: Some(0),
            ..table_game(n, 1, 0, a.into(), Some(b.into()))
        };
        // 1 and 2 won once each; 2's win was over 3, who beat 4.
        let games = [game(1, "1", "4"), game(2, "2", "3"), game(3, "3", "4")];
        let lines = table(&games, &field(4));
        let find = |e: &str| lines.iter().find(|l| l.entry == e).unwrap().clone();
        assert_eq!(lines[0].entry, "2");
        assert_eq!((find("2").buchholz, find("2").sonneborn), (1, 1));
        assert_eq!((find("4").buchholz, find("4").sonneborn), (2, 0));
        assert_eq!((find("1").games, find("3").games), (2, 0));
    }
    #[test]
    fn leaving_and_correcting() {
        let plans = [
            plan("SINGLE"),
            plan("DOUBLE"),
            Plan {
                wins: Some(2),
                playoff: Some("SINGLE".into()),
                ..plan("SWISS")
            },
            Plan {
                playoff: Some("SINGLE".into()),
                advance: Some(4),
                ..plan("ROUND_ROBIN")
            },
        ];
        for mut plan in plans {
            (plan.third, plan.reset) = (true, true);
            // Whoever is left when everyone else goes, wins; if everyone goes, nobody does.
            let seeds = field(7);
            let mut games = Vec::new();
            let mut out = HashSet::new();
            advance(&mut games, &plan, &seeds, &out);
            for e in field(6) {
                out.insert(e);
                advance(&mut games, &plan, &seeds, &out);
            }
            assert!(games.iter().all(|g| g.decided));
            assert_eq!(places(&games, &seeds, &out)[0], ("7".into(), 1));
            let mut games = Vec::new();
            advance(&mut games, &plan, &seeds, &HashSet::new());
            let all = seeds.iter().cloned().collect();
            advance(&mut games, &plan, &seeds, &all);
            assert!(games.iter().all(|g| g.decided) && places(&games, &seeds, &all).is_empty());

            // Every correction leads to the same bracket as getting it right the first time.
            for count in 3..=9 {
                let (seeds, none) = (field(count), HashSet::new());
                let mut clean = Vec::new();
                advance(&mut clean, &plan, &seeds, &none);
                for i in ready(&clean).into_iter().map(|n| n as usize - 1) {
                    let a = clean[i].a_entry.clone().unwrap();
                    let b = clean[i].b_entry.clone().unwrap();
                    let mut right = clean.clone();
                    decide(&mut right, i, &b, Some((0, 1)), false, &none);
                    advance(&mut right, &plan, &seeds, &none);
                    let mut fixed = clean.clone();
                    decide(&mut fixed, i, &a, Some((1, 0)), false, &none);
                    advance(&mut fixed, &plan, &seeds, &none);
                    assert!(reopen(&mut fixed, &plan, i), "{count}");
                    decide(&mut fixed, i, &b, Some((0, 1)), false, &none);
                    advance(&mut fixed, &plan, &seeds, &none);
                    assert!(fixed == right, "{} {count} match {i}", plan.format);
                }
            }
        }
        // Not once the next match has been played.
        let double = Plan {
            reset: true,
            ..plan("DOUBLE")
        };
        let (mut games, _) = play(4, &double, |_| false);
        assert!(!reopen(&mut games.clone(), &double, 0));
        let last = games.iter().position(|g| g.stage == "FINAL").unwrap();
        assert!(reopen(&mut games, &double, last), "an unneeded reset goes");
        let swiss = Plan {
            rounds: Some(3),
            ..plan("SWISS")
        };
        let (games, _) = play(8, &swiss, |_| false);
        assert!(!reopen(&mut games.clone(), &swiss, 0));
        assert!(reopen(&mut games.clone(), &swiss, games.len() - 1));
    }
    #[test]
    fn scores_fit_the_match() {
        assert!(valid_score(1, (1, 0)) && valid_score(3, (1, 2)) && valid_score(5, (3, 0)));
        for s in [(1, 1), (3, 1), (2, 2), (1, 0), (2, -1)] {
            assert!(!valid_score(3, s), "{s:?}");
        }
    }
}
