//! Headless UI regression tests driving `TrackerApp::draw` directly via `egui::Context::run_ui`
//! on Desktop (`1440×900`) and Mobile (`390×844` with `SafeInsets { top: 24, bottom: 48 }`).

use std::path::PathBuf;

use eframe::egui::{pos2, Context, Event, Key, Modifiers, PointerButton, Pos2, RawInput, Rect};
use prdemo_app::camera::FollowTarget;
use prdemo_app::canvas::Selection;
use prdemo_app::cli::LaunchArgs;
use prdemo_app::hud_top::TopPopup;
use prdemo_app::inspector::{FeedFilter, InspectorTab};
use prdemo_app::{theme, SafeInsets, TrackerApp};
use prdemo_core::{Replay, Team};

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

    assert!(top.height() >= 28.0 && top.bottom() <= canvas.top() + 1.0);
    assert!(dock.top() >= canvas.bottom() - 1.0 && dock.bottom() <= DESKTOP.bottom() + 1.0);
    assert!(canvas.width() > 900.0 && canvas.height() > 700.0);

    // Click middle of scrubber -> jumps near 50% of match ticks
    click_at(&ctx, &mut app, DESKTOP, scrubber.center(), 0.2);
    let mid_tick = app.current_tick();
    assert!(
        mid_tick > total_ticks / 3 && mid_tick < (total_ticks * 2) / 3,
        "expected mid-match tick after scrubber click, got {mid_tick} / {total_ticks}"
    );

    // Switch to FEED tab filtered to Kills, click first feed row -> jumps to first_kill.tick - 1
    app.active_tab = InspectorTab::Feed;
    app.feed_filter = FeedFilter::Kills;
    step_frame(&ctx, &mut app, DESKTOP, 0.5, vec![]);
    step_frame(&ctx, &mut app, DESKTOP, 0.6, vec![]);

    let row_rect = app
        .last_first_feed_row_rect
        .expect("first feed row rendered");
    click_at(&ctx, &mut app, DESKTOP, row_rect.center(), 0.7);
    assert_eq!(
        app.current_tick(),
        first_kill.tick.saturating_sub(1).max(1),
        "clicking first kill feed item must jump straight to its timestamp"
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

    // Follow lock + Escape cancel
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
    step_frame(&ctx, &mut app, MOBILE, 1.4, vec![]);
    step_frame(&ctx, &mut app, MOBILE, 1.5, vec![]);
    let row = app.last_first_feed_row_rect.expect("mobile feed row");
    click_at(&ctx, &mut app, MOBILE, row.center(), 1.6);
    assert_eq!(app.current_tick(), first_kill.tick.saturating_sub(1).max(1));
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
    assert!(
        canvas.width() >= 450.0 && canvas.height() >= 850.0,
        "tablet canvas should stay roomy next to docked inspector: {canvas:?}"
    );
    assert!(
        dock.bottom() <= screen.bottom() - tablet_insets.bottom + 0.5,
        "tablet timeline bar must clear bottom safe inset"
    );
}
