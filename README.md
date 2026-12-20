# Luna Time (`luna-clock`)

A local and world clock, timer, stopwatch and private calendar for the Luna
environment, built on libLuna. The name displayed in the launcher and title bar is **Czas**
(English: **Time**); the binary and App ID remain `luna-clock` / `eu.luna.Clock`
for compatibility with the panel.

```sh
cargo run                       # current day
cargo run -- --date 2026-12-24  # opens the calendar on the chosen day
cargo run -- --tab stopwatch    # jumps straight to the stopwatch page
cargo test --lib
cargo run --bin preview         # screenshots into ../../docs/images/clock-*.png
```

## Features

- **Clock** — large local time (12/24 h, seconds), date, time zone, the nearest
  event of the day, several world clocks (IANA zones with DST).
- **Timer** — any hours/minutes/seconds, presets, start/pause/reset,
  progress bar, notification and sound at the end ("Timer sound" toggle).
- **Stopwatch** — start/pause, laps with split times, reset.
- **Calendar** — month with event and holiday dots, adding/editing/deleting
  events, all-day and timed events, `.ics` import/export.
- **Automatic theme** — dark/light based on the chosen hours; the schedule is also read
  by the Luna shell, so it keeps working after the app is closed.
- **Widget under the bar** — closing the app while a timer/stopwatch is running
  leaves a compact card below the panel; clicking it returns to the right page.
  When the countdown finishes, the widget disappears and a notification is shown.

## Privacy

Events are stored exclusively in
`$XDG_DATA_HOME/luna/clock/events.tsv`, and the state of the active timer in
`active.conf` (both `0600`). Holidays are computed **offline** from
built-in rules — the app makes no network requests and does not
send any data. `.ics` import only reads the specified local file.

The panel works with the app through the same events file: it shows dots
and the selected day's schedule, as well as — based on `clock.conf`/the detected country —
**holidays** (separate dots and a name in the day's schedule) and an **Open calendar** button.

Full description: [`docs/clock.md`](https://github.com/LunaDesktop/monorepo/blob/main/docs/clock.md).

## Screenshots

![Luna Time clock](docs/images/clock-clock.png)

![Timer](docs/images/clock-timer.png)

![Stopwatch](docs/images/clock-stopwatch.png)

![Calendar](docs/images/clock-calendar.png)

![Settings](docs/images/clock-settings.png)

## License

GNU GPL v3.0 or later (`GPL-3.0-or-later`) — full text in [`LICENSE`](LICENSE).
© 2026 Luna Project.
