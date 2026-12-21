//! Rysowanie i obsługa zdarzeń interfejsu.

use std::time::Duration;

use libluna_core::style::weight;
use libluna_core::{
    ButtonState, Color, Event, Insets, KeyEvent, Point, PointerButton, Rect, Size, Theme,
    WindowEvent,
};
use libluna_i18n::LunaI18n;
use libluna_render::{Scene, TextLayout};
use libluna_widgets::{
    centered_modal, clipboard_command, hover_fill, paint_close_button, paint_inner_surface,
    paint_modal_card, Button, ButtonVariant, ControlsSide, Entry, HeaderBar, IconButton, IconName,
    IconTile, MenuButton, PaintCtx, SectionHeading, Switch, TextClipboardCommand, Toolbar,
    ToolbarState, ViewSwitcher, WindowControl,
};

use crate::app::{
    format_stopwatch, format_timer, Action, App, DateChoice, FormField, MenuState, PickerKind, Tab,
    TimerUnit,
};
use crate::holidays;
use crate::prefs::zone_city;
use crate::time::{month_name_key, weekday_short_key, CivilDate, DateFormat};

// Keysyms XKB.
const KEY_ESCAPE: u32 = 0xff1b;
const KEY_ENTER: u32 = 0xff0d;
const KEY_KP_ENTER: u32 = 0xff8d;
const KEY_TAB: u32 = 0xff09;
const KEY_BACKSPACE: u32 = 0xff08;
const KEY_DELETE: u32 = 0xffff;
const KEY_HOME: u32 = 0xff50;
const KEY_LEFT: u32 = 0xff51;
const KEY_UP: u32 = 0xff52;
const KEY_RIGHT: u32 = 0xff53;
const KEY_DOWN: u32 = 0xff54;
const KEY_END: u32 = 0xff57;
const KEY_SPACE: u32 = 0x20;
const KEY_F1: u32 = 0xffbe;

/// Wspólny układ okna: pasek tytułu z zakładkami i treść pod nim.
#[derive(Debug, Clone, Copy)]
struct Chrome {
    header: Rect,
    /// Obszar paska tytułu oddany paskowi narzędzi (bez kontrolek okna).
    toolbar: Rect,
    menu: Rect,
    tabs: Rect,
    content: Rect,
}

fn clock_toolbar(app: &App) -> Toolbar {
    Toolbar::new().icon(IconName::Clock).title(app.tr("Time"))
}

fn chrome(app: &App, size: Size, theme: &Theme, text: &dyn TextLayout) -> Chrome {
    let header = Rect::from_xywh(0.0, 0.0, size.width, theme.metrics.headerbar.height);
    let available = HeaderBar::new()
        .controls(ControlsSide::Right)
        .controls_layout(header, theme)
        .content;
    let toolbar = clock_toolbar(app);
    let tb = toolbar.layout(available, theme, text);
    let menu_h = MenuButton::burger()
        .width(text, theme)
        .clamp(26.0, (header.height() - 8.0).max(26.0));
    let menu = Rect::from_xywh(
        available.right() - menu_h,
        header.center().y - menu_h / 2.0,
        menu_h,
        menu_h,
    );

    // Zostawiamy pigułce tytułu miejsce po lewej, a przełącznik stron wyrównujemy
    // w pozostałej części paska (jak AdwViewSwitcher w headerbarze).
    let title_end = tb.pill.right() + 12.0;
    let free = (menu.x() - 8.0 - title_end).max(0.0);
    let tabs_w = free.min(560.0);
    let tabs = Rect::from_xywh(
        title_end + (free - tabs_w) / 2.0,
        header.center().y - 15.0,
        tabs_w,
        30.0,
    );

    let top = header.bottom() + 16.0;
    let content = Rect::from_xywh(
        24.0,
        top,
        (size.width - 48.0).max(0.0),
        (size.height - top - 16.0).max(0.0),
    );
    Chrome {
        header,
        toolbar: available,
        menu,
        tabs,
        content,
    }
}

/// Prostokąt przycisku menu w pasku tytułu (dla podglądów headless).
pub fn menu_anchor(app: &App, size: Size, theme: &Theme, text: &dyn TextLayout) -> Rect {
    chrome(app, size, theme, text).menu
}

fn paint_card(ctx: &mut PaintCtx, rect: Rect) {
    let theme = *ctx.theme;
    libluna_widgets::paint_glass_card(ctx, rect, theme.radius.large);
}

fn push_hit(hits: &mut Vec<(Action, Rect)>, action: Action, rect: Rect) {
    hits.push((action, rect));
}

fn hit(app: &mut App, action: Action, rect: Rect) {
    push_hit(&mut app.hits, action, rect);
}

fn is_hovered(app: &App, rect: Rect) -> bool {
    app.pointer.is_some_and(|point| rect.contains(point))
}

fn paint_button_state(
    ctx: &mut PaintCtx,
    rect: Rect,
    label: &str,
    variant: ButtonVariant,
    hovered: bool,
) {
    let mut button = Button::new(label).variant(variant);
    button.set_hovered(hovered);
    button.paint(ctx, rect);
}

fn paint_button(ctx: &mut PaintCtx, app: &App, rect: Rect, label: &str, variant: ButtonVariant) {
    paint_button_state(ctx, rect, label, variant, is_hovered(app, rect));
}

fn paint_small_button(ctx: &mut PaintCtx, app: &App, rect: Rect, label: &str) {
    paint_button(ctx, app, rect, label, ButtonVariant::Flat);
}

fn paint_icon_button_state(ctx: &mut PaintCtx, rect: Rect, icon: IconName, hovered: bool) {
    let mut button = IconButton::new(icon);
    button.set_hovered(hovered);
    button.paint(ctx, rect);
}

fn paint_icon_button(ctx: &mut PaintCtx, app: &App, rect: Rect, icon: IconName) {
    paint_icon_button_state(ctx, rect, icon, is_hovered(app, rect));
}

fn paint_section(ctx: &mut PaintCtx, rect: Rect, title: &str) {
    SectionHeading::new(title).paint(ctx, rect);
}

fn paint_small_button_state(ctx: &mut PaintCtx, rect: Rect, label: &str, hovered: bool) {
    paint_button_state(ctx, rect, label, ButtonVariant::Flat, hovered);
}

fn paint_switch(ctx: &mut PaintCtx, app: &App, rect: Rect, on: bool) {
    let mut switch = Switch::new(on);
    switch.set_hovered(is_hovered(app, rect));
    switch.paint(ctx, rect);
}

fn caption(ctx: &mut PaintCtx, x: f64, cy: f64, text: &str, color: Color) {
    let theme = ctx.theme;
    ctx.label_left(
        x,
        cy,
        text,
        theme.typography.caption.size,
        weight::NORMAL,
        color,
    );
}

fn ellipsize(ctx: &PaintCtx, text: &str, width: f64, size: f64, font_weight: u16) -> String {
    if width <= 0.0 {
        return String::new();
    }
    if ctx.measure(text, size, font_weight) <= width {
        return text.to_owned();
    }
    let mut out = String::new();
    for ch in text.chars() {
        let candidate = format!("{out}{ch}…");
        if ctx.measure(&candidate, size, font_weight) > width {
            break;
        }
        out.push(ch);
    }
    out.push('…');
    out
}

fn wrap_lines(ctx: &PaintCtx, text: &str, width: f64, size: f64) -> Vec<String> {
    let mut lines = Vec::new();
    let mut current = String::new();
    for word in text.split_whitespace() {
        let candidate = if current.is_empty() {
            word.to_owned()
        } else {
            format!("{current} {word}")
        };
        if !current.is_empty() && ctx.measure(&candidate, size, weight::NORMAL) > width {
            lines.push(current);
            current = word.to_owned();
        } else {
            current = candidate;
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    lines
}

fn paint_wrapped(
    ctx: &mut PaintCtx,
    x: f64,
    top: f64,
    width: f64,
    text: &str,
    size: f64,
    color: Color,
    line_height: f64,
) -> f64 {
    let lines = wrap_lines(ctx, text, width, size);
    let mut y = top;
    for line in lines {
        ctx.label_left(x, y, &line, size, weight::NORMAL, color);
        y += line_height;
    }
    y
}

fn format_date(format: DateFormat, date: CivilDate, weekday: bool, i18n: &LunaI18n) -> String {
    if weekday {
        format.full(date, i18n)
    } else {
        format.date(date, i18n)
    }
}

fn format_month(app: &App, year: i32, month: u32) -> String {
    format!("{} {}", app.tr(month_name_key(month)), year)
}

fn duration_label(minutes: u32) -> String {
    if minutes >= 60 && minutes % 60 == 0 {
        format!("{} h", minutes / 60)
    } else if minutes > 60 {
        format!("{} h {} min", minutes / 60, minutes % 60)
    } else {
        format!("{minutes} min")
    }
}

fn status_label(app: &App) -> String {
    if app.timer.finished {
        app.tr("Finished")
    } else if app.timer.running {
        app.tr("Running")
    } else if app.timer.remaining() < app.timer.duration {
        app.tr("Paused")
    } else {
        app.tr("Ready")
    }
}

/// Rysuje całą klatkę i zbiera regiony kliknięć.
pub fn paint(app: &mut App, scene: &mut Scene, size: Size, theme: &Theme, text: &dyn TextLayout) {
    app.hits.clear();
    app.modal_rect = None;

    let layout = chrome(app, size, theme, text);
    let mut ctx = PaintCtx::new(scene, theme, text);

    ctx.scene
        .fill_rect(Rect::from_size(size), theme.colors.window_bg);

    HeaderBar::new().controls(ControlsSide::Right).paint(
        &mut ctx,
        layout.header,
        app.controls_hover,
    );
    let toolbar = clock_toolbar(app);
    toolbar.paint(&mut ctx, layout.toolbar, ToolbarState::pointer(app.pointer));
    paint_menu_button(app, &mut ctx, layout.menu);

    paint_tabs(app, &mut ctx, layout.tabs);
    paint_page(app, &mut ctx, layout.content);

    if let Some(state) = &mut app.menu {
        state.anchor = layout.menu;
    }
    if let Some(state) = &app.menu {
        let panel = menu_panel(state, size, theme, text);
        state.menu.paint(&mut ctx, panel);
    }
    if let Some(state) = &app.date_menu {
        let panel = date_menu_panel(state, size, theme, text);
        state.menu.paint(&mut ctx, panel);
    }

    if app.form.is_some() {
        app.hits.clear();
        paint_form(app, &mut ctx, size);
    } else if app.picker.is_some() {
        app.hits.clear();
        paint_picker(app, &mut ctx, size);
    } else if app.importer.is_some() {
        app.hits.clear();
        paint_importer(app, &mut ctx, size);
    } else if app.about_open {
        app.hits.clear();
        paint_about(app, &mut ctx, size);
    } else if app.shortcuts_open {
        app.hits.clear();
        paint_shortcuts(app, &mut ctx, size);
    }

    app.toast.paint(&mut ctx, size);
}

fn paint_menu_button(app: &App, ctx: &mut PaintCtx, rect: Rect) {
    let mut button = MenuButton::burger();
    button.set_open(app.menu.is_some());
    button.set_hovered(is_hovered(app, rect));
    button.paint(ctx, rect);
}

fn menu_panel(state: &MenuState, size: Size, theme: &Theme, text: &dyn TextLayout) -> Rect {
    let width = state.menu.width(text, theme);
    state
        .menu
        .place(state.anchor, width, Rect::from_size(size), theme)
}

fn date_menu_panel(
    state: &crate::app::DateMenuState,
    size: Size,
    theme: &Theme,
    text: &dyn TextLayout,
) -> Rect {
    let width = state.menu.width(text, theme);
    state
        .menu
        .place(state.anchor, width, Rect::from_size(size), theme)
}

fn paint_tabs(app: &mut App, ctx: &mut PaintCtx, rect: Rect) {
    let labels: Vec<String> = Tab::ALL.iter().map(|tab| app.tr(tab.title_key())).collect();
    let mut switcher = ViewSwitcher::new(labels);
    switcher.set_selected(app.tab.index());
    if let Some(point) = app.pointer {
        switcher.set_hovered(switcher.index_at(rect, point));
    }
    switcher.paint(ctx, rect);
    for (index, segment) in switcher.segments(rect).into_iter().enumerate() {
        hit(app, Action::Tab(Tab::from_index(index)), segment);
    }
}

fn paint_page(app: &mut App, ctx: &mut PaintCtx, area: Rect) {
    match app.tab {
        Tab::Clock => paint_clock(app, ctx, area),
        Tab::Timer => paint_timer(app, ctx, area),
        Tab::Stopwatch => paint_stopwatch(app, ctx, area),
        Tab::Calendar => paint_calendar(app, ctx, area),
        Tab::Settings => paint_settings(app, ctx, area),
    }
}

// ── Zegar ──

fn paint_clock(app: &mut App, ctx: &mut PaintCtx, area: Rect) {
    let gap = 16.0;
    let wide = area.width() >= 760.0;
    let (local, world) = if wide {
        let left_w = (area.width() * 0.46).floor();
        (
            Rect::from_xywh(area.x(), area.y(), left_w, area.height()),
            Rect::from_xywh(
                area.x() + left_w + gap,
                area.y(),
                area.width() - left_w - gap,
                area.height(),
            ),
        )
    } else {
        let top_h = (area.height() * 0.49).floor();
        (
            Rect::from_xywh(area.x(), area.y(), area.width(), top_h),
            Rect::from_xywh(
                area.x(),
                area.y() + top_h + gap,
                area.width(),
                area.height() - top_h - gap,
            ),
        )
    };

    paint_card(ctx, local);
    paint_card(ctx, world);

    let theme = *ctx.theme;
    let tile = Rect::from_xywh(local.x() + 20.0, local.y() + 18.0, 32.0, 32.0);
    IconTile::new(IconName::Clock).accent().paint(ctx, tile);
    ctx.label_left(
        tile.right() + 12.0,
        tile.center().y,
        &app.tr("Local time"),
        theme.typography.body.size,
        weight::MEDIUM,
        theme.colors.text,
    );

    let time = app
        .now
        .format_clock(app.prefs.use_24h, app.prefs.show_seconds);
    let mut size = (local.width() * 0.21).clamp(42.0, 88.0);
    while ctx.measure(&time, size, weight::BOLD) > local.width() - 48.0 && size > 30.0 {
        size -= 2.0;
    }
    ctx.label_center(
        local.center().x,
        local.y() + local.height() * 0.38,
        &time,
        size,
        weight::BOLD,
        theme.colors.text,
    );
    ctx.label_center(
        local.center().x,
        local.y() + local.height() * 0.38 + size * 0.72,
        &format_date(
            app.prefs.date_format,
            app.now.date,
            true,
            &app.i18n().borrow(),
        ),
        theme.typography.body.size,
        weight::NORMAL,
        theme.colors.text,
    );

    let zone = if app.now.abbr.is_empty() {
        app.now.offset_label()
    } else {
        format!("{} · {}", app.now.abbr, app.now.offset_label())
    };
    let zone_w = (ctx.measure(&zone, theme.typography.caption.size, weight::MEDIUM) + 28.0)
        .min((local.width() - 32.0).max(60.0));
    let zone_pill = Rect::from_xywh(
        local.center().x - zone_w / 2.0,
        local.bottom() - 92.0,
        zone_w,
        28.0,
    );
    paint_inner_surface(ctx, zone_pill, theme.radius.medium);
    ctx.label_center(
        zone_pill.center().x,
        zone_pill.center().y,
        &zone,
        theme.typography.caption.size,
        weight::MEDIUM,
        theme.colors.dim_text,
    );

    // Najbliższe wydarzenie z kalendarza — spójne z zakładką Kalendarz.
    let events = app.events_on(app.now.date);
    let next = events
        .iter()
        .find(|event| {
            event
                .start_minute
                .is_some_and(|minute| minute >= app.now.minute_of_day())
        })
        .or_else(|| events.first());
    let next_text = match next {
        Some(event) => match event.start_minute {
            Some(_) => format!(
                "{} {} · {}",
                app.tr("Next"),
                event.start_label(app.prefs.use_24h),
                event.title
            ),
            None => format!("{} · {}", app.tr("All day"), event.title),
        },
        None => app.tr("No events today").to_owned(),
    };
    let next_w = (ctx.measure(&next_text, theme.typography.caption.size, weight::NORMAL) + 32.0)
        .min((local.width() - 32.0).max(80.0));
    let next_pill = Rect::from_xywh(
        local.center().x - next_w / 2.0,
        local.bottom() - 54.0,
        next_w,
        36.0,
    );
    paint_inner_surface(ctx, next_pill, theme.radius.medium);
    ctx.label_center(
        next_pill.center().x,
        next_pill.center().y,
        &ellipsize(
            ctx,
            &next_text,
            next_w - 20.0,
            theme.typography.caption.size,
            weight::NORMAL,
        ),
        theme.typography.caption.size,
        weight::NORMAL,
        theme.colors.dim_text,
    );

    paint_world_clocks(app, ctx, world);
}

fn paint_world_clocks(app: &mut App, ctx: &mut PaintCtx, card: Rect) {
    let theme = *ctx.theme;
    let pad = 20.0;
    let row_h = 58.0;
    let add_h = 36.0;
    paint_section(
        ctx,
        Rect::from_xywh(
            card.x() + pad,
            card.y() + 14.0,
            card.width() - pad * 2.0,
            36.0,
        ),
        &app.tr("World clocks"),
    );
    let list_top = card.y() + 60.0;
    let list_bottom = card.bottom() - pad - add_h - 10.0;
    let max_rows = (((list_bottom - list_top) / row_h).floor() as usize).max(0);

    if app.zone_times.is_empty() {
        caption(
            ctx,
            card.x() + pad + 4.0,
            list_top + 14.0,
            &app.tr("Add a time zone to see it here."),
            theme.colors.dim_text,
        );
    }

    let zone_times = app.zone_times.clone();
    for (index, (zone, time)) in zone_times.iter().take(max_rows).enumerate() {
        let row = Rect::from_xywh(
            card.x() + pad,
            list_top + index as f64 * row_h,
            card.width() - pad * 2.0,
            row_h - 6.0,
        );
        paint_inner_surface(ctx, row, theme.radius.medium);
        if is_hovered(app, row) {
            ctx.scene
                .fill_rounded_rect(row, theme.radius.medium, hover_fill(&theme));
        }
        ctx.label_left(
            row.x() + 12.0,
            row.y() + row.height() * 0.34,
            &zone_city(zone),
            theme.typography.body.size,
            weight::MEDIUM,
            theme.colors.text,
        );
        ctx.label_left_fit(
            row.x() + 12.0,
            row.y() + row.height() * 0.72,
            &format!("{} · {}", zone, time.offset_label()),
            theme.typography.caption.size,
            weight::NORMAL,
            theme.colors.dim_text,
            (row.width() - 130.0).max(0.0),
        );
        ctx.label_right(
            row.right() - 46.0,
            row.center().y,
            &time.format_clock(app.prefs.use_24h, false),
            theme.typography.heading.size,
            weight::MEDIUM,
            theme.colors.text,
        );
        let remove = Rect::from_xywh(row.right() - 38.0, row.center().y - 13.0, 26.0, 26.0);
        paint_icon_button(ctx, app, remove, IconName::Close);
        hit(app, Action::RemoveZone(index), remove);
    }

    if app.zone_times.len() > max_rows && max_rows > 0 {
        caption(
            ctx,
            card.x() + pad,
            list_bottom,
            &format!(
                "{} +{}",
                app.tr("More time zones"),
                app.zone_times.len() - max_rows
            ),
            theme.colors.dim_text,
        );
    }

    let add = Rect::from_xywh(
        card.x() + pad,
        card.bottom() - pad - add_h,
        card.width() - pad * 2.0,
        add_h,
    );
    paint_button(
        ctx,
        app,
        add,
        &app.tr("Add time zone"),
        ButtonVariant::Suggested,
    );
    hit(app, Action::AddZone, add);
}

// ── Minutnik ──

fn paint_timer(app: &mut App, ctx: &mut PaintCtx, area: Rect) {
    let theme = *ctx.theme;
    let card_w = area.width().min(640.0);
    let card_h = area.height().min(520.0);
    let card = Rect::from_xywh(
        area.center().x - card_w / 2.0,
        area.y() + (area.height() - card_h).max(0.0) / 2.0,
        card_w,
        card_h,
    );
    paint_card(ctx, card);

    let tile = Rect::from_xywh(card.x() + 24.0, card.y() + 20.0, 36.0, 36.0);
    IconTile::new(IconName::Clock).accent().paint(ctx, tile);
    ctx.label_left(
        tile.right() + 12.0,
        tile.center().y,
        &app.tr("Timer"),
        theme.typography.heading.size,
        weight::BOLD,
        theme.colors.text,
    );

    let display = Rect::from_xywh(card.x() + 24.0, card.y() + 68.0, card.width() - 48.0, 160.0);
    paint_inner_surface(ctx, display, theme.radius.medium);
    let remaining = app.timer.remaining();
    let time = format_timer(remaining);
    let big = if app.timer.finished {
        theme.colors.accent
    } else {
        theme.colors.text
    };
    ctx.label_center(
        display.center().x,
        display.y() + 64.0,
        &time,
        68.0,
        weight::BOLD,
        big,
    );
    ctx.label_center(
        display.center().x,
        display.y() + 104.0,
        &status_label(app),
        theme.typography.body.size,
        weight::MEDIUM,
        theme.colors.dim_text,
    );

    // Pasek postępu.
    let bar = Rect::from_xywh(
        display.x() + 24.0,
        display.bottom() - 26.0,
        display.width() - 48.0,
        8.0,
    );
    ctx.scene
        .fill_rounded_rect(bar, 4.0, theme.colors.dim_text.with_alpha(0.22));
    let progress = app.timer.progress().clamp(0.0, 1.0);
    if progress > 0.0 {
        ctx.scene.fill_rounded_rect(
            Rect::from_xywh(bar.x(), bar.y(), bar.width() * progress, bar.height()),
            4.0,
            theme.colors.accent,
        );
    }

    caption(
        ctx,
        card.x() + 26.0,
        display.bottom() + 18.0,
        &app.tr("Quick presets (minutes)"),
        theme.colors.dim_text,
    );
    let presets = [1u32, 3, 5, 10, 15, 25, 30, 60];
    let gap = 6.0;
    let preset_w =
        (card.width() - 48.0 - gap * (presets.len() as f64 - 1.0)) / presets.len() as f64;
    let presets_top = display.bottom() + 30.0;
    for (index, minutes) in presets.iter().enumerate() {
        let rect = Rect::from_xywh(
            card.x() + 24.0 + index as f64 * (preset_w + gap),
            presets_top,
            preset_w,
            30.0,
        );
        paint_button(
            ctx,
            app,
            rect,
            &minutes.to_string(),
            if app.timer.duration == Duration::from_secs(*minutes as u64 * 60) {
                ButtonVariant::Suggested
            } else {
                ButtonVariant::Default
            },
        );
        hit(app, Action::TimerPreset(*minutes), rect);
    }

    let units_surface = Rect::from_xywh(
        card.x() + 24.0,
        presets_top + 30.0 + 14.0,
        card.width() - 48.0,
        80.0,
    );
    paint_inner_surface(ctx, units_surface, theme.radius.medium);
    let units = [
        (TimerUnit::Hours, "Hours", remaining.as_secs() / 3600),
        (
            TimerUnit::Minutes,
            "Minutes",
            (remaining.as_secs() % 3600) / 60,
        ),
        (TimerUnit::Seconds, "Seconds", remaining.as_secs() % 60),
    ];
    let group_w = units_surface.width() / 3.0;
    for (index, (unit, label, value)) in units.iter().enumerate() {
        let gx = units_surface.x() + index as f64 * group_w;
        if index > 0 {
            ctx.scene.fill_rect(
                Rect::from_xywh(
                    gx,
                    units_surface.y() + 12.0,
                    1.0,
                    units_surface.height() - 24.0,
                ),
                theme.colors.border.scale_alpha(0.6),
            );
        }
        let minus = Rect::from_xywh(gx + 12.0, units_surface.y() + 10.0, 30.0, 30.0);
        let plus = Rect::from_xywh(
            gx + group_w - 12.0 - 30.0,
            units_surface.y() + 10.0,
            30.0,
            30.0,
        );
        paint_small_button(ctx, app, minus, "−");
        paint_small_button(ctx, app, plus, "+");
        hit(app, Action::TimerUnit(*unit, -1), minus);
        hit(app, Action::TimerUnit(*unit, 1), plus);
        ctx.label_center(
            gx + group_w / 2.0,
            units_surface.y() + 25.0,
            &format!("{value:02}"),
            26.0,
            weight::BOLD,
            theme.colors.text,
        );
        ctx.label_center(
            gx + group_w / 2.0,
            units_surface.y() + 58.0,
            &app.tr(label),
            theme.typography.caption.size,
            weight::NORMAL,
            theme.colors.dim_text,
        );
    }

    let button_h = 40.0;
    let start_y = card.bottom() - 24.0 - button_h;
    let sound_row = Rect::from_xywh(
        card.x() + 24.0,
        start_y - 12.0 - 44.0,
        card.width() - 48.0,
        44.0,
    );
    paint_inner_surface(ctx, sound_row, theme.radius.medium);
    paint_switch_row(
        app,
        ctx,
        sound_row.x() + 12.0,
        sound_row.center().y - theme.metrics.switch.height / 2.0,
        sound_row.width() - 24.0,
        &app.tr("Timer sound"),
        app.prefs.timer_sound,
        Action::TimerSound,
        theme,
    );

    let start_w = 160.0;
    let reset_w = 110.0;
    let total = start_w + 10.0 + reset_w;
    let start = Rect::from_xywh(card.center().x - total / 2.0, start_y, start_w, button_h);
    let reset = Rect::from_xywh(start.right() + 10.0, start.y(), reset_w, button_h);
    let start_label = if app.timer.running {
        app.tr("Pause")
    } else if app.timer.finished {
        app.tr("Restart")
    } else {
        app.tr("Start")
    };
    paint_button(ctx, app, start, &start_label, ButtonVariant::Suggested);
    paint_button(ctx, app, reset, &app.tr("Reset"), ButtonVariant::Flat);
    hit(app, Action::TimerToggle, start);
    hit(app, Action::TimerReset, reset);
}

// ── Stoper ──

fn paint_stopwatch(app: &mut App, ctx: &mut PaintCtx, area: Rect) {
    let theme = *ctx.theme;
    let card_w = area.width().min(640.0);
    let card_h = area.height().min(480.0);
    let card = Rect::from_xywh(
        area.center().x - card_w / 2.0,
        area.y() + (area.height() - card_h).max(0.0) / 2.0,
        card_w,
        card_h,
    );
    paint_card(ctx, card);
    let tile = Rect::from_xywh(card.x() + 24.0, card.y() + 20.0, 36.0, 36.0);
    IconTile::new(IconName::Clock).accent().paint(ctx, tile);
    ctx.label_left(
        tile.right() + 12.0,
        tile.center().y,
        &app.tr("Stopwatch"),
        theme.typography.heading.size,
        weight::BOLD,
        theme.colors.text,
    );

    let display = Rect::from_xywh(card.x() + 24.0, card.y() + 68.0, card.width() - 48.0, 140.0);
    paint_inner_surface(ctx, display, theme.radius.medium);
    let elapsed = app.stopwatch.elapsed();
    let time = format_stopwatch(elapsed);
    ctx.label_center(
        display.center().x,
        display.y() + 58.0,
        &time,
        62.0,
        weight::BOLD,
        theme.colors.text,
    );
    let watch_status = if app.stopwatch.running {
        app.tr("Running")
    } else if app.stopwatch.is_empty() {
        app.tr("Ready")
    } else {
        app.tr("Paused")
    };
    ctx.label_center(
        display.center().x,
        display.y() + 104.0,
        &watch_status,
        theme.typography.body.size,
        weight::MEDIUM,
        theme.colors.dim_text,
    );

    let gap = 10.0;
    let button_h = 38.0;
    let button_w = (card.width() - 48.0 - gap * 2.0) / 3.0;
    let y = display.bottom() + 20.0;
    let start = Rect::from_xywh(card.x() + 24.0, y, button_w, button_h);
    let lap = Rect::from_xywh(start.right() + gap, y, button_w, button_h);
    let reset = Rect::from_xywh(lap.right() + gap, y, button_w, button_h);
    let start_label = if app.stopwatch.running {
        app.tr("Pause")
    } else {
        app.tr("Start")
    };
    paint_button(ctx, app, start, &start_label, ButtonVariant::Suggested);
    paint_button(ctx, app, lap, &app.tr("Lap"), ButtonVariant::Flat);
    paint_button(ctx, app, reset, &app.tr("Reset"), ButtonVariant::Flat);
    hit(app, Action::WatchToggle, start);
    hit(app, Action::WatchLap, lap);
    hit(app, Action::WatchReset, reset);

    let list_surface = Rect::from_xywh(
        card.x() + 24.0,
        y + button_h + 16.0,
        card.width() - 48.0,
        ((card.bottom() - 20.0) - (y + button_h + 16.0)).max(0.0),
    );
    if list_surface.height() <= 8.0 {
        return;
    }
    paint_inner_surface(ctx, list_surface, theme.radius.medium);
    let list_top = list_surface.y() + 8.0;
    let row_h = 32.0;
    let max_rows = ((list_surface.height() - 16.0) / row_h).floor() as usize;
    if app.stopwatch.laps.is_empty() {
        ctx.label_center(
            list_surface.center().x,
            list_surface.center().y,
            &app.tr("Press Lap to record a split."),
            theme.typography.caption.size,
            weight::NORMAL,
            theme.colors.dim_text,
        );
        return;
    }
    let total_laps = app.stopwatch.laps.len();
    for (index, lap) in app.stopwatch.laps.iter().rev().take(max_rows).enumerate() {
        let row = Rect::from_xywh(
            list_surface.x() + 6.0,
            list_top + index as f64 * row_h,
            list_surface.width() - 12.0,
            row_h - 2.0,
        );
        if index % 2 == 0 || is_hovered(app, row) {
            ctx.scene.fill_rounded_rect(
                row,
                theme.radius.small,
                if is_hovered(app, row) {
                    hover_fill(&theme)
                } else {
                    theme.colors.shade.scale_alpha(0.55)
                },
            );
        }
        ctx.label_left(
            row.x() + 10.0,
            row.center().y,
            &format!("{} {}", app.tr("Lap"), total_laps - index),
            theme.typography.caption.size,
            weight::MEDIUM,
            theme.colors.dim_text,
        );
        ctx.label_right(
            row.right() - 10.0,
            row.center().y,
            &format!(
                "{}   +{}",
                format_stopwatch(lap.total),
                format_stopwatch(lap.delta)
            ),
            theme.typography.caption.size,
            weight::NORMAL,
            theme.colors.text,
        );
    }
}

// ── Kalendarz ──

fn paint_calendar(app: &mut App, ctx: &mut PaintCtx, area: Rect) {
    let gap = 16.0;
    let wide = area.width() >= 780.0;
    let (month_card, details) = if wide {
        let left_w = (area.width() * 0.58).floor();
        (
            Rect::from_xywh(area.x(), area.y(), left_w, area.height()),
            Rect::from_xywh(
                area.x() + left_w + gap,
                area.y(),
                area.width() - left_w - gap,
                area.height(),
            ),
        )
    } else {
        let top_h = (area.height() * 0.56).floor();
        (
            Rect::from_xywh(area.x(), area.y(), area.width(), top_h),
            Rect::from_xywh(
                area.x(),
                area.y() + top_h + gap,
                area.width(),
                area.height() - top_h - gap,
            ),
        )
    };

    paint_card(ctx, month_card);
    paint_card(ctx, details);
    let theme = *ctx.theme;

    // Nagłówek miesiąca: ikona + ‹ Miesiąc Rok [Dziś] ›
    let header_y = month_card.y() + 18.0;
    let nav = 32.0;
    let tile = Rect::from_xywh(month_card.x() + 16.0, header_y, 32.0, 32.0);
    IconTile::new(IconName::Clock).accent().paint(ctx, tile);
    let prev = Rect::from_xywh(tile.right() + 10.0, header_y, nav, nav);
    let next = Rect::from_xywh(month_card.right() - 16.0 - nav, header_y, nav, nav);
    let today_w = 70.0;
    let today = Rect::from_xywh(next.x() - 8.0 - today_w, header_y, today_w, nav);
    paint_icon_button(ctx, app, prev, IconName::ChevronLeft);
    paint_icon_button(ctx, app, next, IconName::ChevronRight);
    paint_button(ctx, app, today, &app.tr("Today"), ButtonVariant::Flat);
    hit(app, Action::MonthPrev, prev);
    hit(app, Action::MonthNext, next);
    hit(app, Action::Today, today);

    let month = format_month(app, app.calendar.year(), app.calendar.month());
    ctx.label_left_fit(
        prev.right() + 10.0,
        header_y + nav / 2.0,
        &month,
        theme.typography.heading.size,
        weight::BOLD,
        theme.colors.text,
        (today.x() - prev.right() - 22.0).max(0.0),
    );

    let cal_surface = Rect::from_xywh(
        month_card.x() + 16.0,
        header_y + nav + 12.0,
        month_card.width() - 32.0,
        month_card.height() - (header_y - month_card.y()) - nav - 12.0 - 14.0,
    );
    paint_inner_surface(ctx, cal_surface, theme.radius.medium);
    let title_h = app.calendar.title_height(&theme);
    let cal_rect = Rect::from_xywh(
        cal_surface.x(),
        cal_surface.y() - title_h,
        cal_surface.width(),
        cal_surface.height() + title_h,
    );
    let weekdays: Vec<String> = (0..7).map(|day| app.tr(weekday_short_key(day))).collect();
    app.calendar.paint(ctx, cal_rect, "", &weekdays);

    // Kropki wydarzeń i świąt + dzisiejszy pierścień.
    let holiday_dates = if app.prefs.show_holidays {
        app.holiday_dates(app.calendar.year(), app.calendar.month())
    } else {
        Vec::new()
    };
    for day in 1..=app.calendar.days_in_month() {
        let date = CivilDate::from_ymd(app.calendar.year(), app.calendar.month(), day);
        let cell = app.calendar.day_rect(cal_rect, &theme, day);
        if date == app.now.date && app.calendar.selected() != day {
            ctx.scene.stroke_rounded_rect(
                cell.deflate(Insets::splat(5.0)),
                theme.radius.small,
                1.5,
                theme.colors.accent.scale_alpha(0.55),
            );
        }
        let selected = app.calendar.selected() == day;
        let mut dots = Vec::new();
        if app.events.count_on(date) > 0 {
            dots.push(if selected {
                theme.colors.accent_fg
            } else {
                theme.colors.accent
            });
        }
        if holiday_dates.contains(&date) {
            dots.push(theme.colors.warning);
        }
        let start_x = cell.center().x - (dots.len() as f64 - 1.0) * 3.5;
        for (index, color) in dots.into_iter().enumerate() {
            ctx.scene.fill_circle(
                Point::new(start_x + index as f64 * 7.0, cell.bottom() - 6.0),
                2.2,
                color,
            );
        }
        hit(app, Action::Day(day), cell);
    }

    paint_day_details(app, ctx, details);
}

fn paint_day_details(app: &mut App, ctx: &mut PaintCtx, card: Rect) {
    let theme = *ctx.theme;
    let pad = 20.0;
    let date = app.selected_date;
    let tile = Rect::from_xywh(card.x() + pad, card.y() + 16.0, 32.0, 32.0);
    IconTile::new(IconName::Clock).accent().paint(ctx, tile);
    let date_text = format_date(app.prefs.date_format, date, true, &app.i18n().borrow());
    ctx.label_left_fit(
        tile.right() + 12.0,
        tile.center().y,
        &date_text,
        theme.typography.heading.size,
        weight::BOLD,
        theme.colors.text,
        (card.width() - pad * 2.0 - 44.0).max(0.0),
    );
    let mut y = card.y() + 62.0;

    let holidays = app.holidays_for(date);
    if !holidays.is_empty() {
        let surface = Rect::from_xywh(
            card.x() + pad,
            y,
            card.width() - pad * 2.0,
            30.0 + holidays.len() as f64 * 22.0 + 6.0,
        );
        paint_inner_surface(ctx, surface, theme.radius.medium);
        caption(
            ctx,
            surface.x() + 12.0,
            surface.y() + 15.0,
            &app.tr("Holidays"),
            theme.colors.warning,
        );
        let mut hy = surface.y() + 36.0;
        for name in holidays {
            ctx.scene.fill_circle(
                Point::new(surface.x() + 18.0, hy),
                3.0,
                theme.colors.warning,
            );
            ctx.label_left(
                surface.x() + 28.0,
                hy,
                &app.tr(name),
                theme.typography.body.size,
                weight::NORMAL,
                theme.colors.text,
            );
            hy += 22.0;
        }
        y = surface.bottom() + 12.0;
    }

    let add_h = 38.0;
    let add = Rect::from_xywh(
        card.x() + pad,
        card.bottom() - pad - add_h,
        card.width() - pad * 2.0,
        add_h,
    );
    let list_bottom = add.y() - 12.0;

    paint_section(
        ctx,
        Rect::from_xywh(card.x() + pad, y, card.width() - pad * 2.0, 30.0),
        &app.tr("Events"),
    );
    y += 34.0;

    let events: Vec<crate::store::Event> = app.events_on(date).into_iter().cloned().collect();
    if events.is_empty() {
        let empty = Rect::from_xywh(card.x() + pad, y, card.width() - pad * 2.0, 52.0);
        paint_inner_surface(ctx, empty, theme.radius.medium);
        ctx.label_center(
            empty.center().x,
            empty.center().y,
            &app.tr("No events for this day."),
            theme.typography.body.size,
            weight::NORMAL,
            theme.colors.dim_text,
        );
    } else {
        let row_h = 52.0;
        let max_rows = (((list_bottom - y) / row_h).floor() as usize).max(0);
        for (index, event) in events.iter().take(max_rows).enumerate() {
            let row = Rect::from_xywh(
                card.x() + pad,
                y + index as f64 * row_h,
                card.width() - pad * 2.0,
                row_h - 6.0,
            );
            paint_inner_surface(ctx, row, theme.radius.medium);
            if is_hovered(app, row) {
                ctx.scene
                    .fill_rounded_rect(row, theme.radius.medium, hover_fill(&theme));
            }
            let time_text = match event.start_minute {
                Some(_) => event.start_label(app.prefs.use_24h),
                None => app.tr("All day"),
            };
            let time_width = ctx.measure(&time_text, theme.typography.caption.size, weight::MEDIUM);
            let title_x = row.x() + 12.0 + time_width.max(28.0) + 12.0;
            let title_w = (row.right() - 42.0 - title_x).max(0.0);
            ctx.label_left(
                row.x() + 12.0,
                row.y() + row.height() * 0.34,
                &time_text,
                theme.typography.caption.size,
                weight::MEDIUM,
                theme.colors.accent,
            );
            ctx.label_left_fit(
                title_x,
                row.y() + row.height() * 0.34,
                &event.title,
                theme.typography.body.size,
                weight::MEDIUM,
                theme.colors.text,
                title_w,
            );
            if !event.note.is_empty() {
                ctx.label_left_fit(
                    title_x,
                    row.y() + row.height() * 0.74,
                    &event.note,
                    theme.typography.caption.size,
                    weight::NORMAL,
                    theme.colors.dim_text,
                    title_w,
                );
            }
            let remove = Rect::from_xywh(row.right() - 38.0, row.center().y - 13.0, 26.0, 26.0);
            paint_icon_button(ctx, app, remove, IconName::Close);
            hit(app, Action::DeleteEvent(event.id), remove);
            hit(app, Action::EditEvent(event.id), row);
        }
        if events.len() > max_rows && max_rows > 0 {
            caption(
                ctx,
                card.x() + pad,
                list_bottom - 8.0,
                &format!("{} +{}", app.tr("More events"), events.len() - max_rows),
                theme.colors.dim_text,
            );
        }
    }

    paint_button(
        ctx,
        app,
        add,
        &app.tr("Add event"),
        ButtonVariant::Suggested,
    );
    hit(app, Action::NewEvent, add);
}

// ── Ustawienia ──

fn paint_settings(app: &mut App, ctx: &mut PaintCtx, area: Rect) {
    let gap = 16.0;
    let col_w = (area.width() - gap) / 2.0;
    let left = Rect::from_xywh(area.x(), area.y(), col_w, area.height());
    let right = Rect::from_xywh(
        area.x() + col_w + gap,
        area.y(),
        area.width() - col_w - gap,
        area.height(),
    );

    let appearance_h = (left.height() * 0.48).min(290.0);
    let clock_h = 148.0;
    let appearance = Rect::from_xywh(left.x(), left.y(), left.width(), appearance_h);
    let clock = Rect::from_xywh(left.x(), appearance.bottom() + 12.0, left.width(), clock_h);
    let privacy = Rect::from_xywh(
        left.x(),
        clock.bottom() + 12.0,
        left.width(),
        (left.bottom() - clock.bottom() - 12.0).max(0.0),
    );
    let calendar = right;

    paint_card(ctx, appearance);
    paint_card(ctx, clock);
    paint_card(ctx, privacy);
    paint_card(ctx, calendar);

    let theme = *ctx.theme;
    let pad = 20.0;

    // Wygląd.
    paint_section(
        ctx,
        Rect::from_xywh(
            appearance.x() + pad,
            appearance.y() + 10.0,
            appearance.width() - pad * 2.0,
            36.0,
        ),
        &app.tr("Appearance"),
    );
    let appearance_surface = Rect::from_xywh(
        appearance.x() + pad,
        appearance.y() + 52.0,
        appearance.width() - pad * 2.0,
        (appearance.height() - 52.0 - 56.0).max(0.0),
    );
    paint_inner_surface(ctx, appearance_surface, theme.radius.medium);
    let auto_row = Rect::from_xywh(
        appearance_surface.x() + 12.0,
        appearance_surface.y() + 8.0,
        appearance_surface.width() - 24.0,
        36.0,
    );
    ctx.label_left(
        auto_row.x(),
        auto_row.center().y,
        &app.tr("Automatic theme"),
        theme.typography.body.size,
        weight::MEDIUM,
        theme.colors.text,
    );
    let switch = Rect::from_xywh(
        auto_row.right() - theme.metrics.switch.width,
        auto_row.center().y - theme.metrics.switch.height / 2.0,
        theme.metrics.switch.width,
        theme.metrics.switch.height,
    );
    paint_switch(ctx, app, switch, app.prefs.auto_theme);
    hit(app, Action::AutoTheme, switch);

    let desc_end = paint_wrapped(
        ctx,
        appearance_surface.x() + 12.0,
        auto_row.bottom() + 12.0,
        appearance_surface.width() - 24.0,
        &app.tr("Switches the system appearance at fixed hours. Works when Luna is set to Auto."),
        theme.typography.caption.size,
        theme.colors.dim_text,
        15.0,
    );
    let dark_y = desc_end - 6.0;
    ctx.scene.fill_rect(
        Rect::from_xywh(
            appearance_surface.x() + 12.0,
            dark_y + 36.0,
            appearance_surface.width() - 24.0,
            1.0,
        ),
        theme.colors.border.scale_alpha(0.55),
    );
    paint_hour_row(
        app,
        ctx,
        appearance_surface.x() + 12.0,
        dark_y,
        appearance_surface.width() - 24.0,
        &app.tr("Dark theme from"),
        app.prefs.dark_hour,
        Action::DarkHour(-1),
        Action::DarkHour(1),
        theme,
    );
    paint_hour_row(
        app,
        ctx,
        appearance_surface.x() + 12.0,
        dark_y + 40.0,
        appearance_surface.width() - 24.0,
        &app.tr("Light theme from"),
        app.prefs.light_hour,
        Action::LightHour(-1),
        Action::LightHour(1),
        theme,
    );

    let apply = Rect::from_xywh(
        appearance.x() + pad,
        appearance.bottom() - 20.0 - 32.0,
        appearance.width() - pad * 2.0,
        32.0,
    );
    if apply.y() > appearance.y() + 200.0 {
        paint_button(
            ctx,
            app,
            apply,
            &app.tr("Apply now"),
            ButtonVariant::Default,
        );
        hit(app, Action::ApplyTheme, apply);
    }

    // Zegar.
    paint_section(
        ctx,
        Rect::from_xywh(
            clock.x() + pad,
            clock.y() + 10.0,
            clock.width() - pad * 2.0,
            36.0,
        ),
        &app.tr("Clock"),
    );
    let clock_surface = Rect::from_xywh(
        clock.x() + pad,
        clock.y() + 52.0,
        clock.width() - pad * 2.0,
        (clock.height() - 64.0).max(0.0),
    );
    paint_inner_surface(ctx, clock_surface, theme.radius.medium);
    ctx.scene.fill_rect(
        Rect::from_xywh(
            clock_surface.x() + 12.0,
            clock_surface.y() + 39.0,
            clock_surface.width() - 24.0,
            1.0,
        ),
        theme.colors.border.scale_alpha(0.55),
    );
    paint_switch_row(
        app,
        ctx,
        clock_surface.x() + 12.0,
        clock_surface.y() + 10.0,
        clock_surface.width() - 24.0,
        &app.tr("Show seconds"),
        app.prefs.show_seconds,
        Action::ShowSeconds,
        theme,
    );
    paint_switch_row(
        app,
        ctx,
        clock_surface.x() + 12.0,
        clock_surface.y() + 44.0,
        clock_surface.width() - 24.0,
        &app.tr("24-hour clock"),
        app.prefs.use_24h,
        Action::Use24h,
        theme,
    );

    // Prywatność.
    paint_section(
        ctx,
        Rect::from_xywh(
            privacy.x() + pad,
            privacy.y() + 10.0,
            privacy.width() - pad * 2.0,
            36.0,
        ),
        &app.tr("Privacy"),
    );
    let privacy_surface = Rect::from_xywh(
        privacy.x() + pad,
        privacy.y() + 52.0,
        privacy.width() - pad * 2.0,
        (privacy.height() - 64.0).max(0.0),
    );
    paint_inner_surface(ctx, privacy_surface, theme.radius.medium);
    let mut y = paint_wrapped(
        ctx,
        privacy_surface.x() + 12.0,
        privacy_surface.y() + 18.0,
        privacy_surface.width() - 24.0,
        &app.tr(
            "All events are stored only on this device. Holidays are calculated offline from built-in rules — Luna Clock never sends your data anywhere.",
        ),
        theme.typography.caption.size,
        theme.colors.dim_text,
        16.0,
    );
    y += 2.0;
    caption(
        ctx,
        privacy_surface.x() + 12.0,
        y,
        &format!("{}: {}", app.tr("Events stored"), app.events.len()),
        theme.colors.dim_text,
    );
    y += 20.0;
    if let Some(path) = app.events.path() {
        ctx.label_left_fit(
            privacy_surface.x() + 12.0,
            y,
            &path.display().to_string(),
            theme.typography.caption.size,
            weight::NORMAL,
            theme.colors.dim_text,
            (privacy_surface.width() - 24.0).max(0.0),
        );
    }

    // Kalendarz: kraj, święta, import/eksport.
    paint_section(
        ctx,
        Rect::from_xywh(
            calendar.x() + pad,
            calendar.y() + 10.0,
            calendar.width() - pad * 2.0,
            36.0,
        ),
        &app.tr("Calendar"),
    );
    let country_surface = Rect::from_xywh(
        calendar.x() + pad,
        calendar.y() + 52.0,
        calendar.width() - pad * 2.0,
        118.0,
    );
    paint_inner_surface(ctx, country_surface, theme.radius.medium);
    caption(
        ctx,
        country_surface.x() + 12.0,
        country_surface.y() + 18.0,
        &app.tr("Country"),
        theme.colors.dim_text,
    );
    let country_width = (country_surface.width() - 24.0 - 106.0).max(0.0);
    ctx.label_left_fit(
        country_surface.x() + 12.0,
        country_surface.y() + 42.0,
        &app.country_label(),
        theme.typography.body.size,
        weight::MEDIUM,
        theme.colors.text,
        country_width,
    );
    let change = Rect::from_xywh(
        country_surface.right() - 12.0 - 96.0,
        country_surface.y() + 12.0,
        96.0,
        32.0,
    );
    paint_button(ctx, app, change, &app.tr("Change"), ButtonVariant::Flat);
    hit(app, Action::PickCountry, change);

    ctx.scene.fill_rect(
        Rect::from_xywh(
            country_surface.x() + 12.0,
            country_surface.y() + 64.0,
            country_surface.width() - 24.0,
            1.0,
        ),
        theme.colors.border.scale_alpha(0.55),
    );
    let detect_y = country_surface.y() + 74.0;
    if app.detected_country.is_some() {
        let text = format!(
            "{}: {} ({})",
            app.tr("Detected"),
            app.tr(holidays::country_name(app.detected_country.unwrap_or(""))),
            app.detected_country.unwrap_or("")
        );
        ctx.label_left_fit(
            country_surface.x() + 12.0,
            detect_y + 14.0,
            &text,
            theme.typography.caption.size,
            weight::NORMAL,
            theme.colors.dim_text,
            (country_surface.width() - 24.0 - 124.0).max(0.0),
        );
        let use_detected = Rect::from_xywh(
            country_surface.right() - 12.0 - 116.0,
            detect_y,
            116.0,
            28.0,
        );
        paint_button(
            ctx,
            app,
            use_detected,
            &app.tr("Use detected"),
            ButtonVariant::Flat,
        );
        hit(app, Action::DetectCountry, use_detected);
    } else {
        ctx.label_left_fit(
            country_surface.x() + 12.0,
            detect_y + 14.0,
            &app.tr("Country is detected from your language and time zone."),
            theme.typography.caption.size,
            weight::NORMAL,
            theme.colors.dim_text,
            (country_surface.width() - 24.0).max(0.0),
        );
    }

    let holidays_surface = Rect::from_xywh(
        calendar.x() + pad,
        country_surface.bottom() + 12.0,
        calendar.width() - pad * 2.0,
        48.0,
    );
    paint_inner_surface(ctx, holidays_surface, theme.radius.medium);
    paint_switch_row(
        app,
        ctx,
        holidays_surface.x() + 12.0,
        holidays_surface.center().y - theme.metrics.switch.height / 2.0,
        holidays_surface.width() - 24.0,
        &app.tr("Show holidays"),
        app.prefs.show_holidays,
        Action::ShowHolidays,
        theme,
    );

    // Format daty — cztery niezależne wybory, każdy cyklicznie klikany.
    let format_label_y = holidays_surface.bottom() + 18.0;
    caption(
        ctx,
        calendar.x() + pad + 4.0,
        format_label_y,
        &app.tr("Date format"),
        theme.colors.dim_text,
    );
    let format_surface = Rect::from_xywh(
        calendar.x() + pad,
        format_label_y + 12.0,
        calendar.width() - pad * 2.0,
        158.0,
    );
    paint_inner_surface(ctx, format_surface, theme.radius.medium);
    for index in 1..4 {
        ctx.scene.fill_rect(
            Rect::from_xywh(
                format_surface.x() + 12.0,
                format_surface.y() + 10.0 + index as f64 * 36.0 - 3.0,
                format_surface.width() - 24.0,
                1.0,
            ),
            theme.colors.border.scale_alpha(0.55),
        );
    }
    let date_button = (format_surface.width() - 24.0).min(190.0);
    let fields_value = app.prefs.date_format.fields.label(&app.i18n().borrow());
    app.date_choice_anchors[DateChoice::Fields.index()] = paint_choice_row(
        app,
        ctx,
        format_surface.x() + 12.0,
        format_surface.y() + 10.0,
        format_surface.width() - 24.0,
        &app.tr("Fields"),
        &fields_value,
        Action::OpenDateChoice(DateChoice::Fields),
        date_button,
        theme,
    );
    let style_value = app.prefs.date_format.style.label(&app.i18n().borrow());
    app.date_choice_anchors[DateChoice::Style.index()] = paint_choice_row(
        app,
        ctx,
        format_surface.x() + 12.0,
        format_surface.y() + 46.0,
        format_surface.width() - 24.0,
        &app.tr("Style"),
        &style_value,
        Action::OpenDateChoice(DateChoice::Style),
        date_button,
        theme,
    );
    let order_value = app.prefs.date_format.order.label(&app.i18n().borrow());
    app.date_choice_anchors[DateChoice::Order.index()] = paint_choice_row(
        app,
        ctx,
        format_surface.x() + 12.0,
        format_surface.y() + 82.0,
        format_surface.width() - 24.0,
        &app.tr("Order"),
        &order_value,
        Action::OpenDateChoice(DateChoice::Order),
        date_button,
        theme,
    );
    app.date_choice_anchors[DateChoice::Separator.index()] = paint_choice_row(
        app,
        ctx,
        format_surface.x() + 12.0,
        format_surface.y() + 118.0,
        format_surface.width() - 24.0,
        &app.tr("Separator"),
        app.prefs.date_format.separator.label(),
        Action::OpenDateChoice(DateChoice::Separator),
        date_button,
        theme,
    );

    let upcoming_label_y = format_surface.bottom() + 18.0;
    caption(
        ctx,
        calendar.x() + pad + 4.0,
        upcoming_label_y,
        &app.tr("Upcoming holidays"),
        theme.colors.dim_text,
    );
    let country = app.country_code();
    let mut upcoming = Vec::new();
    if !country.is_empty() {
        for year in [app.now.date.year, app.now.date.year + 1] {
            for holiday in holidays::year_holidays(country, year) {
                if holiday.date >= app.now.date {
                    upcoming.push(holiday);
                }
            }
            if upcoming.len() >= 5 {
                break;
            }
        }
    }
    let upcoming_y = upcoming_label_y + 16.0;
    if upcoming.is_empty() {
        caption(
            ctx,
            calendar.x() + pad + 4.0,
            upcoming_y + 10.0,
            &app.tr("Choose a country to see its public holidays."),
            theme.colors.dim_text,
        );
    } else {
        let shown = upcoming.len().min(2);
        let surface = Rect::from_xywh(
            calendar.x() + pad,
            upcoming_y,
            calendar.width() - pad * 2.0,
            16.0 + shown as f64 * 22.0,
        );
        paint_inner_surface(ctx, surface, theme.radius.medium);
        let mut row_y = surface.y() + 18.0;
        for holiday in upcoming.iter().take(shown) {
            ctx.scene.fill_circle(
                Point::new(surface.x() + 16.0, row_y),
                3.0,
                theme.colors.warning,
            );
            let text = format!(
                "{} — {}",
                format_date(
                    app.prefs.date_format,
                    holiday.date,
                    false,
                    &app.i18n().borrow(),
                ),
                app.tr(holiday.name)
            );
            ctx.label_left_fit(
                surface.x() + 26.0,
                row_y,
                &text,
                theme.typography.caption.size,
                weight::NORMAL,
                theme.colors.text,
                (surface.width() - 38.0).max(0.0),
            );
            row_y += 22.0;
        }
    }

    let button_y = calendar.bottom() - 20.0 - 36.0;
    let button_w = (calendar.width() - pad * 2.0 - 10.0) / 2.0;
    let import = Rect::from_xywh(calendar.x() + pad, button_y, button_w, 36.0);
    let export = Rect::from_xywh(import.right() + 10.0, button_y, button_w, 36.0);
    paint_button(
        ctx,
        app,
        import,
        &app.tr("Import .ics"),
        ButtonVariant::Default,
    );
    paint_button(
        ctx,
        app,
        export,
        &app.tr("Export .ics"),
        ButtonVariant::Flat,
    );
    hit(app, Action::ImportOpen, import);
    hit(app, Action::ExportIcs, export);
}

fn paint_hour_row(
    app: &mut App,
    ctx: &mut PaintCtx,
    x: f64,
    y: f64,
    width: f64,
    label: &str,
    hour: u32,
    minus_action: Action,
    plus_action: Action,
    theme: Theme,
) {
    ctx.label_left(
        x,
        y + 16.0,
        label,
        theme.typography.body.size,
        weight::NORMAL,
        theme.colors.text,
    );
    let plus = Rect::from_xywh(x + width - 30.0, y, 30.0, 32.0);
    let minus = Rect::from_xywh(plus.x() - 6.0 - 30.0, y, 30.0, 32.0);
    let value = Rect::from_xywh(minus.x() - 6.0 - 56.0, y, 56.0, 32.0);
    paint_small_button(ctx, app, minus, "−");
    paint_small_button(ctx, app, plus, "+");
    ctx.label_center(
        value.center().x,
        value.center().y,
        &format!("{hour:02}:00"),
        theme.typography.body.size,
        weight::MEDIUM,
        theme.colors.text,
    );
    hit(app, minus_action, minus);
    hit(app, plus_action, plus);
}

fn paint_switch_row(
    app: &mut App,
    ctx: &mut PaintCtx,
    x: f64,
    y: f64,
    width: f64,
    label: &str,
    on: bool,
    action: Action,
    theme: Theme,
) {
    ctx.label_left(
        x,
        y + theme.metrics.switch.height / 2.0,
        label,
        theme.typography.body.size,
        weight::NORMAL,
        theme.colors.text,
    );
    let switch = Rect::from_xywh(
        x + width - theme.metrics.switch.width,
        y,
        theme.metrics.switch.width,
        theme.metrics.switch.height,
    );
    paint_switch(ctx, app, switch, on);
    hit(app, action, switch);
}

/// Wiersz wyboru cyklicznego: etykieta po lewej, wartość na płaskim przycisku.
fn paint_choice_row(
    app: &mut App,
    ctx: &mut PaintCtx,
    x: f64,
    y: f64,
    width: f64,
    label: &str,
    value: &str,
    action: Action,
    button_w: f64,
    theme: Theme,
) -> Rect {
    ctx.label_left(
        x,
        y + 15.0,
        label,
        theme.typography.body.size,
        weight::NORMAL,
        theme.colors.text,
    );
    let button = Rect::from_xywh(x + width - button_w, y, button_w, 30.0);
    paint_button(ctx, app, button, value, ButtonVariant::Flat);
    hit(app, action, button);
    button
}

// ── Modale ──

fn modal_card(ctx: &mut PaintCtx, size: Size, width: f64, height: f64) -> Rect {
    paint_modal_card(ctx, size, width, height)
}

fn paint_modal_header(
    ctx: &mut PaintCtx,
    card: Rect,
    title: &str,
    subtitle: &str,
    icon: IconName,
    close_hovered: bool,
) -> Rect {
    let theme = *ctx.theme;
    let pad = 22.0;
    let tile = Rect::from_xywh(card.x() + pad, card.y() + 20.0, 36.0, 36.0);
    IconTile::new(icon).accent().paint(ctx, tile);
    let title_x = tile.right() + 12.0;
    let close = Rect::from_xywh(card.right() - pad - 28.0, card.y() + 22.0, 28.0, 28.0);
    let text_w = (close.x() - 10.0 - title_x).max(0.0);
    if subtitle.is_empty() {
        ctx.label_left_fit(
            title_x,
            tile.center().y,
            title,
            theme.typography.heading.size,
            weight::BOLD,
            theme.colors.text,
            text_w,
        );
    } else {
        ctx.label_left_fit(
            title_x,
            tile.center().y - 8.0,
            title,
            theme.typography.heading.size,
            weight::BOLD,
            theme.colors.text,
            text_w,
        );
        ctx.label_left_fit(
            title_x,
            tile.center().y + 10.0,
            subtitle,
            theme.typography.caption.size,
            weight::NORMAL,
            theme.colors.dim_text,
            text_w,
        );
    }
    paint_close_button(ctx, close, close_hovered);
    close
}

fn paint_form(app: &mut App, ctx: &mut PaintCtx, size: Size) {
    let theme = *ctx.theme;
    let card = modal_card(ctx, size, 540.0, 500.0);
    app.modal_rect = Some(card);
    let pointer = app.pointer;
    let pad = 22.0;
    let inner_w = card.width() - pad * 2.0;

    let editing = app.form.as_ref().is_some_and(|form| form.editing.is_some());
    if app.form.is_none() {
        return;
    }
    let heading_text = if editing {
        app.tr("Edit event")
    } else {
        app.tr("Add event")
    };
    let date_text = app.form.as_ref().map_or_else(String::new, |form| {
        format_date(app.prefs.date_format, form.date, true, &app.i18n().borrow())
    });
    let title_label = app.tr("Title");
    let time_label = app.tr("Time (HH:MM, blank for all day)");
    let duration_label_text = app.tr("Duration");
    let all_day_label = app.tr("All day");
    let note_label = app.tr("Note (optional)");
    let cancel_label = app.tr("Cancel");
    let save_label = app.tr("Save");
    let error_text = app
        .form
        .as_ref()
        .and_then(|form| form.error)
        .map(|error| app.tr(error));

    let close_hovered = app.pointer.is_some_and(|point| {
        Rect::from_xywh(card.right() - pad - 28.0, card.y() + 22.0, 28.0, 28.0).contains(point)
    });
    let close = paint_modal_header(
        ctx,
        card,
        &heading_text,
        &date_text,
        IconName::Edit,
        close_hovered,
    );

    let group = Rect::from_xywh(card.x() + pad, card.y() + 76.0, inner_w, 270.0);
    paint_inner_surface(ctx, group, theme.radius.medium);

    let Some(form) = app.form.as_mut() else {
        return;
    };
    let hits = &mut app.hits;
    push_hit(hits, Action::FormCancel, close);

    form.title.set_focused(form.focus == FormField::Title);
    form.time.set_focused(form.focus == FormField::Time);
    form.note.set_focused(form.focus == FormField::Note);

    let gx = group.x() + 12.0;
    let gw = group.width() - 24.0;
    let field_h = theme.metrics.entry.height.max(32.0);
    let mut y = group.y() + 12.0;

    caption(ctx, gx, y + 4.0, &title_label, theme.colors.dim_text);
    let title = Rect::from_xywh(gx, y + 12.0, gw, field_h);
    form.title.paint(ctx, title);
    push_hit(hits, Action::FormFocus(FormField::Title), title);
    y += 12.0 + field_h + 12.0;

    caption(ctx, gx, y + 4.0, &time_label, theme.colors.dim_text);
    let time = Rect::from_xywh(gx, y + 12.0, gw, field_h);
    form.time.paint(ctx, time);
    push_hit(hits, Action::FormFocus(FormField::Time), time);
    y += 12.0 + field_h + 12.0;

    caption(
        ctx,
        gx,
        y + 4.0,
        &duration_label_text,
        theme.colors.dim_text,
    );
    let dur_y = y + 12.0;
    let minus = Rect::from_xywh(gx, dur_y, 34.0, field_h);
    let plus = Rect::from_xywh(gx + gw - 34.0, dur_y, 34.0, field_h);
    paint_small_button_state(
        ctx,
        minus,
        "−",
        pointer.is_some_and(|point| minus.contains(point)),
    );
    paint_small_button_state(
        ctx,
        plus,
        "+",
        pointer.is_some_and(|point| plus.contains(point)),
    );
    push_hit(hits, Action::FormDuration(-1), minus);
    push_hit(hits, Action::FormDuration(1), plus);
    let duration_text = if form.time.is_empty() {
        all_day_label
    } else {
        duration_label(form.duration())
    };
    ctx.label_center(
        group.center().x,
        dur_y + field_h / 2.0,
        &duration_text,
        theme.typography.body.size,
        weight::MEDIUM,
        theme.colors.text,
    );
    y += 12.0 + field_h + 12.0;

    caption(ctx, gx, y + 4.0, &note_label, theme.colors.dim_text);
    let note = Rect::from_xywh(gx, y + 12.0, gw, field_h);
    form.note.paint(ctx, note);
    push_hit(hits, Action::FormFocus(FormField::Note), note);

    if let Some(error) = &error_text {
        ctx.label_left(
            card.x() + pad,
            group.bottom() + 18.0,
            error,
            theme.typography.caption.size,
            weight::MEDIUM,
            theme.colors.error,
        );
    }

    let button_h = 38.0;
    let save = Rect::from_xywh(
        card.right() - pad - 110.0,
        card.bottom() - 20.0 - button_h,
        110.0,
        button_h,
    );
    let cancel = Rect::from_xywh(save.x() - 10.0 - 100.0, save.y(), 100.0, button_h);
    paint_button_state(
        ctx,
        cancel,
        &cancel_label,
        ButtonVariant::Flat,
        pointer.is_some_and(|point| cancel.contains(point)),
    );
    paint_button_state(
        ctx,
        save,
        &save_label,
        ButtonVariant::Suggested,
        pointer.is_some_and(|point| save.contains(point)),
    );
    push_hit(hits, Action::FormCancel, cancel);
    push_hit(hits, Action::FormSave, save);
}

// ── Modal: lista stref/krajów ──

fn paint_picker(app: &mut App, ctx: &mut PaintCtx, size: Size) {
    let theme = *ctx.theme;
    let card = modal_card(ctx, size, 540.0, 540.0);
    app.modal_rect = Some(card);
    let pad = 22.0;
    let Some(kind) = app.picker.as_ref().map(|picker| picker.kind) else {
        return;
    };
    let values = app.picker_values();
    let labels: Vec<String> = values
        .iter()
        .map(|value| match kind {
            PickerKind::Zone => value.clone(),
            PickerKind::Country => format!("{} ({})", app.tr(holidays::country_name(value)), value),
        })
        .collect();
    let no_results = app.tr("No results");
    let cancel_label = app.tr("Cancel");
    let selected = app
        .picker
        .as_ref()
        .map(|picker| picker.selected)
        .unwrap_or(0)
        .min(values.len().saturating_sub(1));
    let pointer = app.pointer;
    let title = match kind {
        PickerKind::Zone => app.tr("Add time zone"),
        PickerKind::Country => app.tr("Choose country"),
    };
    let close_hovered = app.pointer.is_some_and(|point| {
        Rect::from_xywh(card.right() - pad - 28.0, card.y() + 22.0, 28.0, 28.0).contains(point)
    });
    let close = paint_modal_header(ctx, card, &title, "", IconName::Globe, close_hovered);

    let search = Rect::from_xywh(
        card.x() + pad,
        card.y() + 72.0,
        card.width() - pad * 2.0,
        theme.metrics.entry.height.max(32.0),
    );
    let list_surface = Rect::from_xywh(
        card.x() + pad,
        search.bottom() + 12.0,
        card.width() - pad * 2.0,
        ((card.bottom() - 20.0 - 38.0 - 12.0) - (search.bottom() + 12.0)).max(0.0),
    );
    paint_inner_surface(ctx, list_surface, theme.radius.medium);
    let (picker, hits) = match app.picker.as_mut() {
        Some(picker) => (picker, &mut app.hits),
        None => return,
    };
    picker.query.paint(ctx, search);
    push_hit(hits, Action::PickerCancel, close);

    let list_inner = list_surface.deflate(Insets::splat(6.0));
    let row_h = 34.0;
    let visible = ((list_inner.height() / row_h).floor() as usize).max(1);
    let start = if selected >= visible {
        selected + 1 - visible
    } else {
        0
    };
    if values.is_empty() {
        ctx.label_center(
            list_surface.center().x,
            list_surface.center().y,
            &no_results,
            theme.typography.body.size,
            weight::NORMAL,
            theme.colors.dim_text,
        );
    }
    for (offset, index) in (start..values.len().min(start + visible)).enumerate() {
        let row = Rect::from_xywh(
            list_inner.x(),
            list_inner.y() + offset as f64 * row_h,
            list_inner.width(),
            row_h - 2.0,
        );
        if index == selected {
            ctx.scene.fill_rounded_rect(
                row,
                theme.radius.small,
                theme.colors.accent.scale_alpha(0.18),
            );
            ctx.scene
                .stroke_rounded_rect(row, theme.radius.small, 1.0, theme.colors.accent);
        } else if pointer.is_some_and(|point| row.contains(point)) {
            ctx.scene
                .fill_rounded_rect(row, theme.radius.small, hover_fill(&theme));
        }
        ctx.label_left_fit(
            row.x() + 10.0,
            row.center().y,
            &labels[index],
            theme.typography.body.size,
            weight::NORMAL,
            theme.colors.text,
            (row.width() - 20.0).max(0.0),
        );
        push_hit(hits, Action::PickerApply(index), row);
    }

    let cancel = Rect::from_xywh(
        card.right() - pad - 100.0,
        card.bottom() - 20.0 - 38.0,
        100.0,
        38.0,
    );
    paint_button_state(
        ctx,
        cancel,
        &cancel_label,
        ButtonVariant::Flat,
        pointer.is_some_and(|point| cancel.contains(point)),
    );
    push_hit(hits, Action::PickerCancel, cancel);
}

// ── Modal: import .ics ──

fn paint_importer(app: &mut App, ctx: &mut PaintCtx, size: Size) {
    let theme = *ctx.theme;
    let card = modal_card(ctx, size, 500.0, 310.0);
    app.modal_rect = Some(card);
    let pad = 22.0;
    let pointer = app.pointer;
    let heading_text = app.tr("Import .ics");
    let description = app.tr(
        "Choose a local iCalendar file. The file is read on this device and is never uploaded.",
    );
    let error_text = app
        .importer
        .as_ref()
        .and_then(|importer| importer.error)
        .map(|error| app.tr(error));
    let cancel_label = app.tr("Cancel");
    let import_label = app.tr("Import");
    let close_hovered = app.pointer.is_some_and(|point| {
        Rect::from_xywh(card.right() - pad - 28.0, card.y() + 22.0, 28.0, 28.0).contains(point)
    });
    let close = paint_modal_header(
        ctx,
        card,
        &heading_text,
        "",
        IconName::Attachment,
        close_hovered,
    );
    let button_h = 38.0;
    let import = Rect::from_xywh(
        card.right() - pad - 110.0,
        card.bottom() - 20.0 - button_h,
        110.0,
        button_h,
    );
    let cancel = Rect::from_xywh(import.x() - 10.0 - 100.0, import.y(), 100.0, button_h);
    let surface = Rect::from_xywh(
        card.x() + pad,
        card.y() + 70.0,
        card.width() - pad * 2.0,
        (import.y() - 14.0 - (card.y() + 70.0)).max(0.0),
    );
    paint_inner_surface(ctx, surface, theme.radius.medium);

    let Some(importer) = app.importer.as_mut() else {
        return;
    };
    let hits = &mut app.hits;
    push_hit(hits, Action::ImportCancel, close);
    let desc_end = paint_wrapped(
        ctx,
        surface.x() + 12.0,
        surface.y() + 20.0,
        surface.width() - 24.0,
        &description,
        theme.typography.caption.size,
        theme.colors.dim_text,
        16.0,
    );
    let entry = Rect::from_xywh(
        surface.x() + 12.0,
        desc_end - 2.0,
        surface.width() - 24.0,
        theme.metrics.entry.height.max(32.0),
    );
    importer.path.paint(ctx, entry);
    if let Some(error) = &error_text {
        ctx.label_left_fit(
            surface.x() + 12.0,
            entry.bottom() + 16.0,
            error,
            theme.typography.caption.size,
            weight::MEDIUM,
            theme.colors.error,
            (surface.width() - 24.0).max(0.0),
        );
    }
    paint_button_state(
        ctx,
        cancel,
        &cancel_label,
        ButtonVariant::Flat,
        pointer.is_some_and(|point| cancel.contains(point)),
    );
    paint_button_state(
        ctx,
        import,
        &import_label,
        ButtonVariant::Suggested,
        pointer.is_some_and(|point| import.contains(point)),
    );
    push_hit(hits, Action::ImportCancel, cancel);
    push_hit(hits, Action::ImportSubmit, import);
}

// ── Okna informacyjne ──

struct InfoModalLayout {
    card: Rect,
    close: Rect,
    done: Rect,
}

fn about_layout(size: Size, theme: &Theme) -> InfoModalLayout {
    let card = centered_modal(size, 440.0, 390.0);
    let inner = card.deflate(Insets::symmetric(20.0, 18.0));
    let close = Rect::from_xywh(inner.right() - 28.0, inner.y() - 3.0, 28.0, 28.0);
    let button_h = theme.metrics.button.height;
    let done_w = 120.0;
    let done = Rect::from_xywh(
        card.center().x - done_w / 2.0,
        inner.bottom() - button_h,
        done_w,
        button_h,
    );
    InfoModalLayout { card, close, done }
}

fn paint_about(app: &App, ctx: &mut PaintCtx, size: Size) {
    let theme = *ctx.theme;
    let lay = about_layout(size, &theme);
    paint_modal_card(ctx, size, 440.0, 390.0);
    paint_close_button(ctx, lay.close, is_hovered(app, lay.close));

    let center = lay.card.center();
    let icon_rect = Rect::from_xywh(center.x - 32.0, lay.card.y() + 34.0, 64.0, 64.0);
    IconTile::new(IconName::Clock)
        .accent()
        .paint(ctx, icon_rect);
    ctx.label_center(
        center.x,
        lay.card.y() + 126.0,
        &app.tr("Time"),
        theme.typography.title.size,
        weight::BOLD,
        theme.colors.text,
    );
    ctx.label_center(
        center.x,
        lay.card.y() + 148.0,
        env!("CARGO_PKG_VERSION"),
        theme.typography.caption.size,
        weight::NORMAL,
        theme.colors.dim_text,
    );
    let text_w = (lay.card.width() - 80.0).max(160.0);
    let text_x = center.x - text_w / 2.0;
    ctx.paragraph(
        Rect::from_xywh(text_x, lay.card.y() + 168.0, text_w, 44.0),
        &app.tr("World clock, timer, stopwatch and calendar"),
        theme.typography.body.size,
        theme.typography.body.line_height,
        weight::NORMAL,
        theme.colors.text,
        2,
    );
    ctx.paragraph(
        Rect::from_xywh(text_x, lay.card.y() + 216.0, text_w, 58.0),
        &app.tr("All events are stored only on this device. Holidays are calculated offline from built-in rules — Luna Clock never sends your data anywhere."),
        theme.typography.caption.size,
        theme.typography.caption.line_height,
        weight::NORMAL,
        theme.colors.dim_text,
        3,
    );
    ctx.label_center(
        center.x,
        lay.card.y() + 292.0,
        "© 2026 Luna Project · GPL-3.0-or-later",
        theme.typography.caption.size,
        weight::NORMAL,
        theme.colors.accent,
    );
    let mut done = Button::new(app.tr("Done")).variant(ButtonVariant::Suggested);
    done.set_hovered(is_hovered(app, lay.done));
    done.paint(ctx, lay.done);
}

fn shortcuts_layout(size: Size, theme: &Theme) -> InfoModalLayout {
    let card = centered_modal(size, 500.0, 470.0);
    let inner = card.deflate(Insets::symmetric(22.0, 20.0));
    let close = Rect::from_xywh(card.right() - 22.0 - 28.0, card.y() + 22.0, 28.0, 28.0);
    let button_h = theme.metrics.button.height;
    let done_w = 120.0;
    let done = Rect::from_xywh(
        card.center().x - done_w / 2.0,
        inner.bottom() - button_h,
        done_w,
        button_h,
    );
    InfoModalLayout { card, close, done }
}

fn paint_shortcuts(app: &App, ctx: &mut PaintCtx, size: Size) {
    let theme = *ctx.theme;
    let lay = shortcuts_layout(size, &theme);
    paint_modal_card(ctx, size, 500.0, 470.0);
    paint_modal_header(
        ctx,
        lay.card,
        &app.tr("Keyboard Shortcuts"),
        "",
        IconName::Keyboard,
        is_hovered(app, lay.close),
    );
    let list = Rect::from_xywh(
        lay.card.x() + 22.0,
        lay.card.y() + 76.0,
        lay.card.width() - 44.0,
        (lay.done.y() - 14.0 - (lay.card.y() + 76.0)).max(0.0),
    );
    paint_inner_surface(ctx, list, theme.radius.medium);
    let rows = [
        (
            "1–5".to_owned(),
            format!(
                "{} · {} · {} · {} · {}",
                app.tr("Clock"),
                app.tr("Timer"),
                app.tr("Stopwatch"),
                app.tr("Calendar"),
                app.tr("Settings")
            ),
        ),
        ("Tab".to_owned(), app.tr("Next page")),
        (
            "Space".to_owned(),
            format!(
                "{} / {} · {}",
                app.tr("Start"),
                app.tr("Pause"),
                app.tr("Today")
            ),
        ),
        ("T".to_owned(), app.tr("Today")),
        ("N".to_owned(), app.tr("Add event")),
        (
            "← / →".to_owned(),
            format!("{} / {}", app.tr("Previous month"), app.tr("Next month")),
        ),
        ("Ctrl+,".to_owned(), app.tr("Settings")),
        ("?".to_owned(), app.tr("Keyboard Shortcuts")),
        ("F1".to_owned(), app.tr("About Time")),
        ("Ctrl+Q".to_owned(), app.tr("Quit")),
    ];
    let row_h = 30.0;
    let mut row_y = list.y() + 18.0;
    for (key, description) in rows {
        ctx.label_left(
            list.x() + 12.0,
            row_y,
            &key,
            theme.typography.caption.size,
            weight::MEDIUM,
            theme.colors.accent,
        );
        ctx.label_left_fit(
            list.x() + 96.0,
            row_y,
            &description,
            theme.typography.caption.size,
            weight::NORMAL,
            theme.colors.text,
            (list.width() - 108.0).max(0.0),
        );
        row_y += row_h;
    }
    let mut done = Button::new(app.tr("Done")).variant(ButtonVariant::Suggested);
    done.set_hovered(is_hovered(app, lay.done));
    done.paint(ctx, lay.done);
}

// ── Zdarzenia ──

pub fn handle_events(
    app: &mut App,
    events: &[Event],
    size: Size,
    theme: &Theme,
    text: &dyn TextLayout,
) {
    let layout = chrome(app, size, theme, text);
    let header = HeaderBar::new().controls(ControlsSide::Right);
    let modal_open = app.form.is_some() || app.picker.is_some() || app.importer.is_some();

    if app.about_open || app.shortcuts_open {
        handle_info_modal_events(app, events, size, theme);
        return;
    }
    if app.menu.is_some() {
        handle_menu_events(app, events, size, theme, text, &layout);
        return;
    }
    if app.date_menu.is_some() {
        handle_date_menu_events(app, events, size, theme, text);
        return;
    }

    for event in events {
        match event {
            Event::PointerButton(button)
                if button.button == PointerButton::Left && button.state == ButtonState::Pressed =>
            {
                if let Some(control) = header.control_at(layout.header, theme, button.position) {
                    match control {
                        WindowControl::Minimize => app.pending_minimize = true,
                        WindowControl::Maximize => app.pending_maximize = true,
                        WindowControl::Close => app.pending_close = true,
                    }
                    continue;
                }
                if layout.menu.contains(button.position) {
                    app.open_menu(layout.menu);
                    continue;
                }
                let action = app
                    .hits
                    .iter()
                    .rev()
                    .find(|(_, rect)| rect.contains(button.position))
                    .map(|(action, _)| *action);
                if let Some(action) = action {
                    apply_action(app, action);
                } else if !modal_open && layout.header.contains(button.position) {
                    // Przeciąganie okna za wolny obszar paska tytułu.
                    app.pending_move = true;
                } else if modal_open
                    && app
                        .modal_rect
                        .is_none_or(|rect| !rect.contains(button.position))
                {
                    app.form = None;
                    app.picker = None;
                    app.importer = None;
                }
            }
            Event::PointerMotion { position, .. } => {
                app.pointer = Some(*position);
                app.controls_hover = header.control_at(layout.header, theme, *position);
            }
            Event::PointerLeave => {
                app.pointer = None;
                app.controls_hover = None;
            }
            Event::Scroll(scroll) => {
                if app.picker.is_some() {
                    app.move_picker(if scroll.dy < 0.0 { 1 } else { -1 });
                }
            }
            Event::Key(key) if key.state == ButtonState::Pressed => {
                handle_key(app, key);
            }
            Event::Paste(input) => insert_text(app, &input),
            Event::Window(WindowEvent::CloseRequested) => app.pending_close = true,
            _ => {}
        }
    }
}

fn handle_info_modal_events(app: &mut App, events: &[Event], size: Size, theme: &Theme) {
    let about = app.about_open;
    let lay = if about {
        about_layout(size, theme)
    } else {
        shortcuts_layout(size, theme)
    };
    for event in events {
        match event {
            Event::PointerButton(button)
                if button.button == PointerButton::Left && button.state == ButtonState::Pressed =>
            {
                let pos = button.position;
                if lay.done.contains(pos) || lay.close.contains(pos) || !lay.card.contains(pos) {
                    app.about_open = false;
                    app.shortcuts_open = false;
                    break;
                }
            }
            Event::PointerMotion { position, .. } => app.pointer = Some(*position),
            Event::PointerLeave => app.pointer = None,
            Event::Key(key) if key.state == ButtonState::Pressed && key.keysym == KEY_ESCAPE => {
                app.about_open = false;
                app.shortcuts_open = false;
                break;
            }
            Event::Window(WindowEvent::CloseRequested) => app.pending_close = true,
            _ => {}
        }
    }
}

fn handle_menu_events(
    app: &mut App,
    events: &[Event],
    size: Size,
    theme: &Theme,
    text: &dyn TextLayout,
    layout: &Chrome,
) {
    let header = HeaderBar::new().controls(ControlsSide::Right);
    for event in events {
        match event {
            Event::PointerButton(button)
                if button.button == PointerButton::Left && button.state == ButtonState::Pressed =>
            {
                let pos = button.position;
                if let Some(control) = header.control_at(layout.header, theme, pos) {
                    match control {
                        WindowControl::Minimize => app.pending_minimize = true,
                        WindowControl::Maximize => app.pending_maximize = true,
                        WindowControl::Close => app.pending_close = true,
                    }
                    continue;
                }
                let panel = app
                    .menu
                    .as_ref()
                    .map(|state| menu_panel(state, size, theme, text))
                    .unwrap_or(Rect::from_xywh(0.0, 0.0, 0.0, 0.0));
                let activated = app
                    .menu
                    .as_mut()
                    .and_then(|state| state.menu.click_at(panel, pos, theme));
                if let Some(index) = activated {
                    app.run_menu(index);
                } else if !panel.contains(pos) {
                    app.menu = None;
                }
            }
            Event::PointerMotion { position, .. } => {
                app.pointer = Some(*position);
                app.controls_hover = header.control_at(layout.header, theme, *position);
                let panel = app
                    .menu
                    .as_ref()
                    .map(|state| menu_panel(state, size, theme, text))
                    .unwrap_or(Rect::from_xywh(0.0, 0.0, 0.0, 0.0));
                if let Some(state) = app.menu.as_mut() {
                    state.menu.hover_at(panel, Some(*position), theme);
                }
            }
            Event::PointerLeave => {
                app.pointer = None;
                app.controls_hover = None;
                let panel = app
                    .menu
                    .as_ref()
                    .map(|state| menu_panel(state, size, theme, text))
                    .unwrap_or(Rect::from_xywh(0.0, 0.0, 0.0, 0.0));
                if let Some(state) = app.menu.as_mut() {
                    state.menu.hover_at(panel, None, theme);
                }
            }
            Event::Key(key) if key.state == ButtonState::Pressed => {
                if key.keysym == KEY_ESCAPE {
                    app.menu = None;
                    break;
                }
                let panel = app
                    .menu
                    .as_ref()
                    .map(|state| menu_panel(state, size, theme, text))
                    .unwrap_or(Rect::from_xywh(0.0, 0.0, 0.0, 0.0));
                let activated = app
                    .menu
                    .as_mut()
                    .and_then(|state| state.menu.handle_key(key, panel, theme));
                if let Some(index) = activated {
                    app.run_menu(index);
                    break;
                }
            }
            Event::Window(WindowEvent::CloseRequested) => app.pending_close = true,
            _ => {}
        }
    }
}

fn handle_date_menu_events(
    app: &mut App,
    events: &[Event],
    size: Size,
    theme: &Theme,
    text: &dyn TextLayout,
) {
    let Some(kind) = app.date_menu.as_ref().map(|state| state.kind) else {
        return;
    };
    for event in events {
        match event {
            Event::PointerButton(button)
                if button.button == PointerButton::Left && button.state == ButtonState::Pressed =>
            {
                let pos = button.position;
                let panel = app
                    .date_menu
                    .as_ref()
                    .map(|state| date_menu_panel(state, size, theme, text))
                    .unwrap_or(Rect::from_xywh(0.0, 0.0, 0.0, 0.0));
                let activated = app
                    .date_menu
                    .as_mut()
                    .and_then(|state| state.menu.click_at(panel, pos, theme));
                if let Some(index) = activated {
                    app.apply_date_choice(kind, index);
                } else if !panel.contains(pos) {
                    app.date_menu = None;
                }
            }
            Event::PointerMotion { position, .. } => {
                app.pointer = Some(*position);
                let panel = app
                    .date_menu
                    .as_ref()
                    .map(|state| date_menu_panel(state, size, theme, text))
                    .unwrap_or(Rect::from_xywh(0.0, 0.0, 0.0, 0.0));
                if let Some(state) = app.date_menu.as_mut() {
                    state.menu.hover_at(panel, Some(*position), theme);
                }
            }
            Event::PointerLeave => {
                app.pointer = None;
                let panel = app
                    .date_menu
                    .as_ref()
                    .map(|state| date_menu_panel(state, size, theme, text))
                    .unwrap_or(Rect::from_xywh(0.0, 0.0, 0.0, 0.0));
                if let Some(state) = app.date_menu.as_mut() {
                    state.menu.hover_at(panel, None, theme);
                }
            }
            Event::Key(key) if key.state == ButtonState::Pressed => {
                if key.keysym == KEY_ESCAPE {
                    app.date_menu = None;
                    break;
                }
                let panel = app
                    .date_menu
                    .as_ref()
                    .map(|state| date_menu_panel(state, size, theme, text))
                    .unwrap_or(Rect::from_xywh(0.0, 0.0, 0.0, 0.0));
                let activated = app
                    .date_menu
                    .as_mut()
                    .and_then(|state| state.menu.handle_key(key, panel, theme));
                if let Some(index) = activated {
                    app.apply_date_choice(kind, index);
                    break;
                }
            }
            Event::Window(WindowEvent::CloseRequested) => app.pending_close = true,
            _ => {}
        }
    }
}

fn handle_key(app: &mut App, key: &KeyEvent) {
    // Schowek działa tylko wtedy, gdy otwarte jest pole modalne.
    if focused_entry_mut(app).is_some() {
        if let Some(command) = {
            let entry = focused_entry_mut(app).expect("entry");
            clipboard_command(entry, key)
        } {
            match command {
                TextClipboardCommand::Copy(text) | TextClipboardCommand::Cut(text) => {
                    if let Some(text) = text {
                        app.clipboard_text = Some(text);
                    }
                }
                TextClipboardCommand::Paste => app.pending_paste = true,
            }
            return;
        }
    }

    if app.form.is_some() {
        match key.keysym {
            KEY_ESCAPE => app.form = None,
            KEY_ENTER | KEY_KP_ENTER => {
                app.save_form();
            }
            KEY_TAB => {
                if let Some(form) = app.form.as_mut() {
                    form.focus_next(key.modifiers.shift);
                }
            }
            KEY_BACKSPACE => {
                if let Some(form) = app.form.as_mut() {
                    form.focused_mut().backspace();
                }
            }
            KEY_DELETE => {
                if let Some(form) = app.form.as_mut() {
                    form.focused_mut().delete_forward();
                }
            }
            KEY_LEFT => {
                if let Some(form) = app.form.as_mut() {
                    form.focused_mut().move_left_selecting(key.modifiers.shift);
                }
            }
            KEY_RIGHT => {
                if let Some(form) = app.form.as_mut() {
                    form.focused_mut().move_right_selecting(key.modifiers.shift);
                }
            }
            KEY_HOME => {
                if let Some(form) = app.form.as_mut() {
                    form.focused_mut().home_selecting(key.modifiers.shift);
                }
            }
            KEY_END => {
                if let Some(form) = app.form.as_mut() {
                    form.focused_mut().end_selecting(key.modifiers.shift);
                }
            }
            0x61 if key.modifiers.ctrl => {
                if let Some(form) = app.form.as_mut() {
                    form.focused_mut().select_all();
                }
            }
            _ => {
                if !key.modifiers.ctrl {
                    if let Some(text) = &key.text {
                        insert_plain(app, text);
                    }
                }
            }
        }
        return;
    }

    if app.picker.is_some() {
        match key.keysym {
            KEY_ESCAPE => app.picker = None,
            KEY_ENTER | KEY_KP_ENTER => app.apply_picker(),
            KEY_UP => app.move_picker(-1),
            KEY_DOWN | KEY_TAB => app.move_picker(1),
            KEY_BACKSPACE => {
                if let Some(picker) = app.picker.as_mut() {
                    picker.query.backspace();
                    picker.selected = 0;
                }
            }
            KEY_DELETE => {
                if let Some(picker) = app.picker.as_mut() {
                    picker.query.delete_forward();
                    picker.selected = 0;
                }
            }
            KEY_LEFT => {
                if let Some(picker) = app.picker.as_mut() {
                    picker.query.move_left();
                }
            }
            KEY_RIGHT => {
                if let Some(picker) = app.picker.as_mut() {
                    picker.query.move_right();
                }
            }
            KEY_HOME => {
                if let Some(picker) = app.picker.as_mut() {
                    picker.query.home();
                }
            }
            KEY_END => {
                if let Some(picker) = app.picker.as_mut() {
                    picker.query.end();
                }
            }
            0x61 if key.modifiers.ctrl => {
                if let Some(picker) = app.picker.as_mut() {
                    picker.query.select_all();
                }
            }
            _ => {
                if !key.modifiers.ctrl {
                    if let Some(text) = &key.text {
                        insert_plain(app, text);
                    }
                }
            }
        }
        return;
    }

    if app.importer.is_some() {
        match key.keysym {
            KEY_ESCAPE => app.importer = None,
            KEY_ENTER | KEY_KP_ENTER => {
                app.import_ics();
            }
            KEY_BACKSPACE => {
                if let Some(importer) = app.importer.as_mut() {
                    importer.path.backspace();
                }
            }
            KEY_DELETE => {
                if let Some(importer) = app.importer.as_mut() {
                    importer.path.delete_forward();
                }
            }
            KEY_LEFT => {
                if let Some(importer) = app.importer.as_mut() {
                    importer.path.move_left();
                }
            }
            KEY_RIGHT => {
                if let Some(importer) = app.importer.as_mut() {
                    importer.path.move_right();
                }
            }
            KEY_HOME => {
                if let Some(importer) = app.importer.as_mut() {
                    importer.path.home();
                }
            }
            KEY_END => {
                if let Some(importer) = app.importer.as_mut() {
                    importer.path.end();
                }
            }
            0x61 if key.modifiers.ctrl => {
                if let Some(importer) = app.importer.as_mut() {
                    importer.path.select_all();
                }
            }
            _ => {
                if !key.modifiers.ctrl {
                    if let Some(text) = &key.text {
                        insert_plain(app, text);
                    }
                }
            }
        }
        return;
    }

    // Skróty globalne.
    match key.keysym {
        0x31..=0x35 => app.set_tab(Tab::from_index((key.keysym - 0x31) as usize)),
        KEY_TAB => {
            let index = app.tab.index();
            let next = (index + 1) % Tab::ALL.len();
            app.set_tab(Tab::ALL[next]);
        }
        KEY_SPACE => match app.tab {
            Tab::Timer => app.timer.start_pause(),
            Tab::Stopwatch => app.stopwatch.start_pause(),
            Tab::Calendar => app.go_today(),
            _ => {}
        },
        0x74 if app.tab == Tab::Calendar => app.go_today(), // t
        0x6e if app.tab == Tab::Calendar => app.open_new_event(), // n
        0x71 if key.modifiers.ctrl => app.pending_close = true, // Ctrl+Q
        0x2c if key.modifiers.ctrl => app.set_tab(Tab::Settings), // Ctrl+,
        0x3f => app.shortcuts_open = true,                  // ?
        KEY_F1 => app.about_open = true,                    // F1
        KEY_LEFT if app.tab == Tab::Calendar => app.month_prev(),
        KEY_RIGHT if app.tab == Tab::Calendar => app.month_next(),
        _ => {}
    }
}

fn focused_entry_mut(app: &mut App) -> Option<&mut Entry> {
    if let Some(form) = app.form.as_mut() {
        let field = form.focus;
        return Some(form.entry_mut(field));
    }
    if let Some(picker) = app.picker.as_mut() {
        return Some(&mut picker.query);
    }
    app.importer.as_mut().map(|importer| &mut importer.path)
}

fn insert_text(app: &mut App, text: &str) {
    if app.form.is_none() && app.picker.is_none() && app.importer.is_none() {
        return;
    }
    insert_plain(app, text);
}

fn insert_plain(app: &mut App, text: &str) {
    let plain: String = text.chars().filter(|ch| !ch.is_control()).collect();
    if plain.is_empty() {
        return;
    }
    if let Some(entry) = focused_entry_mut(app) {
        entry.insert_str(&plain);
    }
}

fn apply_action(app: &mut App, action: Action) {
    match action {
        Action::Window(control) => match control {
            WindowControl::Minimize => app.pending_minimize = true,
            WindowControl::Maximize => app.pending_maximize = true,
            WindowControl::Close => app.pending_close = true,
        },
        Action::Tab(tab) => app.set_tab(tab),
        Action::AddZone => app.open_picker(PickerKind::Zone),
        Action::RemoveZone(index) => app.remove_zone(index),
        Action::TimerUnit(unit, delta) => {
            app.timer.adjust(unit, delta);
            app.persist_activity(true);
        }
        Action::TimerPreset(minutes) => {
            app.timer
                .set_duration(Duration::from_secs(minutes as u64 * 60));
            app.prefs.timer_minutes = minutes;
            app.prefs.save();
            app.persist_activity(true);
        }
        Action::TimerToggle => {
            app.timer.start_pause();
            app.persist_activity(true);
        }
        Action::TimerReset => {
            app.timer.reset();
            app.persist_activity(true);
        }
        Action::TimerSound => {
            app.prefs.timer_sound = !app.prefs.timer_sound;
            app.prefs.save();
            if app.prefs.timer_sound {
                libluna_core::sound::play_timer_alarm();
            }
        }
        Action::WatchToggle => {
            app.stopwatch.start_pause();
            app.persist_activity(true);
        }
        Action::WatchLap => {
            app.stopwatch.lap();
            app.persist_activity(true);
        }
        Action::WatchReset => {
            app.stopwatch.reset();
            app.persist_activity(true);
        }
        Action::MonthPrev => app.month_prev(),
        Action::MonthNext => app.month_next(),
        Action::Today => app.go_today(),
        Action::Day(day) => app.select_day(day),
        Action::NewEvent => app.open_new_event(),
        Action::EditEvent(id) => app.open_edit_event(id),
        Action::DeleteEvent(id) => app.delete_event(id),
        Action::FormSave => {
            app.save_form();
        }
        Action::FormCancel => app.form = None,
        Action::FormFocus(field) => {
            if let Some(form) = app.form.as_mut() {
                form.focus = field;
                form.title.set_focused(field == FormField::Title);
                form.time.set_focused(field == FormField::Time);
                form.note.set_focused(field == FormField::Note);
            }
        }
        Action::FormDuration(delta) => app.cycle_duration(delta),
        Action::PickerApply(index) => {
            if let Some(picker) = app.picker.as_mut() {
                picker.selected = index;
            }
            app.apply_picker();
        }
        Action::PickerCancel => app.picker = None,
        Action::ImportOpen => app.open_importer(),
        Action::ImportSubmit => {
            app.import_ics();
        }
        Action::ImportCancel => app.importer = None,
        Action::SubOpen => app.open_sub_form(),
        Action::SubCancel => app.sub_form = None,
        Action::SubSave => {
            app.save_sub_form();
        }
        Action::SubFocus(field) => {
            if let Some(form) = app.sub_form.as_mut() {
                form.set_focus(field);
            }
        }
        Action::SubDelete(id) => app.remove_subscription(id),
        Action::SubRefresh(id) => app.refresh_subscription(id),
        Action::AutoTheme => {
            app.prefs.auto_theme = !app.prefs.auto_theme;
            app.prefs.save();
            if app.prefs.auto_theme {
                let dark = app.apply_theme_now();
                app.show_toast(if dark {
                    app.tr("Automatic dark theme")
                } else {
                    app.tr("Automatic light theme")
                });
            } else {
                app.show_toast(app.tr("Automatic theme off"));
            }
        }
        Action::ApplyTheme => {
            let dark = app.apply_theme_now();
            app.show_toast(if dark {
                app.tr("Dark theme")
            } else {
                app.tr("Light theme")
            });
        }
        Action::ShowHolidays => {
            app.prefs.show_holidays = !app.prefs.show_holidays;
            app.prefs.save();
        }
        Action::ShowSeconds => {
            app.prefs.show_seconds = !app.prefs.show_seconds;
            app.prefs.save();
        }
        Action::Use24h => {
            app.prefs.use_24h = !app.prefs.use_24h;
            app.prefs.save();
        }
        Action::CycleDateFields => {
            app.prefs.date_format.fields = app.prefs.date_format.fields.next();
            app.prefs.save();
        }
        Action::CycleDateStyle => {
            app.prefs.date_format.style = app.prefs.date_format.style.next();
            app.prefs.save();
        }
        Action::CycleDateOrder => {
            app.prefs.date_format.order = app.prefs.date_format.order.next();
            app.prefs.save();
        }
        Action::CycleDateSeparator => {
            app.prefs.date_format.separator = app.prefs.date_format.separator.next();
            app.prefs.save();
        }
        Action::OpenDateChoice(choice) => app.open_date_choice(choice),
        Action::DarkHour(delta) => {
            app.prefs.dark_hour = (app.prefs.dark_hour as i64 + delta).rem_euclid(24) as u32;
            app.prefs.save();
            if app.prefs.auto_theme {
                app.apply_theme_now();
            }
        }
        Action::LightHour(delta) => {
            app.prefs.light_hour = (app.prefs.light_hour as i64 + delta).rem_euclid(24) as u32;
            app.prefs.save();
            if app.prefs.auto_theme {
                app.apply_theme_now();
            }
        }
        Action::PickCountry => app.open_picker(PickerKind::Country),
        Action::DetectCountry => app.use_detected_country(),
        Action::ExportIcs => app.export_ics(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prefs::Prefs;
    use crate::store::EventStore;
    use libluna_render::TextEngine;

    fn app() -> App {
        let mut store = EventStore::from_text("", None);
        store.set_path(None);
        App::new(Prefs::default(), store, None, None)
    }

    #[test]
    fn paints_every_tab_without_a_window() {
        let mut app = app();
        let theme = Theme::dark();
        let text = TextEngine::none();
        let size = Size::new(1120.0, 760.0);
        for tab in Tab::ALL {
            app.set_tab(tab);
            let mut scene = Scene::new();
            paint(&mut app, &mut scene, size, &theme, &text);
            assert!(scene.len() > 10, "strona {tab:?} powinna coś narysować");
        }
    }

    #[test]
    fn tab_switch_clicks_change_page() {
        let mut app = app();
        let theme = Theme::dark();
        let text = TextEngine::none();
        let size = Size::new(1120.0, 760.0);
        let mut scene = Scene::new();
        paint(&mut app, &mut scene, size, &theme, &text);
        let layout = chrome(&app, size, &theme, &text);
        let segments = ViewSwitcher::new(["a", "b", "c", "d", "e"]).segments(layout.tabs);
        let click = Event::PointerButton(libluna_core::PointerEvent {
            position: segments[3].center(),
            button: PointerButton::Left,
            state: ButtonState::Pressed,
            modifiers: libluna_core::Modifiers::NONE,
        });
        handle_events(&mut app, &[click], size, &theme, &text);
        assert_eq!(app.tab, Tab::Calendar);
    }

    #[test]
    fn calendar_day_click_selects_date() {
        let mut app = app();
        app.set_tab(Tab::Calendar);
        let theme = Theme::dark();
        let text = TextEngine::none();
        let size = Size::new(1120.0, 760.0);
        let mut scene = Scene::new();
        paint(&mut app, &mut scene, size, &theme, &text);
        let day_hit = app
            .hits
            .iter()
            .find(|(action, _)| matches!(action, Action::Day(15)))
            .map(|(_, rect)| rect.center())
            .expect("dzień 15 powinien mieć region kliknięcia");
        let click = Event::PointerButton(libluna_core::PointerEvent {
            position: day_hit,
            button: PointerButton::Left,
            state: ButtonState::Pressed,
            modifiers: libluna_core::Modifiers::NONE,
        });
        handle_events(&mut app, &[click], size, &theme, &text);
        assert_eq!(app.selected_date.day, 15);
    }

    #[test]
    fn form_modal_blocks_background_and_escape_closes() {
        let mut app = app();
        app.open_new_event();
        let theme = Theme::dark();
        let text = TextEngine::none();
        let size = Size::new(1120.0, 760.0);
        let mut scene = Scene::new();
        paint(&mut app, &mut scene, size, &theme, &text);
        assert!(app
            .hits
            .iter()
            .all(|(action, _)| !matches!(action, Action::Tab(_))));
        let escape = Event::Key(KeyEvent {
            keysym: KEY_ESCAPE,
            keycode: 0,
            text: None,
            state: ButtonState::Pressed,
            modifiers: libluna_core::Modifiers::NONE,
            repeat: false,
        });
        handle_events(&mut app, &[escape], size, &theme, &text);
        assert!(app.form.is_none());
    }

    #[test]
    fn timer_click_starts_and_pauses() {
        let mut app = app();
        app.set_tab(Tab::Timer);
        let theme = Theme::dark();
        let text = TextEngine::none();
        let size = Size::new(1120.0, 760.0);
        let mut scene = Scene::new();
        paint(&mut app, &mut scene, size, &theme, &text);
        let start = app
            .hits
            .iter()
            .find(|(action, _)| *action == Action::TimerToggle)
            .map(|(_, rect)| rect.center())
            .expect("przycisk Start");
        let event = Event::PointerButton(libluna_core::PointerEvent {
            position: start,
            button: PointerButton::Left,
            state: ButtonState::Pressed,
            modifiers: libluna_core::Modifiers::NONE,
        });
        handle_events(&mut app, &[event.clone()], size, &theme, &text);
        assert!(app.timer.running);
        handle_events(&mut app, &[event], size, &theme, &text);
        assert!(!app.timer.running);
    }

    #[test]
    fn world_clock_add_and_remove() {
        let mut app = app();
        app.prefs.world_clocks.clear();
        app.refresh_clock();
        let theme = Theme::dark();
        let text = TextEngine::none();
        let size = Size::new(1120.0, 760.0);
        let mut scene = Scene::new();
        paint(&mut app, &mut scene, size, &theme, &text);
        let add = app
            .hits
            .iter()
            .find(|(action, _)| *action == Action::AddZone)
            .map(|(_, rect)| rect.center())
            .expect("przycisk dodania strefy");
        let event = Event::PointerButton(libluna_core::PointerEvent {
            position: add,
            button: PointerButton::Left,
            state: ButtonState::Pressed,
            modifiers: libluna_core::Modifiers::NONE,
        });
        handle_events(&mut app, &[event], size, &theme, &text);
        assert!(app.picker.is_some());
    }

    #[test]
    fn menu_button_opens_and_escape_closes() {
        let mut app = app();
        let theme = Theme::dark();
        let text = TextEngine::none();
        let size = Size::new(1120.0, 760.0);
        let mut scene = Scene::new();
        paint(&mut app, &mut scene, size, &theme, &text);
        let anchor = menu_anchor(&app, size, &theme, &text);
        let click = Event::PointerButton(libluna_core::PointerEvent {
            position: anchor.center(),
            button: PointerButton::Left,
            state: ButtonState::Pressed,
            modifiers: libluna_core::Modifiers::NONE,
        });
        handle_events(&mut app, &[click], size, &theme, &text);
        assert!(app.menu.is_some());
        let escape = Event::Key(KeyEvent {
            keysym: KEY_ESCAPE,
            keycode: 0,
            text: None,
            state: ButtonState::Pressed,
            modifiers: libluna_core::Modifiers::NONE,
            repeat: false,
        });
        handle_events(&mut app, &[escape], size, &theme, &text);
        assert!(app.menu.is_none());
    }

    #[test]
    fn info_modals_close_with_escape() {
        let mut app = app();
        let theme = Theme::dark();
        let text = TextEngine::none();
        let size = Size::new(1120.0, 760.0);
        let escape = Event::Key(KeyEvent {
            keysym: KEY_ESCAPE,
            keycode: 0,
            text: None,
            state: ButtonState::Pressed,
            modifiers: libluna_core::Modifiers::NONE,
            repeat: false,
        });
        app.about_open = true;
        let mut scene = Scene::new();
        paint(&mut app, &mut scene, size, &theme, &text);
        handle_events(&mut app, &[escape.clone()], size, &theme, &text);
        assert!(!app.about_open);
        app.shortcuts_open = true;
        let mut scene = Scene::new();
        paint(&mut app, &mut scene, size, &theme, &text);
        handle_events(&mut app, &[escape], size, &theme, &text);
        assert!(!app.shortcuts_open);
    }
}
