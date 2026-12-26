//! Main `TrackerApp` state, playback engine, keyboard shortcuts, lazy map eviction,
//! BF5/BF6 Empty Tactical Lobby, and responsive Desktop + Mobile HUD orchestration.

use std::error::Error;

use eframe::egui::{
    self, pos2, vec2, Align2, CentralPanel, Color32, ColorImage, Context, CornerRadius, FontId, Id,
    Image, Key, Margin, Panel, Rect, RichText, Sense, Stroke, StrokeKind, TextEdit, TextureHandle,
    TextureOptions, Ui,
};
use prdemo_assets::{decode_png, AssetCatalog, RgbaTexture};
use prdemo_core::{InterpolatedWorld, Replay, Team, Vec3i16, WorldState};

use crate::camera::Camera;
use crate::canvas::{
    draw_map_canvas, CanvasDrawContext, CanvasInteractionState, IncidentHighlight, LayerSettings,
    Selection, TrailMode,
};
use crate::cli::LaunchArgs;
use crate::fetch::{AsyncLoader, LoadEvent, EXAMPLES};
use crate::hud_timeline::{draw_timeline, panel_exact_height, TimelineInput};
use crate::hud_top::{draw_top_hud, TopHudInput, TopPopup};
use crate::inspector::{
    draw_desktop_entity_card, draw_desktop_inspector, draw_mobile_entity_card, draw_mobile_sheet,
    draw_scoreboard_modal, AssetsSubTab, FeedFilter, FeedScope, InspectorActions, InspectorState,
    InspectorTab,
};
use crate::safe_insets::{is_mobile_layout, SafeInsets};
#[cfg(all(feature = "shots", not(target_arch = "wasm32")))]
use crate::screenshot::ScreenshotCapture;
use crate::theme;

pub type StartError = Box<dyn Error + Send + Sync>;

const STORAGE_LAYERS_KEY: &str = "prdemo_layers_v2";
const EMBEDDED_LOGO_PNG: &[u8] = include_bytes!("../assets/icon.png");

pub struct TrackerApp {
    catalog: AssetCatalog,
    atlas_handle: Option<TextureHandle>,
    logo_handle: Option<TextureHandle>,
    /// Single active minimap GPU texture; dropped immediately when switching replays.
    active_map_name: Option<String>,
    map_handle: Option<TextureHandle>,

    loader: AsyncLoader,
    loading_status: Option<String>,
    error_banner: Option<String>,
    toast_message: Option<(String, f32)>,

    /// Loaded replay + playback state (owned without self-referential lifetimes).
    replay: Option<Replay>,
    replay_source: Option<String>,
    current_tick: usize,
    prev_state: WorldState,
    curr_state: WorldState,
    prev_tickets_snapshot: Option<(i16, i16)>,
    pub is_playing: bool,
    pub speed: f32,
    interp_alpha: f32,

    pub camera: Camera,
    pub layers: LayerSettings,
    pub selection: Selection,
    pub selected_squad: Option<(Team, u8)>,
    pub pinned_player: Option<u8>,
    pub locked_kill: Option<usize>,
    pub ruler_mode: bool,
    pub scoreboard_open: bool,
    pub highlight: Option<IncidentHighlight>,
    canvas_interaction: CanvasInteractionState,

    /// Cached sampled breadcrumb trail for selected/followed player or vehicle.
    cached_trail_key: Option<(Selection, usize, TrailMode)>,
    cached_trail_points: Vec<(usize, Vec3i16)>,

    pub inspector_open: bool,
    pub mobile_sheet_open: bool,
    pub active_tab: InspectorTab,
    pub feed_filter: FeedFilter,
    pub feed_scope: FeedScope,
    pub destroyed_scope: FeedScope,
    pub feed_query: String,
    pub squad_query: String,
    pub assets_tab: AssetsSubTab,
    pub bookmark_draft: String,
    pub active_popup: TopPopup,
    pub url_draft: String,
    pub lobby_url_open: bool,
    pub safe_insets: SafeInsets,

    pending_args: LaunchArgs,
    last_frame_time: Option<f64>,
    last_lobby_card_h: f32,

    /// Layout rects recorded each frame for headless UI regression assertions.
    pub last_canvas_rect: Option<Rect>,
    pub last_top_bar_rect: Option<Rect>,
    pub last_scoreboard_strip_rect: Option<Rect>,
    pub last_dock_rect: Option<Rect>,
    pub last_bottom_panel_rect: Option<Rect>,
    pub last_scrubber_rect: Option<Rect>,
    pub last_clock_rect: Option<Rect>,
    pub last_timeline_hover_preview_rect: Option<Rect>,
    pub last_timeline_hover_preview_order: Option<egui::Order>,
    pub last_timeline_hover_preview_interactable: Option<bool>,
    pub last_popup_rect: Option<Rect>,
    pub last_sheet_rect: Option<Rect>,
    pub last_detail_card_rect: Option<Rect>,
    pub last_first_feed_row_rect: Option<Rect>,
    pub last_inspector_panel_rect: Option<Rect>,
    pub last_squad_action_max_x: Option<f32>,
    pub last_squad_kit_icons_drawn: usize,
    pub last_scroll_viewport_rect: Option<Rect>,
    pub last_scroll_widget_max_x: Option<f32>,
    pub last_scoreboard_modal_rect: Option<Rect>,
    pub last_scoreboard_scroll_checks: Vec<(Rect, f32)>,
    pub last_lobby_card_rect: Option<Rect>,
    pub last_lobby_cta_rect: Option<Rect>,

    #[cfg(target_os = "android")]
    android_open_picker: Option<std::sync::Arc<dyn Fn() + Send + Sync>>,

    #[cfg(all(feature = "shots", not(target_arch = "wasm32")))]
    screenshot: Option<ScreenshotCapture>,
}

impl TrackerApp {
    pub fn new(cc: &eframe::CreationContext<'_>, args: LaunchArgs) -> Result<Self, StartError> {
        let loader = AsyncLoader::new(args.maps_dir.clone());
        Self::new_with_loader(cc, args, loader)
    }

    #[cfg(target_os = "android")]
    pub fn with_android_hooks(
        cc: &eframe::CreationContext<'_>,
        args: LaunchArgs,
        map_loader: std::sync::Arc<dyn prdemo_assets::MapLoader>,
        open_picker: std::sync::Arc<dyn Fn() + Send + Sync>,
    ) -> Result<Self, StartError> {
        let loader = AsyncLoader::with_map_loader(map_loader);
        let mut app = Self::new_with_loader(cc, args, loader)?;
        app.android_open_picker = Some(open_picker);
        Ok(app)
    }

    fn new_with_loader(
        cc: &eframe::CreationContext<'_>,
        args: LaunchArgs,
        loader: AsyncLoader,
    ) -> Result<Self, StartError> {
        theme::install(&cc.egui_ctx);
        let layers: LayerSettings = cc
            .storage
            .and_then(|s| eframe::get_value(s, STORAGE_LAYERS_KEY))
            .unwrap_or_default();

        let mut app = Self::build_inner(args, layers, loader)?;
        app.upload_static_textures(&cc.egui_ctx);

        if let Some(src) = app.pending_args.demo.clone() {
            app.request_load_source(src, Some(cc.egui_ctx.clone()));
        }
        Ok(app)
    }

    /// Creates a headless instance with no GPU renderer (used by `tests/ui.rs`).
    pub fn headless(args: LaunchArgs) -> Result<Self, StartError> {
        let loader = AsyncLoader::new(args.maps_dir.clone());
        Self::build_inner(args, LayerSettings::default(), loader)
    }

    fn build_inner(
        args: LaunchArgs,
        layers: LayerSettings,
        loader: AsyncLoader,
    ) -> Result<Self, StartError> {
        let catalog = AssetCatalog::load_embedded()?;
        let safe_insets = args.safe_insets.unwrap_or_default();
        let (mobile_sheet_open, active_tab) = match args.open_sheet_tab.as_deref() {
            Some("squads") => (true, InspectorTab::Squads),
            Some("feed") => (true, InspectorTab::Feed),
            Some("assets") => (true, InspectorTab::Assets),
            Some("layers") => (true, InspectorTab::Layers),
            _ => (false, InspectorTab::Squads),
        };

        #[cfg(all(feature = "shots", not(target_arch = "wasm32")))]
        let screenshot = args.screenshot.clone().map(ScreenshotCapture::new);

        Ok(Self {
            catalog,
            atlas_handle: None,
            logo_handle: None,
            active_map_name: None,
            map_handle: None,
            loader,
            loading_status: None,
            error_banner: None,
            toast_message: None,
            replay: None,
            replay_source: None,
            current_tick: 0,
            prev_state: WorldState::default(),
            curr_state: WorldState::default(),
            prev_tickets_snapshot: None,
            is_playing: false,
            speed: 1.0,
            interp_alpha: 0.0,
            camera: Camera::default(),
            layers,
            selection: Selection::None,
            selected_squad: None,
            pinned_player: None,
            locked_kill: None,
            ruler_mode: false,
            scoreboard_open: false,
            highlight: None,
            canvas_interaction: CanvasInteractionState::default(),
            cached_trail_key: None,
            cached_trail_points: Vec::new(),
            inspector_open: true,
            mobile_sheet_open,
            active_tab,
            feed_filter: FeedFilter::All,
            feed_scope: FeedScope::Live,
            destroyed_scope: FeedScope::Live,
            feed_query: String::new(),
            squad_query: String::new(),
            assets_tab: AssetsSubTab::Active,
            bookmark_draft: String::new(),
            active_popup: TopPopup::None,
            url_draft: String::new(),
            lobby_url_open: false,
            safe_insets,
            pending_args: args,
            last_frame_time: None,
            last_lobby_card_h: 360.0,
            last_canvas_rect: None,
            last_top_bar_rect: None,
            last_scoreboard_strip_rect: None,
            last_dock_rect: None,
            last_bottom_panel_rect: None,
            last_scrubber_rect: None,
            last_clock_rect: None,
            last_timeline_hover_preview_rect: None,
            last_timeline_hover_preview_order: None,
            last_timeline_hover_preview_interactable: None,
            last_popup_rect: None,
            last_sheet_rect: None,
            last_detail_card_rect: None,
            last_first_feed_row_rect: None,
            last_inspector_panel_rect: None,
            last_squad_action_max_x: None,
            last_squad_kit_icons_drawn: 0,
            last_scroll_viewport_rect: None,
            last_scroll_widget_max_x: None,
            last_scoreboard_modal_rect: None,
            last_scoreboard_scroll_checks: Vec::new(),
            last_lobby_card_rect: None,
            last_lobby_cta_rect: None,
            #[cfg(target_os = "android")]
            android_open_picker: None,
            #[cfg(all(feature = "shots", not(target_arch = "wasm32")))]
            screenshot,
        })
    }

    pub fn set_safe_insets(&mut self, insets: SafeInsets) {
        self.safe_insets = insets;
    }

    /// Parses raw `.PRdemo` bytes pushed from an external source (e.g., Android SAF / `ACTION_VIEW`).
    pub fn load_demo_bytes(&mut self, source: String, bytes: Vec<u8>, ctx: &Context) {
        self.loading_status = Some(format!("PARSING {source}..."));
        self.error_banner = None;
        self.loader
            .load_demo_bytes(source, bytes, Some(ctx.clone()));
    }

    /// Re-uploads GPU textures cleanly after an Android OpenGL ES surface resume.
    pub fn reload_active_textures(&mut self, ctx: &Context) {
        self.atlas_handle = None;
        self.logo_handle = None;
        self.upload_static_textures(ctx);
        if let Some(map_name) = self.active_map_name.clone() {
            self.map_handle = None;
            self.loader.load_map_async(map_name, Some(ctx.clone()));
        }
    }

    pub fn replay(&self) -> Option<&Replay> {
        self.replay.as_ref()
    }

    pub fn current_tick(&self) -> usize {
        self.current_tick
    }

    pub fn is_playing(&self) -> bool {
        self.is_playing
    }

    /// Synchronously installs a parsed replay (ideal for headless tests and instant local loads).
    pub fn install_replay(&mut self, source: String, replay: Replay, ctx: Option<&Context>) {
        // Evict previous map GPU texture immediately so only 1 map ever resides in RAM/VRAM.
        let new_map = replay.details.map_name.to_ascii_lowercase();
        if self.active_map_name.as_deref() != Some(new_map.as_str()) {
            self.map_handle = None;
            self.active_map_name = Some(new_map.clone());
            self.loader.load_map_async(new_map, ctx.cloned());
        }

        let max_tick = replay.tick_count();
        let initial_tick = if let Some(t) = self.pending_args.initial_tick.take() {
            t.clamp(1, max_tick.max(1))
        } else if let Some(hms) = self.pending_args.initial_time_hms.take() {
            replay
                .tick_for_countdown_clock(&hms)
                .unwrap_or(1)
                .clamp(1, max_tick.max(1))
        } else {
            1.min(max_tick)
        };

        let init_state = replay.state_at_tick(initial_tick);
        let init_tickets = (init_state.tickets_opfor, init_state.tickets_blufor);
        self.prev_state = init_state.clone();
        self.curr_state = init_state;
        self.prev_tickets_snapshot = Some(init_tickets);
        self.current_tick = initial_tick;
        self.interp_alpha = 0.0;
        self.is_playing = false;
        self.selection = Selection::None;
        self.selected_squad = None;
        self.pinned_player = None;
        self.locked_kill = None;
        self.ruler_mode = false;
        self.scoreboard_open = false;
        self.highlight = None;
        self.canvas_interaction.ruler = None;
        self.cached_trail_key = None;
        self.cached_trail_points.clear();
        self.camera.reset();

        if let (Some(cx), Some(cy)) = (
            self.pending_args.initial_cx.take(),
            self.pending_args.initial_cy.take(),
        ) {
            self.camera.center_x = cx;
            self.camera.center_z = cy;
            if let Some(cz) = self.pending_args.initial_czoom.take() {
                self.camera.zoom = cz.clamp(crate::camera::ZOOM_MIN, crate::camera::ZOOM_MAX);
            }
        }

        self.replay = Some(replay);
        self.replay_source = Some(source);
        self.loading_status = None;
        self.error_banner = None;
        self.lobby_url_open = false;
    }

    /// Synchronously installs a map image texture (useful for headless tests).
    pub fn install_map_texture(&mut self, ctx: &Context, map_name: String, tex: RgbaTexture) {
        let img = ColorImage::from_rgba_unmultiplied(
            [tex.width as usize, tex.height as usize],
            &tex.rgba,
        );
        self.map_handle = Some(ctx.load_texture(
            format!("prdemo_map_{map_name}"),
            img,
            TextureOptions::LINEAR,
        ));
        self.active_map_name = Some(map_name);
    }

    pub fn seek_to_tick(&mut self, target_tick: usize) {
        let Some(replay) = &self.replay else { return };
        let max_tick = replay.tick_count();
        if max_tick == 0 {
            return;
        }
        let target = target_tick.clamp(1, max_tick);
        if target == self.current_tick {
            return;
        }
        let prev_tickets = (
            self.curr_state.tickets_opfor,
            self.curr_state.tickets_blufor,
        );
        if target > self.current_tick && target - self.current_tick < replay.keyframe_interval() {
            while self.current_tick + 1 < target {
                replay.advance_one_tick(self.current_tick, &mut self.curr_state);
                self.current_tick += 1;
            }
            self.prev_state = self.curr_state.clone();
            replay.advance_one_tick(self.current_tick, &mut self.curr_state);
            self.current_tick += 1;
        } else {
            let st = replay.state_at_tick(target);
            self.prev_state = st.clone();
            self.curr_state = st;
            self.current_tick = target;
        }
        self.prev_tickets_snapshot = Some(prev_tickets);
        self.interp_alpha = 0.0;
    }

    pub fn request_load_source(&mut self, source: String, ctx: Option<Context>) {
        self.loading_status = Some(format!("LOADING {source}..."));
        self.error_banner = None;
        self.loader.load_demo_source(source, ctx);
    }

    fn upload_static_textures(&mut self, ctx: &Context) {
        if self.atlas_handle.is_none() {
            if let Ok(tex) = AssetCatalog::decode_embedded_atlas() {
                let img = ColorImage::from_rgba_unmultiplied(
                    [tex.width as usize, tex.height as usize],
                    &tex.rgba,
                );
                self.atlas_handle =
                    Some(ctx.load_texture("prdemo_atlas_hd", img, TextureOptions::LINEAR));
            }
        }
        if self.logo_handle.is_none() {
            if let Ok(tex) = decode_png(EMBEDDED_LOGO_PNG) {
                let img = ColorImage::from_rgba_unmultiplied(
                    [tex.width as usize, tex.height as usize],
                    &tex.rgba,
                );
                self.logo_handle =
                    Some(ctx.load_texture("prdemo_app_logo", img, TextureOptions::LINEAR));
            }
        }
    }

    fn poll_loader(&mut self, ctx: &Context) {
        for ev in self.loader.poll() {
            match ev {
                LoadEvent::ReplayLoaded { source, replay } => {
                    self.install_replay(source, *replay, Some(ctx));
                }
                LoadEvent::ReplayFailed { source, error } => {
                    self.loading_status = None;
                    self.error_banner = Some(format!("Failed to load {source}: {error}"));
                }
                LoadEvent::MapLoaded {
                    map_name, texture, ..
                } => {
                    if self.active_map_name.as_deref() == Some(map_name.as_str()) {
                        self.install_map_texture(ctx, map_name, texture);
                    }
                }
                LoadEvent::MapUnavailable { map_name, reason } => {
                    if self.active_map_name.as_deref() == Some(map_name.as_str()) {
                        self.toast_message = Some((
                            format!(
                                "Map '{map_name}' unavailable ({reason}) — using tactical grid"
                            ),
                            4.0,
                        ));
                    }
                }
            }
        }
    }

    fn handle_dropped_files(&mut self, ctx: &Context) {
        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        let Some(f) = dropped.into_iter().next() else {
            return;
        };
        let name = f
            .path()
            .file_name()
            .and_then(|s| s.to_str())
            .filter(|s| !s.is_empty())
            .unwrap_or("dropped.PRdemo")
            .to_owned();

        #[cfg(not(target_arch = "wasm32"))]
        {
            let path = f.path();
            if path.is_file() {
                self.request_load_source(path.display().to_string(), Some(ctx.clone()));
                return;
            }
            match f.bytes() {
                Ok(bytes) => {
                    self.loading_status = Some(format!("PARSING {name}..."));
                    self.loader.load_demo_bytes(name, bytes, Some(ctx.clone()));
                }
                Err(err) => {
                    self.error_banner = Some(format!("Failed to read dropped file {name}: {err}"));
                }
            }
        }

        #[cfg(target_arch = "wasm32")]
        {
            self.loading_status = Some(format!("PARSING {name}..."));
            let tx = self.loader.sender();
            let ctx_clone = ctx.clone();
            wasm_bindgen_futures::spawn_local(async move {
                let ev = match f.bytes_async().await {
                    Ok(bytes) => match Replay::parse(&bytes) {
                        Ok(r) => LoadEvent::ReplayLoaded {
                            source: name,
                            replay: Box::new(r),
                        },
                        Err(e) => LoadEvent::ReplayFailed {
                            source: name,
                            error: e.to_string(),
                        },
                    },
                    Err(err) => LoadEvent::ReplayFailed {
                        source: name,
                        error: err,
                    },
                };
                let _ = tx.send(ev);
                ctx_clone.request_repaint();
            });
        }
    }

    fn advance_playback(&mut self, ctx: &Context) {
        let now = ctx.input(|i| i.time);
        let dt = self
            .last_frame_time
            .map_or(0.0, |prev| ((now - prev) as f32).clamp(0.0, 0.1));
        self.last_frame_time = Some(now);

        if let Some(hl) = &mut self.highlight {
            hl.remaining_s -= dt;
            if hl.remaining_s <= 0.0 {
                self.highlight = None;
            } else {
                ctx.request_repaint();
            }
        }

        if let Some((_, rem)) = &mut self.toast_message {
            *rem -= dt;
            if *rem <= 0.0 {
                self.toast_message = None;
            }
        }

        if !self.is_playing {
            return;
        }
        let Some(replay) = &self.replay else {
            self.is_playing = false;
            return;
        };
        let tpt = replay.details.demo_time_per_tick.max(0.05);
        self.interp_alpha += (dt / tpt) * self.speed;

        let mut steps = 0usize;
        while self.interp_alpha >= 1.0 && steps < 128 {
            self.prev_state = self.curr_state.clone();
            if !replay.advance_one_tick(self.current_tick, &mut self.curr_state) {
                self.is_playing = false;
                self.interp_alpha = 0.0;
                break;
            }
            self.current_tick += 1;
            self.interp_alpha -= 1.0;
            steps += 1;
        }
        if self.interp_alpha >= 1.0 {
            self.interp_alpha = 0.0;
        }
        ctx.request_repaint();
    }

    fn refresh_trail_cache(&mut self) {
        let Some(replay) = &self.replay else {
            self.cached_trail_key = None;
            self.cached_trail_points.clear();
            return;
        };
        if self.layers.trail_mode == TrailMode::Off {
            self.cached_trail_key = None;
            self.cached_trail_points.clear();
            return;
        }

        // Track selected player/vehicle, or followed target if nothing selected.
        let target = match self.selection {
            Selection::Player(id) => Selection::Player(id),
            Selection::Vehicle(id) => Selection::Vehicle(id),
            _ => match self.camera.follow {
                Some(crate::camera::FollowTarget::Player(id)) => Selection::Player(id),
                Some(crate::camera::FollowTarget::Vehicle(id)) => Selection::Vehicle(id),
                None => Selection::None,
            },
        };
        if matches!(target, Selection::None | Selection::Projectile(_)) {
            self.cached_trail_key = None;
            self.cached_trail_points.clear();
            return;
        }

        let bucket = self.current_tick / 4;
        let key = (target, bucket, self.layers.trail_mode);
        if self.cached_trail_key == Some(key) {
            return;
        }

        let (window_ticks, current_life) = match self.layers.trail_mode {
            TrailMode::Off => (0, false),
            TrailMode::Seconds30 => (replay.seconds_to_ticks(30.0), false),
            TrailMode::Seconds120 => (replay.seconds_to_ticks(120.0), false),
            TrailMode::CurrentLife => (replay.seconds_to_ticks(600.0), true),
        };
        self.cached_trail_points = match target {
            Selection::Player(pid) => {
                replay.sample_player_trail(pid, self.current_tick, window_ticks, current_life)
            }
            Selection::Vehicle(vid) => {
                replay.sample_vehicle_trail(vid, self.current_tick, window_ticks)
            }
            _ => Vec::new(),
        };
        self.cached_trail_key = Some(key);
    }

    fn handle_hotkeys(&mut self, ctx: &Context) {
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        ctx.input(|i| {
            if i.key_pressed(Key::Space) && self.replay.is_some() {
                self.is_playing = !self.is_playing;
            }
            if i.key_pressed(Key::Tab) && self.replay.is_some() {
                self.scoreboard_open = !self.scoreboard_open;
            }
            if i.key_pressed(Key::M) && self.replay.is_some() {
                self.ruler_mode = !self.ruler_mode;
                if !self.ruler_mode {
                    self.canvas_interaction.ruler = None;
                }
            }
            if i.key_pressed(Key::Escape) {
                if self.scoreboard_open {
                    self.scoreboard_open = false;
                } else if self.active_popup != TopPopup::None {
                    self.active_popup = TopPopup::None;
                } else if self.mobile_sheet_open {
                    self.mobile_sheet_open = false;
                } else if self.ruler_mode || self.canvas_interaction.ruler.is_some() {
                    self.ruler_mode = false;
                    self.canvas_interaction.ruler = None;
                } else if self.locked_kill.is_some() {
                    self.locked_kill = None;
                } else if self.camera.follow.is_some() {
                    self.camera.follow = None;
                } else {
                    self.selection = Selection::None;
                }
            }
            let step = if i.modifiers.shift { 40isize } else { 10isize };
            if i.key_pressed(Key::ArrowLeft) && self.replay.is_some() {
                let target = self.current_tick.saturating_sub(step as usize).max(1);
                self.seek_to_tick(target);
            }
            if i.key_pressed(Key::ArrowRight) && self.replay.is_some() {
                self.seek_to_tick(self.current_tick.saturating_add(step as usize));
            }
            if i.key_pressed(Key::Z) && self.replay.is_some() {
                self.active_tab = InspectorTab::Squads;
                self.inspector_open = true;
            }
            if (i.key_pressed(Key::X) || i.key_pressed(Key::T)) && self.replay.is_some() {
                self.active_tab = InspectorTab::Feed;
                self.inspector_open = true;
            }
            if i.key_pressed(Key::C) && self.replay.is_some() {
                self.active_tab = InspectorTab::Assets;
                self.inspector_open = true;
            }

            // Legacy 1–9 (BLUFOR Team 2) and Shift+1–9 (OPFOR Team 1) squad selection hotkeys
            let digit_keys = [
                (Key::Num1, 1u8),
                (Key::Num2, 2),
                (Key::Num3, 3),
                (Key::Num4, 4),
                (Key::Num5, 5),
                (Key::Num6, 6),
                (Key::Num7, 7),
                (Key::Num8, 8),
                (Key::Num9, 9),
            ];
            for ev in &i.events {
                if let egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } = *ev
                {
                    if let Some(&(_, sq)) = digit_keys.iter().find(|&&(k, _)| k == key) {
                        let team = if modifiers.shift || i.modifiers.shift {
                            Team::Opfor
                        } else {
                            Team::Blufor
                        };
                        if self.selected_squad == Some((team, sq)) {
                            self.selected_squad = None;
                        } else {
                            self.selected_squad = Some((team, sq));
                        }
                    }
                }
            }
        });
    }

    fn trigger_open_file_dialog(&mut self, ctx: &Context) {
        #[cfg(all(not(target_arch = "wasm32"), not(target_os = "android")))]
        {
            if let Some(path) = rfd::FileDialog::new()
                .add_filter("PR Demo", &["PRdemo", "prdemo"])
                .pick_file()
            {
                self.request_load_source(path.display().to_string(), Some(ctx.clone()));
            }
        }
        #[cfg(target_arch = "wasm32")]
        {
            crate::web::open_file_picker(self.loader.sender(), ctx.clone());
        }
        #[cfg(target_os = "android")]
        {
            let _ = ctx;
            if let Some(cb) = &self.android_open_picker {
                cb();
            } else {
                self.toast_message = Some(("Android file picker unavailable".to_owned(), 3.0));
            }
        }
    }

    fn copy_share_link(&mut self, ctx: &Context) {
        let Some(replay) = &self.replay else { return };
        let Some(src) = &self.replay_source else {
            return;
        };
        let clock = replay.countdown_clock_at_tick(self.current_tick);
        let query = format!(
            "?demo={src}&t={clock}&cx={:.1}&cy={:.1}&czoom={:.2}",
            self.camera.center_x, self.camera.center_z, self.camera.zoom
        );
        ctx.copy_text(query);
        self.toast_message = Some(("Copied deep link with timestamp & camera".to_owned(), 2.5));
    }

    /// Main UI draw pass (callable both from `eframe::App::ui` and headless `tests/ui.rs`).
    pub fn draw(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        #[cfg(target_arch = "wasm32")]
        if let Some(insets) = crate::web::take_updated_safe_insets() {
            self.safe_insets = insets;
        }
        self.poll_loader(&ctx);
        self.handle_dropped_files(&ctx);
        self.advance_playback(&ctx);
        self.handle_hotkeys(&ctx);
        self.refresh_trail_cache();

        let screen_rect = ctx.content_rect();
        let is_mobile = is_mobile_layout(screen_rect);
        theme::configure_scroll_style(&ctx, is_mobile);
        let has_replay = self.replay.is_some();
        let atlas_tex = self.atlas_handle.as_ref().map(|h| h.id());
        let map_tex = self.map_handle.as_ref().map(|h| h.id());

        self.last_top_bar_rect = None;
        self.last_scoreboard_strip_rect = None;
        self.last_dock_rect = None;
        self.last_bottom_panel_rect = None;
        self.last_scrubber_rect = None;
        self.last_clock_rect = None;
        self.last_timeline_hover_preview_rect = None;
        self.last_timeline_hover_preview_order = None;
        self.last_timeline_hover_preview_interactable = None;
        self.last_popup_rect = None;
        self.last_sheet_rect = None;
        self.last_detail_card_rect = None;
        self.last_first_feed_row_rect = None;
        self.last_inspector_panel_rect = None;
        self.last_squad_action_max_x = None;
        self.last_squad_kit_icons_drawn = 0;
        self.last_scroll_viewport_rect = None;
        self.last_scroll_widget_max_x = None;
        self.last_scoreboard_modal_rect = None;
        self.last_scoreboard_scroll_checks.clear();
        self.last_lobby_card_rect = None;
        self.last_lobby_cta_rect = None;

        // --- 1. Top HUD Strip (ONLY when replay is loaded — home screen owns its own header) ---
        if has_replay {
            let mut top_actions = Default::default();
            Panel::top("prdemo_top_hud")
                .frame(egui::Frame::NONE)
                .show(ui, |ui| {
                    let mut top_in = TopHudInput {
                        replay: self.replay.as_ref(),
                        state: self.replay.as_ref().map(|_| &self.curr_state),
                        current_tick: self.current_tick,
                        prev_tickets: self.prev_tickets_snapshot,
                        catalog: &self.catalog,
                        atlas_tex,
                        inspector_open: self.inspector_open,
                        scoreboard_open: self.scoreboard_open,
                        is_mobile,
                        safe_insets: self.safe_insets,
                        screen_rect,
                        active_popup: &mut self.active_popup,
                        url_draft: &mut self.url_draft,
                        loading_label: self.loading_status.as_deref(),
                    };
                    top_actions = draw_top_hud(ui, &mut top_in);
                });
            self.last_top_bar_rect = top_actions.top_bar_rect;
            self.last_scoreboard_strip_rect = top_actions.scoreboard_strip_rect;
            self.last_popup_rect = top_actions.popup_rect;

            if top_actions.open_file_dialog {
                self.trigger_open_file_dialog(&ctx);
            }
            if let Some(src) = top_actions.load_source {
                self.request_load_source(src, Some(ctx.clone()));
            }
            if top_actions.copy_share_link {
                self.copy_share_link(&ctx);
            }
            if top_actions.toggle_inspector {
                self.inspector_open = !self.inspector_open;
            }
            if top_actions.toggle_scoreboard {
                self.scoreboard_open = !self.scoreboard_open;
            }
        }

        // --- 2. Bottom Timeline Bar / Mobile Playback Dock (ONLY when replay is loaded!) ---
        let mut dock_top_y = self.safe_insets.safe_bottom_limit(screen_rect);
        if has_replay {
            let mut tl_actions = Default::default();
            let exact_h = panel_exact_height(is_mobile, self.safe_insets);
            let dock_resp = Panel::bottom("prdemo_timeline_bar")
                .exact_size(exact_h)
                .resizable(false)
                .frame(egui::Frame::NONE)
                .show(ui, |ui| {
                    let tl_in = TimelineInput {
                        replay: self.replay.as_ref(),
                        catalog: &self.catalog,
                        current_tick: self.current_tick,
                        is_playing: self.is_playing,
                        speed: self.speed,
                        is_mobile,
                        mobile_sheet_open: self.mobile_sheet_open,
                        safe_insets: self.safe_insets,
                        screen_rect,
                    };
                    tl_actions = draw_timeline(ui, &tl_in);
                });
            self.last_bottom_panel_rect = tl_actions.panel_rect.or(Some(dock_resp.response.rect));
            self.last_dock_rect = tl_actions.dock_rect;
            self.last_scrubber_rect = tl_actions.scrubber_rect;
            self.last_clock_rect = tl_actions.clock_rect;
            self.last_timeline_hover_preview_rect = tl_actions.hover_preview_rect;
            self.last_timeline_hover_preview_order = tl_actions.hover_preview_order;
            self.last_timeline_hover_preview_interactable = tl_actions.hover_preview_interactable;
            dock_top_y = dock_resp.response.rect.top();

            if tl_actions.toggle_play {
                self.is_playing = !self.is_playing;
            }
            if tl_actions.step_delta != 0 {
                let next = (self.current_tick as isize + tl_actions.step_delta).max(1) as usize;
                self.seek_to_tick(next);
            }
            if let Some(target) = tl_actions.seek_to_tick {
                self.seek_to_tick(target);
            }
            if let Some(spd) = tl_actions.set_speed {
                self.speed = spd;
            }
            if tl_actions.add_bookmark_now {
                if let Some(replay) = &mut self.replay {
                    let lbl = format!("Mark @ {}", replay.elapsed_clock_at_tick(self.current_tick));
                    replay.events.add_bookmark(self.current_tick, lbl);
                    self.toast_message = Some(("Bookmark added".to_owned(), 2.0));
                }
            }
            if tl_actions.toggle_mobile_sheet {
                self.mobile_sheet_open = !self.mobile_sheet_open;
                if self.mobile_sheet_open {
                    self.active_popup = TopPopup::None;
                }
            }
        }

        // --- 3. Desktop / Tablet Docked Right Inspector (ONLY when replay is loaded!) ---
        let mut insp_actions = InspectorActions::default();
        if has_replay && !is_mobile && self.inspector_open {
            let default_w = (screen_rect.width() * 0.34).clamp(248.0, 320.0);
            Panel::right("prdemo_right_inspector")
                .default_size(default_w)
                .size_range(240.0..=420.0)
                .frame(egui::Frame::NONE)
                .show(ui, |ui| {
                    let mut st = InspectorState {
                        replay: self.replay.as_ref(),
                        state: Some(&self.curr_state),
                        current_tick: self.current_tick,
                        catalog: &self.catalog,
                        atlas_tex,
                        active_tab: &mut self.active_tab,
                        feed_filter: &mut self.feed_filter,
                        feed_scope: &mut self.feed_scope,
                        destroyed_scope: &mut self.destroyed_scope,
                        feed_query: &mut self.feed_query,
                        squad_query: &mut self.squad_query,
                        assets_tab: &mut self.assets_tab,
                        bookmark_draft: &mut self.bookmark_draft,
                        layers: &mut self.layers,
                        selection: self.selection,
                        selected_squad: self.selected_squad,
                        pinned_player: self.pinned_player,
                        follow: self.camera.follow,
                        is_mobile: false,
                    };
                    insp_actions = draw_desktop_inspector(ui, &mut st);
                });
        }

        // --- 4. Central Full-Bleed Map Canvas (or BF5/BF6 Empty Tactical Lobby) ---
        let overlay_blocks = self.active_popup != TopPopup::None
            || self.scoreboard_open
            || (is_mobile && self.mobile_sheet_open);

        let mut desktop_card_actions = InspectorActions::default();
        CentralPanel::default()
            .frame(egui::Frame::NONE.fill(theme::BG_CANVAS))
            .show(ui, |ui| {
                if let Some(replay) = &self.replay {
                    let interp = InterpolatedWorld::sample(
                        &self.prev_state,
                        &self.curr_state,
                        self.interp_alpha,
                    );
                    let mut draw_ctx = CanvasDrawContext {
                        replay,
                        current_tick: self.current_tick,
                        state: &self.curr_state,
                        interp: &interp,
                        catalog: &self.catalog,
                        atlas_tex,
                        map_tex,
                        layers: &self.layers,
                        selection: &mut self.selection,
                        selected_squad: &mut self.selected_squad,
                        pinned_player: self.pinned_player,
                        locked_kill: self.locked_kill,
                        trail_points: &self.cached_trail_points,
                        ruler_mode: &mut self.ruler_mode,
                        camera: &mut self.camera,
                        highlight: self.highlight,
                        overlay_blocks_input: overlay_blocks,
                        is_mobile,
                        interaction: &mut self.canvas_interaction,
                    };
                    let res = draw_map_canvas(ui, &mut draw_ctx);
                    self.last_canvas_rect = Some(res.canvas_rect);
                    if res.stop_follow_clicked {
                        self.camera.follow = None;
                    }
                    if res.clear_locked_kill_clicked {
                        self.locked_kill = None;
                    }
                    if res.fit_camera_clicked {
                        self.camera.reset();
                    }

                    // Desktop Bottom-Left Selected-Entity Tactical Card
                    if !is_mobile && !overlay_blocks && !matches!(self.selection, Selection::None) {
                        let mut dummy_tab = self.active_tab;
                        let mut dummy_filter = self.feed_filter;
                        let mut dummy_scope = self.feed_scope;
                        let mut dummy_dscope = self.destroyed_scope;
                        let mut dummy_fq = String::new();
                        let mut dummy_sq = String::new();
                        let mut dummy_at = self.assets_tab;
                        let mut dummy_bm = String::new();
                        let mut dummy_layers = self.layers.clone();
                        let st = InspectorState {
                            replay: self.replay.as_ref(),
                            state: Some(&self.curr_state),
                            current_tick: self.current_tick,
                            catalog: &self.catalog,
                            atlas_tex,
                            active_tab: &mut dummy_tab,
                            feed_filter: &mut dummy_filter,
                            feed_scope: &mut dummy_scope,
                            destroyed_scope: &mut dummy_dscope,
                            feed_query: &mut dummy_fq,
                            squad_query: &mut dummy_sq,
                            assets_tab: &mut dummy_at,
                            bookmark_draft: &mut dummy_bm,
                            layers: &mut dummy_layers,
                            selection: self.selection,
                            selected_squad: self.selected_squad,
                            pinned_player: self.pinned_player,
                            follow: self.camera.follow,
                            is_mobile: false,
                        };
                        desktop_card_actions = draw_desktop_entity_card(ui, res.canvas_rect, &st);
                        self.last_detail_card_rect = desktop_card_actions.detail_card_rect;
                    }
                } else {
                    self.last_canvas_rect = Some(ui.available_rect_before_wrap());
                    self.draw_empty_lobby(ui, &ctx, screen_rect, is_mobile);
                }

                // Error / Toast strip
                let toast_x = self.safe_insets.safe_left_x(screen_rect) + 12.0;
                let toast_max_w =
                    (self.safe_insets.safe_right_x(screen_rect) - toast_x - 12.0).max(180.0);
                if let Some(err) = &self.error_banner {
                    egui::Area::new(Id::unique("error_toast"))
                        .order(egui::Order::Foreground)
                        .fixed_pos(pos2(
                            toast_x,
                            self.safe_insets.safe_top_y(screen_rect) + 46.0,
                        ))
                        .show(&ctx, |ui| {
                            theme::opaque_popup_frame(Margin::same(8)).show(ui, |ui| {
                                ui.set_max_width(toast_max_w);
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(err)
                                            .monospace()
                                            .size(11.5)
                                            .color(theme::OPFOR_RED),
                                    )
                                    .wrap(),
                                );
                            });
                        });
                } else if let Some((msg, _)) = &self.toast_message {
                    egui::Area::new(Id::unique("info_toast"))
                        .order(egui::Order::Foreground)
                        .fixed_pos(pos2(
                            toast_x,
                            self.safe_insets.safe_top_y(screen_rect) + 46.0,
                        ))
                        .show(&ctx, |ui| {
                            theme::opaque_popup_frame(Margin::same(6)).show(ui, |ui| {
                                ui.set_max_width(toast_max_w);
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(msg)
                                            .monospace()
                                            .size(11.0)
                                            .color(theme::TEXT),
                                    )
                                    .wrap(),
                                );
                            });
                        });
                }
            });

        // --- 5. Mobile Slide-Up Sheet & Tap-Entity Detail Card ---
        if has_replay && is_mobile {
            if self.mobile_sheet_open {
                let mut st = InspectorState {
                    replay: self.replay.as_ref(),
                    state: Some(&self.curr_state),
                    current_tick: self.current_tick,
                    catalog: &self.catalog,
                    atlas_tex,
                    active_tab: &mut self.active_tab,
                    feed_filter: &mut self.feed_filter,
                    feed_scope: &mut self.feed_scope,
                    destroyed_scope: &mut self.destroyed_scope,
                    feed_query: &mut self.feed_query,
                    squad_query: &mut self.squad_query,
                    assets_tab: &mut self.assets_tab,
                    bookmark_draft: &mut self.bookmark_draft,
                    layers: &mut self.layers,
                    selection: self.selection,
                    selected_squad: self.selected_squad,
                    pinned_player: self.pinned_player,
                    follow: self.camera.follow,
                    is_mobile: true,
                };
                insp_actions =
                    draw_mobile_sheet(ui, screen_rect, self.safe_insets, dock_top_y, &mut st);
                self.last_sheet_rect = insp_actions.sheet_rect;
            } else if self.active_popup == TopPopup::None
                && !self.scoreboard_open
                && !matches!(self.selection, Selection::None)
            {
                let mut dummy_tab = self.active_tab;
                let mut dummy_filter = self.feed_filter;
                let mut dummy_scope = self.feed_scope;
                let mut dummy_dscope = self.destroyed_scope;
                let mut dummy_fq = String::new();
                let mut dummy_sq = String::new();
                let mut dummy_at = self.assets_tab;
                let mut dummy_bm = String::new();
                let mut dummy_layers = self.layers.clone();
                let st = InspectorState {
                    replay: self.replay.as_ref(),
                    state: Some(&self.curr_state),
                    current_tick: self.current_tick,
                    catalog: &self.catalog,
                    atlas_tex,
                    active_tab: &mut dummy_tab,
                    feed_filter: &mut dummy_filter,
                    feed_scope: &mut dummy_scope,
                    destroyed_scope: &mut dummy_dscope,
                    feed_query: &mut dummy_fq,
                    squad_query: &mut dummy_sq,
                    assets_tab: &mut dummy_at,
                    bookmark_draft: &mut dummy_bm,
                    layers: &mut dummy_layers,
                    selection: self.selection,
                    selected_squad: self.selected_squad,
                    pinned_player: self.pinned_player,
                    follow: self.camera.follow,
                    is_mobile: true,
                };
                let card_actions =
                    draw_mobile_entity_card(ui, screen_rect, self.safe_insets, dock_top_y, &st);
                self.last_detail_card_rect = card_actions.detail_card_rect;
                self.apply_inspector_actions(card_actions);
            }
        }

        // --- 6. BF5/BF6 `Tab` Match Scoreboard Modal ---
        let mut sb_actions = InspectorActions::default();
        if self.scoreboard_open {
            if let Some(replay) = &self.replay {
                let (close, modal_rect, acts) = draw_scoreboard_modal(
                    ui,
                    screen_rect,
                    self.safe_insets,
                    replay,
                    &self.curr_state,
                    self.current_tick,
                    is_mobile,
                );
                self.last_scoreboard_modal_rect = modal_rect;
                self.last_scoreboard_scroll_checks = acts.scoreboard_scroll_checks.clone();
                if close {
                    self.scoreboard_open = false;
                }
                sb_actions = acts;
            }
        }

        self.last_first_feed_row_rect = insp_actions.first_feed_row_rect;
        self.last_inspector_panel_rect = insp_actions.inspector_panel_rect;
        self.last_squad_action_max_x = insp_actions.squad_action_max_x;
        self.last_squad_kit_icons_drawn = insp_actions.squad_kit_icons_drawn;
        self.last_scroll_viewport_rect = insp_actions.scroll_viewport_rect;
        self.last_scroll_widget_max_x = insp_actions.scroll_widget_max_x;
        self.apply_inspector_actions(insp_actions);
        self.apply_inspector_actions(desktop_card_actions);
        self.apply_inspector_actions(sb_actions);
    }

    fn apply_inspector_actions(&mut self, actions: InspectorActions) {
        if actions.close_mobile_sheet {
            self.mobile_sheet_open = false;
        }
        if actions.toggle_scoreboard {
            self.scoreboard_open = !self.scoreboard_open;
        }
        if actions.toggle_trail_for_selection {
            self.layers.trail_mode = if self.layers.trail_mode == TrailMode::Off {
                TrailMode::Seconds30
            } else {
                TrailMode::Off
            };
        }
        if let Some(sel) = actions.select_entity {
            self.selection = sel;
        }
        if let Some(sq) = actions.toggle_squad {
            if self.selected_squad == Some(sq) {
                self.selected_squad = None;
            } else {
                self.selected_squad = Some(sq);
            }
        }
        if let Some(fol) = actions.follow_target {
            self.camera.follow = fol;
        }
        if let Some(pin) = actions.pin_player {
            self.pinned_player = pin;
        }
        if let Some((wx, wz, zoom_in)) = actions.focus_world {
            self.camera.follow = None;
            self.camera.focus_world(wx, wz, zoom_in.then_some(2.5));
        }
        if let Some((kill_idx, pre_roll_s)) = actions.jump_to_kill {
            if let Some(replay) = &self.replay {
                if let Some(kill) = replay.events.kills.get(kill_idx).cloned() {
                    let pre_ticks = replay.seconds_to_ticks(pre_roll_s);
                    let target = kill.tick.saturating_sub(pre_ticks).max(1);
                    self.seek_to_tick(target);
                    self.locked_kill = Some(kill_idx);
                    let focus = match (kill.attacker_pos, kill.victim_pos) {
                        (Some(a), Some(v)) => Some((
                            (f32::from(a.x) + f32::from(v.x)) * 0.5,
                            (f32::from(a.z) + f32::from(v.z)) * 0.5,
                        )),
                        (None, Some(v)) => Some((f32::from(v.x), f32::from(v.z))),
                        (Some(a), None) => Some((f32::from(a.x), f32::from(a.z))),
                        (None, None) => None,
                    };
                    if let Some((wx, wz)) = focus {
                        self.camera.follow = None;
                        self.camera.focus_world(wx, wz, Some(2.8));
                        self.highlight = Some(IncidentHighlight {
                            world_x: wx,
                            world_z: wz,
                            remaining_s: 2.5,
                        });
                    }
                }
            }
        }
        if let Some((tick, pos)) = actions.jump_to_event {
            self.seek_to_tick(tick.saturating_sub(1).max(1));
            if let Some((wx, wz)) = pos {
                self.camera.follow = None;
                self.camera.focus_world(wx, wz, Some(2.8));
                self.highlight = Some(IncidentHighlight {
                    world_x: wx,
                    world_z: wz,
                    remaining_s: 2.5,
                });
            }
        }
        if let Some(note) = actions.add_bookmark {
            if let Some(replay) = &mut self.replay {
                replay.events.add_bookmark(self.current_tick, note);
            }
        }
        if let Some(idx) = actions.remove_bookmark {
            if let Some(replay) = &mut self.replay {
                replay.events.remove_bookmark(idx);
            }
        }
    }

    /// Minimalist asymmetric BF5 / PR Server-Browser Home Screen when `replay.is_none()`.
    ///
    /// Flat matte obsidian `#0B0E11` canvas (zero decorative grids, zero corner brackets, zero
    /// modal card chrome), clean primary actions, single-column tabular `SAMPLE REPLAYS` list,
    /// and a full-window drag-and-drop overlay shown *only* while dragging a file over the window.
    fn draw_empty_lobby(&mut self, ui: &mut Ui, ctx: &Context, screen_rect: Rect, is_mobile: bool) {
        const HOME_BG: Color32 = Color32::from_rgb(0x0B, 0x0E, 0x11);
        const ROW_DIVIDER: Color32 = Color32::from_rgb(0x1E, 0x24, 0x2C);
        const ROW_HOVER: Color32 = Color32::from_rgb(0x14, 0x1A, 0x22);
        const MUTED_DIM: Color32 = Color32::from_rgb(0x6B, 0x77, 0x85);

        let full_rect = ui.available_rect_before_wrap();
        ui.painter_at(full_rect)
            .rect_filled(full_rect, CornerRadius::ZERO, HOME_BG);

        // Compute safe bounds strictly inside SafeInsets
        let safe_left = self
            .safe_insets
            .safe_left_x(screen_rect)
            .max(full_rect.left());
        let safe_right = self
            .safe_insets
            .safe_right_x(screen_rect)
            .min(full_rect.right());
        let safe_top = self
            .safe_insets
            .safe_top_y(screen_rect)
            .max(full_rect.top());
        let safe_bottom = self
            .safe_insets
            .safe_bottom_limit(screen_rect)
            .min(full_rect.bottom());
        let safe_rect = Rect::from_min_max(
            pos2(safe_left, safe_top),
            pos2(safe_right, safe_bottom.max(safe_top + 80.0)),
        );

        let compact_h = safe_rect.height() < 520.0;
        let col_w = if is_mobile {
            (safe_rect.width() - 32.0).clamp(240.0, 680.0)
        } else {
            (safe_rect.width() - 64.0).clamp(320.0, 720.0)
        };
        // Calm asymmetric left offset on desktop (like BF5 menus / PR server browser),
        // clean 16px margin on phones.
        let left_pad = if is_mobile {
            ((safe_rect.width() - col_w) * 0.5).max(16.0)
        } else {
            ((safe_rect.width() - col_w) * 0.22).clamp(32.0, 148.0)
        };
        let top_pad = if compact_h {
            16.0
        } else if is_mobile {
            24.0
        } else {
            ((safe_rect.height() - self.last_lobby_card_h) * 0.30).clamp(28.0, 108.0)
        };

        let btn_h = if is_mobile && !compact_h { 44.0 } else { 36.0 };
        let row_h = if is_mobile && !compact_h { 46.0 } else { 36.0 };
        let hovering_file = ctx.input(|i| !i.raw.hovered_files.is_empty());

        let mut open_clicked = false;
        let mut load_source: Option<String> = None;

        ui.scope_builder(
            eframe::egui::UiBuilder::new().max_rect(safe_rect),
            |ui| {
                theme::show_tactical_scroll(
                    ui,
                    theme::tactical_scroll("empty_lobby_scroll").content_margin(Margin::ZERO),
                    |ui| {
                        ui.add_space(top_pad);
                        ui.horizontal(|ui| {
                            ui.add_space(left_pad);
                            let block_resp = ui.vertical(|ui| {
                                ui.set_min_width(col_w);
                                ui.set_max_width(col_w);

                                // 1. Header block: small crisp logo + title + plain subtitle
                                ui.horizontal(|ui| {
                                    if let Some(logo) = &self.logo_handle {
                                        let sz = if compact_h { 26.0 } else { 34.0 };
                                        ui.add(Image::new((logo.id(), vec2(sz, sz))));
                                        ui.add_space(8.0);
                                    }
                                    ui.vertical(|ui| {
                                        ui.label(
                                            RichText::new("REALITY TRACKER")
                                                .family(theme::semibold_family())
                                                .size(if compact_h { 18.0 } else { 22.0 })
                                                .color(theme::TEXT),
                                        );
                                        ui.label(
                                            RichText::new(concat!(
                                                "Project Reality: BF2 Replay Viewer  ·  v",
                                                env!("CARGO_PKG_VERSION")
                                            ))
                                            .size(12.0)
                                            .color(theme::MUTED),
                                        );
                                    });
                                });

                                ui.add_space(if compact_h { 14.0 } else { 22.0 });

                                // 2. Primary actions row: OPEN .PRDEMO + LOAD URL + quiet drop hint
                                let cta_resp = if is_mobile && col_w < 420.0 {
                                    let half_w = ((col_w - 8.0) * 0.5).max(110.0);
                                    ui.horizontal(|ui| {
                                        if ui
                                            .add(theme::tile(
                                                true,
                                                "OPEN .PRDEMO",
                                                vec2(half_w, btn_h),
                                            ))
                                            .clicked()
                                        {
                                            open_clicked = true;
                                        }
                                        if ui
                                            .add(theme::tile(
                                                self.lobby_url_open,
                                                "LOAD URL",
                                                vec2(half_w, btn_h),
                                            ))
                                            .clicked()
                                        {
                                            self.lobby_url_open = !self.lobby_url_open;
                                        }
                                    })
                                    .response
                                } else {
                                    ui.horizontal(|ui| {
                                        if ui
                                            .add(theme::tile(
                                                true,
                                                "OPEN .PRDEMO",
                                                vec2(142.0, btn_h),
                                            ))
                                            .clicked()
                                        {
                                            open_clicked = true;
                                        }
                                        ui.add_space(4.0);
                                        if ui
                                            .add(theme::tile(
                                                self.lobby_url_open,
                                                "LOAD URL",
                                                vec2(104.0, btn_h),
                                            ))
                                            .clicked()
                                        {
                                            self.lobby_url_open = !self.lobby_url_open;
                                        }
                                        ui.add_space(10.0);
                                        ui.label(
                                            RichText::new("or drop a .PRdemo file anywhere")
                                                .size(12.0)
                                                .color(MUTED_DIM),
                                        );
                                    })
                                    .response
                                };
                                self.last_lobby_cta_rect = Some(cta_resp.rect);

                                // Sleek inline URL input (zero modal bounce)
                                if self.lobby_url_open {
                                    ui.add_space(8.0);
                                    let url_h = if is_mobile && !compact_h { 38.0 } else { 28.0 };
                                    ui.horizontal(|ui| {
                                        let edit = ui.add(
                                            TextEdit::singleline(&mut self.url_draft)
                                                .hint_text("https://.../tracker_match.PRdemo")
                                                .desired_width((col_w - 80.0).max(120.0)),
                                        );
                                        let enter = edit.lost_focus()
                                            && ctx.input(|i| i.key_pressed(Key::Enter));
                                        if (ui
                                            .add(theme::tile(true, "FETCH", vec2(72.0, url_h)))
                                            .clicked()
                                            || enter)
                                            && !self.url_draft.trim().is_empty()
                                        {
                                            load_source = Some(self.url_draft.trim().to_owned());
                                        }
                                    });
                                    #[cfg(target_arch = "wasm32")]
                                    ui.label(
                                        RichText::new(
                                            "Browser CORS may block some PR archives — download the file and use OPEN .PRDEMO if blocked.",
                                        )
                                        .size(10.5)
                                        .color(MUTED_DIM),
                                    );
                                }

                                // Inline loading feedback when fetching from home screen
                                if let Some(msg) = &self.loading_status {
                                    ui.add_space(6.0);
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(msg)
                                                .monospace()
                                                .size(11.0)
                                                .color(theme::WARN_AMBER),
                                        )
                                        .wrap(),
                                    );
                                }

                                ui.add_space(if compact_h { 14.0 } else { 24.0 });

                                // Structural 1px hairline separating actions from Sample Replays
                                let (div_r, _) =
                                    ui.allocate_exact_size(vec2(col_w, 1.0), Sense::empty());
                                ui.painter().hline(
                                    div_r.left()..=div_r.right(),
                                    div_r.center().y,
                                    Stroke::new(1.0, ROW_DIVIDER),
                                );

                                ui.add_space(if compact_h { 10.0 } else { 16.0 });

                                // 3. PR Server-Browser style `SAMPLE REPLAYS` tabular list
                                ui.label(
                                    RichText::new("SAMPLE REPLAYS")
                                        .family(theme::semibold_family())
                                        .size(11.0)
                                        .color(theme::MUTED),
                                );
                                ui.add_space(6.0);

                                let show_meta_cols = col_w >= 460.0;
                                let w_load = if show_meta_cols { 62.0 } else { 0.0 };
                                let w_len = if show_meta_cols { 72.0 } else { 0.0 };
                                let w_layer = 56.0f32;
                                let w_mode = 64.0f32;

                                let x_load_r = col_w - 8.0;
                                let x_len_r = if show_meta_cols {
                                    x_load_r - w_load
                                } else {
                                    col_w - 8.0
                                };
                                let x_layer_r = x_len_r - w_len;
                                let x_mode_l = x_layer_r - w_layer - w_mode;

                                // Table column header bar
                                let (hdr_r, _) =
                                    ui.allocate_exact_size(vec2(col_w, 22.0), Sense::empty());
                                let hp = ui.painter();
                                hp.hline(
                                    hdr_r.left()..=hdr_r.right(),
                                    hdr_r.bottom(),
                                    Stroke::new(1.0, theme::HAIRLINE),
                                );
                                let hfont = FontId::monospace(10.0);
                                let hy = hdr_r.center().y;
                                hp.text(
                                    pos2(hdr_r.left() + 8.0, hy),
                                    Align2::LEFT_CENTER,
                                    "MAP",
                                    hfont.clone(),
                                    MUTED_DIM,
                                );
                                hp.text(
                                    pos2(hdr_r.left() + x_mode_l, hy),
                                    Align2::LEFT_CENTER,
                                    "MODE",
                                    hfont.clone(),
                                    MUTED_DIM,
                                );
                                hp.text(
                                    pos2(hdr_r.left() + x_layer_r, hy),
                                    Align2::RIGHT_CENTER,
                                    "LAYER",
                                    hfont.clone(),
                                    MUTED_DIM,
                                );
                                if show_meta_cols {
                                    hp.text(
                                        pos2(hdr_r.left() + x_len_r, hy),
                                        Align2::RIGHT_CENTER,
                                        "LENGTH",
                                        hfont,
                                        MUTED_DIM,
                                    );
                                }

                                // 5 aligned single-column match rows
                                for ex in EXAMPLES {
                                    let (rr, resp) = ui
                                        .allocate_exact_size(vec2(col_w, row_h), Sense::click());
                                    let p = ui.painter();
                                    let hovered =
                                        resp.hovered() || resp.is_pointer_button_down_on();
                                    if hovered {
                                        p.rect_filled(rr, CornerRadius::ZERO, ROW_HOVER);
                                        // Crisp 2px left indicator bar on hovered row
                                        p.rect_filled(
                                            Rect::from_min_max(
                                                rr.min,
                                                pos2(rr.left() + 2.0, rr.bottom()),
                                            ),
                                            CornerRadius::ZERO,
                                            theme::INVERTED_BG,
                                        );
                                    }
                                    p.hline(
                                        rr.left()..=rr.right(),
                                        rr.bottom(),
                                        Stroke::new(1.0, ROW_DIVIDER),
                                    );

                                    let cy = rr.center().y;
                                    p.text(
                                        pos2(rr.left() + 8.0, cy),
                                        Align2::LEFT_CENTER,
                                        ex.map_name,
                                        FontId::proportional(if is_mobile { 13.5 } else { 13.0 }),
                                        theme::TEXT,
                                    );
                                    p.text(
                                        pos2(rr.left() + x_mode_l, cy),
                                        Align2::LEFT_CENTER,
                                        ex.mode,
                                        FontId::monospace(11.5),
                                        if hovered { theme::TEXT } else { theme::MUTED },
                                    );
                                    p.text(
                                        pos2(rr.left() + x_layer_r, cy),
                                        Align2::RIGHT_CENTER,
                                        ex.layer,
                                        FontId::monospace(11.5),
                                        if hovered { theme::TEXT } else { theme::MUTED },
                                    );
                                    if show_meta_cols {
                                        p.text(
                                            pos2(rr.left() + x_len_r, cy),
                                            Align2::RIGHT_CENTER,
                                            ex.length,
                                            FontId::monospace(11.0),
                                            MUTED_DIM,
                                        );
                                        if hovered {
                                            p.text(
                                                pos2(rr.left() + x_load_r, cy),
                                                Align2::RIGHT_CENTER,
                                                "LOAD >",
                                                FontId::new(10.5, theme::semibold_family()),
                                                theme::TEXT,
                                            );
                                        }
                                    }
                                    if resp.clicked() {
                                        load_source = Some(ex.rel_path.to_owned());
                                    }
                                }

                                // 4. Quiet footer with generous breathing room (touch-specific on mobile)
                                ui.add_space(if compact_h { 12.0 } else { 20.0 });
                                let footer_hint = if is_mobile {
                                    "Drag: Pan  ·  Pinch: Zoom  ·  Tap: Inspect"
                                } else {
                                    "Space: Play  ·  Scroll/Pinch: Zoom  ·  M: Ruler  ·  Tab: Scoreboard"
                                };
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(footer_hint)
                                            .monospace()
                                            .size(10.5)
                                            .color(MUTED_DIM),
                                    )
                                    .wrap(),
                                );
                            });

                            let br = block_resp.response.rect;
                            self.last_lobby_card_rect = Some(br);
                            self.last_lobby_card_h = br.height();
                        });
                        ui.add_space(16.0);
                    },
                );
            },
        );

        // Full-window drag-and-drop overlay painted ONLY while dragging a file over the window.
        if hovering_file {
            let p = ui.painter_at(full_rect);
            p.rect_filled(
                full_rect,
                CornerRadius::ZERO,
                Color32::from_rgba_unmultiplied(0x08, 0x0B, 0x0E, 224),
            );
            p.rect_stroke(
                full_rect.shrink(14.0),
                CornerRadius::ZERO,
                Stroke::new(1.5, theme::BLUFOR_BLUE),
                StrokeKind::Inside,
            );
            p.text(
                full_rect.center(),
                Align2::CENTER_CENTER,
                "DROP .PRDEMO FILE TO OPEN",
                FontId::new(15.0, theme::semibold_family()),
                theme::TEXT,
            );
        }

        if open_clicked {
            self.trigger_open_file_dialog(ctx);
        }
        if let Some(src) = load_source {
            self.request_load_source(src, Some(ctx.clone()));
        }
    }
}

impl eframe::App for TrackerApp {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.draw(ui);
        #[cfg(all(feature = "shots", not(target_arch = "wasm32")))]
        if let Some(shot) = &mut self.screenshot {
            let ready = self.atlas_handle.is_some()
                && (self.replay.is_none()
                    || self.map_handle.is_some()
                    || self.toast_message.is_some());
            shot.tick(ui.ctx(), ready);
        }
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        eframe::set_value(storage, STORAGE_LAYERS_KEY, &self.layers);
    }

    fn persist_egui_memory(&self) -> bool {
        self.pending_args.window.is_none() && self.pending_args.screenshot.is_none()
    }
}
