//! OhMemoJang: runs the program's windows without a graphics driver.
//!
//! The same event handling as `glow_integration`, but what egui wants to show
//! is drawn by [`crate::soft`] in memory and shown by [`super::soft_present`].
//! There is no context to switch, no swap chain per window, and nothing that a
//! graphics driver could lose, tear or crash over.
//!
//! What the program tells the windows through egui's temporary data, by an id
//! `.with(viewport_id)`:
//!
//! * `eframe_rest` (`bool`, once): the program built nothing for this window
//!   this time; it keeps showing its last picture.
//! * `eframe_paint_once` (`bool`, once): show the whole window again.
//! * `eframe_place` (once): where the window goes, in pixels of the whole
//!   desktop. It is moved before its next picture is shown.
//! * `eframe_opacity` (`f32`): how opaque a translucent window is as a whole.
//! * `eframe_stable_hover_rects`: areas in which moving the mouse changes
//!   nothing, so it needs no new frame.
//! * `eframe_win32_hwnd` (`isize`), written here: the native window.
//! * `eframe_stale` (`bool`), written here: the window has another size than
//!   its picture, which cannot be kept.

use std::{cell::RefCell, rc::Rc, sync::Arc, time::Instant};

use ahash::{HashMap, HashSet};
use egui::{
    epaint::ClippedShape, DeferredViewportUiCallback, ImmediateViewport, TexturesDelta,
    ViewportBuilder, ViewportCommand, ViewportId, ViewportIdMap, ViewportIdPair,
    ViewportInfo, ViewportOutput,
};
#[cfg(feature = "accesskit")]
use egui_winit::accesskit_winit;
use egui_winit::ActionRequested;
use raw_window_handle::HasWindowHandle as _;
use winit::{
    event_loop::{ActiveEventLoop, EventLoop, EventLoopProxy},
    platform::windows::{WindowAttributesExtWindows as _, WindowExtWindows as _},
    window::{Window, WindowId},
};

use super::{
    epi_integration, event_loop_context,
    soft_present::{self, Surface},
    winit_integration::{create_egui_context, EventResult, UserEvent, WinitApp},
};
use crate::{
    native::epi_integration::EpiIntegration,
    soft::{Place, Shown, Textures},
    App, AppCreator, CreationContext, NativeOptions, Result, Storage,
};

/// Pictures may be this large on a side (there is no graphics card to set a
/// limit, but egui wants one).
const MAX_TEXTURE_SIDE: usize = 16 * 1024;

pub struct SoftWinitApp<'app> {
    repaint_proxy: Arc<egui::mutex::Mutex<EventLoopProxy<UserEvent>>>,
    app_name: String,
    native_options: NativeOptions,
    running: Option<Running<'app>>,
    app_creator: Option<AppCreator<'app>>,
}

struct Running<'app> {
    integration: EpiIntegration,
    app: Box<dyn 'app + App>,
    /// Shared with the renderer of the windows inside a frame.
    windows: Rc<RefCell<Windows>>,
}

struct Windows {
    egui_ctx: egui::Context,
    /// Windows that could not be made, and when that was tried.
    unshown: HashMap<ViewportId, Instant>,
    textures: Textures,
    viewports: ViewportIdMap<Viewport>,
    viewport_from_window: HashMap<WindowId, ViewportId>,
    window_from_viewport: ViewportIdMap<WindowId>,
}

struct Viewport {
    ids: ViewportIdPair,
    builder: ViewportBuilder,
    deferred_commands: Vec<ViewportCommand>,
    info: ViewportInfo,
    actions_requested: HashSet<ActionRequested>,

    /// The user-callback that shows the ui.
    /// None for immediate viewports.
    viewport_ui_cb: Option<Arc<DeferredViewportUiCallback>>,

    native: Option<Native>,
}

impl Viewport {
    /// The viewport whose frame draws this one: none if it has a frame of its
    /// own. egui names the kind of a window, too, but calls an immediate one
    /// `Root` once a frame is over.
    fn drawn_in(&self) -> Option<ViewportId> {
        let own = self.viewport_ui_cb.is_some() || self.ids.this == ViewportId::ROOT;
        (!own).then_some(self.ids.parent)
    }
}

/// What exists as long as the native window does.
struct Native {
    window: Arc<Window>,
    egui_winit: egui_winit::State,
    surface: Option<Surface>,
    /// What the window's picture shows.
    shown: Shown,
    /// Nothing was shown in the window yet.
    blank: bool,
    /// Minimized and maximized as of the last frame: when one of them
    /// changes, the whole window is shown again.
    state: (Option<bool>, Option<bool>),
}

fn logical(size: egui::Vec2, zoom: f32) -> winit::dpi::Size {
    winit::dpi::LogicalSize::new(size.x * zoom, size.y * zoom).into()
}
/// A smallest or largest size; none if it does not limit anything.
fn limit(size: egui::Vec2, zoom: f32) -> Option<winit::dpi::Size> {
    (size.is_finite() && size != egui::Vec2::ZERO).then(|| logical(size, zoom))
}

fn take_place(ctx: &egui::Context, id: ViewportId) -> Option<Place> {
    ctx.data_mut(|d| d.remove_temp(egui::Id::new("eframe_place").with(id)))
}

/// Whether Windows asked for the window to be drawn again, because what it
/// showed is gone (uncovered on a system without composition, display or DPI
/// changed, the desktop's compositor restarted).
fn os_damaged(window: &Window) -> bool {
    if let Ok(handle) = window.window_handle() {
        if let raw_window_handle::RawWindowHandle::Win32(h) = handle.as_raw() {
            return winit::platform::windows::take_os_repaint(h.hwnd.get());
        }
    }
    false
}

impl Native {
    fn new(ctx: &egui::Context, event_loop: &ActiveEventLoop, viewport: &mut Viewport) -> Result<Self> {
        let builder = &viewport.builder;
        let layered = builder.transparent.unwrap_or(false);
        let mut attributes =
            egui_winit::create_winit_window_attributes(ctx, event_loop, builder.clone())
                // The way of `soft_present`, not DWM's blur.
                .with_transparent(false)
                .with_layered(layered)
                .with_cloaked(!layered);
        // Sizes keep their meaning on a monitor of another scale.
        let zoom = ctx.zoom_factor();
        attributes.inner_size = builder.inner_size.map(|s| logical(s, zoom));
        attributes.min_inner_size = builder.min_inner_size.and_then(|s| limit(s, zoom));
        attributes.max_inner_size = builder.max_inner_size.and_then(|s| limit(s, zoom));
        let place = take_place(ctx, viewport.ids.this);
        if place.is_some() {
            attributes.position = None;
        }
        let window = event_loop.create_window(attributes)?;
        if let Some(mouse_passthrough) = builder.mouse_passthrough {
            if let Err(err) = window.set_cursor_hittest(!mouse_passthrough) {
                log::warn!("set_cursor_hittest failed: {err}");
            }
        }
        if let Some(place) = place {
            soft_present::put(&window, place, zoom);
        }
        egui_winit::update_viewport_info(&mut viewport.info, ctx, &window, true);
        let egui_winit = egui_winit::State::new(
            ctx.clone(),
            viewport.ids.this,
            event_loop,
            Some(window.scale_factor() as f32),
            event_loop.system_theme(),
            Some(MAX_TEXTURE_SIDE),
        );
        Ok(Self {
            surface: Surface::new(&window, layered),
            window: Arc::new(window),
            egui_winit,
            shown: Shown::default(),
            blank: true,
            state: Default::default(),
        })
    }

    /// Changes between an ordinary and a translucent window.
    fn set_layered(&mut self, layered: bool) {
        if self.surface.as_ref().is_some_and(|s| s.layered() == layered) {
            return;
        }
        if !layered {
            // Off the screen until its picture is in it the other way.
            soft_present::cloak(&self.window, true);
        }
        self.window.set_layered(layered);
        self.surface = Surface::new(&self.window, layered);
        self.shown = Shown::default();
        self.blank = true;
    }

    /// Whether the window has this size, or is about to get it, and no picture
    /// for it.
    fn lacks(&self, size: winit::dpi::PhysicalSize<u32>) -> bool {
        self.window.inner_size() == size
            && self
                .surface
                .as_ref()
                .is_some_and(|s| s.lacks(size.width, size.height))
    }

    /// Whether the window's last picture is one for another size.
    fn stale(&self) -> bool {
        let size = self.window.inner_size();
        size.width > 0
            && size.height > 0
            && self
                .surface
                .as_ref()
                .is_some_and(|s| !s.fits(size.width, size.height))
    }

    /// Shows the window's picture as it is, if Windows lost it. Returns whether
    /// that is all there was to do.
    fn keep(&mut self) -> bool {
        let size = self.window.inner_size();
        let Some(surface) = &mut self.surface else {
            return false;
        };
        !self.blank
            && surface.fits(size.width, size.height)
            && os_damaged(&self.window)
            && surface.show_all()
    }

    /// Draws what changed and shows it.
    fn paint(
        &mut self,
        ctx: &egui::Context,
        id: ViewportId,
        textures: &Textures,
        shapes: Vec<ClippedShape>,
        pixels_per_point: f32,
        info: &ViewportInfo,
    ) {
        let (once, opacity) = ctx.data_mut(|d| {
            (
                d.remove_temp::<bool>(egui::Id::new("eframe_paint_once").with(id)),
                d.get_temp::<f32>(egui::Id::new("eframe_opacity").with(id)),
            )
        });
        let size = self.window.inner_size();
        let Some(surface) = &mut self.surface else {
            return;
        };
        if size.width == 0 || size.height == 0 {
            // Minimized: nothing to see.
            return;
        }
        let fresh = surface.resize(size.width, size.height);
        let state = (info.minimized, info.maximized);
        let all = std::mem::replace(&mut self.state, state) != state
            || os_damaged(&self.window)
            || once.unwrap_or(false)
            || self.blank;
        let mut parts = vec![];
        // A gap that no panel covers shows the usual ground, not black.
        let base = if surface.layered() {
            egui::Color32::TRANSPARENT
        } else {
            ctx.style().visuals.panel_fill.to_opaque()
        };
        if let Some(mut canvas) = surface.canvas() {
            let (shown, ppp) = (&mut self.shown, pixels_per_point);
            parts = shown.draw(ctx, textures, &mut canvas, shapes, ppp, base, fresh);
        }
        let opacity = opacity.unwrap_or(1.);
        let done = if all {
            surface.set_opacity(opacity);
            surface.show_all()
        } else if !parts.is_empty() || surface.fades(opacity) {
            surface.set_opacity(opacity);
            surface.show(&parts)
        } else {
            true
        };
        if std::mem::take(&mut self.blank) {
            if !surface.layered() {
                soft_present::cloak(&self.window, false);
            }
            if !done {
                log::error!("The first picture of the window {id:?} could not be shown");
            }
        }
    }

    /// Clipboard keys and pictures of the window the program asked for.
    fn act(&mut self, id: ViewportId, actions: &mut HashSet<ActionRequested>) {
        for action in actions.drain() {
            let event = match action {
                ActionRequested::Screenshot(user_data) => {
                    let image = self
                        .surface
                        .as_mut()
                        .and_then(|s| s.canvas().map(|c| crate::soft::image(&c)));
                    image.map(|image| egui::Event::Screenshot {
                        viewport_id: id,
                        user_data,
                        image: image.into(),
                    })
                }
                ActionRequested::Cut => Some(egui::Event::Cut),
                ActionRequested::Copy => Some(egui::Event::Copy),
                ActionRequested::Paste => self
                    .egui_winit
                    .clipboard_text()
                    .map(|text| text.replace("\r\n", "\n"))
                    .filter(|text| !text.is_empty())
                    .map(egui::Event::Paste),
            };
            self.egui_winit.egui_input_mut().events.extend(event);
        }
    }
}

// ----------------------------------------------------------------------------

impl<'app> SoftWinitApp<'app> {
    pub fn new(
        event_loop: &EventLoop<UserEvent>,
        app_name: &str,
        native_options: NativeOptions,
        app_creator: AppCreator<'app>,
    ) -> Self {
        Self {
            repaint_proxy: Arc::new(egui::mutex::Mutex::new(event_loop.create_proxy())),
            app_name: app_name.to_owned(),
            native_options,
            running: None,
            app_creator: Some(app_creator),
        }
    }

    fn init_run_state(&mut self, event_loop: &ActiveEventLoop) -> Result<&mut Running<'app>> {
        profiling::function_scope!();

        // Raw mouse motion arrives for every move of the mouse anywhere, and
        // nothing here uses it: a move over our windows is `CursorMoved`.
        event_loop.listen_device_events(winit::event_loop::DeviceEvents::Never);
        egui::FONT_ATLAS_PER_SCALE.store(true, std::sync::atomic::Ordering::Relaxed);

        let storage: Option<Box<dyn Storage>> =
            if let Some(file) = &self.native_options.persistence_path {
                epi_integration::create_storage_with_file(file)
            } else {
                epi_integration::create_storage(
                    self.native_options
                        .viewport
                        .app_id
                        .as_ref()
                        .unwrap_or(&self.app_name),
                )
            };
        let egui_ctx = create_egui_context(storage.as_deref());
        let settings = epi_integration::load_window_settings(storage.as_deref());
        let builder = epi_integration::viewport_builder(
            egui_ctx.zoom_factor(),
            event_loop,
            &mut self.native_options,
            settings,
        );

        let mut windows = Windows {
            egui_ctx: egui_ctx.clone(),
            unshown: HashMap::default(),
            textures: Textures::default(),
            viewports: ViewportIdMap::default(),
            viewport_from_window: HashMap::default(),
            window_from_viewport: ViewportIdMap::default(),
        };
        windows.update_viewport(ViewportIdPair::ROOT, builder, None);
        windows.initialize_window(ViewportId::ROOT, event_loop)?;
        let window = windows.root_window();
        epi_integration::apply_window_settings(&window, settings);

        let integration = EpiIntegration::new(
            egui_ctx,
            &window,
            &self.app_name,
            &self.native_options,
            storage,
            #[cfg(feature = "glow")]
            None,
            #[cfg(feature = "glow")]
            None,
            #[cfg(feature = "wgpu")]
            None,
        );

        {
            let event_loop_proxy = self.repaint_proxy.clone();
            integration
                .egui_ctx
                .set_request_repaint_callback(move |info| {
                    let when = Instant::now() + info.delay;
                    let cumulative_pass_nr = info.current_cumulative_pass_nr;
                    event_loop_proxy
                        .lock()
                        .send_event(UserEvent::RequestRepaint {
                            viewport_id: info.viewport_id,
                            when,
                            cumulative_pass_nr,
                        })
                        .ok();
                });
        }

        #[cfg(feature = "accesskit")]
        {
            let event_loop_proxy = self.repaint_proxy.lock().clone();
            if let Some(native) = windows
                .viewports
                .get_mut(&ViewportId::ROOT)
                .and_then(|v| v.native.as_mut())
            {
                native.egui_winit.init_accesskit(&native.window, event_loop_proxy);
            }
        }

        if self
            .native_options
            .viewport
            .mouse_passthrough
            .unwrap_or(false)
        {
            if let Err(err) = window.set_cursor_hittest(false) {
                log::warn!("set_cursor_hittest(false) failed: {err}");
            }
        }

        let app_creator = std::mem::take(&mut self.app_creator)
            .expect("Single-use AppCreator has unexpectedly already been taken");
        let app: Box<dyn 'app + App> = {
            use raw_window_handle::HasDisplayHandle as _;
            let cc = CreationContext {
                egui_ctx: integration.egui_ctx.clone(),
                integration_info: integration.frame.info().clone(),
                storage: integration.frame.storage(),
                #[cfg(feature = "glow")]
                gl: None,
                #[cfg(feature = "glow")]
                get_proc_address: None,
                #[cfg(feature = "wgpu")]
                wgpu_render_state: None,
                raw_display_handle: window.display_handle().map(|h| h.as_raw()),
                raw_window_handle: window.window_handle().map(|h| h.as_raw()),
            };
            app_creator(&cc).map_err(crate::Error::AppCreation)?
        };

        let windows = Rc::new(RefCell::new(windows));
        {
            // A weak pointer, so that nothing is kept alive for too long.
            let windows = Rc::downgrade(&windows);
            let beginning = integration.beginning;
            egui::Context::set_immediate_viewport_renderer(move |egui_ctx, viewport| {
                if let Some(windows) = windows.upgrade() {
                    render_immediate_viewport(egui_ctx, &windows, beginning, viewport);
                } else {
                    log::warn!("render_sync_callback called after window closed");
                }
            });
        }

        Ok(self.running.insert(Running {
            integration,
            app,
            windows,
        }))
    }
}

impl WinitApp for SoftWinitApp<'_> {
    fn egui_ctx(&self) -> Option<&egui::Context> {
        self.running.as_ref().map(|r| &r.integration.egui_ctx)
    }

    fn window(&self, window_id: WindowId) -> Option<Arc<Window>> {
        let windows = self.running.as_ref()?.windows.borrow();
        let viewport_id = windows.viewport_from_window.get(&window_id)?;
        windows.window(*viewport_id)
    }

    fn window_id_from_viewport_id(&self, id: ViewportId) -> Option<WindowId> {
        self.running
            .as_ref()
            .and_then(|r| r.windows.borrow().window_from_viewport.get(&id).copied())
    }

    fn save(&mut self) {
        if let Some(running) = self.running.as_mut() {
            let window = running.windows.borrow().window(ViewportId::ROOT);
            running
                .integration
                .save(running.app.as_mut(), window.as_deref());
        }
    }

    fn save_and_destroy(&mut self) {
        if let Some(mut running) = self.running.take() {
            let window = running.windows.borrow().window(ViewportId::ROOT);
            running
                .integration
                .save(running.app.as_mut(), window.as_deref());
            #[cfg(feature = "glow")]
            running.app.on_exit(None);
            #[cfg(not(feature = "glow"))]
            running.app.on_exit();
        }
    }

    fn run_ui_and_paint(
        &mut self,
        event_loop: &ActiveEventLoop,
        window_id: WindowId,
    ) -> Result<EventResult> {
        if let Some(running) = &mut self.running {
            running.run_ui_and_paint(event_loop, window_id)
        } else {
            Ok(EventResult::Wait)
        }
    }

    fn resumed(&mut self, event_loop: &ActiveEventLoop) -> Result<EventResult> {
        let running = if let Some(running) = &mut self.running {
            // Not the first resume event. Create all outstanding windows.
            running
                .windows
                .borrow_mut()
                .initialize_all_windows(event_loop);
            running
        } else {
            self.init_run_state(event_loop)?
        };
        let window_id = running.windows.borrow().root_window().id();
        Ok(EventResult::RepaintNow(window_id))
    }

    /// The Windows session ends: the process is gone as soon as this
    /// returns, so what is left to do is done here.
    fn show_again(&mut self, window_id: WindowId) -> bool {
        let Some(running) = &self.running else {
            return false;
        };
        let mut windows = running.windows.borrow_mut();
        let id = windows.viewport_from_window.get(&window_id).copied();
        id.and_then(|id| windows.viewports.get_mut(&id)?.native.as_mut())
            .is_some_and(Native::keep)
    }

    fn suspended(&mut self, _: &ActiveEventLoop) -> Result<EventResult> {
        let Some(running) = &mut self.running else {
            return Ok(EventResult::Exit);
        };
        #[cfg(feature = "glow")]
        running.app.on_exit(None);
        #[cfg(not(feature = "glow"))]
        running.app.on_exit();
        Ok(EventResult::Exit)
    }

    fn device_event(
        &mut self,
        _: &ActiveEventLoop,
        _: winit::event::DeviceId,
        _: winit::event::DeviceEvent,
    ) -> Result<EventResult> {
        Ok(EventResult::Wait)
    }

    fn window_event(
        &mut self,
        _: &ActiveEventLoop,
        window_id: WindowId,
        event: winit::event::WindowEvent,
    ) -> Result<EventResult> {
        if let Some(running) = &mut self.running {
            Ok(running.on_window_event(window_id, &event))
        } else {
            Ok(EventResult::Wait)
        }
    }

    #[cfg(feature = "accesskit")]
    fn on_accesskit_event(&mut self, event: accesskit_winit::Event) -> Result<EventResult> {
        use super::winit_integration;

        if let Some(running) = &self.running {
            let mut windows = running.windows.borrow_mut();
            if let Some(viewport_id) = windows.viewport_from_window.get(&event.window_id).copied() {
                if let Some(native) = windows
                    .viewports
                    .get_mut(&viewport_id)
                    .and_then(|v| v.native.as_mut())
                {
                    return Ok(winit_integration::on_accesskit_window_event(
                        &mut native.egui_winit,
                        event.window_id,
                        &event.window_event,
                    ));
                }
            }
        }
        Ok(EventResult::Wait)
    }
}

impl Running<'_> {
    fn run_ui_and_paint(
        &mut self,
        event_loop: &ActiveEventLoop,
        window_id: WindowId,
    ) -> Result<EventResult> {
        let Some(viewport_id) = self
            .windows
            .borrow()
            .viewport_from_window
            .get(&window_id)
            .copied()
        else {
            return Ok(EventResult::Wait);
        };

        let mut frame_timer = crate::stopwatch::Stopwatch::new();
        frame_timer.start();

        let (raw_input, viewport_ui_cb) = {
            let mut windows = self.windows.borrow_mut();
            let egui_ctx = windows.egui_ctx.clone();
            let Some(viewport) = windows.viewports.get_mut(&viewport_id) else {
                return Ok(EventResult::Wait);
            };
            if let Some(parent) = viewport.drawn_in() {
                return Ok(match windows.window(parent) {
                    Some(window) => EventResult::RepaintNext(window.id()),
                    None => EventResult::Wait,
                });
            }
            let Viewport {
                info,
                native: Some(native),
                viewport_ui_cb,
                ..
            } = viewport
            else {
                return Ok(EventResult::Wait);
            };
            egui_winit::update_viewport_info(info, &egui_ctx, &native.window, false);
            let mut raw_input = native.egui_winit.take_egui_input(&native.window);
            let viewport_ui_cb = viewport_ui_cb.clone();

            self.integration.pre_update();
            raw_input.time = Some(self.integration.beginning.elapsed().as_secs_f64());
            raw_input.viewports = windows.infos();
            (raw_input, viewport_ui_cb)
        };

        // ------------------------------------------------------------
        // The update function, which could call immediate viewports,
        // so make sure we don't hold any locks here required by the immediate viewports rendeer.

        let full_output =
            self.integration
                .update(self.app.as_mut(), viewport_ui_cb.as_deref(), raw_input);

        // ------------------------------------------------------------

        let Self {
            integration,
            app,
            windows,
        } = self;
        let mut windows = windows.borrow_mut();
        let egui::FullOutput {
            platform_output,
            textures_delta,
            shapes,
            pixels_per_point,
            viewport_output,
        } = full_output;

        windows.remove_viewports_not_in(&viewport_output);
        windows.platform_output(viewport_id, platform_output);
        windows.paint(viewport_id, shapes, pixels_per_point, &textures_delta);
        let window = windows.window(viewport_id);
        if let Some(window) = &window {
            integration.post_rendering(window);
        }
        windows.handle_viewport_output(event_loop, &viewport_output);

        integration.report_frame_time(frame_timer.total_time_sec()); // don't count auto-save time as part of regular frame time
        integration.maybe_autosave(app.as_mut(), window.as_deref());

        if integration.should_close() {
            Ok(EventResult::Exit)
        } else {
            Ok(EventResult::Wait)
        }
    }

    fn on_window_event(
        &mut self,
        window_id: WindowId,
        event: &winit::event::WindowEvent,
    ) -> EventResult {
        use winit::event::WindowEvent;

        let mut windows = self.windows.borrow_mut();
        let viewport_id = windows.viewport_from_window.get(&window_id).copied();

        // A window whose size changes is drawn at once, inside the event
        // handler: its content keeps up with its edges.
        let mut repaint_asap = false;

        match event {
            WindowEvent::Resized(size) => {
                // Zero is a window being minimized. A size given by the program itself while
                // it draws a frame is seen by that frame or waits for the next: a frame that
                // gives two sizes in turn would call for another one for ever.
                repaint_asap = size.width > 0
                    && size.height > 0
                    && !winit::platform::windows::event_is_late()
                    && viewport_id
                        .and_then(|id| windows.viewports.get(&id)?.native.as_ref())
                        .is_some_and(|native| native.lacks(*size));
            }
            WindowEvent::CloseRequested => {
                if viewport_id == Some(ViewportId::ROOT) && self.integration.should_close() {
                    return EventResult::Exit;
                }
                if let Some(viewport) = viewport_id.and_then(|id| windows.viewports.get_mut(&id)) {
                    // Tell viewport it should close:
                    viewport.info.events.push(egui::ViewportEvent::Close);
                    // We may need to repaint both us and our parent to close the window,
                    // and perhaps twice (once to notice the close-event, once again to enforce it).
                    // `request_repaint_of` does a double-repaint though:
                    let ctx = &self.integration.egui_ctx;
                    ctx.request_repaint_of(viewport.ids.this);
                    ctx.request_repaint_of(viewport.ids.parent);
                }
            }
            WindowEvent::Destroyed => {
                if viewport_id == Some(ViewportId::ROOT) {
                    return EventResult::Exit;
                }
                // A window destroyed from outside is let go at once, so it is
                // never drawn or measured again; egui makes it anew if it is
                // still shown. A window eframe closed itself is no longer
                // listed here.
                if let Some(id) = viewport_id {
                    windows.viewports.remove(&id);
                    windows.viewport_from_window.remove(&window_id);
                    windows.window_from_viewport.remove(&id);
                    self.integration
                        .egui_ctx
                        .request_repaint_of(ViewportId::ROOT);
                }
                return EventResult::Wait;
            }
            _ => {}
        }

        if self.integration.should_close() {
            return EventResult::Exit;
        }

        let mut repaint = false;
        if let Some((viewport_id, native)) = viewport_id.and_then(|id| {
            let native = windows.viewports.get_mut(&id)?.native.as_mut()?;
            Some((id, native))
        }) {
            let ctx = self.integration.egui_ctx.clone();
            let stable_hover = if let WindowEvent::CursorMoved { position, .. } = event {
                stable_hover(&ctx, viewport_id, &native.window, *position)
            } else {
                false
            };
            repaint = self
                .integration
                .on_window_event(&native.window, &mut native.egui_winit, event)
                .repaint;
            if stable_hover {
                let events = &mut native.egui_winit.egui_input_mut().events;
                // Only the last of several moves counts.
                let moved = |e: Option<&egui::Event>| matches!(e, Some(egui::Event::PointerMoved(_)));
                let n = events.len();
                if n >= 2 && moved(events.get(n - 1)) && moved(events.get(n - 2)) {
                    events.remove(n - 2);
                }
                // A pending click, wheel, key, or touch must still repaint.
                if events.len() == 1 && moved(events.first()) {
                    repaint = false;
                }
            }
        }
        if !repaint {
            EventResult::Wait
        } else if repaint_asap {
            // Immediate viewports are drawn by the window they belong to.
            EventResult::RepaintNow(windows.drawn_by(window_id))
        } else {
            EventResult::RepaintNext(window_id)
        }
    }
}

/// Whether the mouse stays within an area where moving it changes nothing.
fn stable_hover(
    ctx: &egui::Context,
    viewport_id: ViewportId,
    window: &Window,
    position: winit::dpi::PhysicalPosition<f64>,
) -> bool {
    let regions = ctx.data(|d| {
        d.get_temp::<Arc<Vec<egui::Rect>>>(
            egui::Id::new("eframe_stable_hover_rects").with(viewport_id),
        )
    });
    let Some(regions) = regions else {
        return false;
    };
    let scale = egui_winit::pixels_per_point(ctx, window);
    let point = egui::pos2(position.x as f32 / scale, position.y as f32 / scale);
    ctx.input_for(viewport_id, |i| {
        !i.pointer.any_down()
            && i.pointer.hover_pos().is_some_and(|previous| {
                regions
                    .iter()
                    .any(|r| r.contains(previous) && r.contains(point))
            })
    })
}

impl Windows {
    fn window(&self, id: ViewportId) -> Option<Arc<Window>> {
        Some(self.viewports.get(&id)?.native.as_ref()?.window.clone())
    }
    fn root_window(&self) -> Arc<Window> {
        self.window(ViewportId::ROOT)
            .expect("the root window lives as long as the program")
    }
    fn infos(&self) -> ViewportIdMap<ViewportInfo> {
        self.viewports
            .iter()
            .map(|(id, viewport)| (*id, viewport.info.clone()))
            .collect()
    }

    /// The window whose frame draws `window` as well: itself, or for an
    /// immediate viewport the window it belongs to.
    fn drawn_by(&self, window: WindowId) -> WindowId {
        let mut id = self.viewport_from_window.get(&window).copied();
        for _ in 0..self.viewports.len() {
            let Some(parent) = id.and_then(|id| self.viewports.get(&id)?.drawn_in()) else {
                break;
            };
            id = Some(parent);
        }
        id.and_then(|id| self.window_from_viewport.get(&id).copied())
            .unwrap_or(window)
    }

    /// Creates the windows of all viewports lacking one. Errors are logged.
    fn initialize_all_windows(&mut self, event_loop: &ActiveEventLoop) {
        let viewports: Vec<ViewportId> = self.viewports.keys().copied().collect();
        for viewport_id in viewports {
            if let Err(err) = self.initialize_window(viewport_id, event_loop) {
                log::error!("Failed to initialize a window for viewport {viewport_id:?}: {err}");
            }
        }
    }

    fn initialize_window(
        &mut self,
        viewport_id: ViewportId,
        event_loop: &ActiveEventLoop,
    ) -> Result {
        let Some(viewport) = self.viewports.get_mut(&viewport_id) else {
            return Ok(());
        };
        if viewport.native.is_none() {
            let native = Native::new(&self.egui_ctx, event_loop, viewport)?;
            let window = native.window.id();
            viewport.native = Some(native);
            self.viewport_from_window.insert(window, viewport_id);
            self.window_from_viewport.insert(viewport_id, window);
        }
        Ok(())
    }

    fn remove_viewports_not_in(&mut self, viewport_output: &ViewportIdMap<ViewportOutput>) {
        self.viewports
            .retain(|id, _| viewport_output.contains_key(id));
        self.viewport_from_window
            .retain(|_, id| viewport_output.contains_key(id));
        self.window_from_viewport
            .retain(|id, _| viewport_output.contains_key(id));
    }

    fn platform_output(&mut self, id: ViewportId, output: egui::PlatformOutput) {
        if let Some(viewport) = self.viewports.get_mut(&id) {
            viewport.info.events.clear(); // they should have been processed
            if let Some(native) = &mut viewport.native {
                native
                    .egui_winit
                    .handle_platform_output(&native.window, epi_integration::ime_at_caret(output));
            }
        }
    }

    /// Takes over new textures and draws a window.
    fn paint(
        &mut self,
        id: ViewportId,
        shapes: Vec<ClippedShape>,
        pixels_per_point: f32,
        textures_delta: &TexturesDelta,
    ) {
        // Textures belong to all windows: whatever becomes of this one,
        // what came with its frame is needed.
        self.textures.update(textures_delta, pixels_per_point);
        if let Some(viewport) = self.viewports.get_mut(&id) {
            if let Some(native) = &mut viewport.native {
                native.paint(
                    &self.egui_ctx,
                    id,
                    &self.textures,
                    shapes,
                    pixels_per_point,
                    &viewport.info,
                );
                native.act(id, &mut viewport.actions_requested);
            }
        }
        self.textures.free(textures_delta);
    }

    /// The window keeps its last picture.
    fn keep(&mut self, id: ViewportId, textures_delta: &TexturesDelta, pixels_per_point: f32) {
        self.textures.update(textures_delta, pixels_per_point);
        self.textures.free(textures_delta);
        if let Some(native) = self.viewports.get_mut(&id).and_then(|v| v.native.as_mut()) {
            native.keep();
        }
    }

    fn handle_viewport_output(
        &mut self,
        event_loop: &ActiveEventLoop,
        viewport_output: &ViewportIdMap<ViewportOutput>,
    ) {
        for (
            viewport_id,
            ViewportOutput {
                parent,
                class: _, // see `Viewport::drawn_in`
                builder,
                viewport_ui_cb,
                mut commands,
                repaint_delay: _, // ignored - we listened to the repaint callback instead
            },
        ) in viewport_output.clone()
        {
            if viewport_ui_cb.is_none() && !self.viewports.contains_key(&viewport_id) {
                // A command for a window that is not shown. It is not made
                // for it: only `render_immediate_viewport` knows how it looks.
                continue;
            }
            let ids = ViewportIdPair::from_self_and_parent(viewport_id, parent);
            let viewport = self.update_viewport(ids, builder, viewport_ui_cb);
            viewport.deferred_commands.append(&mut commands);
            self.obey(viewport_id);
        }

        // Create windows for any new viewports:
        self.initialize_all_windows(event_loop);
        self.remove_viewports_not_in(viewport_output);
    }

    /// Carries out what the program asked of a window: its place last, which
    /// is meant for the window as it is after everything else.
    fn obey(&mut self, id: ViewportId) {
        let egui_ctx = self.egui_ctx.clone();
        let Some(viewport) = self.viewports.get_mut(&id) else {
            return;
        };
        let Some(native) = &mut viewport.native else {
            return;
        };
        let zoom = egui_ctx.zoom_factor();
        let mut commands = std::mem::take(&mut viewport.deferred_commands);
        commands.retain(|command| {
            match command {
                ViewportCommand::Transparent(on) => {
                    native.set_layered(*on);
                    egui_ctx.request_repaint_of(id);
                }
                // As logical sizes, so that they hold on any monitor.
                ViewportCommand::MinInnerSize(s) => {
                    native.window.set_min_inner_size(limit(*s, zoom));
                }
                ViewportCommand::MaxInnerSize(s) => {
                    native.window.set_max_inner_size(limit(*s, zoom));
                }
                _ => return true,
            }
            false
        });
        egui_winit::process_viewport_commands(
            &egui_ctx,
            &mut viewport.info,
            commands,
            &native.window,
            &mut viewport.actions_requested,
        );
        if let Some(place) = take_place(&egui_ctx, id) {
            soft_present::put(&native.window, place, zoom);
        }
    }

    fn update_viewport(
        &mut self,
        ids: ViewportIdPair,
        mut builder: ViewportBuilder,
        viewport_ui_cb: Option<Arc<DeferredViewportUiCallback>>,
    ) -> &mut Viewport {
        if builder.icon.is_none() {
            // Inherit icon from parent
            builder.icon = self
                .viewports
                .get(&ids.parent)
                .and_then(|vp| vp.builder.icon.clone());
        }
        match self.viewports.entry(ids.this) {
            std::collections::hash_map::Entry::Vacant(entry) => entry.insert(Viewport {
                ids,
                builder,
                deferred_commands: vec![],
                info: Default::default(),
                actions_requested: Default::default(),
                viewport_ui_cb,
                native: None,
            }),
            std::collections::hash_map::Entry::Occupied(entry) => {
                let viewport = entry.into_mut();
                viewport.ids.parent = ids.parent;
                viewport.viewport_ui_cb = viewport_ui_cb;
                let (mut delta_commands, recreate) = viewport.builder.patch(builder);
                if recreate {
                    if let Some(native) = viewport.native.take() {
                        self.viewport_from_window.remove(&native.window.id());
                    }
                    self.window_from_viewport.remove(&ids.this);
                }
                viewport.deferred_commands.append(&mut delta_commands);
                viewport
            }
        }
    }
}

/// Runs and draws a window that belongs to the frame of another.
fn render_immediate_viewport(
    egui_ctx: &egui::Context,
    windows: &RefCell<Windows>,
    beginning: Instant,
    immediate_viewport: ImmediateViewport<'_>,
) {
    let ImmediateViewport {
        ids,
        builder,
        mut viewport_ui_cb,
    } = immediate_viewport;
    let viewport_id = ids.this;

    let input = {
        let mut windows = windows.borrow_mut();
        let size = builder.inner_size.unwrap_or(egui::vec2(400., 300.));
        windows.update_viewport(ids, builder, None);
        // What changed about the window (its kind, size, place) takes effect
        // before it is drawn, so that it is right with this very picture.
        windows.obey(viewport_id);
        // One that Windows refused is tried again every few seconds.
        let lately = windows
            .unshown
            .get(&viewport_id)
            .is_some_and(|t| t.elapsed().as_secs() < 3);
        if !lately {
            let made = event_loop_context::with_current_event_loop(|event_loop| {
                windows.initialize_window(viewport_id, event_loop)
            });
            if let Some(Err(err)) = made {
                log::error!("Failed to initialize a window for viewport {viewport_id:?}: {err}");
                windows.unshown.insert(viewport_id, Instant::now());
            } else {
                windows.unshown.remove(&viewport_id);
            }
        }
        let mut raw_input = if let Some(Viewport {
            info,
            native: Some(native),
            ..
        }) = windows.viewports.get_mut(&viewport_id)
        {
            egui_winit::update_viewport_info(info, egui_ctx, &native.window, false);
            let stale = native.stale();
            egui_ctx.data_mut(|d| {
                d.insert_temp(egui::Id::new("eframe_stale").with(viewport_id), stale);
            });
            if let Ok(handle) = native.window.window_handle() {
                if let raw_window_handle::RawWindowHandle::Win32(handle) = handle.as_raw() {
                    egui_ctx.data_mut(|data| {
                        data.insert_temp(
                            egui::Id::new("eframe_win32_hwnd").with(viewport_id),
                            handle.hwnd.get(),
                        );
                    });
                }
            }
            native.egui_winit.take_egui_input(&native.window)
        } else {
            // Without a window the program still has to run what it shows
            // there; egui gives up otherwise.
            egui::RawInput {
                viewport_id,
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                ..Default::default()
            }
        };
        raw_input.viewports = windows.infos();
        raw_input.time = Some(beginning.elapsed().as_secs_f64());
        raw_input
    };

    // ---------------------------------------------------
    // Call the user ui-code, which could re-entrantly call this function again!
    // No locks may be hold while calling this function.

    let egui::FullOutput {
        platform_output,
        textures_delta,
        shapes,
        pixels_per_point,
        viewport_output,
    } = egui_ctx.run(input, |ctx| {
        viewport_ui_cb(ctx);
    });

    // ---------------------------------------------------

    let rest = egui_ctx.data_mut(|d| {
        d.remove_temp::<bool>(egui::Id::new("eframe_rest").with(viewport_id))
            .unwrap_or(false)
    });
    let mut windows = windows.borrow_mut();
    if rest {
        windows.keep(viewport_id, &textures_delta, pixels_per_point);
    } else {
        windows.paint(viewport_id, shapes, pixels_per_point, &textures_delta);
    }
    windows.platform_output(viewport_id, platform_output);
    event_loop_context::with_current_event_loop(|event_loop| {
        windows.handle_viewport_output(event_loop, &viewport_output);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A window whose size changes is drawn at once by the window whose frame
    /// it belongs to, also after that frame is over.
    #[test]
    fn a_window_inside_a_frame_is_drawn_by_its_owner() {
        let mut windows = Windows {
            egui_ctx: egui::Context::default(),
            unshown: HashMap::default(),
            textures: Textures::default(),
            viewports: ViewportIdMap::default(),
            viewport_from_window: HashMap::default(),
            window_from_viewport: ViewportIdMap::default(),
        };
        let id = |name: &str| ViewportId::from_hash_of(name);
        let native = |n: u64| WindowId::from(n);
        let own: Arc<DeferredViewportUiCallback> = Arc::new(|_| {});
        for (n, this, parent, own_frame) in [
            (1, ViewportId::ROOT, ViewportId::ROOT, None),
            (2, id("memo"), ViewportId::ROOT, None),
            (3, id("its menu"), id("memo"), None),
            (4, id("apart"), ViewportId::ROOT, Some(own)),
            (5, id("inside that"), id("apart"), None),
        ] {
            let ids = ViewportIdPair::from_self_and_parent(this, parent);
            windows.update_viewport(ids, ViewportBuilder::default(), own_frame);
            windows.viewport_from_window.insert(native(n), this);
            windows.window_from_viewport.insert(this, native(n));
        }
        for (window, owner) in [(1, 1), (2, 1), (3, 1), (4, 4), (5, 4), (9, 9)] {
            assert_eq!(windows.drawn_by(native(window)), native(owner), "{window}");
        }
    }
}
