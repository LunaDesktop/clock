//! Przypomnienia o wydarzeniach kalendarza.
//!
//! Logika „które wydarzenia właśnie się zaczynają” jest czysta i testowalna.
//! Wysyłka używa D-Busa (`org.freedesktop.Notifications`), a gdy sesja go nie
//! ma — `notify-send`. Powiadomienie leci z wątku w tle, więc nie blokuje UI.

use std::collections::HashSet;

use crate::store::EventStore;
use crate::time::LocalTime;

/// Pojedyncze przypomnienie do wyświetlenia.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reminder {
    pub event_id: u64,
    pub title: String,
    pub body: String,
}

/// Zwraca wydarzenia, których godzina startu właśnie nadeszła.
///
/// `reminded` trzyma ID już pokazanych wydarzeń, więc w ciągu jednej minuty
/// (a także po ponownym wywołaniu w tej samej sekundzie) nie dublujemy
/// powiadomień. Wydarzenia całodniowe są pomijane.
pub fn due(store: &EventStore, now: &LocalTime, reminded: &mut HashSet<u64>) -> Vec<Reminder> {
    let minute = now.minute_of_day();
    let mut out = Vec::new();
    for event in store.on(now.date) {
        if event.start_minute != Some(minute) {
            continue;
        }
        if !reminded.insert(event.id) {
            continue;
        }
        let body = match event.note.trim() {
            "" => event.start_label(true),
            note => format!("{} — {note}", event.start_label(true)),
        };
        out.push(Reminder {
            event_id: event.id,
            title: event.title.clone(),
            body,
        });
    }
    out
}

/// Wysyła powiadomienie w tle (D-Bus, potem `notify-send` jako fallback).
pub fn send(title: &str, body: &str) {
    let title = title.to_owned();
    let body = body.to_owned();
    let _ = std::thread::Builder::new()
        .name("luna-clock-notify".into())
        .spawn(move || {
            if send_dbus(&title, &body).is_err() {
                let _ = std::process::Command::new("notify-send")
                    .arg("--app-name=Luna Time")
                    .arg(&title)
                    .arg(&body)
                    .status();
            }
        });
}

fn send_dbus(title: &str, body: &str) -> Result<(), String> {
    use std::collections::HashMap;

    use zbus::zvariant::Value;

    let connection = zbus::blocking::Connection::session().map_err(|err| err.to_string())?;
    let actions: Vec<&str> = Vec::new();
    let hints: HashMap<&str, Value<'_>> = HashMap::new();
    connection
        .call_method(
            Some("org.freedesktop.Notifications"),
            "/org/freedesktop/Notifications",
            Some("org.freedesktop.Notifications"),
            "Notify",
            &(
                "Luna Time",
                0u32,
                "appointment-soon",
                title,
                body,
                actions,
                hints,
                6000i32,
            ),
        )
        .map_err(|err| err.to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::time::CivilDate;

    fn local(day: u32, hour: u32, minute: u32) -> LocalTime {
        LocalTime {
            date: CivilDate::from_ymd(2026, 12, day),
            hour,
            minute,
            second: 0,
            weekday: 0,
            offset_seconds: 3600,
            abbr: "CET".to_owned(),
        }
    }

    fn store() -> EventStore {
        let mut store = EventStore::from_text("", None);
        store.add(
            CivilDate::from_ymd(2026, 12, 6),
            Some(10 * 60),
            30,
            "Kawa",
            "z Anią",
        );
        store.add(
            CivilDate::from_ymd(2026, 12, 6),
            Some(10 * 60),
            30,
            "Telefon",
            "",
        );
        store.add(CivilDate::from_ymd(2026, 12, 6), None, 0, "Cały dzień", "");
        store.add(
            CivilDate::from_ymd(2026, 12, 6),
            Some(11 * 60),
            30,
            "Później",
            "",
        );
        store
    }

    #[test]
    fn due_only_matches_the_current_minute() {
        let store = store();
        let mut reminded = HashSet::new();
        let found = due(&store, &local(6, 10, 0), &mut reminded);
        assert_eq!(found.len(), 2);
        assert!(found.iter().any(|r| r.title == "Kawa"));
        assert!(found.iter().any(|r| r.body.contains("z Anią")));

        // Druga sekunda tej samej minuty nie dubluje powiadomień.
        assert!(due(&store, &local(6, 10, 0), &mut reminded).is_empty());
        // Inna minuta i całodniowe nie pasują.
        assert!(due(&store, &local(6, 10, 1), &mut reminded).is_empty());
    }

    #[test]
    fn due_respects_the_date() {
        let store = store();
        let mut reminded = HashSet::new();
        assert!(due(&store, &local(7, 10, 0), &mut reminded).is_empty());
    }
}
