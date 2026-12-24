//! Battle royale counters read from a recorded segment for MAGNet endgame moments (docs/MAGNET.md
//! "What counts as a moment"): Fortnite's and Warzone's players left and Apex Legends' squads
//! left. CLIP can't read numbers, so each game's digits are matched against 10 digit templates
//! instead.
//!
//! A game's `area` is where its counter can be, as fractions of the game area. It is cut at the
//! stream's own resolution and scaled to 44×18 (the counter's size at 720p). The reader tries each
//! place the last digit can start, matches it against the templates (normalized cross-correlation,
//! so any background and brightness works), then walks left one digit at a time, searching the gap
//! so a narrow 1 fits, until nothing scores like a digit. It keeps the best-scoring number.
//!
//! The templates (`<game>_digits.bin`: 10 × the slot size in little-endian f32, each z-normalized,
//! row-major) are averages of hand-labeled counters from long recordings of each game. Training on
//! half the labels and reading the other half: Fortnite 175 of 181 (5 of the 6 misses read nothing),
//! Apex 191 of 191, Warzone 205 of 232 (its see-through counter fades into bright skies; 12 misses
//! read nothing, and every wrong read dropped a digit, which `Endgame::read` refuses). `Endgame::read`
//! turns reads into moments a lone misread can't fake.
//!
//! League of Legends has no counter but announces its big moments in a banner at the top of the
//! screen. `Banner` matches the banner's text rows against one template per announcement: "Ally
//! super minions now spawning!" shows the moment the streamer's team takes an inhibitor, "Enemy
//! super minions now spawning!" when they lose one. Across 12 hours of footage (7,999 keyframes,
//! every other banner included) the 31 inhibitor banners scored 0.70 or more, apart from one caught
//! mid-fade, and nothing else above 0.32.
use std::ops::Range;

pub struct Counter {
    /// The game, as staff read it.
    pub game: &'static str,
    /// Where the counter can be, as `[x0, y0, x1, y1]` fractions of the game area.
    pub area: [f32; 4],
    /// Counts at or below this are the endgame.
    pub endgame: u32,
    /// What is counted, for the moment's title.
    pub unit: &'static str,
    /// Slot sizes for the HUD scales seen; patches are resampled to the first (the templates').
    sizes: &'static [(usize, usize)],
    /// Where the last digit's slot can start, and its top.
    xs: Range<i32>,
    ys: Range<i32>,
    /// From one digit's slot to the next one left.
    steps: Range<i32>,
    max_digits: usize,
    /// The score a digit after the first needs (Apex's box edge passes for a 1 at lower scores).
    next: f32,
    /// The space right of the number is empty (Fortnite) rather than a label (Apex).
    right_blank: bool,
    templates: &'static [u8],
}

pub const WIDTH: u32 = 44;
pub const HEIGHT: u32 = 18;
const MIN_MATCH: f32 = 0.7;

/// Right-aligned under the kills count, left of the minimap, at two HUD scales.
pub static FORTNITE: Counter = Counter {
    game: "Fortnite",
    area: [1060.0 / 1280.0, 40.0 / 720.0, 1104.0 / 1280.0, 58.0 / 720.0],
    endgame: 10,
    unit: "players",
    sizes: &[(8, 10), (7, 9)],
    xs: 23..34,
    ys: 3..7,
    steps: 6..10,
    max_digits: 3,
    next: MIN_MATCH,
    right_blank: true,
    templates: include_bytes!("fortnite_digits.bin"),
};
/// Right-aligned against the "SQUADS LEFT" label, top right.
pub static APEX: Counter = Counter {
    game: "Apex Legends",
    area: [1030.0 / 1280.0, 35.0 / 720.0, 1074.0 / 1280.0, 53.0 / 720.0],
    endgame: 3,
    unit: "squads",
    sizes: &[(6, 11)],
    xs: 22..33,
    ys: 2..6,
    steps: 5..11,
    max_digits: 2,
    next: 0.88,
    right_blank: false,
    templates: include_bytes!("apex_digits.bin"),
};

/// Centred under the players-left icon, top right; see-through digits with a narrow 1.
pub static WARZONE: Counter = Counter {
    game: "Call of Duty: Warzone",
    area: [1154.0 / 1280.0, 70.0 / 720.0, 1198.0 / 1280.0, 88.0 / 720.0],
    endgame: 10,
    unit: "players",
    sizes: &[(5, 8)],
    xs: 14..32,
    ys: 2..8,
    steps: 4..8,
    max_digits: 3,
    next: MIN_MATCH,
    right_blank: true,
    templates: include_bytes!("warzone_digits.bin"),
};

/// A category name the way the catalog and Steam spell it: any case, no ™ or ®, plain apostrophes.
fn plain(name: &str) -> String {
    name.replace(['™', '®'], "")
        .replace('’', "'")
        .trim()
        .to_lowercase()
}

/// The counter for a stream category, if it has one.
pub fn for_category(name: &str) -> Option<&'static Counter> {
    match plain(name).as_str() {
        "fortnite" => Some(&FORTNITE),
        "apex legends" => Some(&APEX),
        "call of duty: warzone" | "call of duty: warzone 2.0" => Some(&WARZONE),
        _ => None,
    }
}

/// A game's announcement banner.
pub struct Banner {
    /// The banner, as `[x0, y0, x1, y1]` fractions of the game area, read at `width`×`height`.
    pub area: [f32; 4],
    pub width: u32,
    pub height: u32,
    /// The text rows and columns within that crop.
    rows: Range<usize>,
    cols: Range<usize>,
    /// How far sideways the text may sit (a centred line moves with the width of what's in it).
    slide: i32,
    /// Columns of a part that must also match on its own, at the same place: Siege's "1" before
    /// "VS", which the whole line can't tell from a 3.
    part: Option<Range<usize>>,
    whole_min: f32,
    part_min: f32,
    /// Match only the bright text: pixels above this become 1, the rest 0 (small text over a
    /// see-through banner, where the scene behind would swamp a grayscale match).
    text_above: Option<f32>,
    /// The moment title for each template, in the file's order.
    titles: &'static [&'static str],
    /// Per title, z-normalized templates (little-endian f32, row-major): over `rows` × `cols`, then
    /// over `rows` × `part` when there is one.
    templates: &'static [u8],
}

/// "Ally/Enemy super minions now spawning!", top centre: an inhibitor just fell.
pub static LEAGUE: Banner = Banner {
    area: [384.0 / 1280.0, 86.0 / 720.0, 896.0 / 1280.0, 126.0 / 720.0],
    width: 256,
    height: 20,
    rows: 5..16,
    cols: 40..216,
    slide: 0,
    part: None,
    whole_min: 0.55,
    part_min: 0.0,
    text_above: None,
    titles: &["Took an inhibitor", "Lost an inhibitor"],
    templates: include_bytes!("league_banners.bin"),
};
/// Today's League client draws the same banners higher and smaller, and announces Baron: "Ally
/// super minions now spawning!" and "Your team has slain Baron Nashor!". From 4 hours of 2025
/// footage (2,372 keyframes): the 11 inhibitor banners scored 0.48 or more against each other's
/// average, the 2 Baron banners 0.54, and nothing else above 0.36. The losing side's versions never
/// came up in that footage, so they aren't matched in this position yet.
pub static LEAGUE_NOW: Banner = Banner {
    area: [384.0 / 1280.0, 50.0 / 720.0, 896.0 / 1280.0, 90.0 / 720.0],
    width: 256,
    height: 20,
    rows: 3..17,
    cols: 30..226,
    slide: 0,
    part: None,
    whole_min: 0.44,
    part_min: 0.0,
    text_above: Some(150.0),
    titles: &["Took an inhibitor", "Took Baron"],
    templates: include_bytes!("league_banners_now.bin"),
};
/// "1 VS n", upper centre: the streamer's team is down to its last player. Across 3.7 hours of
/// footage (3,212 keyframes) all 13 such banners matched and nothing else did; other "n VS m"
/// banners score at most 0.65 on the "1" alone, the real ones 0.82 or more.
pub static SIEGE: Banner = Banner {
    area: [480.0 / 1280.0, 140.0 / 720.0, 800.0 / 1280.0, 200.0 / 720.0],
    width: 160,
    height: 30,
    rows: 5..27,
    cols: 54..88,
    slide: 4,
    part: Some(54..68),
    whole_min: 0.6,
    part_min: 0.75,
    text_above: None,
    titles: &["Clutch: last one standing"],
    templates: include_bytes!("siege_banner.bin"),
};

static LEAGUE_BANNERS: [&Banner; 2] = [&LEAGUE_NOW, &LEAGUE];
static SIEGE_BANNERS: [&Banner; 1] = [&SIEGE];

/// The banners for a stream category: League's in both positions seen.
pub fn banners_for_category(name: &str) -> &'static [&'static Banner] {
    let name = plain(name);
    if name == "league of legends" {
        &LEAGUE_BANNERS
    } else if name.starts_with("tom clancy's rainbow six siege") {
        &SIEGE_BANNERS
    } else {
        &[]
    }
}

impl Banner {
    /// The moment title when a `width`×`height` RGB crop of `area` shows one of the banners.
    pub fn read(&self, rgb: &[u8]) -> Option<&'static str> {
        let w = self.width as usize;
        if rgb.len() != w * self.height as usize * 3 {
            return None;
        }
        let gray: Vec<f32> = rgb
            .as_chunks::<3>()
            .0
            .iter()
            .map(|p| p.iter().map(|&v| f32::from(v)).sum::<f32>() / 3.0)
            .map(|v| self.text_above.map_or(v, |t| f32::from(u8::from(v > t))))
            .collect();
        // Normalized cross-correlation of `rows` × `cols` moved `dx` sideways against `t`.
        let ncc = |cols: &Range<usize>, dx: i32, t: &[f32]| -> f32 {
            let px: Vec<f32> = self
                .rows
                .clone()
                .flat_map(|r| cols.clone().map(move |c| (r, c as i32 + dx)))
                .map(|(r, c)| {
                    usize::try_from(c)
                        .ok()
                        .filter(|&c| c < w)
                        .map_or(0.0, |c| gray[r * w + c])
                })
                .collect();
            let mean = px.iter().sum::<f32>() / px.len() as f32;
            let sd = std_dev(&px);
            if sd < 1e-3 {
                return 0.0;
            }
            px.iter()
                .zip(t)
                .map(|(v, t)| (v - mean) / sd * t)
                .sum::<f32>()
                / px.len() as f32
        };
        let values: Vec<f32> = self
            .templates
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| f32::from_le_bytes(*b))
            .collect();
        let whole = self.rows.len() * self.cols.len();
        let part = self.part.as_ref().map_or(0, |p| self.rows.len() * p.len());
        values
            .chunks(whole + part)
            .zip(self.titles)
            .filter_map(|(t, title)| {
                let (t_whole, t_part) = t.split_at(whole);
                let (dx, score) = (-self.slide..=self.slide)
                    .map(|dx| (dx, ncc(&self.cols, dx, t_whole)))
                    .max_by(|a, b| a.1.total_cmp(&b.1))?;
                let part_ok = self
                    .part
                    .as_ref()
                    .is_none_or(|p| ncc(p, dx, t_part) >= self.part_min);
                (score >= self.whole_min && part_ok).then_some((*title, score))
            })
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(title, _)| title)
    }
}

/// A top bar of agent portraits that shows only the players still alive, packed toward the
/// centre (VALORANT). A slot holds a portrait when it has a face's detail; an empty slot is the
/// bar's flat tint. Across 2.6 hours of footage, slot detail splits cleanly: empty under 9,
/// portraits 27 and up.
pub struct Roster {
    /// The bar, as `[x0, y0, x1, y1]` fractions of the game area, read at `width`×`height`.
    pub area: [f32; 4],
    pub width: u32,
    pub height: u32,
    /// Slot centres in the crop: the streamer's team, outermost first, then the enemies.
    team: [usize; 5],
    enemies: [usize; 5],
    rows: Range<usize>,
    half: usize,
}
pub static VALORANT: Roster = Roster {
    area: [
        420.0 / 1920.0,
        10.0 / 1080.0,
        1500.0 / 1920.0,
        70.0 / 1080.0,
    ],
    width: 720,
    height: 40,
    team: [31, 73, 118, 161, 205],
    enemies: [513, 556, 600, 643, 686],
    rows: 10..38,
    half: 13,
};
const PORTRAIT_DETAIL: f32 = 18.0;

/// The roster for a stream category, if it has one.
pub fn roster_for_category(name: &str) -> Option<&'static Roster> {
    (plain(name) == "valorant").then_some(&VALORANT)
}

impl Roster {
    /// Enemies alive when a `width`×`height` RGB crop of `area` shows the streamer's team down to
    /// one player (the slot nearest the centre) against at least one enemy.
    pub fn clutch(&self, rgb: &[u8]) -> Option<u32> {
        let w = self.width as usize;
        if rgb.len() != w * self.height as usize * 3 {
            return None;
        }
        let gray = |r: usize, c: usize| {
            rgb[(r * w + c) * 3..][..3]
                .iter()
                .map(|&v| f32::from(v))
                .sum::<f32>()
                / 3.0
        };
        // Mean absolute step between neighbouring pixels across, plus the same down.
        let filled = |cx: usize| {
            let cols = cx - self.half..cx + self.half;
            let (mut across, mut down) = (0.0, 0.0);
            for r in self.rows.clone() {
                for c in cols.clone() {
                    if c + 1 < cols.end {
                        across += (gray(r, c + 1) - gray(r, c)).abs();
                    }
                    if r + 1 < self.rows.end {
                        down += (gray(r + 1, c) - gray(r, c)).abs();
                    }
                }
            }
            let (h, w) = (self.rows.len() as f32, cols.len() as f32);
            across / (h * (w - 1.0)) + down / ((h - 1.0) * w) > PORTRAIT_DETAIL
        };
        let team: Vec<bool> = self.team.iter().map(|&c| filled(c)).collect();
        let enemies = self.enemies.iter().filter(|&&c| filled(c)).count() as u32;
        (team == [false, false, false, false, true] && enemies > 0).then_some(enemies)
    }
}

/// Grayscale crop, row-major.
struct Gray {
    px: Vec<f32>,
    w: usize,
    h: usize,
}
impl Gray {
    /// The `w`×`h` patch at (x, y) resampled to `tw`×`th`; None when it leaves the crop.
    fn patch(
        &self,
        x: i32,
        y: i32,
        (w, h): (usize, usize),
        (tw, th): (usize, usize),
    ) -> Option<Vec<f32>> {
        if x < 0 || y < 0 || x as usize + w > self.w || y as usize + h > self.h {
            return None;
        }
        let (x, y) = (x as usize, y as usize);
        let at = |c: usize, r: usize| self.px[(y + r) * self.w + x + c];
        let mut out = Vec::with_capacity(tw * th);
        for r in 0..th {
            // Bilinear, pixel centres aligned (an exact copy when the sizes match).
            let sy = ((r as f32 + 0.5) * h as f32 / th as f32 - 0.5).clamp(0.0, (h - 1) as f32);
            let (y0, fy) = (sy as usize, sy.fract());
            let y1 = (y0 + 1).min(h - 1);
            for c in 0..tw {
                let sx = ((c as f32 + 0.5) * w as f32 / tw as f32 - 0.5).clamp(0.0, (w - 1) as f32);
                let (x0, fx) = (sx as usize, sx.fract());
                let x1 = (x0 + 1).min(w - 1);
                let top = at(x0, y0) * (1.0 - fx) + at(x1, y0) * fx;
                let bottom = at(x0, y1) * (1.0 - fx) + at(x1, y1) * fx;
                out.push(top * (1.0 - fy) + bottom * fy);
            }
        }
        Some(out)
    }
}

fn std_dev(p: &[f32]) -> f32 {
    let mean = p.iter().sum::<f32>() / p.len() as f32;
    (p.iter().map(|v| (v - mean).powi(2)).sum::<f32>() / p.len() as f32).sqrt()
}

impl Counter {
    fn templates(&self) -> Vec<Vec<f32>> {
        let values: Vec<f32> = self
            .templates
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| f32::from_le_bytes(*b))
            .collect();
        values
            .chunks(values.len() / 10)
            .map(<[f32]>::to_vec)
            .collect()
    }

    /// The count in a `WIDTH`×`HEIGHT` RGB crop of `area`, or None when no counter is readable.
    pub fn read(&self, rgb: &[u8]) -> Option<u32> {
        let (w, h) = (WIDTH as usize, HEIGHT as usize);
        if rgb.len() != w * h * 3 {
            return None;
        }
        let g = Gray {
            px: rgb
                .as_chunks::<3>()
                .0
                .iter()
                .map(|p| p.iter().map(|&v| f32::from(v)).sum::<f32>() / 3.0)
                .collect(),
            w,
            h,
        };
        let templates = self.templates();
        // The closest digit and how well it matches (-1 to 1).
        let best = |p: &[f32]| -> (u32, f32) {
            let mean = p.iter().sum::<f32>() / p.len() as f32;
            let sd = std_dev(p);
            if sd < 1e-3 {
                return (0, 0.0);
            }
            let score = |t: &[f32]| {
                p.iter()
                    .zip(t)
                    .map(|(v, t)| (v - mean) / sd * t)
                    .sum::<f32>()
                    / p.len() as f32
            };
            (0..10u32)
                .map(|d| (d, score(&templates[d as usize])))
                .max_by(|a, b| a.1.total_cmp(&b.1))
                .unwrap_or((0, 0.0))
        };
        let to = self.sizes[0];
        let mut top: Option<(f32, u32)> = None;
        for &size in self.sizes {
            let at = |x: i32, y: i32| g.patch(x, y, size, to);
            for y in self.ys.clone() {
                for x in self.xs.clone() {
                    let Some(last) = at(x, y) else { continue };
                    let (digit, score) = best(&last);
                    let contrast = std_dev(&last);
                    if score < MIN_MATCH || contrast < 15.0 {
                        continue;
                    }
                    if self.right_blank
                        && self.right_taken(&g, x, y, size, contrast, &last, &at, &best)
                    {
                        continue;
                    }
                    let (mut digits, mut scores, mut px) = (vec![digit], vec![score], x);
                    let mut too_long = false;
                    // The best-scoring digit one gap further left, while there is one.
                    while let Some(((d, s), nx, p)) = self
                        .steps
                        .clone()
                        .filter_map(|step| at(px - step, y).map(|p| (best(&p), px - step, p)))
                        .max_by(|a, b| a.0.1.total_cmp(&b.0.1))
                    {
                        if s < self.next || std_dev(&p) < 0.3 * contrast {
                            break;
                        }
                        if digits.len() == self.max_digits {
                            too_long = true;
                            break;
                        }
                        digits.insert(0, d);
                        scores.insert(0, s);
                        px = nx;
                    }
                    if too_long || (digits.len() > 1 && digits[0] == 0) {
                        continue;
                    }
                    let mean = scores.iter().sum::<f32>() / scores.len() as f32;
                    if top.is_none_or(|t| mean > t.0) {
                        top = Some((mean, digits.iter().fold(0, |v, d| v * 10 + d)));
                    }
                }
            }
        }
        top.map(|t| t.1)
    }

    /// Something digit-like, or strokes as bright as the digit, right of a guessed last digit: the
    /// number is longer than the guess.
    #[allow(clippy::too_many_arguments)]
    fn right_taken(
        &self,
        g: &Gray,
        x: i32,
        y: i32,
        (w, h): (usize, usize),
        contrast: f32,
        last: &[f32],
        at: &dyn Fn(i32, i32) -> Option<Vec<f32>>,
        best: &dyn Fn(&[f32]) -> (u32, f32),
    ) -> bool {
        let digit_like = self.steps.clone().any(|step| {
            at(x + step, y).is_some_and(|p| std_dev(&p) > 0.3 * contrast && best(&p).1 >= 0.6)
        });
        let peak = last.iter().copied().fold(0.0, f32::max);
        let (from, to) = (
            (x + w as i32 + 1) as usize,
            ((x + w as i32 + self.steps.end - 1).max(0) as usize).min(g.w),
        );
        let bright = (from..to).any(|c| {
            (y as usize..(y as usize + h).min(g.h))
                .filter(|&r| g.px[r * g.w + c] >= 0.92 * peak)
                .count()
                >= 5
        });
        digit_like || bright
    }
}

/// One recording's recent reads. Within a match the count only falls, so a read counts only when
/// it is at most 8 below the last plausible one; a dropped digit (30 read as 3) never does. A
/// clearly higher read is a new match. A plausible read goes stale after 30 seconds, so a real
/// fall of more than 8 at once (or a long stretch with the map open) costs one read, not the moment.
/// 1 is never a count: the game is over and its win screen covers the counter.
///
/// An endgame is one the count was seen falling into from above `endgame` in the same match, or,
/// when the stream was joined in its endgame, one that holds for a minute. Between matches Warzone
/// counts down from 10 in the counter's place, which falls like an endgame but lasts half a minute.
#[derive(Default)]
pub struct Endgame {
    /// The last plausible count, when it was read, the highest count since this run of plausible
    /// reads began, and when that run began.
    last: Option<(u32, std::time::Instant, u32, std::time::Instant)>,
    /// Plausible reads in that run.
    run: u32,
    /// Since the last `checked`: whether the counter was seen counting down, the time checked, and
    /// when the last check was.
    counted: bool,
    unsaved: std::time::Duration,
    checked_at: Option<std::time::Instant>,
}
impl Endgame {
    /// The count, if this read is a plausible endgame count (`endgame` or fewer).
    pub fn read(&mut self, count: Option<u32>, endgame: u32) -> Option<u32> {
        self.read_at(count, endgame, std::time::Instant::now())
    }
    fn read_at(
        &mut self,
        count: Option<u32>,
        endgame: u32,
        now: std::time::Instant,
    ) -> Option<u32> {
        use std::time::Duration;
        let count = count.filter(|&v| v > 1)?;
        let fresh = self
            .last
            .filter(|(_, at, ..)| now.duration_since(*at) < Duration::from_secs(30));
        match fresh {
            Some((last, _, top, since)) if count + 8 >= last && count <= last + 2 => {
                let top = top.max(count);
                self.last = Some((count, now, top, since));
                self.run += 1;
                // Twenty reads over 90 seconds that fell by 3 or more are a match being played. A
                // match clock read by its seconds falls too, but starts again every minute, and
                // stray digits don't line up for that long.
                // ponytail: a clock read by its minutes, a plain countdown past 90 seconds or a
                // number that wobbles still passes; if an update puts one here, teach it apart.
                self.counted |= self.run >= 20
                    && top - count >= 3
                    && now.duration_since(since) >= Duration::from_secs(90);
                // Joined in the endgame: it has to last a minute and fall, which a painted-on
                // number doesn't.
                let falling = now.duration_since(since) >= Duration::from_secs(60) && count < top;
                (count <= endgame && (top > endgame || falling)).then_some(count)
            }
            // An implausible fall: a misread.
            Some((last, ..)) if count <= last + 2 => None,
            // The first read, a stale one, or a new match: a fresh run that can't be a moment yet.
            _ => {
                self.last = Some((count, now, count, now));
                self.run = 1;
                None
            }
        }
    }
    /// Called with each segment checked. About once a minute: the seconds checked since the last
    /// time, and whether the counter was seen counting down in them.
    pub fn checked(&mut self, now: std::time::Instant) -> Option<(f64, bool)> {
        use std::time::Duration;
        // A longer gap is a break in the stream, not footage.
        let since = self
            .checked_at
            .replace(now)
            .map(|at| now.duration_since(at));
        self.unsaved += since.unwrap_or_default().min(Duration::from_secs(10));
        (self.unsaved >= Duration::from_secs(60)).then(|| {
            (
                std::mem::take(&mut self.unsaved).as_secs_f64(),
                std::mem::take(&mut self.counted),
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A crop with `number` drawn right-aligned from the game's templates on a busy background,
    /// last digit at `x`, digits `step` apart.
    fn crop(game: &Counter, number: Option<u32>, x: usize, y: usize, step: usize) -> Vec<u8> {
        let (w, h) = (WIDTH as usize, HEIGHT as usize);
        let (tw, th) = game.sizes[0];
        let templates = game.templates();
        let mut px: Vec<f32> = (0..w * h)
            .map(|i| 70.0 + ((i * 37) % 23) as f32 + (i % w) as f32)
            .collect();
        if let Some(n) = number {
            for (k, d) in n.to_string().bytes().rev().enumerate() {
                let t = &templates[usize::from(d - b'0')];
                let x0 = x - step * k;
                for r in 0..th {
                    for c in 0..tw {
                        px[(y + r) * w + x0 + c] = (140.0 + 45.0 * t[r * tw + c]).clamp(0.0, 255.0);
                    }
                }
            }
        }
        px.iter().flat_map(|&v| [v as u8; 3]).collect()
    }

    #[test]
    fn the_shipped_templates_parse() {
        for game in [&FORTNITE, &APEX, &WARZONE] {
            let (tw, th) = game.sizes[0];
            assert_eq!(game.templates.len(), 10 * tw * th * 4);
            for t in game.templates() {
                assert!(
                    (std_dev(&t) - 1.0).abs() < 0.01,
                    "templates are z-normalized"
                );
            }
        }
    }

    #[test]
    fn reads_one_to_three_digits_and_nothing_from_a_blank() {
        for n in [2, 7, 10, 12, 38, 64, 99, 100] {
            assert_eq!(
                FORTNITE.read(&crop(&FORTNITE, Some(n), 30, 4, 8)),
                Some(n),
                "Fortnite {n}"
            );
        }
        for n in [2, 3, 9, 14, 20] {
            assert_eq!(
                APEX.read(&crop(&APEX, Some(n), 27, 4, 8)),
                Some(n),
                "Apex {n}"
            );
        }
        for game in [&FORTNITE, &APEX] {
            assert_eq!(game.read(&crop(game, None, 0, 0, 0)), None);
            assert_eq!(game.read(&[0; 10]), None);
        }
    }

    #[test]
    fn categories_with_a_counter() {
        assert!(for_category("Fortnite").is_some_and(|c| c.unit == "players"));
        assert!(for_category("Apex Legends™").is_some_and(|c| c.unit == "squads"));
        assert!(for_category("Apex Legends Mobile").is_none());
        assert!(for_category("Call of Duty: Warzone 2.0").is_some_and(|c| c.unit == "players"));
        assert!(for_category("Call of Duty: Warzone Mobile").is_none());
        assert!(for_category("Call of Duty: Modern Warfare 4").is_none());
        assert_eq!(banners_for_category("League of Legends").len(), 2);
        assert!(banners_for_category("League of Legends: Wild Rift").is_empty());
        assert_eq!(
            banners_for_category("Tom Clancy’s Rainbow Six® Siege X").len(),
            1
        );
        assert!(banners_for_category("Tom Clancy's Rainbow Six Extraction").is_empty());
        assert!(for_category("FORTNITE").is_some(), "any case");
        assert!(roster_for_category("VALORANT").is_some());
        assert!(roster_for_category("Valorant Mobile").is_none());
    }

    #[test]
    fn a_roster_down_to_one_is_a_clutch() {
        let r = &VALORANT;
        let w = r.width as usize;
        // The bar's flat tint, with "portraits" (busy detail) in the given slots.
        let bar = |team: &[usize], enemies: &[usize]| {
            let mut px = vec![90u8; w * r.height as usize];
            for &cx in team
                .iter()
                .map(|&k| &r.team[k])
                .chain(enemies.iter().map(|&k| &r.enemies[k]))
            {
                for row in r.rows.clone() {
                    for c in cx - r.half..cx + r.half {
                        px[row * w + c] = if (row + c) % 2 == 0 { 40 } else { 200 };
                    }
                }
            }
            px.iter().flat_map(|&v| [v; 3]).collect::<Vec<u8>>()
        };
        assert_eq!(r.clutch(&bar(&[4], &[0, 1, 2])), Some(3));
        assert_eq!(r.clutch(&bar(&[4], &[4])), Some(1));
        assert_eq!(r.clutch(&bar(&[3, 4], &[0, 1])), None, "two left");
        assert_eq!(r.clutch(&bar(&[4], &[])), None, "round won");
        assert_eq!(r.clutch(&bar(&[], &[])), None, "no bar");
        assert_eq!(r.clutch(&[0; 9]), None);
    }

    /// Valorant footage: HUD_CROPS a file of RGB crops of `VALORANT.area` at its size, HUD_LABELS a
    /// CSV of `index,value` with the enemies alive in a clutch frame (checked by eye) or nothing.
    #[test]
    #[ignore = "needs local footage crops; run explicitly with --ignored"]
    fn reads_labeled_rosters() {
        let crops = std::fs::read(std::env::var("HUD_CROPS").unwrap()).unwrap();
        let labels = std::fs::read_to_string(std::env::var("HUD_LABELS").unwrap()).unwrap();
        let size = (VALORANT.width * VALORANT.height * 3) as usize;
        let (mut same, mut total) = (0, 0);
        for line in labels.lines().skip(1) {
            let (i, v) = line.split_once(',').unwrap();
            let i: usize = i.parse().unwrap();
            let got = VALORANT.clutch(&crops[i * size..(i + 1) * size]);
            total += 1;
            if got == v.parse().ok() {
                same += 1;
            } else {
                eprintln!("{i}: labeled {v:?}, read {got:?}");
            }
        }
        eprintln!("{same}/{total} read as labeled");
        assert_eq!(same, total);
    }

    #[test]
    fn banners_parse_and_match_only_themselves() {
        for banner in [&LEAGUE_NOW, &LEAGUE, &SIEGE] {
            let whole = banner.rows.len() * banner.cols.len();
            let part = banner
                .part
                .as_ref()
                .map_or(0, |p| banner.rows.len() * p.len());
            assert_eq!(
                banner.templates.len(),
                banner.titles.len() * (whole + part) * 4
            );
            let values: Vec<f32> = banner
                .templates
                .as_chunks::<4>()
                .0
                .iter()
                .map(|b| f32::from_le_bytes(*b))
                .collect();
            let w = banner.width as usize;
            // Each template drawn over a busy background reads as its own title.
            for (t, title) in values.chunks(whole + part).zip(banner.titles) {
                let mut px: Vec<u8> = (0..w * banner.height as usize)
                    .map(|i| (60 + (i * 37) % 41) as u8)
                    .collect();
                for (k, v) in t[..whole].iter().enumerate() {
                    let (r, c) = (
                        banner.rows.start + k / banner.cols.len(),
                        banner.cols.start + k % banner.cols.len(),
                    );
                    px[r * w + c] = (120.0 + 40.0 * v).clamp(0.0, 255.0) as u8;
                }
                let rgb: Vec<u8> = px.iter().flat_map(|&v| [v; 3]).collect();
                assert_eq!(banner.read(&rgb), Some(*title));
            }
            let busy: Vec<u8> = (0..w * banner.height as usize * 3)
                .map(|i| (i * 31 % 251) as u8)
                .collect();
            assert_eq!(banner.read(&busy), None);
            assert_eq!(banner.read(&[0; 9]), None);
        }
    }

    /// Banners in real footage: HUD_GAME is the category, HUD_CROPS a file of RGB crops of the
    /// banner's `area` at its size, HUD_LABELS a CSV of `index,value` with the expected moment
    /// title or nothing. Allows one missed banner (one caught mid-fade) and no false alarms.
    #[test]
    #[ignore = "needs local footage crops; run explicitly with --ignored"]
    fn reads_labeled_banners() {
        // HUD_BANNER picks one of the game's banner positions (0 by default).
        let which: usize = std::env::var("HUD_BANNER").map_or(0, |v| v.parse().unwrap());
        let banner = banners_for_category(&std::env::var("HUD_GAME").unwrap())[which];
        let crops = std::fs::read(std::env::var("HUD_CROPS").unwrap()).unwrap();
        let labels = std::fs::read_to_string(std::env::var("HUD_LABELS").unwrap()).unwrap();
        let size = (banner.width * banner.height * 3) as usize;
        let (mut found, mut banners, mut false_alarms) = (0, 0, 0);
        for line in labels.lines().skip(1) {
            let (i, v) = line.split_once(',').unwrap();
            let i: usize = i.parse().unwrap();
            let expected = (!v.is_empty()).then_some(v);
            let got = banner.read(&crops[i * size..(i + 1) * size]);
            banners += usize::from(expected.is_some());
            found += usize::from(expected.is_some() && got == expected);
            if expected.is_none() && got.is_some() {
                false_alarms += 1;
                eprintln!("{i}: read {got:?} with no banner");
            }
        }
        eprintln!("{found}/{banners} banners read, {false_alarms} false alarms");
        assert_eq!(false_alarms, 0);
        assert!(found + 1 >= banners);
    }

    #[test]
    fn endgame_needs_a_plausible_fall_and_ignores_dropped_digits() {
        use std::time::{Duration, Instant};
        let t0 = Instant::now();
        let at = |s: u64| t0 + Duration::from_secs(s);
        // Seen falling in: 12 -> 9 is a moment at once.
        let mut e = Endgame::default();
        assert_eq!(
            e.read_at(Some(12), 10, at(0)),
            None,
            "the first read only sets the level"
        );
        assert_eq!(e.read_at(Some(9), 10, at(6)), Some(9));
        assert_eq!(
            e.read_at(None, 10, at(12)),
            None,
            "no counter on this frame"
        );
        assert_eq!(e.read_at(Some(7), 10, at(18)), Some(7));
        assert_eq!(
            e.read_at(Some(1), 10, at(24)),
            None,
            "1 is the win screen, never a count"
        );
        assert_eq!(e.read_at(Some(70), 10, at(30)), None, "a new match");
        // Dropped digits never count.
        let mut e = Endgame::default();
        for (s, v) in [(0, 33), (6, 32), (12, 30)] {
            assert_eq!(e.read_at(Some(v), 10, at(s)), None);
        }
        assert_eq!(e.read_at(Some(3), 10, at(18)), None, "30 read as 3");
        assert_eq!(
            e.read_at(Some(3), 10, at(24)),
            None,
            "still 27 below the last plausible read"
        );
        for (s, v) in [(30, 28), (36, 22), (42, 15), (48, 11)] {
            assert_eq!(e.read_at(Some(v), 10, at(s)), None);
        }
        assert_eq!(e.read_at(Some(10), 10, at(54)), Some(10));
        // A between-matches countdown after a stale gap: 8, 6, 5, 2 over half a minute is never one.
        let mut e = Endgame::default();
        assert_eq!(e.read_at(Some(125), 10, at(0)), None);
        for (s, v) in [(40, 8), (46, 6), (52, 5), (58, 5), (70, 2)] {
            assert_eq!(e.read_at(Some(v), 10, at(s)), None, "countdown {v}");
        }
        // A low number that never changes isn't a match.
        let mut e = Endgame::default();
        for s in 0..60 {
            assert_eq!(e.read_at(Some(3), 10, at(s * 10)), None, "painted on");
        }
        // Joined in the endgame: it counts once the low count has held for a minute.
        let mut e = Endgame::default();
        assert_eq!(e.read_at(Some(4), 10, at(0)), None);
        assert_eq!(e.read_at(Some(4), 10, at(20)), None);
        assert_eq!(e.read_at(Some(3), 10, at(40)), None);
        assert_eq!(e.read_at(Some(3), 10, at(60)), Some(3));
        // Apex: 3 squads left after 5 and 4.
        let mut e = Endgame::default();
        for (s, v) in [(0, 5), (6, 4)] {
            e.read_at(Some(v), 3, at(s));
        }
        assert_eq!(
            e.read_at(Some(3), 3, at(12)),
            Some(3),
            "Apex: 3 squads left"
        );
    }

    #[test]
    fn a_counter_works_while_it_is_seen_counting_down() {
        use std::time::{Duration, Instant};
        let t0 = Instant::now();
        // Reads every 2 seconds, as segments arrive; what each minute reports. The first can't
        // count: a match has to last 90 seconds.
        let minutes = |reads: &dyn Fn(u64) -> Option<u32>| {
            let mut e = Endgame::default();
            (0..100)
                .filter_map(|i| {
                    let now = t0 + Duration::from_secs(i * 2);
                    e.read_at(reads(i), 10, now);
                    e.checked(now)
                })
                .collect::<Vec<_>>()
        };
        let is = |counted: [bool; 3]| counted.map(|c| (60.0, c)).to_vec();
        let never = is([false; 3]);
        assert_eq!(
            minutes(&|i| Some(100 - i as u32 / 3)),
            is([false, true, true]),
            "a match"
        );
        assert_eq!(minutes(&|_| None), never, "no counter");
        assert_eq!(minutes(&|_| Some(7)), never, "a number painted on");
        // Every 20 seconds: one run of 10 reads that falls by 9.
        assert_eq!(
            minutes(&|i| (i % 10 == 0).then_some(40 - i as u32 / 10)),
            never,
            "stray digits"
        );
        assert_eq!(
            minutes(&|i| Some(59 - (i as u32 * 2) % 60)),
            never,
            "a match clock's seconds"
        );
        // It counted only in the second minute: the third doesn't inherit it.
        assert_eq!(
            minutes(&|i| (i < 50).then(|| 100 - i as u32)),
            is([false, true, false])
        );
        // A break in the stream isn't footage.
        let mut e = Endgame::default();
        for at in [0, 300, 600, 900, 1200, 1500] {
            assert_eq!(e.checked(t0 + Duration::from_secs(at)), None);
        }
    }

    /// A real MPEG-TS segment through the production crop: HUD_GAME is the category, HUD_SEGMENT
    /// the segment's path, HUD_COUNT the count on its first frame (HUD_TITLE the banner's moment
    /// title, for League).
    #[tokio::test]
    #[ignore = "needs ffmpeg and a local segment; run explicitly with --ignored"]
    async fn reads_a_real_segment() {
        let name = std::env::var("HUD_GAME").unwrap();
        let ts = std::fs::read(std::env::var("HUD_SEGMENT").unwrap()).unwrap();
        if let Some(roster) = roster_for_category(&name) {
            let crop = crate::probe::region(ts, roster.area, roster.width, roster.height)
                .await
                .unwrap();
            let enemies: u32 = std::env::var("HUD_COUNT").unwrap().parse().unwrap();
            assert_eq!(roster.clutch(&crop), Some(enemies));
            return;
        }
        let banners = banners_for_category(&name);
        if !banners.is_empty() {
            let mut read = None;
            for banner in banners {
                let crop =
                    crate::probe::region(ts.clone(), banner.area, banner.width, banner.height)
                        .await
                        .unwrap();
                read = read.or(banner.read(&crop));
            }
            assert_eq!(read, Some(std::env::var("HUD_TITLE").unwrap().as_str()));
            return;
        }
        let game = for_category(&name).unwrap();
        let crop = crate::probe::region(ts, game.area, WIDTH, HEIGHT)
            .await
            .unwrap();
        let count: u32 = std::env::var("HUD_COUNT").unwrap().parse().unwrap();
        assert_eq!(game.read(&crop), Some(count));
    }

    /// Hand-labeled counters from real footage. Not shipped (the footage isn't ours): HUD_GAME is
    /// the category, HUD_CROPS a file of 44×18 RGB crops of its `area`, HUD_LABELS a CSV of
    /// `index,value` (an empty value: no counter on screen).
    #[test]
    #[ignore = "needs local footage crops; run explicitly with --ignored"]
    fn reads_labeled_footage() {
        let game = for_category(&std::env::var("HUD_GAME").unwrap()).unwrap();
        let crops = std::fs::read(std::env::var("HUD_CROPS").unwrap()).unwrap();
        let labels = std::fs::read_to_string(std::env::var("HUD_LABELS").unwrap()).unwrap();
        let size = (WIDTH * HEIGHT * 3) as usize;
        let (mut same, mut total) = (0, 0);
        for line in labels.lines().skip(1) {
            let (i, v) = line.split_once(',').unwrap();
            let i: usize = i.parse().unwrap();
            let expected = v.parse::<u32>().ok();
            let got = game.read(&crops[i * size..(i + 1) * size]);
            total += 1;
            if got == expected {
                same += 1;
            } else {
                eprintln!("{i}: labeled {expected:?}, read {got:?}");
            }
        }
        eprintln!("{same}/{total} read as labeled");
        // Warzone's see-through counter often reads nothing against a bright sky.
        let floor = if std::ptr::eq(game, &WARZONE) {
            0.85
        } else {
            0.95
        };
        assert!(same as f64 >= floor * total as f64);
    }
}
