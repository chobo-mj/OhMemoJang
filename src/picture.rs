//! Pictures of windows that are never shown. A test draws a screen the way
//! the program does, with its fonts and its own renderer, and saves what it
//! would look like to `target/pictures`, for looking at while working on it:
//!
//! ```ignore
//! let mut cam = Camera::new(egui::vec2(1440., 860.));
//! for _ in 0..3 {
//!     cam.frame(vec![], |ctx| {
//!         app.theme(ctx);
//!         app.main_ui(ctx);
//!     });
//! }
//! cam.save("", "home");
//! ```
//! Windows of their own (dialogs, menus, stickers) are kept by their title:
//! `cam.save("일정 설정", "schedule")`. Mark such tests `#[ignore]`.
use eframe::egui::{self, pos2, vec2, Event, Id, Pos2, Rect, Vec2, ViewportId};
use eframe::soft::{self, Canvas, Place, Shown, Textures};
use std::{cell::RefCell, collections::HashMap, rc::Rc};

#[derive(Default)]
struct Film {
    textures: Textures,
    pictures: HashMap<String, egui::ColorImage>,
    texts: HashMap<String, Vec<(String, Rect)>>,
    sizes: HashMap<ViewportId, Vec2>,
    /// Sizes a test gave windows, and what it does in them next, by title.
    given: HashMap<String, Vec2>,
    events: HashMap<String, Vec<Event>>,
    time: f64,
    scale: f32,
}

impl Film {
    fn develop(&mut self, ctx: &egui::Context, name: &str, size: Vec2, out: egui::FullOutput) {
        let ppp = out.pixels_per_point;
        self.textures.update(&out.textures_delta, ppp);
        let (w, h) = ((size.x * ppp).round(), (size.y * ppp).round());
        let mut pixels = vec![0; (w * h) as usize];
        let mut canvas = Canvas {
            pixels: &mut pixels,
            stride: w as usize,
            width: w as i32,
            height: h as i32,
        };
        let texts = crate::date_line::tests::texts(&out);
        self.texts.insert(name.to_owned(), texts);
        let base = ctx.style().visuals.panel_fill.to_opaque();
        let (all, textures) = (out.shapes, &self.textures);
        Shown::default().draw(ctx, textures, &mut canvas, all, ppp, base, true);
        let picture = soft::image(&canvas);
        self.pictures.insert(name.to_owned(), picture);
        self.textures.free(&out.textures_delta);
    }
    fn input(&self, id: ViewportId, size: Vec2, events: Vec<Event>) -> egui::RawInput {
        let mut input = egui::RawInput {
            viewport_id: id,
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
            time: Some(self.time),
            events,
            ..Default::default()
        };
        let info = input.viewports.entry(id).or_default();
        info.native_pixels_per_point = Some(self.scale);
        input
    }
}

pub(crate) struct Camera {
    pub ctx: egui::Context,
    size: Vec2,
    film: Rc<RefCell<Film>>,
}

impl Camera {
    /// A window of `size` points, at twice the usual scale.
    pub fn new(size: Vec2) -> Self {
        let ctx = egui::Context::default();
        ctx.set_theme(egui::Theme::Light);
        ctx.set_fonts(crate::program_fonts());
        ctx.set_embed_viewports(false);
        let film = Film {
            scale: 2.,
            ..Default::default()
        };
        let film = Rc::new(RefCell::new(film));
        Self { ctx, size, film }
    }

    /// Draws one frame; the next is 50 ms later.
    pub fn frame(&mut self, events: Vec<Event>, draw: impl FnMut(&egui::Context)) {
        let film = self.film.clone();
        egui::Context::set_immediate_viewport_renderer(move |ctx, window| {
            let id = window.ids.this;
            let place = Id::new("eframe_place").with(id);
            let put = ctx.data_mut(|d| d.remove_temp::<Place>(place));
            let size = put.and_then(|p| p.size).or(window.builder.inner_size);
            let title = window.builder.title.clone().unwrap_or_default();
            let size = {
                let mut film = film.borrow_mut();
                let known = film.sizes.entry(id).or_insert(vec2(400., 300.));
                *known = size.filter(|_| put.is_some()).unwrap_or(*known);
                let known = *known;
                film.given.get(&title).copied().unwrap_or(known)
            };
            let events = film.borrow_mut().events.remove(&title);
            let input = film.borrow().input(id, size, events.unwrap_or_default());
            let mut draw = window.viewport_ui_cb;
            let out = ctx.run(input, |ctx| draw(ctx));
            let rest = Id::new("eframe_rest").with(id);
            let mut film = film.borrow_mut();
            if ctx.data_mut(|d| d.remove_temp::<bool>(rest)).is_none() {
                film.develop(ctx, &title, size, out);
            } else {
                // The last picture stays, but new letters are for all windows.
                let delta = &out.textures_delta;
                film.textures.update(delta, out.pixels_per_point);
                film.textures.free(delta);
            }
        });
        let input = self
            .film
            .borrow()
            .input(ViewportId::ROOT, self.size, events);
        let out = self.ctx.run(input, draw);
        let mut film = self.film.borrow_mut();
        film.develop(&self.ctx, "", self.size, out);
        film.time += 0.05;
    }

    /// Makes a window (by its title) as large as this from now on.
    pub fn size_of(&mut self, window: &str, size: Vec2) {
        self.film.borrow_mut().given.insert(window.into(), size);
    }

    /// What happens in a window (by its title) in the next frame.
    pub fn send(&mut self, window: &str, events: Vec<Event>) {
        self.film.borrow_mut().events.insert(window.into(), events);
    }

    /// The events of a click there, for two frames.
    pub fn click(at: Pos2) -> [Vec<Event>; 2] {
        let press = |pressed| Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        [
            vec![Event::PointerMoved(at), press(true)],
            vec![press(false)],
        ]
    }

    /// The middle of a text in the last picture of a window (by its title).
    pub fn find(&self, window: &str, text: &str) -> Option<Pos2> {
        let film = self.film.borrow();
        let found = film.texts.get(window)?.iter().find(|t| t.0 == text);
        found.map(|t| t.1.center())
    }

    /// The titles of the windows there are pictures of.
    pub fn windows(&self) -> Vec<String> {
        self.film.borrow().pictures.keys().cloned().collect()
    }

    /// Saves the last picture of a window (by its title; "" is the one the
    /// camera is for) as `target/pictures/<file>.png`. Returns its size.
    pub fn save(&self, window: &str, file: &str) -> [usize; 2] {
        let film = self.film.borrow();
        let picture = film.pictures.get(window);
        let picture = picture.unwrap_or_else(|| {
            panic!("no window {window:?}, but {:?}", self.windows());
        });
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/pictures");
        std::fs::create_dir_all(&dir).unwrap();
        let bytes: Vec<u8> = picture.pixels.iter().flat_map(|c| c.to_array()).collect();
        let [w, h] = picture.size;
        let path = dir.join(format!("{file}.png"));
        image::save_buffer(&path, &bytes, w as u32, h as u32, image::ColorType::Rgba8).unwrap();
        println!("{}", path.display());
        picture.size
    }
}

/// The main screens with the sample data.
#[test]
#[ignore]
fn main_screens() {
    let today = chrono::Local::now().date_naive();
    let mut a = crate::App::sample(today);
    a.start_fresh();
    let mut cam = Camera::new(vec2(1440., 860.));
    for (page, name) in [(0, "home"), (2, "todo"), (5, "calendar"), (4, "all")] {
        a.page = page;
        for _ in 0..4 {
            cam.frame(vec![], |ctx| {
                a.theme(ctx);
                a.main_ui(ctx);
            });
        }
        cam.save("", name);
    }
    let at = pos2(40., 40.);
    for events in Camera::click(at) {
        cam.frame(events, |ctx| {
            a.theme(ctx);
            a.main_ui(ctx);
        });
    }
}
