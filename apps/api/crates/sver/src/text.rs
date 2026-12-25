//! Shared text and link validation for profile content (docs/PROFILES.md, "Identity fields").
use crate::profiles::Fail;
use unicode_normalization::UnicodeNormalization;
use unicode_segmentation::UnicodeSegmentation;

/// Words rejected by the shared profile text filter, matched against a compacted form.
/// The message never names the matched word.
pub(crate) const SLURS: &[&str] = &[
    "nigger",
    "nigga",
    "faggot",
    "kike",
    "chink",
    "tranny",
    "spic",
    "wetback",
    "retard",
    "coon",
    "gook",
    "heilhitler",
    "1488",
];

pub(crate) fn is_emoji(c: char) -> bool {
    matches!(c as u32,
        0x1F000..=0x1FAFF | 0x2600..=0x27BF | 0x2300..=0x23FF | 0x2B00..=0x2BFF | 0x2190..=0x21FF
        | 0x3030 | 0x303D | 0x3297 | 0x3299 | 0x00A9 | 0x00AE | 0x203C | 0x2049 | 0x2122 | 0x2139
        | 0x24C2 | 0x25AA..=0x25FE | 0x2934 | 0x2935 | 0xE0020..=0xE007F)
}
fn is_emoji_component(c: char) -> bool {
    is_emoji(c)
        || matches!(c as u32, 0xFE0F | 0xFE0E | 0x20E3 | 0x1F3FB..=0x1F3FF)
        || c.is_ascii_digit()
        || c == '#'
        || c == '*'
}

/// Bidi controls, zero-width, Hangul fillers and other invisible format characters: never drawn,
/// so they can hide a banned word or a link from a filter, or reorder text on screen. ZWJ (U+200D)
/// is listed too; `clean` still allows it between emoji.
pub fn invisible(c: char) -> bool {
    matches!(c as u32, 0x00AD | 0x034F | 0x061C | 0x115F | 0x1160 | 0x17B4 | 0x17B5 | 0x180E | 0x200B..=0x200F | 0x202A..=0x202E | 0x2060..=0x206F | 0x3164 | 0xFEFF | 0xFFA0 | 0xFFF0..=0xFFF8 | 0x1BCA0..=0x1BCA3 | 0x1D173..=0x1D17A)
}
/// Variation selectors and tag characters: invisible too, but part of emoji (a presentation
/// selector, a subdivision flag's tags), so `clean` allows them only right after an emoji part.
fn selector(c: char) -> bool {
    matches!(c as u32, 0xFE00..=0xFE0F | 0xE0000..=0xE0FFF)
}
/// Letters and marks of scripts whose spelling uses zero-width joiners (Persian, Urdu, Hindi,
/// Sinhala and their neighbors). Filters drop the joiners before comparing (`unmasked`).
fn joins(c: char) -> bool {
    matches!(c as u32, 0x0620..=0x06FF | 0x0750..=0x077F | 0x08A0..=0x08FF | 0x0900..=0x0DFF)
}
/// `text` as filters compare it: compatibility forms folded (fullwidth, ligatures) and every
/// default-ignorable character dropped, so neither can split or disguise a banned word or link.
pub fn unmasked(text: &str) -> String {
    text.nfkc()
        .filter(|&c| !invisible(c) && !selector(c) && !matches!(c as u32, 0x180B..=0x180F))
        .collect()
}

/// A character carrying more than 8 stacked code points (emoji parts aside), such as piled-up
/// combining marks that draw over the lines around them.
pub fn stacked(value: &str) -> bool {
    value.graphemes(true).any(|g| {
        g.chars()
            .filter(|&c| !is_emoji_component(c) && c != '\u{200D}')
            .count()
            > 8
    })
}

/// NFC-normalizes and trims, then rejects control, bidi-override and zero-width characters.
/// ZWJ is allowed only between emoji, ZWJ and ZWNJ between letters of a script that spells with
/// them, variation selectors and tags only after an emoji part. `allow_newlines` keeps `\n` (after normalizing `\r\n`).
pub fn clean(value: &str, field: &'static str, allow_newlines: bool) -> Result<String, Fail> {
    let normalized: String = value.replace("\r\n", "\n").nfc().collect();
    let text = normalized.trim().to_string();
    let chars: Vec<char> = text.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        let code = c as u32;
        if matches!(code, 0x200C | 0x200D)
            && i > 0
            && joins(chars[i - 1])
            && chars.get(i + 1).is_some_and(|&next| joins(next))
        {
            continue;
        }
        let bad = (c.is_control() && !(allow_newlines && c == '\n'))
            || matches!(code, 0x2028 | 0x2029)
            || (invisible(c) && code != 0x200D)
            || (selector(c) && !(i > 0 && is_emoji_component(chars[i - 1])));
        if bad {
            return Err(Fail::field(
                field,
                "Remove hidden or control characters and try again.",
            ));
        }
        if code == 0x200D {
            let before = i.checked_sub(1).map(|j| chars[j]);
            let after = chars.get(i + 1).copied();
            if !(before.is_some_and(is_emoji_component) && after.is_some_and(is_emoji)) {
                return Err(Fail::field(
                    field,
                    "Remove hidden or control characters and try again.",
                ));
            }
        }
    }
    Ok(text)
}

/// Lowercase letters/digits only with common digit substitutions, for filter matching.
pub fn compact(value: &str) -> String {
    value
        .chars()
        .flat_map(char::to_lowercase)
        .filter(|c| c.is_alphanumeric())
        .map(|c| match c {
            '0' => 'o',
            '1' => 'i',
            '3' => 'e',
            '4' => 'a',
            '5' => 's',
            '7' => 't',
            '@' => 'a',
            _ => c,
        })
        .collect()
}

/// The shared filter: the existing abuse list plus the slur list. Never echoes the word.
pub fn filter(value: &str, field: &'static str) -> Result<(), Fail> {
    let value = unmasked(value);
    let plain: String = value
        .chars()
        .flat_map(char::to_lowercase)
        .filter(|c| c.is_alphanumeric())
        .collect();
    let compacted = compact(&value);
    if SLURS
        .iter()
        .chain(crate::reserved::ABUSE.iter())
        .any(|word| compacted.contains(word) || plain.contains(word))
    {
        return Err(Fail::field(field, "Remove the blocked word and try again."));
    }
    Ok(())
}

pub fn count(value: &str) -> usize {
    value.chars().count()
}
fn line_breaks(value: &str) -> usize {
    value.matches('\n').count()
}

/// General plain text: cleaned, length-bounded, filtered. `min` 0 allows empty.
pub fn plain(
    value: &str,
    field: &'static str,
    min: usize,
    max: usize,
    max_breaks: usize,
    filtered: bool,
) -> Result<String, Fail> {
    let text = clean(value, field, max_breaks > 0)?;
    let n = count(&text);
    if n < min || n > max {
        return Err(Fail::field_owned(
            field,
            if min == 0 {
                format!("Use up to {max} characters.")
            } else if min == max {
                format!("Use exactly {max} characters.")
            } else {
                format!("Use {min}-{max} characters.")
            },
        ));
    }
    if line_breaks(&text) > max_breaks {
        return Err(Fail::field_owned(
            field,
            if max_breaks == 0 {
                "Use a single line.".to_string()
            } else {
                format!("Use up to {max_breaks} line breaks.")
            },
        ));
    }
    if filtered {
        filter(&text, field)?;
    }
    Ok(text)
}

/// One line a viewer writes to be shown on someone's stream or in their Studio: plain filtered text
/// without piled-up accent marks, as chat takes.
pub fn viewer_line(value: &str, field: &'static str, max: usize) -> Result<String, Fail> {
    let text = plain(value, field, 1, max, 0, true)?;
    if stacked(&text) {
        return Err(Fail::field(
            field,
            "Remove the stacked accent marks and try again.",
        ));
    }
    Ok(text)
}

/// Staff and brand terms that a display name may not impersonate.
const STAFF_TERMS: &[&str] = &[
    "admin",
    "moderator",
    "staff",
    "support",
    "sver",
    "svertv",
    "official",
];

/// Display name: 1-32 characters, collapsed whitespace, letters/digits in any script plus a
/// small punctuation set, no staff impersonation unless it equals the owner's own username.
pub fn display_name(value: &str, own_username: &str) -> Result<String, Fail> {
    let cleaned = clean(value, "display_name", false)?;
    let collapsed = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    let n = count(&collapsed);
    if !(1..=32).contains(&n) {
        return Err(Fail::field("display_name", "Use 1-32 characters."));
    }
    if !collapsed
        .chars()
        .all(|c| c.is_alphanumeric() || c == ' ' || ".-_'!?&()".contains(c) || c.is_mark())
    {
        return Err(Fail::field(
            "display_name",
            "Use letters, numbers, spaces and . _ - ' ! ? & ( ) only.",
        ));
    }
    let compacted = compact(&collapsed);
    if !compacted.eq_ignore_ascii_case(&own_username.to_ascii_lowercase().replace('_', ""))
        && !collapsed.eq_ignore_ascii_case(own_username)
        && (STAFF_TERMS.contains(&compacted.as_str())
            || ["admin", "moderator", "support", "sverstaff", "sverofficial"]
                .iter()
                .any(|w| compacted.contains(w)))
    {
        return Err(Fail::field(
            "display_name",
            "That display name isn't allowed.",
        ));
    }
    filter(&collapsed, "display_name")?;
    Ok(collapsed)
}
trait Mark {
    fn is_mark(&self) -> bool;
}
impl Mark for char {
    /// Combining marks (needed for scripts such as Devanagari after NFC).
    fn is_mark(&self) -> bool {
        matches!(*self as u32, 0x0300..=0x036F | 0x0483..=0x0489 | 0x0591..=0x05BD | 0x0610..=0x061A | 0x064B..=0x065F | 0x0900..=0x0903 | 0x093A..=0x094F | 0x0E31 | 0x0E34..=0x0E3A | 0x0E47..=0x0E4E | 0x1AB0..=0x1AFF | 0x1DC0..=0x1DFF | 0x20D0..=0x20FF | 0xFE20..=0xFE2F)
    }
}

/// Mood: exactly one emoji grapheme, or empty.
pub fn mood(value: &str) -> Result<String, Fail> {
    let text = clean(value, "mood_emoji", false)?;
    if text.is_empty() {
        return Ok(text);
    }
    let graphemes: Vec<&str> = text.graphemes(true).collect();
    if graphemes.len() != 1
        || !graphemes[0].chars().any(is_emoji)
        || graphemes[0]
            .chars()
            .any(|c| c.is_alphanumeric() && !is_emoji_component(c))
    {
        return Err(Fail::field("mood_emoji", "Choose a single emoji."));
    }
    Ok(text)
}
/// Mood presets offered under the Mood field (decision P2); each must pass `mood`.
pub const MOOD_PRESETS: &[&str] = &[
    "🎮", "🔥", "😎", "🎧", "⚔️", "🛡️", "🏆", "💀", "😴", "🍕", "🎉", "❤️",
];
/// `/users/{17-20 digit snowflake}`: a Discord profile link (decision P5).
fn discord_user_path(path: &str) -> bool {
    path.strip_prefix("/users/")
        .map(|id| id.trim_end_matches('/'))
        .is_some_and(|id| (17..=20).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_digit()))
}
/// The public provider handle kept on an identity, or None when it doesn't fit the pattern.
pub fn provider_handle(provider: &str, value: &str) -> Option<String> {
    let v = value.trim().to_ascii_lowercase();
    let ok = match provider {
        "twitch" => {
            (3..=25).contains(&v.len())
                && v.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        }
        "discord" => {
            (2..=32).contains(&v.len())
                && v.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'.')
        }
        _ => false,
    };
    ok.then_some(v)
}
pub fn valid_mood(value: &str) -> bool {
    mood(value).is_ok_and(|m| m == value)
}

/// Social link platforms and their allowed hosts.
pub const PLATFORMS: &[(&str, &[&str])] = &[
    ("twitch", &["twitch.tv"]),
    ("youtube", &["youtube.com", "youtu.be"]),
    ("kick", &["kick.com"]),
    ("tiktok", &["tiktok.com"]),
    ("instagram", &["instagram.com"]),
    ("x", &["x.com", "twitter.com"]),
    ("bluesky", &["bsky.app"]),
    ("discord", &["discord.gg", "discord.com"]),
    ("facebook", &["facebook.com"]),
    ("patreon", &["patreon.com"]),
    ("kofi", &["ko-fi.com"]),
    ("fourthwall", &["4thwall.com"]),
    ("website", &[]),
];

fn host_matches(host: &str, allowed: &str) -> bool {
    host == allowed || host.ends_with(&format!(".{allowed}"))
}

/// Validates an https URL usable as a Website link (and the base rules for every link).
pub fn website_url(value: &str, field: &'static str) -> Result<String, Fail> {
    let value = value.trim();
    let invalid = || Fail::field(field, "Use a full https:// link.");
    if value.is_empty()
        || value.len() > 2048
        || value.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return Err(invalid());
    }
    let url = url::Url::parse(value).map_err(|_| invalid())?;
    if url.scheme() != "https" || !url.username().is_empty() || url.password().is_some() {
        return Err(invalid());
    }
    let host = match url.host() {
        Some(url::Host::Domain(host)) => host.to_ascii_lowercase(),
        _ => {
            return Err(Fail::field(
                field,
                "Use a link to a website, not an IP address.",
            ));
        }
    };
    if host == "localhost"
        || host.ends_with(".localhost")
        || !host.contains('.')
        || host_matches(&host, "sver.tv")
        || host.ends_with(".local")
        || host.ends_with(".internal")
    {
        return Err(Fail::field(field, "That link isn't allowed."));
    }
    // Normalizing percent-encodes some characters, so check the stored length too.
    let out = url.to_string();
    if out.len() > 2048 {
        return Err(invalid());
    }
    Ok(out)
}

/// Validates a social link for a platform, returning the normalized URL.
pub fn social_link(platform: &str, value: &str) -> Result<String, Fail> {
    let (_, hosts) = PLATFORMS
        .iter()
        .find(|(name, _)| *name == platform)
        .ok_or_else(|| Fail::field("platform", "Choose a supported platform."))?;
    let url = website_url(value, "url")?;
    if hosts.is_empty() {
        return Ok(url);
    }
    let parsed =
        url::Url::parse(&url).map_err(|_| Fail::field("url", "Use a full https:// link."))?;
    let host = parsed.host_str().unwrap_or("").to_ascii_lowercase();
    let ok = match platform {
        "discord" => {
            host_matches(&host, "discord.gg")
                || (host_matches(&host, "discord.com")
                    && (parsed.path().starts_with("/invite/") || discord_user_path(parsed.path())))
        }
        "fourthwall" => host.ends_with(".4thwall.com"),
        _ => hosts.iter().any(|allowed| host_matches(&host, allowed)),
    };
    if !ok {
        return Err(Fail::field("url", "That link doesn't match the platform."));
    }
    Ok(url)
}

/// Markdown-subset bodies (About and Panel blocks): length and character rules only; the web
/// renders the subset without HTML.
pub fn markdown(value: &str, field: &'static str, max: usize) -> Result<String, Fail> {
    plain(value, field, 1, max, 200, true)
}

pub fn contains_url(value: &str) -> bool {
    let lower = value.to_ascii_lowercase();
    lower.contains("http://") || lower.contains("https://") || lower.contains("www.") || {
        // Bare domains such as example.com/path.
        lower.split_whitespace().any(|word| {
            let word = word.trim_matches(|c: char| !c.is_alphanumeric());
            word.split_once('.').is_some_and(|(a, b)| {
                !a.is_empty()
                    && b.len() >= 2
                    && b.chars()
                        .take_while(|c| *c != '/')
                        .all(|c| c.is_ascii_alphabetic() || c == '.')
                    && [
                        "com", "net", "org", "gg", "tv", "io", "co", "ly", "me", "xyz", "app",
                        "dev",
                    ]
                    .iter()
                    .any(|tld| b.starts_with(tld))
            })
        })
    }
}

/// Normalized parts-list name (docs/PROFILES.md, "Setup parts picker"): lowercase, `+` spelled
/// "plus", every other non-alphanumeric character a separator, single spaces. Migration
/// `0011_setup_parts.sql` stores this for the seed list, and a test checks the two agree.
pub fn part_norm(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for c in value.chars().flat_map(char::to_lowercase) {
        if c == '+' {
            out.push_str(" plus ");
        } else if c.is_alphanumeric() {
            out.push(c);
        } else {
            out.push(' ');
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}
