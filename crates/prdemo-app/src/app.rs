//! Main `TrackerApp` state, playback engine, keyboard shortcuts, lazy map eviction,
//! and responsive Desktop (`>= 720 pt`) + Mobile (`< 720 pt`) layout orchestration.

use std::error::Error;

use eframe::egui::{
    self, vec2, CentralPanel, ColorImage, Context, Id, Key, Panel, Rect, TextureHandle,
    TextureOptions, Ui,
};
use prdemo_assets::{AssetCatalog, RgbaTexture};
use prdemo_core::{InterpolatedWorld, Replay, Team, WorldState};

use crate::camera::Camera;
use crate::canvas::{
    draw_map_canvas, CanvasDrawContext, CanvasInteractionState, IncidentHighlight, LayerSettings,
    Selection,
};
use crate::cli::LaunchArgs;
use crate::fetch::{AsyncLoader, LoadEvent, EXAMPLES};
use crate::hud_timeline::{draw_timeline, TimelineInput};
use crate::hud_top::{draw_top_hud, TopHudInput, TopPopup};
use crate::inspector::{
    draw_desktop_inspector, draw_mobile_entity_card, draw_mobile_sheet, FeedFilter,
    InspectorActions, InspectorState, InspectorTab,
};
use crate::safe_insets::{is_mobile_layout, SafeInsets};
#[cfg(all(feature = "shots", not(target_arch = "wasm32")))]
use crate::screenshot::ScreenshotCapture;
use crate::theme;

pub type StartError = Box<dyn Error + Send + Sync>;

const STORAGE_LAYERS_KEY: &str = "prdemo_layers_v1";

pub struct TrackerApp {
    catalog: AssetCatalog,
    atlas_handle: Option<TextureHandle>,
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
    is_playing: bool,
    speed: f32,
    interp_alpha: f32,

    pub camera: Camera,
    pub layers: LayerSettings,
    pub selection: Selection,
    pub selected_squad: Option<(Team, u8)>,
    pub highlight: Option<IncidentHighlight>,
    canvas_interaction: CanvasInteractionState,

    pub inspector_open: bool,
    pub mobile_sheet_open: bool,
    pub active_tab: InspectorTab,
    pub feed_filter: FeedFilter,
    pub feed_query: String,
    pub bookmark_draft: String,
    pub active_popup: TopPopup,
    pub url_draft: String,
    pub safe_insets: SafeInsets,

    pending_args: LaunchArgs,
    last_frame_time: Option<f64>,

    /// Layout rects recorded each frame for headless UI regression assertions.
    pub last_canvas_rect: Option<Rect>,
    pub last_top_bar_rect: Option<Rect>,
    pub last_dock_rect: Option<Rect>,
    pub last_scrubber_rect: Option<Rect>,
    pub last_popup_rect: Option<Rect>,
    pub last_sheet_rect: Option<Rect>,
    pub last_detail_card_rect: Option<Rect>,
    pub last_first_feed_row_rect: Option<Rect>,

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
        app.upload_atlas(&cc.egui_ctx);

        // Kick off initial replay load if requested via CLI or URL query parameter.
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
            highlight: None,
            canvas_interaction: CanvasInteractionState::default(),
            inspector_open: true,
            mobile_sheet_open,
            active_tab,
            feed_filter: FeedFilter::All,
            feed_query: String::new(),
            bookmark_draft: String::new(),
            active_popup: TopPopup::None,
            url_draft: String::new(),
            safe_insets,
            pending_args: args,
            last_frame_time: None,
            last_canvas_rect: None,
            last_top_bar_rect: None,
            last_dock_rect: None,
            last_scrubber_rect: None,
            last_popup_rect: None,
            last_sheet_rect: None,
            last_detail_card_rect: None,
            last_first_feed_row_rect: None,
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
        self.upload_atlas(ctx);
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
        self.highlight = None;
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

    fn upload_atlas(&mut self, ctx: &Context) {
        if self.atlas_handle.is_some() {
            return;
        }
        if let Ok(tex) = AssetCatalog::decode_embedded_atlas() {
            let img = ColorImage::from_rgba_unmultiplied(
                [tex.width as usize, tex.height as usize],
                &tex.rgba,
            );
            self.atlas_handle =
                Some(ctx.load_texture("prdemo_atlas_hd", img, TextureOptions::LINEAR));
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
                    // Only accept map if it still matches the active replay.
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

    fn handle_hotkeys(&mut self, ctx: &Context) {
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        ctx.input(|i| {
            if i.key_pressed(Key::Space) && self.replay.is_some() {
                self.is_playing = !self.is_playing;
            }
            if i.key_pressed(Key::Escape) {
                if self.active_popup != TopPopup::None {
                    self.active_popup = TopPopup::None;
                } else if self.mobile_sheet_open {
                    self.mobile_sheet_open = false;
                } else if self.camera.follow.is_some() {
                    self.camera.follow = None;
                } else {
                    self.selection = Selection::None;
                }
            }
            let step = if i.modifiers.shift { 40isize } else { 10isize };
            if i.key_pressed(Key::ArrowLeft) {
                let target = self.current_tick.saturating_sub(step as usize).max(1);
                self.seek_to_tick(target);
            }
            if i.key_pressed(Key::ArrowRight) {
                self.seek_to_tick(self.current_tick.saturating_add(step as usize));
            }
            if i.key_pressed(Key::Z) {
                self.active_tab = InspectorTab::Squads;
                self.inspector_open = true;
            }
            if i.key_pressed(Key::X) || i.key_pressed(Key::T) {
                self.active_tab = InspectorTab::Feed;
                self.inspector_open = true;
            }
            if i.key_pressed(Key::C) {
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

        let screen_rect = ctx.content_rect();
        let is_mobile = is_mobile_layout(screen_rect);
        let atlas_tex = self.atlas_handle.as_ref().map(|h| h.id());
        let map_tex = self.map_handle.as_ref().map(|h| h.id());

        self.last_popup_rect = None;
        self.last_sheet_rect = None;
        self.last_detail_card_rect = None;
        self.last_first_feed_row_rect = None;

        // --- 1. Top HUD Strip ---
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

        // --- 2. Bottom Timeline Bar / Mobile Playback Dock ---
        let mut tl_actions = Default::default();
        let dock_resp = Panel::bottom("prdemo_timeline_bar")
            .frame(egui::Frame::NONE)
            .show(ui, |ui| {
                let tl_in = TimelineInput {
                    replay: self.replay.as_ref(),
                    current_tick: self.current_tick,
                    is_playing: self.is_playing,
                    speed: self.speed,
                    is_mobile,
                    mobile_sheet_open: self.mobile_sheet_open,
                    safe_insets: self.safe_insets,
                };
                tl_actions = draw_timeline(ui, &tl_in);
            });
        self.last_dock_rect = tl_actions.dock_rect;
        self.last_scrubber_rect = tl_actions.scrubber_rect;
        let dock_top_y = dock_resp.response.rect.top();

        if tl_actions.toggle_play && self.replay.is_some() {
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
                let lbl = format!(
                    "Mark @ {}",
                    replay.countdown_clock_at_tick(self.current_tick)
                );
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

        // --- 3. Desktop / Tablet Docked Right Inspector (`width >= 720 && height >= 520`) ---
        let mut insp_actions = InspectorActions::default();
        if !is_mobile && self.inspector_open {
            let default_w = (screen_rect.width() * 0.34).clamp(248.0, 320.0);
            Panel::right("prdemo_right_inspector")
                .default_size(default_w)
                .size_range(240.0..=420.0)
                .frame(egui::Frame::NONE)
                .show(ui, |ui| {
                    let mut st = InspectorState {
                        replay: self.replay.as_ref(),
                        state: self.replay.as_ref().map(|_| &self.curr_state),
                        current_tick: self.current_tick,
                        catalog: &self.catalog,
                        atlas_tex,
                        active_tab: &mut self.active_tab,
                        feed_filter: &mut self.feed_filter,
                        feed_query: &mut self.feed_query,
                        bookmark_draft: &mut self.bookmark_draft,
                        layers: &mut self.layers,
                        selection: self.selection,
                        selected_squad: self.selected_squad,
                        follow: self.camera.follow,
                        is_mobile: false,
                    };
                    insp_actions = draw_desktop_inspector(ui, &mut st);
                });
        }

        // --- 4. Central Full-Bleed Map Canvas (or Welcome Empty State) ---
        let overlay_blocks =
            self.active_popup != TopPopup::None || (is_mobile && self.mobile_sheet_open);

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
                } else {
                    self.last_canvas_rect = Some(ui.available_rect_before_wrap());
                    self.draw_empty_welcome(ui, &ctx, is_mobile);
                }

                // Error / Toast strip (wrapped cleanly inside safe horizontal bounds)
                let toast_x = self.safe_insets.safe_left_x(screen_rect) + 12.0;
                let toast_max_w =
                    (self.safe_insets.safe_right_x(screen_rect) - toast_x - 12.0).max(180.0);
                if let Some(err) = &self.error_banner {
                    egui::Area::new(Id::unique("error_toast"))
                        .order(egui::Order::Foreground)
                        .fixed_pos(egui::pos2(
                            toast_x,
                            self.safe_insets.safe_top_y(screen_rect) + 52.0,
                        ))
                        .show(&ctx, |ui| {
                            theme::opaque_popup_frame(egui::Margin::same(8)).show(ui, |ui| {
                                ui.set_max_width(toast_max_w);
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(err)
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
                        .fixed_pos(egui::pos2(
                            toast_x,
                            self.safe_insets.safe_top_y(screen_rect) + 52.0,
                        ))
                        .show(&ctx, |ui| {
                            theme::opaque_popup_frame(egui::Margin::same(6)).show(ui, |ui| {
                                ui.set_max_width(toast_max_w);
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(msg)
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
        if is_mobile {
            if self.mobile_sheet_open {
                let mut st = InspectorState {
                    replay: self.replay.as_ref(),
                    state: self.replay.as_ref().map(|_| &self.curr_state),
                    current_tick: self.current_tick,
                    catalog: &self.catalog,
                    atlas_tex,
                    active_tab: &mut self.active_tab,
                    feed_filter: &mut self.feed_filter,
                    feed_query: &mut self.feed_query,
                    bookmark_draft: &mut self.bookmark_draft,
                    layers: &mut self.layers,
                    selection: self.selection,
                    selected_squad: self.selected_squad,
                    follow: self.camera.follow,
                    is_mobile: true,
                };
                insp_actions =
                    draw_mobile_sheet(ui, screen_rect, self.safe_insets, dock_top_y, &mut st);
                self.last_sheet_rect = insp_actions.sheet_rect;
            } else if self.active_popup == TopPopup::None
                && !matches!(self.selection, Selection::None)
            {
                let st = InspectorState {
                    replay: self.replay.as_ref(),
                    state: self.replay.as_ref().map(|_| &self.curr_state),
                    current_tick: self.current_tick,
                    catalog: &self.catalog,
                    atlas_tex,
                    active_tab: &mut self.active_tab,
                    feed_filter: &mut self.feed_filter,
                    feed_query: &mut self.feed_query,
                    bookmark_draft: &mut self.bookmark_draft,
                    layers: &mut self.layers,
                    selection: self.selection,
                    selected_squad: self.selected_squad,
                    follow: self.camera.follow,
                    is_mobile: true,
                };
                let card_actions =
                    draw_mobile_entity_card(ui, screen_rect, self.safe_insets, dock_top_y, &st);
                self.last_detail_card_rect = card_actions.detail_card_rect;
                if let Some(sel) = card_actions.select_entity {
                    self.selection = sel;
                }
                if let Some(fol) = card_actions.follow_target {
                    self.camera.follow = fol;
                }
            }
        }

        // Apply inspector / mobile sheet actions
        self.last_first_feed_row_rect = insp_actions.first_feed_row_rect;
        self.apply_inspector_actions(insp_actions);
    }

    fn apply_inspector_actions(&mut self, actions: InspectorActions) {
        if actions.close_mobile_sheet {
            self.mobile_sheet_open = false;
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
        if let Some((wx, wz, zoom_in)) = actions.focus_world {
            self.camera.follow = None;
            self.camera.focus_world(wx, wz, zoom_in.then_some(2.5));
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

    fn draw_empty_welcome(&mut self, ui: &mut Ui, ctx: &Context, is_mobile: bool) {
        let card_w = if is_mobile {
            (ui.available_width() - 24.0).clamp(240.0, 380.0)
        } else {
            460.0
        };
        let row_h = if is_mobile { 40.0 } else { 28.0 };

        ui.centered_and_justified(|ui| {
            theme::opaque_popup_frame(egui::Margin::same(14)).show(ui, |ui| {
                ui.set_width(card_w);
                ui.label(
                    egui::RichText::new("REALITY TRACKER  ·  PR:BF2 REPLAY VIEWER")
                        .family(theme::semibold_family())
                        .size(14.0)
                        .color(theme::TEXT),
                );
                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new("Drop any .PRdemo file onto this window, open a local file, fetch a URL, or launch an example match:")
                        .size(12.0)
                        .color(theme::MUTED),
                );
                ui.add_space(10.0);

                ui.horizontal(|ui| {
                    if ui
                        .add(theme::tile(true, "OPEN .PRDEMO FILE", vec2(150.0, row_h)))
                        .clicked()
                    {
                        self.trigger_open_file_dialog(ctx);
                    }
                    if ui
                        .add(theme::action("LOAD URL", vec2(96.0, row_h)))
                        .clicked()
                    {
                        self.active_popup = TopPopup::UrlInput;
                    }
                });

                ui.add_space(10.0);
                theme::section_header(ui, "EXAMPLE REPLAYS");
                ui.add_space(4.0);
                for ex in EXAMPLES {
                    if ui
                        .add(theme::action(ex.label, vec2(ui.available_width(), row_h)))
                        .clicked()
                    {
                        self.request_load_source(ex.rel_path.to_owned(), Some(ctx.clone()));
                    }
                }
            });
        });
    }
}

impl eframe::App for TrackerApp {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.draw(ui);
        #[cfg(all(feature = "shots", not(target_arch = "wasm32")))]
        if let Some(shot) = &mut self.screenshot {
            let ready = self.replay.is_some()
                && (self.map_handle.is_some() || self.toast_message.is_some())
                && self.atlas_handle.is_some();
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
