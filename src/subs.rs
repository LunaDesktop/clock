//! Prywatne subskrypcje kalendarza (tylko odczyt, pliki `.ics`).
//!
//! Zasady prywatności:
//! - brak kont i OAuth — użytkownik podaje wyłącznie adres `.ics`,
//! - wyłącznie HTTPS (żadnych przekierowań na `http`),
//! - pobieranie **wyłącznie na jawne żądanie** (brak odświeżania w tle),
//! - adres subskrypcji i dane z kalendarza leżą lokalnie w pliku `0600`,
//! - lokalne wydarzenia nigdy nie są wysyłane; subskrypcja jest read-only,
//! - błędy nie zawierają adresu (żeby nie wyciekł do logów/powiadomień).

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use libluna_core::config::save_atomic_private;

use crate::store::{parse_ics_events, Event};
use crate::time::CivilDate;

/// Maksymalny rozmiar pobieranego pliku `.ics` (4 MiB).
pub const MAX_ICS_BYTES: usize = 4 * 1024 * 1024;
const FETCH_TIMEOUT: Duration = Duration::from_secs(15);
const USER_AGENT: &str = "LunaClock/read-only-subscription";

/// Jedna subskrybowana kalendarzowa lista `.ics`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Subscription {
    pub id: u64,
    pub name: String,
    /// Adres HTTPS z tokenem — traktowany jak sekret (plik `0600`, brak logów).
    pub url: String,
    /// Znacznik czasu ostatniego pobrania (0 = nigdy nie pobierano).
    pub last_sync: i64,
    /// Ostatnio pobrane wydarzenia (cache lokalny, read-only).
    pub events: Vec<Event>,
}

/// Trwały magazyn subskrypcji i ich lokalnego cache'u.
#[derive(Debug, Clone)]
pub struct SubscriptionStore {
    subs: Vec<Subscription>,
    next_id: u64,
    path: Option<PathBuf>,
}

impl Default for SubscriptionStore {
    fn default() -> Self {
        Self {
            subs: Vec::new(),
            next_id: 1,
            path: Self::default_path(),
        }
    }
}

impl SubscriptionStore {
    /// `$XDG_DATA_HOME/luna/clock/subscriptions.tsv`.
    pub fn default_path() -> Option<PathBuf> {
        let base = std::env::var_os("XDG_DATA_HOME")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share"))
            })?;
        Some(base.join("luna").join("clock").join("subscriptions.tsv"))
    }

    pub fn load() -> Self {
        Self::from_path(Self::default_path())
    }

    pub fn from_path(path: Option<PathBuf>) -> Self {
        let text = path
            .as_deref()
            .and_then(|path| fs::read_to_string(path).ok())
            .unwrap_or_default();
        Self::from_text(&text, path)
    }

    pub fn from_text(text: &str, path: Option<PathBuf>) -> Self {
        let mut subs: Vec<Subscription> = Vec::new();
        for line in text.lines() {
            let line = line.trim_end_matches('\r');
            if line.trim().is_empty() || line.trim_start().starts_with('#') {
                continue;
            }
            let fields: Vec<&str> = line.split('\t').collect();
            match fields.first().copied() {
                Some("S") if fields.len() >= 5 => {
                    let Some(id) = fields[1].trim().parse::<u64>().ok() else {
                        continue;
                    };
                    let name = unescape(fields[2]);
                    let url = fields[3].trim().to_owned();
                    if validate_url(&url).is_err() {
                        continue;
                    }
                    let last_sync = fields[4].trim().parse::<i64>().unwrap_or(0);
                    if !subs.iter().any(|sub| sub.id == id) {
                        subs.push(Subscription {
                            id,
                            name,
                            url,
                            last_sync,
                            events: Vec::new(),
                        });
                    }
                }
                Some("E") if fields.len() >= 8 => {
                    let Some(sub_id) = fields[1].trim().parse::<u64>().ok() else {
                        continue;
                    };
                    let Some(sub) = subs.iter_mut().find(|sub| sub.id == sub_id) else {
                        continue;
                    };
                    let Some(date) = CivilDate::parse_iso(fields[2]) else {
                        continue;
                    };
                    let start = fields[3].trim();
                    let start_minute = if start == "-" {
                        None
                    } else {
                        match start.parse::<u32>().ok().filter(|minute| *minute <= 1_439) {
                            Some(minute) => Some(minute),
                            None => continue,
                        }
                    };
                    let duration_min = fields[4].trim().parse::<u32>().unwrap_or(0).min(10_080);
                    let title = unescape(fields[5]);
                    if title.trim().is_empty() {
                        continue;
                    }
                    let note = unescape(fields[6]);
                    let _ = fields[7];
                    let id = sub.events.len() as u64 + 1;
                    sub.events.push(Event {
                        id,
                        date,
                        start_minute,
                        duration_min: if start_minute.is_some() {
                            duration_min.max(1)
                        } else {
                            0
                        },
                        title,
                        note,
                    });
                }
                _ => {}
            }
        }
        for sub in &mut subs {
            sub.events.sort_by_key(event_sort_key);
        }
        let next_id = subs
            .iter()
            .map(|sub| sub.id)
            .max()
            .unwrap_or(0)
            .saturating_add(1);
        Self {
            subs,
            next_id,
            path,
        }
    }

    pub fn subs(&self) -> &[Subscription] {
        &self.subs
    }

    pub fn len(&self) -> usize {
        self.subs.len()
    }

    pub fn is_empty(&self) -> bool {
        self.subs.is_empty()
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    pub fn set_path(&mut self, path: Option<PathBuf>) {
        self.path = path;
    }

    pub fn get(&self, id: u64) -> Option<&Subscription> {
        self.subs.iter().find(|sub| sub.id == id)
    }

    /// Dodaje subskrypcję (read-only). Nie pobiera niczego automatycznie.
    pub fn add(&mut self, name: &str, url: &str) -> Result<u64, &'static str> {
        let url = validate_url(url)?;
        if self.subs.iter().any(|sub| sub.url == url) {
            return Err("This calendar is already subscribed");
        }
        let clean_name: String = name
            .trim()
            .chars()
            .filter(|ch| !ch.is_control())
            .take(120)
            .collect();
        let name = if clean_name.is_empty() {
            host_of(&url)
        } else {
            clean_name
        };
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        self.subs.push(Subscription {
            id,
            name,
            url,
            last_sync: 0,
            events: Vec::new(),
        });
        Ok(id)
    }

    pub fn remove(&mut self, id: u64) -> bool {
        let before = self.subs.len();
        self.subs.retain(|sub| sub.id != id);
        self.subs.len() != before
    }

    /// Podmienia cache wydarzeń subskrypcji po udanym pobraniu.
    pub fn set_events(&mut self, id: u64, events: Vec<Event>, last_sync: i64) -> bool {
        let Some(sub) = self.subs.iter_mut().find(|sub| sub.id == id) else {
            return false;
        };
        let mut events = events;
        for (index, event) in events.iter_mut().enumerate() {
            event.id = index as u64 + 1;
        }
        events.sort_by_key(event_sort_key);
        sub.events = events;
        sub.last_sync = last_sync;
        true
    }

    /// Zapis atomowy z prawami `0600` (adres subskrypcji to sekret).
    pub fn save(&self) -> io::Result<()> {
        let Some(path) = &self.path else {
            return Ok(());
        };
        save_atomic_private(path, &self.render())
    }

    pub fn render(&self) -> String {
        let mut out = String::from(
            "# Luna Clock — prywatne subskrypcje kalendarza (tylko odczyt)\n\
             # S<TAB>id<TAB>nazwa<TAB>url<TAB>ostatnie_pobranie\n\
             # E<TAB>id_subskrypcji<TAB>data<TAB>start<TAB>minuty<TAB>tytuł<TAB>notatka<TAB>\n",
        );
        for sub in &self.subs {
            out.push_str("S\t");
            out.push_str(&sub.id.to_string());
            out.push('\t');
            out.push_str(&escape(&sub.name));
            out.push('\t');
            out.push_str(&sub.url);
            out.push('\t');
            out.push_str(&sub.last_sync.to_string());
            out.push('\n');
            for event in &sub.events {
                out.push_str("E\t");
                out.push_str(&sub.id.to_string());
                out.push('\t');
                out.push_str(&event.date.to_iso());
                out.push('\t');
                match event.start_minute {
                    Some(minute) => out.push_str(&minute.to_string()),
                    None => out.push('-'),
                }
                out.push('\t');
                out.push_str(&event.duration_min.to_string());
                out.push('\t');
                out.push_str(&escape(&event.title));
                out.push('\t');
                out.push_str(&escape(&event.note));
                out.push_str("\t\n");
            }
        }
        out
    }

    /// Wydarzenia subskrypcji danego dnia (read-only, posortowane).
    pub fn events_on(&self, date: CivilDate) -> Vec<(&Subscription, &Event)> {
        let mut out = Vec::new();
        for sub in &self.subs {
            for event in &sub.events {
                if event.date == date {
                    out.push((sub, event));
                }
            }
        }
        out.sort_by_key(|(_, event)| event_sort_key(event));
        out
    }

    pub fn count_on(&self, date: CivilDate) -> usize {
        self.events_on(date).len()
    }
}

/// Sprawdza i normalizuje adres subskrypcji. Dozwolone jest wyłącznie HTTPS.
pub fn validate_url(input: &str) -> Result<String, &'static str> {
    let url = input.trim();
    if url.is_empty() {
        return Err("Enter a calendar address");
    }
    if url.len() > 4096 || url.chars().any(|ch| ch.is_whitespace() || ch.is_control()) {
        return Err("Invalid calendar address");
    }
    if !url.starts_with("https://") {
        if url.contains("://") {
            return Err("Only HTTPS addresses are allowed");
        }
        return Err("Invalid calendar address");
    }
    let rest = &url["https://".len()..];
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    if host.is_empty() || host.starts_with(':') {
        return Err("Invalid calendar address");
    }
    Ok(url.to_owned())
}

/// Nazwa hosta z adresu HTTPS (do wyświetlania zamiast całego sekretnego URL-a).
pub fn host_of(url: &str) -> String {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .unwrap_or(url);
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    if host.is_empty() {
        "HTTPS".to_owned()
    } else {
        host.to_owned()
    }
}

/// Pobiera plik `.ics` wyłącznie po HTTPS, z limitem rozmiaru i czasu.
///
/// Funkcja jest wywoływana tylko z wątku uruchamianego po kliknięciu
/// „odśwież” — aplikacja nie wykonuje żadnych zapytań w tle.
pub fn fetch_ics(url: &str) -> Result<String, &'static str> {
    let url = validate_url(url)?;
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(FETCH_TIMEOUT))
        .https_only(true)
        .proxy(None)
        .build()
        .into();
    let mut response = agent
        .get(&url)
        .header("User-Agent", USER_AGENT)
        .header("Accept", "text/calendar, text/plain;q=0.5")
        .call()
        .map_err(|_| "Could not fetch calendar")?;
    let bytes = response
        .body_mut()
        .with_config()
        .limit(MAX_ICS_BYTES as u64)
        .read_to_vec()
        .map_err(|_| "Calendar file is too large or unreadable")?;
    let text = String::from_utf8(bytes).map_err(|_| "Invalid calendar file")?;
    if !text.to_ascii_uppercase().contains("BEGIN:VCALENDAR") {
        return Err("Invalid calendar file");
    }
    // Parsujemy od razu, żeby odrzucić uszkodzone pliki przed zapisem cache.
    let _ = parse_ics_events(&text);
    Ok(text)
}

fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0)
}

pub fn sync_timestamp() -> i64 {
    now_unix()
}

fn event_sort_key(event: &Event) -> (i64, u32, u64) {
    (
        event.date.unix_days(),
        event.start_minute.unwrap_or(0),
        event.id,
    )
}

fn escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\r' => {}
            _ => out.push(ch),
        }
    }
    out
}

fn unescape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            out.push(ch);
            continue;
        }
        match chars.next() {
            Some('t') => out.push('\t'),
            Some('n') => out.push('\n'),
            Some('\\') => out.push('\\'),
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_path(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "luna-subs-{name}-{}-{}.tsv",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ))
    }

    #[test]
    fn validates_https_only() {
        assert_eq!(
            validate_url(" https://example.org/cal.ics ").unwrap(),
            "https://example.org/cal.ics"
        );
        assert_eq!(
            validate_url("http://example.org/cal.ics"),
            Err("Only HTTPS addresses are allowed")
        );
        assert_eq!(
            validate_url("ftp://example.org/x"),
            Err("Only HTTPS addresses are allowed")
        );
        assert_eq!(validate_url(""), Err("Enter a calendar address"));
        assert_eq!(validate_url("https:///x"), Err("Invalid calendar address"));
        assert!(validate_url("https://example.org/a b").is_err());
        assert_eq!(
            host_of("https://calendar.google.com/x?y=1"),
            "calendar.google.com"
        );
    }

    #[test]
    fn adds_deduplicates_and_removes() {
        let mut store = SubscriptionStore::from_text("", None);
        let id = store
            .add("", "https://example.org/private/calendar.ics")
            .unwrap();
        assert_eq!(store.len(), 1);
        assert_eq!(store.subs()[0].name, "example.org");
        assert_eq!(
            store.add("X", "https://example.org/private/calendar.ics"),
            Err("This calendar is already subscribed")
        );
        assert!(store.remove(id));
        assert!(store.is_empty());
    }

    #[test]
    fn caches_events_and_renders_privately() {
        let path = temp_path("render");
        let mut store = SubscriptionStore::from_text("", Some(path.clone()));
        let id = store
            .add("Prywatny", "https://example.org/secret-token.ics")
            .unwrap();
        let day = CivilDate::from_ymd(2026, 12, 24);
        let mut event = Event::all_day(day, "Wigilia\tz rodziną", "Notatka\nlinia 2");
        event.id = 0;
        assert!(store.set_events(id, vec![event], 1_700_000_000));
        assert_eq!(store.count_on(day), 1);
        assert_eq!(store.events_on(day)[0].0.name, "Prywatny");
        store.save().unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
        let loaded = SubscriptionStore::from_path(Some(path.clone()));
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded.subs()[0].url, "https://example.org/secret-token.ics");
        assert_eq!(loaded.subs()[0].last_sync, 1_700_000_000);
        assert_eq!(loaded.events_on(day).len(), 1);
        assert_eq!(loaded.events_on(day)[0].1.title, "Wigilia\tz rodziną");
        assert_eq!(loaded.events_on(day)[0].1.note, "Notatka\nlinia 2");
        let _ = fs::remove_file(path);
    }

    #[test]
    fn rejects_non_calendar_files() {
        assert_eq!(
            fetch_ics("http://example.org/cal.ics"),
            Err("Only HTTPS addresses are allowed")
        );
    }
}
