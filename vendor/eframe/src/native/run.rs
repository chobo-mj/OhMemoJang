use std::time::Instant;

use winit::{
    application::ApplicationHandler,
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    window::WindowId,
};

use ahash::HashMap;

use super::winit_integration::{UserEvent, WinitApp};
use crate::{
    epi,
    native::{event_loop_context, winit_integration::EventResult},
    Result,
};

// ----------------------------------------------------------------------------
fn create_event_loop(native_options: &mut epi::NativeOptions) -> Result<EventLoop<UserEvent>> {
    #[cfg(target_os = "android")]
    use winit::platform::android::EventLoopBuilderExtAndroid as _;

    profiling::function_scope!();
    let mut builder = winit::event_loop::EventLoop::with_user_event();

    #[cfg(target_os = "android")]
    let mut builder =
        builder.with_android_app(native_options.android_app.take().ok_or_else(|| {
            crate::Error::AppCreation(Box::from(
                "`NativeOptions` is missing required `android_app`",
            ))
        })?);

    if let Some(hook) = std::mem::take(&mut native_options.event_loop_builder) {
        hook(&mut builder);
    }

    profiling::scope!("EventLoopBuilder::build");
    Ok(builder.build()?)
}

/// Access a thread-local event loop.
///
/// We reuse the event-loop so we can support closing and opening an eframe window
/// multiple times. This is just a limitation of winit.
#[cfg(not(target_os = "ios"))]
fn with_event_loop<R>(
    mut native_options: epi::NativeOptions,
    f: impl FnOnce(&mut EventLoop<UserEvent>, epi::NativeOptions) -> R,
) -> Result<R> {
    thread_local!(static EVENT_LOOP: std::cell::RefCell<Option<EventLoop<UserEvent>>> = const { std::cell::RefCell::new(None) });

    EVENT_LOOP.with(|event_loop| {
        // Since we want to reference NativeOptions when creating the EventLoop we can't
        // do that as part of the lazy thread local storage initialization and so we instead
        // create the event loop lazily here
        let mut event_loop_lock = event_loop.borrow_mut();
        let event_loop = if let Some(event_loop) = &mut *event_loop_lock {
            event_loop
        } else {
            event_loop_lock.insert(create_event_loop(&mut native_options)?)
        };
        Ok(f(event_loop, native_options))
    })
}

/// The shortest time between two frames of one window (about 60 per second).
const MIN_FRAME: std::time::Duration = std::time::Duration::from_millis(16);
/// The same while the mouse only passes over a window, no button held (about
/// 30 per second): hover highlights need no more, and every frame runs all
/// windows' interfaces.
const HOVER_FRAME: std::time::Duration = std::time::Duration::from_millis(33);

/// OhMemoJang: windows that were asked to paint and have not done so yet.
///
/// Windows can lose the request. It is a paint message without anything to
/// repaint, and the loop of a menu (that of the tray icon) takes such a
/// message out of the queue without handing it on. egui does not ask twice,
/// so nothing was drawn any more, and the program neither opened nor quit.
#[derive(Default)]
struct Asked(HashMap<WindowId, (Instant, u32)>);

impl Asked {
    fn note(&mut self, window: WindowId, now: Instant) {
        let times = self.0.get(&window).map_or(0, |(_, times)| times + 1);
        self.0.insert(window, (now, times));
    }
    /// Returns whether it was asked at all.
    fn painted(&mut self, window: WindowId) -> bool {
        self.0.remove(&window).is_some()
    }
    /// When to ask again: soon, then less and less often.
    fn again((at, times): &(Instant, u32)) -> Instant {
        *at + std::time::Duration::from_millis(50 << times.min(&5))
    }
    fn next(&self) -> Option<Instant> {
        self.0.values().map(Self::again).min()
    }
    fn overdue(&self, now: Instant) -> Vec<WindowId> {
        let late = self.0.iter().filter(|(_, asked)| Self::again(asked) <= now);
        late.map(|(window, _)| *window).collect()
    }
}

/// Wraps a [`WinitApp`] to implement [`ApplicationHandler`]. This handles redrawing, exit states, and
/// some events, but otherwise forwards events to the [`WinitApp`].
struct WinitAppWrapper<T: WinitApp> {
    windows_next_repaint_times: HashMap<WindowId, Instant>,
    /// When each window last ran a frame (OhMemoJang: frames are spaced by
    /// at least [`MIN_FRAME`]).
    last_frames: HashMap<WindowId, Instant>,
    asked: Asked,
    /// Mouse buttons held now.
    buttons_held: u32,
    /// The latest input was the mouse moving with no button held.
    hover_only: bool,
    winit_app: T,
    return_result: Result<(), crate::Error>,
    run_and_return: bool,
}

impl<T: WinitApp> WinitAppWrapper<T> {
    fn new(winit_app: T, run_and_return: bool) -> Self {
        Self {
            windows_next_repaint_times: HashMap::default(),
            last_frames: HashMap::default(),
            asked: Asked::default(),
            buttons_held: 0,
            hover_only: false,
            winit_app,
            return_result: Ok(()),
            run_and_return,
        }
    }

    fn handle_event_result(
        &mut self,
        event_loop: &ActiveEventLoop,
        event_result: Result<EventResult>,
    ) {
        let mut exit = false;
        let mut save = false;

        log::trace!("event_result: {event_result:?}");

        let combined_result = event_result.and_then(|event_result| {
            match event_result {
                EventResult::Wait => {
                    event_loop.set_control_flow(ControlFlow::Wait);
                    Ok(event_result)
                }
                EventResult::RepaintNow(window_id) => {
                    log::trace!("RepaintNow of {window_id:?}",);

                    if cfg!(target_os = "windows") {
                        // Fix flickering on Windows, see https://github.com/emilk/egui/pull/2280
                        // OhMemoJang: also if the last frame was only just now. The hand that
                        // holds the border waits for this one, and a size that is put off is
                        // on the screen with a picture that does not fit.
                        let result = self.winit_app.run_ui_and_paint(event_loop, window_id);
                        // Counted from its end: what asks for one more frame comes after the
                        // next size, not in between.
                        self.last_frames.insert(window_id, Instant::now());
                        result
                    } else {
                        // Fix for https://github.com/emilk/egui/issues/2425
                        self.windows_next_repaint_times
                            .insert(window_id, Instant::now());
                        Ok(event_result)
                    }
                }
                EventResult::RepaintNext(window_id) => {
                    log::trace!("RepaintNext of {window_id:?}",);
                    let at = self.spaced(window_id, Instant::now());
                    self.windows_next_repaint_times.insert(
                        window_id,
                        self.windows_next_repaint_times
                            .get(&window_id)
                            .map_or(at, |last| (*last).min(at)),
                    );
                    Ok(event_result)
                }
                EventResult::RepaintAt(window_id, repaint_time) => {
                    let repaint_time = self.spaced(window_id, repaint_time);
                    self.windows_next_repaint_times.insert(
                        window_id,
                        self.windows_next_repaint_times
                            .get(&window_id)
                            .map_or(repaint_time, |last| (*last).min(repaint_time)),
                    );
                    Ok(event_result)
                }
                EventResult::Save => {
                    save = true;
                    Ok(event_result)
                }
                EventResult::Exit => {
                    exit = true;
                    Ok(event_result)
                }
            }
        });

        if let Err(err) = combined_result {
            log::error!("Exiting because of error: {err}");
            exit = true;
            self.return_result = Err(err);
        };

        if save {
            log::debug!("Received an EventResult::Save - saving app state");
            self.winit_app.save();
        }

        if exit {
            if self.run_and_return {
                log::debug!("Asking to exit event loop…");
                event_loop.exit();
            } else {
                log::debug!("Quitting - saving app state…");
                self.winit_app.save_and_destroy();

                log::debug!("Exiting with return code 0");

                #[allow(clippy::exit)]
                std::process::exit(0);
            }
        }

        self.check_redraw_requests(event_loop);
    }

    /// `at`, or later so that the window's frames are at least [`MIN_FRAME`]
    /// apart. Moving the mouse over a window asks for two or three frames per
    /// move (egui draws once more after input, and every window asks for
    /// itself); requests within one interval share a frame.
    fn spaced(&self, window_id: WindowId, at: Instant) -> Instant {
        let gap = if self.hover_only {
            HOVER_FRAME
        } else {
            MIN_FRAME
        };
        self.last_frames
            .get(&window_id)
            .map_or(at, |last| at.max(*last + gap))
    }
    /// Keeps [`Self::hover_only`] up to date.
    fn note_input(&mut self, event: &winit::event::WindowEvent) {
        use winit::event::{ElementState, WindowEvent as E};
        match event {
            E::CursorMoved { .. } => self.hover_only = self.buttons_held == 0,
            E::MouseInput { state, .. } => {
                self.buttons_held = match state {
                    ElementState::Pressed => self.buttons_held + 1,
                    ElementState::Released => self.buttons_held.saturating_sub(1),
                };
                self.hover_only = false;
            }
            // A release can be missed while another program has the focus.
            E::Focused(_) => self.buttons_held = 0,
            E::KeyboardInput { .. }
            | E::Ime(_)
            | E::MouseWheel { .. }
            | E::Resized(_)
            | E::Moved(_)
            | E::Touch(_) => self.hover_only = false,
            _ => {}
        }
    }

    fn check_redraw_requests(&mut self, event_loop: &ActiveEventLoop) {
        let now = Instant::now();

        for window_id in self.asked.overdue(now) {
            log::debug!("{window_id:?} was asked to paint and did not");
            self.windows_next_repaint_times.insert(window_id, now);
        }
        self.windows_next_repaint_times
            .retain(|window_id, repaint_time| {
                if now < *repaint_time {
                    return true; // not yet ready
                };

                if let Some(window) = self.winit_app.window(*window_id) {
                    log::trace!("request_redraw for {window_id:?}");
                    window.request_redraw();
                    // Hidden windows are never told to paint. Minimized ones are,
                    // and the host of all others must go on when it is one.
                    if window.is_visible() != Some(false) {
                        self.asked.note(*window_id, now);
                    } else {
                        self.asked.painted(*window_id);
                    }
                } else {
                    log::trace!("No window found for {window_id:?}");
                    self.asked.painted(*window_id);
                }
                false
            });

        // The paint message itself ends the wait.
        let next_repaint_time = self.windows_next_repaint_times.values().min().copied();
        let next = next_repaint_time.into_iter().chain(self.asked.next()).min();
        event_loop.set_control_flow(next.map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
    }
}

impl<T: WinitApp> ApplicationHandler<UserEvent> for WinitAppWrapper<T> {
    fn suspended(&mut self, event_loop: &ActiveEventLoop) {
        profiling::scope!("Event::Suspended");

        event_loop_context::with_event_loop_context(event_loop, move || {
            let event_result = self.winit_app.suspended(event_loop);
            self.handle_event_result(event_loop, event_result);
        });
    }

    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        profiling::scope!("Event::Resumed");

        // Nb: Make sure this guard is dropped after this function returns.
        event_loop_context::with_event_loop_context(event_loop, move || {
            let event_result = self.winit_app.resumed(event_loop);
            self.handle_event_result(event_loop, event_result);
        });
    }

    fn exiting(&mut self, event_loop: &ActiveEventLoop) {
        // On Mac, Cmd-Q we get here and then `run_app_on_demand` doesn't return (despite its name),
        // so we need to save state now:
        log::debug!("Received Event::LoopExiting - saving app state…");
        event_loop_context::with_event_loop_context(event_loop, move || {
            self.winit_app.save_and_destroy();
        });
    }

    fn device_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        device_id: winit::event::DeviceId,
        event: winit::event::DeviceEvent,
    ) {
        profiling::function_scope!(egui_winit::short_device_event_description(&event));

        // Nb: Make sure this guard is dropped after this function returns.
        event_loop_context::with_event_loop_context(event_loop, move || {
            let event_result = self.winit_app.device_event(event_loop, device_id, event);
            self.handle_event_result(event_loop, event_result);
        });
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: UserEvent) {
        profiling::function_scope!(match &event {
            UserEvent::RequestRepaint { .. } => "UserEvent::RequestRepaint",
            #[cfg(feature = "accesskit")]
            UserEvent::AccessKitActionRequest(_) => "UserEvent::AccessKitActionRequest",
        });

        event_loop_context::with_event_loop_context(event_loop, move || {
            let event_result = match event {
                UserEvent::RequestRepaint {
                    when,
                    cumulative_pass_nr,
                    viewport_id,
                } => {
                    let current_pass_nr = self
                        .winit_app
                        .egui_ctx()
                        .map_or(0, |ctx| ctx.cumulative_pass_nr_for(viewport_id));
                    if current_pass_nr == cumulative_pass_nr
                        || current_pass_nr == cumulative_pass_nr + 1
                    {
                        log::trace!("UserEvent::RequestRepaint scheduling repaint at {when:?}");
                        if let Some(window_id) =
                            self.winit_app.window_id_from_viewport_id(viewport_id)
                        {
                            Ok(EventResult::RepaintAt(window_id, when))
                        } else {
                            Ok(EventResult::Wait)
                        }
                    } else {
                        log::trace!("Got outdated UserEvent::RequestRepaint");
                        Ok(EventResult::Wait) // old request - we've already repainted
                    }
                }
                #[cfg(feature = "accesskit")]
                UserEvent::AccessKitActionRequest(request) => {
                    self.winit_app.on_accesskit_event(request)
                }
            };
            self.handle_event_result(event_loop, event_result);
        });
    }

    fn new_events(&mut self, event_loop: &ActiveEventLoop, cause: winit::event::StartCause) {
        if let winit::event::StartCause::ResumeTimeReached { .. } = cause {
            log::trace!("Woke up to check next_repaint_time");
        }

        self.check_redraw_requests(event_loop);
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        window_id: WindowId,
        event: winit::event::WindowEvent,
    ) {
        profiling::function_scope!(egui_winit::short_window_event_description(&event));

        // Nb: Make sure this guard is dropped after this function returns.
        event_loop_context::with_event_loop_context(event_loop, move || {
            let event_result = match event {
                winit::event::WindowEvent::RedrawRequested => {
                    if !self.asked.painted(window_id) && self.winit_app.show_again(window_id) {
                        return;
                    }
                    self.last_frames.insert(window_id, Instant::now());
                    self.winit_app.run_ui_and_paint(event_loop, window_id)
                }
                _ => {
                    self.note_input(&event);
                    self.winit_app.window_event(event_loop, window_id, event)
                }
            };

            self.handle_event_result(event_loop, event_result);
        });
    }
}

#[cfg(not(target_os = "ios"))]
fn run_and_return(event_loop: &mut EventLoop<UserEvent>, winit_app: impl WinitApp) -> Result {
    use winit::platform::run_on_demand::EventLoopExtRunOnDemand;

    log::trace!("Entering the winit event loop (run_app_on_demand)…");

    let mut app = WinitAppWrapper::new(winit_app, true);
    event_loop.run_app_on_demand(&mut app)?;
    log::debug!("eframe window closed");
    app.return_result
}

fn run_and_exit(event_loop: EventLoop<UserEvent>, winit_app: impl WinitApp) -> Result {
    log::trace!("Entering the winit event loop (run_app)…");

    // When to repaint what window
    let mut app = WinitAppWrapper::new(winit_app, false);
    event_loop.run_app(&mut app)?;

    log::debug!("winit event loop unexpectedly returned");
    Ok(())
}

// ----------------------------------------------------------------------------

#[cfg(feature = "glow")]
pub fn run_glow(
    app_name: &str,
    mut native_options: epi::NativeOptions,
    app_creator: epi::AppCreator<'_>,
) -> Result {
    #![allow(clippy::needless_return_with_question_mark)] // False positive

    use super::glow_integration::GlowWinitApp;

    #[cfg(not(target_os = "ios"))]
    if native_options.run_and_return {
        return with_event_loop(native_options, |event_loop, native_options| {
            let glow_eframe = GlowWinitApp::new(event_loop, app_name, native_options, app_creator);
            run_and_return(event_loop, glow_eframe)
        })?;
    }

    let event_loop = create_event_loop(&mut native_options)?;
    let glow_eframe = GlowWinitApp::new(&event_loop, app_name, native_options, app_creator);
    run_and_exit(event_loop, glow_eframe)
}

// ----------------------------------------------------------------------------

/// OhMemoJang: without a graphics driver.
#[cfg(all(feature = "soft", target_os = "windows"))]
pub fn run_soft(
    app_name: &str,
    mut native_options: epi::NativeOptions,
    app_creator: epi::AppCreator<'_>,
) -> Result {
    use super::soft_integration::SoftWinitApp;

    if native_options.run_and_return {
        return with_event_loop(native_options, |event_loop, native_options| {
            let app = SoftWinitApp::new(event_loop, app_name, native_options, app_creator);
            run_and_return(event_loop, app)
        })?;
    }

    let event_loop = create_event_loop(&mut native_options)?;
    let app = SoftWinitApp::new(&event_loop, app_name, native_options, app_creator);
    run_and_exit(event_loop, app)
}

// ----------------------------------------------------------------------------

#[cfg(feature = "wgpu")]
pub fn run_wgpu(
    app_name: &str,
    mut native_options: epi::NativeOptions,
    app_creator: epi::AppCreator<'_>,
) -> Result {
    #![allow(clippy::needless_return_with_question_mark)] // False positive

    use super::wgpu_integration::WgpuWinitApp;

    #[cfg(not(target_os = "ios"))]
    if native_options.run_and_return {
        return with_event_loop(native_options, |event_loop, native_options| {
            let wgpu_eframe = WgpuWinitApp::new(event_loop, app_name, native_options, app_creator);
            run_and_return(event_loop, wgpu_eframe)
        })?;
    }

    let event_loop = create_event_loop(&mut native_options)?;
    let wgpu_eframe = WgpuWinitApp::new(&event_loop, app_name, native_options, app_creator);
    run_and_exit(event_loop, wgpu_eframe)
}
