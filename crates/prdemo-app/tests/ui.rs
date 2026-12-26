//! Headless UI regression tests driving `TrackerApp::draw` directly via `egui::Context::run_ui`
//! on Desktop (`1440×900`) and Mobile (`390×844` with `SafeInsets { top: 24, bottom: 48 }`).

use std::path::PathBuf;

use eframe::egui::{
    pos2, Context, Event, FontId, Key, Modifiers, Order, PointerButton, Pos2, RawInput, Rect,
};
use prdemo_app::camera::FollowTarget;
use prdemo_app::canvas::{short_kit, Selection};
use prdemo_app::cli::LaunchArgs;
use prdemo_app::hud_top::TopPopup;
use prdemo_app::inspector::{
    format_kill_feed_entry, AssetsSubTab, FeedFilter, FeedScope, InspectorTab,
};
use prdemo_app::{theme, SafeInsets, TrackerApp};
use prdemo_assets::AssetCatalog;
use prdemo_core::{KillEvent, Replay, Team};

const DESKTOP: Rect = Rect::from_min_max(pos2(0.0, 0.0), pos2(1440.0, 900.0));
const MOBILE: Rect = Rect::from_min_max(pos2(0.0, 0.0), pos2(390.0, 844.0));
const MOBILE_INSETS: SafeInsets = SafeInsets::new(24.0, 0.0, 48.0, 0.0);

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root")
        .to_path_buf()
}

fn load_demo(rel: &str) -> Replay {
    let bytes = std::fs::read(repo_root().join(rel)).expect("demo file exists");
    Replay::parse(&bytes).expect("demo parses cleanly")
}

fn setup_ctx() -> Context {
    let ctx = Context::default();
    theme::install(&ctx);
    ctx
}

fn step_frame(ctx: &Context, app: &mut TrackerApp, screen: Rect, time: f64, events: Vec<Event>) {
    let input = RawInput {
        screen_rect: Some(screen),
        time: Some(time),
        events,
        ..Default::default()
    };
    let mut out = ctx.run_ui(input, |ui| app.draw(ui));
    out.textures_delta.clear();
}

fn click_at(ctx: &Context, app: &mut TrackerApp, screen: Rect, pos: Pos2, base_time: f64) {
    step_frame(
        ctx,
        app,
        screen,
        base_time,
        vec![
            Event::PointerMoved(pos),
            Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            },
        ],
    );
    step_frame(
        ctx,
        app,
        screen,
        base_time + 0.05,
        vec![
            Event::PointerMoved(pos),
            Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            },
        ],
    );
    step_frame(ctx, app, screen, base_time + 0.10, vec![]);
}

#[test]
fn desktop_layout_scrub_feed_jump_and_hotkeys_on_kashan() {
    let ctx = setup_ctx();
    let mut app = TrackerApp::headless(LaunchArgs::default()).expect("headless app");
    let replay = load_demo("examples/tracker_2021_06_24_14_37_43_kashan_desert_gpm_cq_128.PRdemo");
    let total_ticks = replay.tick_count();
    let first_kill = replay
        .events
        .kills
        .first()
        .expect("kashan has kills")
        .clone();
    app.install_replay("kashan_desert".to_owned(), replay, Some(&ctx));

    // Settle layout across 2 frames
    step_frame(&ctx, &mut app, DESKTOP, 0.0, vec![]);
    step_frame(&ctx, &mut app, DESKTOP, 0.1, vec![]);

    let top = app.last_top_bar_rect.expect("top bar rect");
    let dock = app.last_dock_rect.expect("timeline dock rect");
    let canvas = app.last_canvas_rect.expect("canvas rect");
    let scrubber = app.last_scrubber_rect.expect("scrubber rect");
    let clock = app.last_clock_rect.expect("dedicated clock rect");

    assert!(top.height() >= 28.0 && top.bottom() <= canvas.top() + 1.0);
    assert!(dock.top() >= canvas.bottom() - 1.0 && dock.bottom() <= DESKTOP.bottom() + 1.0);
    assert!(canvas.width() > 900.0 && canvas.height() > 700.0);
    assert!(
        !scrubber.intersects(clock) && scrubber.right() <= clock.left() + 0.5,
        "timeline scrubber ({scrubber:?}) must NEVER overlap dedicated clock ({clock:?})"
    );

    // Click middle of scrubber -> jumps near 50% of match ticks
    click_at(&ctx, &mut app, DESKTOP, scrubber.center(), 0.2);
    let mid_tick = app.current_tick();
    assert!(
        mid_tick > total_ticks / 3 && mid_tick < (total_ticks * 2) / 3,
        "expected mid-match tick after scrubber click, got {mid_tick} / {total_ticks}"
    );

    // Switch to FEED tab (ALL scope) filtered to Kills, click first feed row -> jumps to T - 3s & locks sightline
    app.active_tab = InspectorTab::Feed;
    app.feed_filter = FeedFilter::Kills;
    app.feed_scope = FeedScope::All;
    step_frame(&ctx, &mut app, DESKTOP, 0.5, vec![]);
    step_frame(&ctx, &mut app, DESKTOP, 0.6, vec![]);

    let row_rect = app
        .last_first_feed_row_rect
        .expect("first feed row rendered");
    click_at(&ctx, &mut app, DESKTOP, row_rect.center(), 0.7);
    let expected_tick = first_kill
        .tick
        .saturating_sub(app.replay().unwrap().seconds_to_ticks(3.0))
        .max(1);
    assert_eq!(
        app.current_tick(),
        expected_tick,
        "clicking first kill feed item must jump straight to T - 3s pre-roll"
    );
    assert_eq!(
        app.locked_kill,
        Some(0),
        "clicking kill feed item must lock forensic sightline"
    );
    if first_kill.victim_pos.is_some() {
        assert!(
            app.highlight.is_some(),
            "clicking feed item with coordinates must highlight the incident"
        );
    }

    // Legacy squad hotkeys: `1` -> BLUFOR Sq 1, `Shift+2` -> OPFOR Sq 2
    step_frame(
        &ctx,
        &mut app,
        DESKTOP,
        1.0,
        vec![Event::Key {
            key: Key::Num1,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }],
    );
    assert_eq!(app.selected_squad, Some((Team::Blufor, 1)));

    step_frame(
        &ctx,
        &mut app,
        DESKTOP,
        1.1,
        vec![Event::Key {
            key: Key::Num2,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::SHIFT,
        }],
    );
    assert_eq!(app.selected_squad, Some((Team::Opfor, 2)));

    // Follow lock + Escape unwinds locked_kill then follow
    app.locked_kill = None;
    app.camera.follow = Some(FollowTarget::Player(1));
    step_frame(
        &ctx,
        &mut app,
        DESKTOP,
        1.2,
        vec![Event::Key {
            key: Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }],
    );
    assert!(app.camera.follow.is_none());

    // Tab toggles Match Scoreboard modal; M toggles Tactical Ruler
    step_frame(
        &ctx,
        &mut app,
        DESKTOP,
        1.3,
        vec![Event::Key {
            key: Key::Tab,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }],
    );
    assert!(app.scoreboard_open, "Tab key must open Match Scoreboard");
    step_frame(&ctx, &mut app, DESKTOP, 1.35, vec![]);
    step_frame(
        &ctx,
        &mut app,
        DESKTOP,
        1.4,
        vec![Event::Key {
            key: Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }],
    );
    assert!(!app.scoreboard_open, "Escape must close Match Scoreboard");

    step_frame(
        &ctx,
        &mut app,
        DESKTOP,
        1.5,
        vec![Event::Key {
            key: Key::M,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }],
    );
    assert!(app.ruler_mode, "M key must toggle Tactical Ruler");
    app.ruler_mode = false;

    // Desktop Selected-Entity Tactical Card renders cleanly inside canvas for Player, Vehicle & Projectile
    let state = app.replay().unwrap().state_at_tick(app.current_tick());
    if let Some(&pid) = state.players.keys().next() {
        app.selection = Selection::Player(pid);
        step_frame(&ctx, &mut app, DESKTOP, 1.6, vec![]);
        let card = app
            .last_detail_card_rect
            .expect("desktop player entity card");
        assert!(card.bottom() <= canvas.bottom() + 1.0 && card.left() >= canvas.left() - 1.0);
    }
    if let Some(&vid) = state.vehicles.keys().next() {
        app.selection = Selection::Vehicle(vid);
        step_frame(&ctx, &mut app, DESKTOP, 1.7, vec![]);
        let card = app
            .last_detail_card_rect
            .expect("desktop vehicle entity card");
        assert!(card.bottom() <= canvas.bottom() + 1.0);
    }
    if !app.replay().unwrap().events.projectile_tracks.is_empty() {
        app.selection = Selection::Projectile(0);
        step_frame(&ctx, &mut app, DESKTOP, 1.8, vec![]);
        let card = app
            .last_detail_card_rect
            .expect("desktop projectile entity card");
        assert!(card.bottom() <= canvas.bottom() + 1.0);
    }

    // Team color semantic invariant: OPFOR (Team 1) is Red, BLUFOR (Team 2) is Blue
    assert_eq!(theme::team_color(Team::Opfor), theme::OPFOR_RED);
    assert_eq!(theme::team_color(Team::Blufor), theme::BLUFOR_BLUE);
}

#[test]
fn mobile_safe_insets_dock_sheet_popup_and_backdrop_guard_on_korengal() {
    let ctx = setup_ctx();
    let mut app = TrackerApp::headless(LaunchArgs::default()).expect("headless app");
    app.set_safe_insets(MOBILE_INSETS);

    let replay =
        load_demo("examples/tracker_2018_04_06_00_24_26_korengal_gpm_insurgency_64.PRdemo");
    let first_kill = replay
        .events
        .kills
        .first()
        .expect("korengal has kills")
        .clone();
    app.install_replay("korengal".to_owned(), replay, Some(&ctx));
    app.seek_to_tick(2000);

    let safe_bottom = MOBILE.bottom() - MOBILE_INSETS.bottom; // 796.0

    // Settle mobile layout
    step_frame(&ctx, &mut app, MOBILE, 0.0, vec![]);
    step_frame(&ctx, &mut app, MOBILE, 0.1, vec![]);

    let top = app.last_top_bar_rect.expect("mobile top bar");
    let dock = app.last_dock_rect.expect("mobile playback dock");
    assert!(
        top.height() >= MOBILE_INSETS.top + 30.0,
        "mobile top bar must include safe top inset padding"
    );
    assert!(
        dock.bottom() <= safe_bottom + 0.5,
        "mobile playback dock visual bottom ({}) must stay above safe bottom ({safe_bottom})",
        dock.bottom()
    );

    // Open mobile slide-up bottom sheet and verify ALL 4 tabs stay strictly above safe_bottom
    app.mobile_sheet_open = true;
    for (idx, tab) in [
        InspectorTab::Squads,
        InspectorTab::Feed,
        InspectorTab::Assets,
        InspectorTab::Layers,
    ]
    .into_iter()
    .enumerate()
    {
        app.active_tab = tab;
        step_frame(&ctx, &mut app, MOBILE, 0.2 + idx as f64 * 0.1, vec![]);
        step_frame(&ctx, &mut app, MOBILE, 0.25 + idx as f64 * 0.1, vec![]);
        let sheet = app.last_sheet_rect.expect("mobile sheet rect");
        assert!(
            sheet.bottom() <= safe_bottom + 0.5,
            "mobile sheet tab {tab:?} bottom ({}) exceeded safe bottom ({safe_bottom})",
            sheet.bottom()
        );
    }

    // Tapping outside the mobile sheet on the backdrop closes sheet WITHOUT selecting any map entity
    app.selection = Selection::None;
    let sheet = app.last_sheet_rect.expect("sheet rect");
    let backdrop_point = pos2(MOBILE.center().x, (top.bottom() + sheet.top()) * 0.5);
    click_at(&ctx, &mut app, MOBILE, backdrop_point, 1.0);
    assert!(
        !app.mobile_sheet_open,
        "tapping backdrop above sheet must close mobile bottom sheet"
    );
    assert_eq!(
        app.selection,
        Selection::None,
        "closing mobile sheet via backdrop must not select any map entity underneath"
    );

    // Clicking a FEED item on mobile jumps timestamp AND auto-closes the sheet
    app.mobile_sheet_open = true;
    app.active_tab = InspectorTab::Feed;
    app.feed_filter = FeedFilter::Kills;
    app.feed_scope = FeedScope::All;
    step_frame(&ctx, &mut app, MOBILE, 1.4, vec![]);
    step_frame(&ctx, &mut app, MOBILE, 1.5, vec![]);
    let row = app.last_first_feed_row_rect.expect("mobile feed row");
    click_at(&ctx, &mut app, MOBILE, row.center(), 1.6);
    let expected_tick = first_kill
        .tick
        .saturating_sub(app.replay().unwrap().seconds_to_ticks(3.0))
        .max(1);
    assert_eq!(app.current_tick(), expected_tick);
    assert!(
        !app.mobile_sheet_open,
        "jumping to a FEED event on mobile must close the bottom sheet"
    );

    // Opening mobile OPEN popup stays strictly above safe_bottom
    app.active_popup = TopPopup::MobileOpen;
    step_frame(&ctx, &mut app, MOBILE, 2.0, vec![]);
    step_frame(&ctx, &mut app, MOBILE, 2.1, vec![]);
    let popup = app.last_popup_rect.expect("mobile open popup");
    assert!(
        popup.bottom() <= safe_bottom + 0.5,
        "mobile OPEN popup bottom ({}) exceeded safe bottom ({safe_bottom})",
        popup.bottom()
    );
    app.active_popup = TopPopup::None;

    // Entity tap detail card stays strictly above dock & safe_bottom
    let any_player_id = app
        .replay()
        .and_then(|r| {
            r.state_at_tick(app.current_tick())
                .players
                .keys()
                .next()
                .copied()
        })
        .expect("korengal has players");
    app.selection = Selection::Player(any_player_id);
    step_frame(&ctx, &mut app, MOBILE, 2.4, vec![]);
    step_frame(&ctx, &mut app, MOBILE, 2.5, vec![]);
    let card = app.last_detail_card_rect.expect("mobile entity card");
    assert!(
        card.bottom() <= safe_bottom + 0.5,
        "mobile entity detail card bottom ({}) exceeded safe bottom ({safe_bottom})",
        card.bottom()
    );
}

#[test]
fn small_portrait_phone_360x640_layout_and_safe_insets() {
    let screen = Rect::from_min_max(pos2(0.0, 0.0), pos2(360.0, 640.0));
    let insets = SafeInsets::new(24.0, 0.0, 48.0, 0.0);
    assert!(prdemo_app::safe_insets::is_mobile_layout(screen));

    let ctx = setup_ctx();
    let mut app = TrackerApp::headless(LaunchArgs::default()).expect("headless app");
    app.set_safe_insets(insets);
    let replay = load_demo("examples/tracker_2021_06_24_14_37_43_kashan_desert_gpm_cq_128.PRdemo");
    app.install_replay("kashan_desert".to_owned(), replay, Some(&ctx));

    let safe_bottom = screen.bottom() - insets.bottom; // 592.0
    step_frame(&ctx, &mut app, screen, 0.0, vec![]);
    step_frame(&ctx, &mut app, screen, 0.1, vec![]);

    let dock = app.last_dock_rect.expect("360x640 dock");
    let canvas = app.last_canvas_rect.expect("360x640 canvas");
    assert!(dock.bottom() <= safe_bottom + 0.5);
    assert!(canvas.width() >= 340.0 && canvas.height() >= 380.0);

    app.mobile_sheet_open = true;
    app.active_tab = InspectorTab::Layers;
    step_frame(&ctx, &mut app, screen, 0.2, vec![]);
    step_frame(&ctx, &mut app, screen, 0.3, vec![]);
    let sheet = app.last_sheet_rect.expect("360x640 sheet");
    assert!(sheet.bottom() <= safe_bottom + 0.5);
    assert!(sheet.right() <= screen.right() + 0.5);

    app.mobile_sheet_open = false;
    app.active_popup = TopPopup::MobileOpen;
    step_frame(&ctx, &mut app, screen, 0.4, vec![]);
    step_frame(&ctx, &mut app, screen, 0.5, vec![]);
    let popup = app.last_popup_rect.expect("360x640 popup");
    assert!(popup.bottom() <= safe_bottom + 0.5);
}

#[test]
fn iphone_portrait_390x844_with_ios_safe_insets() {
    let screen = Rect::from_min_max(pos2(0.0, 0.0), pos2(390.0, 844.0));
    let ios_insets = SafeInsets::new(47.0, 0.0, 34.0, 0.0);
    assert!(prdemo_app::safe_insets::is_mobile_layout(screen));

    let ctx = setup_ctx();
    let mut app = TrackerApp::headless(LaunchArgs::default()).expect("headless app");
    app.set_safe_insets(ios_insets);
    let replay = load_demo("examples/tracker_2021_06_24_14_37_43_kashan_desert_gpm_cq_128.PRdemo");
    app.install_replay("kashan_desert".to_owned(), replay, Some(&ctx));

    let safe_bottom = screen.bottom() - ios_insets.bottom; // 810.0
    step_frame(&ctx, &mut app, screen, 0.0, vec![]);
    step_frame(&ctx, &mut app, screen, 0.1, vec![]);

    let top = app.last_top_bar_rect.expect("iOS top bar");
    let dock = app.last_dock_rect.expect("iOS bottom dock");
    assert!(
        top.height() >= ios_insets.top + 40.0,
        "iOS top bar must clear Dynamic Island (47pt) + >=40pt touch height"
    );
    assert!(dock.bottom() <= safe_bottom + 0.5);

    app.mobile_sheet_open = true;
    app.active_tab = InspectorTab::Feed;
    step_frame(&ctx, &mut app, screen, 0.2, vec![]);
    step_frame(&ctx, &mut app, screen, 0.3, vec![]);
    let sheet = app.last_sheet_rect.expect("iOS sheet");
    assert!(sheet.top() >= ios_insets.top + 40.0);
    assert!(sheet.bottom() <= safe_bottom + 0.5);
}

#[test]
fn rotated_landscape_phone_844x390_uses_compact_touch_layout() {
    let screen = Rect::from_min_max(pos2(0.0, 0.0), pos2(844.0, 390.0));
    let landscape_insets = SafeInsets::new(0.0, 47.0, 21.0, 47.0);
    // Must remain in mobile/compact touch mode even though width >= 720!
    assert!(
        prdemo_app::safe_insets::is_mobile_layout(screen),
        "844x390 rotated landscape phone must stay in compact mobile layout"
    );

    let ctx = setup_ctx();
    let mut app = TrackerApp::headless(LaunchArgs::default()).expect("headless app");
    app.set_safe_insets(landscape_insets);
    let replay = load_demo("examples/tracker_2021_06_24_14_37_43_kashan_desert_gpm_cq_128.PRdemo");
    app.install_replay("kashan_desert".to_owned(), replay, Some(&ctx));

    let safe_bottom = screen.bottom() - landscape_insets.bottom; // 369.0
    step_frame(&ctx, &mut app, screen, 0.0, vec![]);
    step_frame(&ctx, &mut app, screen, 0.1, vec![]);

    let canvas = app.last_canvas_rect.expect("landscape canvas");
    let dock = app.last_dock_rect.expect("landscape dock");
    // Full-width canvas (not crushed by a desktop sidebar!)
    assert!(
        canvas.width() >= 800.0 && canvas.height() >= 200.0,
        "landscape phone map canvas must stay uncrushed: {canvas:?}"
    );
    assert!(
        dock.bottom() <= safe_bottom + 0.5,
        "landscape dock bottom ({}) exceeded safe_bottom ({safe_bottom})",
        dock.bottom()
    );

    // Slide-up sheet clears left/right notch insets AND stays strictly above safe_bottom
    app.mobile_sheet_open = true;
    app.active_tab = InspectorTab::Squads;
    step_frame(&ctx, &mut app, screen, 0.2, vec![]);
    step_frame(&ctx, &mut app, screen, 0.3, vec![]);
    let sheet = app.last_sheet_rect.expect("landscape sheet");
    assert!(sheet.bottom() <= safe_bottom + 0.5);
    assert!(sheet.left() >= landscape_insets.left - 0.5);
    assert!(sheet.right() <= screen.right() - landscape_insets.right + 0.5);

    // OPEN popup stays strictly inside safe bounds
    app.mobile_sheet_open = false;
    app.active_popup = TopPopup::MobileOpen;
    step_frame(&ctx, &mut app, screen, 0.4, vec![]);
    step_frame(&ctx, &mut app, screen, 0.5, vec![]);
    let popup = app.last_popup_rect.expect("landscape popup");
    assert!(popup.bottom() <= safe_bottom + 0.5);
}

#[test]
fn tablet_portrait_768x1024_uses_docked_layout_with_roomy_canvas() {
    let screen = Rect::from_min_max(pos2(0.0, 0.0), pos2(768.0, 1024.0));
    let tablet_insets = SafeInsets::new(24.0, 0.0, 20.0, 0.0);
    assert!(
        !prdemo_app::safe_insets::is_mobile_layout(screen),
        "768x1024 tablet should use docked layout"
    );

    let ctx = setup_ctx();
    let mut app = TrackerApp::headless(LaunchArgs::default()).expect("headless app");
    app.set_safe_insets(tablet_insets);
    let replay = load_demo("examples/tracker_2021_06_24_14_37_43_kashan_desert_gpm_cq_128.PRdemo");
    app.install_replay("kashan_desert".to_owned(), replay, Some(&ctx));

    step_frame(&ctx, &mut app, screen, 0.0, vec![]);
    step_frame(&ctx, &mut app, screen, 0.1, vec![]);

    let canvas = app.last_canvas_rect.expect("tablet canvas");
    let dock = app.last_dock_rect.expect("tablet timeline bar");
    let scrubber = app.last_scrubber_rect.expect("tablet scrubber");
    let clock = app.last_clock_rect.expect("tablet clock");
    assert!(
        !scrubber.intersects(clock) && scrubber.right() <= clock.left() + 0.5,
        "tablet timeline scrubber ({scrubber:?}) must not overlap clock ({clock:?})"
    );
    assert!(
        canvas.width() >= 450.0 && canvas.height() >= 850.0,
        "tablet canvas should stay roomy next to docked inspector: {canvas:?}"
    );
    assert!(
        dock.bottom() <= screen.bottom() - tablet_insets.bottom + 0.5,
        "tablet timeline bar must clear bottom safe inset"
    );
}

#[test]
fn empty_landing_screen_renders_cleanly_without_clipping_across_viewports() {
    let cases = [
        ("desktop_1440x900", DESKTOP, SafeInsets::default()),
        (
            "iphone_portrait_390x844",
            MOBILE,
            SafeInsets::new(47.0, 0.0, 34.0, 0.0),
        ),
        (
            "landscape_phone_844x390",
            Rect::from_min_max(pos2(0.0, 0.0), pos2(844.0, 390.0)),
            SafeInsets::new(0.0, 47.0, 21.0, 47.0),
        ),
    ];

    for (name, screen, insets) in cases {
        let ctx = setup_ctx();
        let mut app = TrackerApp::headless(LaunchArgs::default()).expect("headless app");
        app.set_safe_insets(insets);

        // Settle 3 frames so measured lobby card height stabilizes
        step_frame(&ctx, &mut app, screen, 0.0, vec![]);
        step_frame(&ctx, &mut app, screen, 0.1, vec![]);
        step_frame(&ctx, &mut app, screen, 0.2, vec![]);

        // Dead timeline bar AND redundant top header bar must remain hidden on empty home screen
        assert!(
            app.last_dock_rect.is_none(),
            "{name}: bottom timeline must be hidden on empty lobby"
        );
        assert!(
            app.last_top_bar_rect.is_none(),
            "{name}: redundant top header bar must be hidden on empty home screen"
        );

        let card = app.last_lobby_card_rect.expect("empty lobby briefing card");
        let cta = app.last_lobby_cta_rect.expect("primary CTA row");
        let safe_bottom = screen.bottom() - insets.bottom;

        assert!(
            card.left() >= insets.left - 0.5 && card.right() <= screen.right() - insets.right + 0.5,
            "{name}: lobby card horizontal bounds ({card:?}) exceeded safe width"
        );
        assert!(
            card.top() >= insets.top - 0.5,
            "{name}: lobby content top ({}) clipped into SafeInsets.top ({})",
            card.top(),
            insets.top
        );
        assert!(
            cta.bottom() <= safe_bottom + 0.5,
            "{name}: primary CTA row bottom ({}) clipped past safe_bottom ({safe_bottom})",
            cta.bottom()
        );
        // On full-height desktop and portrait phone, the entire home workspace fits without clipping
        if screen.height() >= 600.0 {
            assert!(
                card.bottom() <= safe_bottom + 0.5,
                "{name}: full home workspace bottom ({}) clipped past safe_bottom ({safe_bottom})",
                card.bottom()
            );
        }
        // Desktop home screen uses an asymmetric left-aligned utility layout (not a dead-centered modal)
        if name == "desktop_1440x900" {
            assert!(
                card.center().x < screen.center().x - 40.0,
                "desktop home workspace ({card:?}) should sit asymmetrically left of center ({})",
                screen.center().x
            );
        }
    }
}

#[test]
fn feed_live_scope_prevents_spoilers_and_formats_suicides_cleanly() {
    let catalog = AssetCatalog::load_embedded().expect("embedded catalog");

    // Self-kill formatting omits `[?]` and redundant `(suicide)` suffix
    let suicide = KillEvent {
        tick: 100,
        attacker_id: 7,
        attacker_name: "nico_the_dude".to_owned(),
        attacker_team: Team::Opfor,
        attacker_squad: 1,
        attacker_pos: None,
        victim_id: 7,
        victim_name: "nico_the_dude".to_owned(),
        victim_team: Team::Opfor,
        victim_pos: None,
        weapon: "?".to_owned(),
        distance_m: Some(0),
        is_teamkill: true,
    };
    let (tag, text) = format_kill_feed_entry(&suicide, &catalog);
    assert_eq!(tag, "SUICIDE");
    assert_eq!(text, "nico_the_dude");
    assert!(!text.contains("[?]"));
    assert!(!text.contains("(suicide)"));

    // Humanized PR weapon display names + clean `(384m)` distance separation
    let kill = KillEvent {
        tick: 150,
        attacker_id: 1,
        attacker_name: "Alpha".to_owned(),
        attacker_team: Team::Blufor,
        attacker_squad: 1,
        attacker_pos: None,
        victim_id: 2,
        victim_name: "prototype001".to_owned(),
        victim_team: Team::Opfor,
        victim_pos: None,
        weapon: "uslmg_m249elcandeployed".to_owned(),
        distance_m: Some(384),
        is_teamkill: false,
    };
    let (ktag, ktext) = format_kill_feed_entry(&kill, &catalog);
    assert_eq!(ktag, "KILL");
    assert!(
        ktext.contains("[M249 Elcan Deployed]") && ktext.contains("prototype001 (384m)"),
        "expected humanized weapon & separated distance, got: {ktext}"
    );

    // Uppercase multi-word kit role labels
    assert_eq!(short_kit(""), "INFANTRY");
    assert_eq!(short_kit("us_riflemanat"), "RIFLEMAN AT");
    assert_eq!(short_kit("gb_specialist_alt"), "SPECIALIST");

    // Live scope at tick 1 hides future kills (spoiler-free default!)
    let ctx = setup_ctx();
    let mut app = TrackerApp::headless(LaunchArgs::default()).expect("headless app");
    let replay = load_demo("examples/tracker_2021_06_24_14_37_43_kashan_desert_gpm_cq_128.PRdemo");
    app.install_replay("kashan_desert".to_owned(), replay, Some(&ctx));
    assert_eq!(app.feed_scope, FeedScope::Live);
    app.active_tab = InspectorTab::Feed;
    app.feed_filter = FeedFilter::Kills;
    step_frame(&ctx, &mut app, DESKTOP, 0.0, vec![]);
    assert!(
        app.last_first_feed_row_rect.is_none(),
        "LIVE feed at tick 1 must not spoil future kills"
    );
}

#[test]
fn squads_zero_right_edge_clipping_and_scoreboard_fit_desktop() {
    let ctx = setup_ctx();
    let mut app = TrackerApp::headless(LaunchArgs::default()).expect("headless app");
    let replay = load_demo("examples/tracker_2021_06_24_14_37_43_kashan_desert_gpm_cq_128.PRdemo");
    app.install_replay("kashan_desert".to_owned(), replay, Some(&ctx));
    app.seek_to_tick(2500);
    app.active_tab = InspectorTab::Squads;

    // Verify SQUADS [P]/[F] controls stay strictly inside inspector right edge on Desktop AND Tablet
    for screen in [
        DESKTOP,
        Rect::from_min_max(pos2(0.0, 0.0), pos2(768.0, 1024.0)),
    ] {
        step_frame(&ctx, &mut app, screen, 0.0, vec![]);
        step_frame(&ctx, &mut app, screen, 0.1, vec![]);
        let panel = app.last_inspector_panel_rect.expect("inspector panel rect");
        let max_btn_x = app
            .last_squad_action_max_x
            .expect("squad [P]/[F] button right edge");
        assert!(
            max_btn_x <= panel.right() - 2.0,
            "SQUADS [F] button right edge ({max_btn_x}) clipped against inspector panel right ({}) on {screen:?}",
            panel.right()
        );
        assert!(
            app.last_squad_kit_icons_drawn > 0,
            "SQUADS rows must render a fixed kit icon slot on {screen:?}"
        );
    }

    // Verify fixed-column Match Scoreboard modal fits cleanly inside 1440x900
    app.scoreboard_open = true;
    step_frame(&ctx, &mut app, DESKTOP, 0.2, vec![]);
    step_frame(&ctx, &mut app, DESKTOP, 0.3, vec![]);
    let sb = app
        .last_scoreboard_modal_rect
        .expect("scoreboard modal rect");
    assert!(
        sb.left() >= DESKTOP.left()
            && sb.right() <= DESKTOP.right()
            && sb.top() >= DESKTOP.top()
            && sb.bottom() <= DESKTOP.bottom(),
        "scoreboard modal ({sb:?}) must fit cleanly inside 1440x900"
    );
}

#[test]
fn global_scrollbars_never_overlap_content_across_all_views() {
    let ctx = setup_ctx();
    let mut app = TrackerApp::headless(LaunchArgs::default()).expect("headless app");
    let replay = load_demo("examples/tracker_2021_06_24_14_37_43_kashan_desert_gpm_cq_128.PRdemo");
    app.install_replay("kashan_desert".to_owned(), replay, Some(&ctx));
    app.seek_to_tick(3000);
    app.feed_scope = FeedScope::All;
    app.destroyed_scope = FeedScope::All;

    let mut t = 0.0;
    for (label, screen, is_mobile) in [
        ("desktop_1440x900", DESKTOP, false),
        ("mobile_390x844", MOBILE, true),
    ] {
        app.set_safe_insets(if is_mobile {
            MOBILE_INSETS
        } else {
            SafeInsets::default()
        });
        app.scoreboard_open = false;
        app.mobile_sheet_open = is_mobile;

        for (tab_name, tab, assets_sub) in [
            ("SQUADS", InspectorTab::Squads, AssetsSubTab::Active),
            ("FEED", InspectorTab::Feed, AssetsSubTab::Active),
            ("ASSETS_ACTIVE", InspectorTab::Assets, AssetsSubTab::Active),
            (
                "ASSETS_DESTROYED",
                InspectorTab::Assets,
                AssetsSubTab::Destroyed,
            ),
            ("LAYERS", InspectorTab::Layers, AssetsSubTab::Active),
        ] {
            app.active_tab = tab;
            app.assets_tab = assets_sub;
            // Two frames let egui settle scroll-bar gutter animation
            step_frame(&ctx, &mut app, screen, t, vec![]);
            t += 0.1;
            step_frame(&ctx, &mut app, screen, t, vec![]);
            t += 0.1;

            let scroll_style = ctx.global_style().spacing.scroll;
            assert!(
                !scroll_style.floating,
                "{label}/{tab_name}: ScrollStyle::floating must be false globally"
            );
            let expected_bar_w = if is_mobile { 4.0 } else { 6.0 };
            assert!(
                (scroll_style.bar_width - expected_bar_w).abs() < 0.01,
                "{label}/{tab_name}: expected bar_width {expected_bar_w}, got {}",
                scroll_style.bar_width
            );

            let panel = app
                .last_inspector_panel_rect
                .unwrap_or_else(|| panic!("{label}/{tab_name}: missing inspector panel rect"));
            let viewport = app
                .last_scroll_viewport_rect
                .unwrap_or_else(|| panic!("{label}/{tab_name}: missing scroll viewport rect"));
            let widget_max_x = app
                .last_scroll_widget_max_x
                .unwrap_or_else(|| panic!("{label}/{tab_name}: missing rendered widget max_x"));

            // Solid scrollbar gutter (`bar_inner_margin + bar_width + bar_outer_margin`) MUST sit
            // strictly to the right of `viewport.right()` inside the panel.
            let min_gutter = scroll_style.bar_width + scroll_style.bar_inner_margin;
            assert!(
                viewport.right() <= panel.right() - min_gutter,
                "{label}/{tab_name}: scroll viewport ({}) did not reserve solid scrollbar gutter inside panel ({})",
                viewport.right(),
                panel.right()
            );
            // Every row's rightmost interactive widget MUST stay strictly inside `viewport.right()`
            // with crisp inner padding and zero overlap against the scrollbar gutter!
            assert!(
                widget_max_x <= viewport.right() - 4.0,
                "{label}/{tab_name}: rightmost widget ({widget_max_x}) encroached on scroll viewport right ({}) / scrollbar gutter",
                viewport.right()
            );
        }

        // Match Scoreboard modal columns (2 columns on Desktop, 1 on Mobile)
        app.mobile_sheet_open = false;
        app.scoreboard_open = true;
        step_frame(&ctx, &mut app, screen, t, vec![]);
        t += 0.1;
        step_frame(&ctx, &mut app, screen, t, vec![]);
        t += 0.1;

        assert!(
            !app.last_scoreboard_scroll_checks.is_empty(),
            "{label}/SCOREBOARD: expected scoreboard scroll viewport checks"
        );
        if !is_mobile {
            assert_eq!(
                app.last_scoreboard_scroll_checks.len(),
                2,
                "{label}/SCOREBOARD: expected both OPFOR and BLUFOR scroll checks"
            );
        }
        for (idx, (col_viewport, tk_max_x)) in app.last_scoreboard_scroll_checks.iter().enumerate()
        {
            assert!(
                *tk_max_x <= col_viewport.right() - 4.0,
                "{label}/SCOREBOARD col {idx}: TK column right edge ({tk_max_x}) encroached on scroll viewport right ({})",
                col_viewport.right()
            );
        }
    }
}

fn assert_rect_eq(label: &str, a: Rect, b: Rect) {
    let diff = (a.left() - b.left())
        .abs()
        .max((a.top() - b.top()).abs())
        .max((a.right() - b.right()).abs())
        .max((a.bottom() - b.bottom()).abs());
    assert!(
        diff <= 0.01,
        "{label} shifted by {diff:.4} px (baseline={a:?}, current={b:?})"
    );
}

#[test]
fn timeline_zero_jitter_fixed_geometry_and_tooltip_layer() {
    let ctx = setup_ctx();

    // 1. Verify FontFamily::Monospace renders true tabular digits (0–9 identical advance width).
    let mut widths = Vec::new();
    let mut out = ctx.run_ui(
        RawInput {
            screen_rect: Some(DESKTOP),
            time: Some(0.0),
            ..Default::default()
        },
        |ui| {
            let p = ui.painter();
            for sample in ["00:00:00", "11:11:11", "44:44:44", "77:77:77", "88:88:88"] {
                let w = p
                    .layout_no_wrap(sample.to_owned(), FontId::monospace(11.5), theme::TEXT)
                    .size()
                    .x;
                widths.push((sample, w));
            }
        },
    );
    out.textures_delta.clear();
    let base_w = widths[0].1;
    for (sample, w) in &widths[1..] {
        assert!(
            (*w - base_w).abs() <= 0.01,
            "Monospace digits must be tabular: '{sample}' width ({w}) != '00:00:00' width ({base_w})"
        );
    }

    // 2. Load 20,557-tick Korengal replay so we can test T8, T111, T8888, T10203 directly.
    let mut app = TrackerApp::headless(LaunchArgs::default()).expect("headless app");
    let mut replay =
        load_demo("examples/tracker_2018_04_06_00_24_26_korengal_gpm_insurgency_64.PRdemo");
    replay
        .events
        .add_bookmark(10203, "Ambush test mark".to_owned());
    app.install_replay("korengal".to_owned(), replay, Some(&ctx));
    app.seek_to_tick(8);
    app.is_playing = false;
    app.speed = 1.0;

    // Settle initial layout
    step_frame(&ctx, &mut app, DESKTOP, 0.1, vec![]);
    step_frame(&ctx, &mut app, DESKTOP, 0.2, vec![]);

    let base_panel = app.last_bottom_panel_rect.expect("bottom panel rect");
    let base_dock = app.last_dock_rect.expect("dock rect");
    let base_scrubber = app.last_scrubber_rect.expect("scrubber rect");
    let base_clock = app.last_clock_rect.expect("clock rect");
    let base_canvas = app.last_canvas_rect.expect("canvas rect");

    assert!(
        base_scrubber.right() <= base_clock.left() - 6.0,
        "scrubber ({base_scrubber:?}) must have clean separation before clock ({base_clock:?})"
    );

    let scrub_center = base_scrubber.center();
    let scrub_right = pos2(base_scrubber.right() - 4.0, base_scrubber.center().y);
    let clock_center = base_clock.center();

    // 3. Step across varying digit shapes, tick lengths, PLAY/PAUSE, 0.5x/64x, and stationary hovers.
    let cases = [
        ("T8_paused_0.5x", 8usize, false, 0.5f32, None),
        ("T111_playing_1x", 111, true, 1.0, None),
        (
            "T8888_paused_16x_hover_mid",
            8888,
            false,
            16.0,
            Some(scrub_center),
        ),
        (
            "T10203_playing_64x_hover_right_1",
            10203,
            true,
            64.0,
            Some(scrub_right),
        ),
        (
            "T10203_playing_64x_hover_right_2",
            10203,
            true,
            64.0,
            Some(scrub_right),
        ),
        (
            "T10203_paused_0.5x_hover_clock",
            10203,
            false,
            0.5,
            Some(clock_center),
        ),
    ];

    let mut time_s = 0.3;
    for (name, tick, playing, speed, hover) in cases {
        app.seek_to_tick(tick);
        app.is_playing = playing;
        app.speed = speed;
        let events = hover
            .map(|p| vec![Event::PointerMoved(p)])
            .unwrap_or_default();
        step_frame(&ctx, &mut app, DESKTOP, time_s, events);
        time_s += 0.05;

        assert_rect_eq(
            &format!("{name}/bottom_panel_rect"),
            base_panel,
            app.last_bottom_panel_rect.expect("bottom panel"),
        );
        assert_rect_eq(
            &format!("{name}/dock_rect"),
            base_dock,
            app.last_dock_rect.expect("dock"),
        );
        assert_rect_eq(
            &format!("{name}/scrubber_rect"),
            base_scrubber,
            app.last_scrubber_rect.expect("scrubber"),
        );
        assert_rect_eq(
            &format!("{name}/clock_rect"),
            base_clock,
            app.last_clock_rect.expect("clock"),
        );
        assert_rect_eq(
            &format!("{name}/canvas_rect"),
            base_canvas,
            app.last_canvas_rect.expect("canvas"),
        );

        if hover == Some(scrub_center) || hover == Some(scrub_right) {
            let preview = app
                .last_timeline_hover_preview_rect
                .unwrap_or_else(|| panic!("{name}: expected timeline hover preview rect"));
            assert_eq!(
                app.last_timeline_hover_preview_order,
                Some(Order::Tooltip),
                "{name}: hover preview must render in Order::Tooltip"
            );
            assert_eq!(
                app.last_timeline_hover_preview_interactable,
                Some(false),
                "{name}: hover preview must be non-interactive (cannot steal scrubber hover)"
            );
            assert!(
                preview.left() >= DESKTOP.left() + 5.0 && preview.right() <= DESKTOP.right() - 5.0,
                "{name}: hover preview ({preview:?}) must stay clamped inside screen_rect"
            );
            assert!(
                preview.bottom() <= base_panel.top() - 4.0,
                "{name}: hover preview ({preview:?}) must sit cleanly ABOVE bottom panel ({base_panel:?})"
            );
        }
    }
}
