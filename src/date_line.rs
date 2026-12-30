//! The top line of the days in the calendar grid: the day, what it is called,
//! the week's number at the end, and the buttons that come with the pointer.
use crate::vacation::Strip;
use crate::*;
use chrono::Duration;
use egui::{pos2, Color32, FontId, Rect, Sense, Stroke};

/// The days as they lie on the screen.
#[derive(Clone, Copy)]
pub struct Grid {
    pub all: Rect,
    pub first: NaiveDate,
    pub rows: usize,
    pub col: f32,
    pub height: f32,
}

impl Grid {
    pub fn cell(&self, slot: usize) -> (NaiveDate, Rect) {
        let at = Vec2::new(
            (slot % 7) as f32 * self.col,
            (slot / 7) as f32 * self.height,
        );
        (
            self.first + Duration::days(slot as i64),
            Rect::from_min_size(self.all.min + at, Vec2::new(self.col, self.height)),
        )
    }
    /// The day at `p`, or the nearest one.
    pub fn day(&self, p: egui::Pos2) -> NaiveDate {
        crate::views::grid_day(p, self.all, self.first, self.rows, self.col, self.height)
    }
}

/// Where the bands of the memos begin, below the line.
pub const LINE: f32 = 26.;
/// The middle of all that stands in the line.
const MIDDLE: f32 = LINE / 2.;
/// Half as high as the day's number in its circle.
const ROUND: f32 = 9.5;
/// Cells less wide than this have no week, and those less wide than the
/// second one only where nothing else wants the room.
const WEEK_FROM: f32 = 46.;
const WEEK_FIRST: f32 = 90.;

/// The box of a vacation over `line`: a little less high than the line.
pub(crate) fn vacation_box(line: Rect) -> Rect {
    let top = line.top();
    Rect::from_x_y_ranges(line.x_range(), top + 2.0..=top + LINE - 2.)
}

/// The week a row from Sunday to Saturday is called by: that of its Thursday
/// (ISO 8601), so the last days of December can be in week 53 or week 1.
pub fn week_of(sunday: NaiveDate) -> u32 {
    (sunday + Duration::days(4)).iso_week().week()
}

/// What a day is called, in at most `room`: holidays in their colour, 패데 in
/// blue, everything else quietly. Nothing where not even a letter fits.
fn day_words(
    ui: &egui::Ui,
    names: &crate::holidays::Day,
    tone: &ui::Tone,
    sun: Color32,
    blue: Color32,
    fade: f32,
    room: f32,
) -> Option<std::sync::Arc<egui::Galley>> {
    if room < 14. {
        return None;
    }
    let holiday = names.holiday.iter().map(|name| (name, sun));
    let special = names.special.iter();
    let special = special.map(|(name, is_blue)| (name, if *is_blue { blue } else { tone.muted }));
    let mut job = egui::text::LayoutJob::default();
    let format = |color: Color32| egui::TextFormat {
        font_id: FontId::proportional(10.5),
        color: color.gamma_multiply(fade),
        ..Default::default()
    };
    for (name, color) in holiday.chain(special) {
        if !job.is_empty() {
            job.append("·", 0., format(tone.faint));
        }
        job.append(name, 0., format(color));
    }
    job.wrap = egui::text::TextWrapping::truncate_at_width(room);
    Some(ui.fonts(|f| f.layout_job(job)))
}

/// The middle of the day's number in `cell`.
pub(crate) fn number_at(ui: &egui::Ui, cell: Rect) -> egui::Pos2 {
    // Under the names of the weekdays, which stand further in there.
    let roomy = ui::variant(ui) == 2 && ui.ctx().viewport_id() != crate::main_viewport();
    cell.min + Vec2::new(if roomy { 19. } else { 17. }, MIDDLE)
}

fn text_width(ui: &egui::Ui, text: &str, size: f32) -> f32 {
    let font = FontId::proportional(size);
    let text = (ui.painter()).layout_no_wrap(text.into(), font, Color32::WHITE);
    text.size().x
}

/// How large the buttons of a day are. Narrow days have small ones: the
/// number stays free.
fn button_side(cell: Rect) -> f32 {
    ((cell.width() - 33.) / 2.).clamp(15., 20.)
}

/// Where the buttons of a day go, `side` wide each: beside each other at the
/// right end of its line. Nowhere there if they would cover the number or the
/// vacation's word.
pub(crate) fn beside(
    ui: &egui::Ui,
    cell: Rect,
    side: f32,
    strip: Option<&Strip>,
    ends: bool,
) -> Option<[Rect; 2]> {
    // An end of a box stays free to be pulled.
    let right = cell.right() - if ends { 10. } else { 4. };
    let places = button_row(cell.top() + MIDDLE - side / 2., right, side);
    let word = strip.and_then(|s| s.word).filter(|w| cell.intersects(*w));
    let number = number_at(ui, cell).x + 9.;
    let taken = word.map_or(number, |w| number.max(w.right() + 2.));
    (taken <= places[0].left()).then_some(places)
}

pub(crate) fn button_row(top: f32, right: f32, side: f32) -> [Rect; 2] {
    let plus = Rect::from_min_size(pos2(right - side, top), Vec2::splat(side));
    [plus.translate(Vec2::new(-side - 2., 0.)), plus]
}

impl App {
    /// Returns the vacations, for [`Self::date_buttons`].
    pub(crate) fn date_lines(&mut self, ui: &mut egui::Ui, grid: Grid) -> Vec<Strip> {
        let mut strips = self.vacation_strips(ui, grid);
        for slot in 0..grid.rows * 7 {
            let (day, rect) = grid.cell(slot);
            if ui.is_rect_visible(rect) {
                let strip = strips.iter_mut().find(|s| s.covers(slot));
                self.date_line(ui, slot, day, rect, strip);
            }
        }
        self.vacation_words(ui, grid, &strips);
        strips
    }

    /// The buttons of the day under the pointer, over the bands of its memos.
    pub(crate) fn date_buttons(&mut self, ui: &mut egui::Ui, grid: Grid, strips: &[Strip]) {
        for slot in 0..grid.rows * 7 {
            let (day, rect) = grid.cell(slot);
            if self.buttons_come(ui, rect) {
                let strip = strips.iter().find(|s| s.covers(slot));
                self.day_buttons(ui, slot, day, rect, strip);
            }
        }
    }

    fn buttons_come(&self, ui: &egui::Ui, cell: Rect) -> bool {
        ui.rect_contains_pointer(cell)
            && self.stand_allows(crate::calendar_dock::StandFeature::NewMemo)
            && !self.extra.vacations.busy(ui.ctx().viewport_id())
    }

    fn date_line(
        &mut self,
        ui: &mut egui::Ui,
        slot: usize,
        day: NaiveDate,
        rect: Rect,
        mut strip: Option<&mut Strip>,
    ) {
        let (mut tone, mut sun, mut sat, today_mark) = self.calendar_tone(ui);
        if strip.is_some() {
            // On the green of a vacation everything is white.
            (tone.ink, sun, sat) = (Color32::WHITE, Color32::WHITE, Color32::WHITE);
            tone.muted = Color32::from_white_alpha(215);
            tone.faint = Color32::from_white_alpha(170);
        }
        let weekday = day.weekday().num_days_from_sunday();
        // Days of the months before and after: faint, but a memo or a
        // schedule can be added on them like on any other day.
        let other_month = self.prefs.cal_weeks == 0 && day.month() != self.month.month();
        let fade = match &strip {
            Some(_) => 1.,
            None if other_month => 0.45,
            None => 1.,
        };
        let names = crate::holidays::day(day);
        let holiday = &names.holiday;
        let datecolor = if holiday.is_some() || weekday == 0 {
            sun
        } else if weekday == 6 || names.blue {
            sat
        } else {
            tone.ink
        }
        .gamma_multiply(fade);
        let number = number_at(ui, rect);
        let today = day == Local::now().date_naive();
        let on_green = today && strip.is_some();
        if today {
            let mark = if on_green { Color32::WHITE } else { today_mark };
            ui.painter().circle_filled(number, ROUND, mark);
        }
        ui.painter().text(
            number,
            egui::Align2::CENTER_CENTER,
            day.day().to_string(),
            FontId::proportional(12.5),
            match (on_green, today) {
                (true, _) => crate::vacation::GREEN,
                (_, true) => Color32::WHITE,
                _ => datecolor,
            },
        );
        let mut end = number.x + if today { ROUND } else { 8. };
        // The week, faint, at the far end of its Sunday. All else ends before
        // it, but in a narrow day the names need its room.
        let mut week = (weekday == 0 && rect.width() >= WEEK_FROM).then(|| {
            let week = format!("W{}", week_of(day));
            (ui.painter()).layout_no_wrap(week, FontId::proportional(8.), tone.faint)
        });
        let closes = strip.as_ref().is_some_and(|s| s.ends_at(slot));
        let edge = rect.right() - if closes { 9. } else { 6. };
        if rect.width() < WEEK_FIRST {
            let words = (strip.as_ref()).and_then(|s| self.extra.vacations.on(s.first));
            let word = words.map_or(0., |v| 4. + text_width(ui, v.word(), 11.));
            let named = names.holiday.is_some() || !names.special.is_empty();
            let name = day_words(ui, &names, &tone, sun, sat, fade, f32::INFINITY);
            let name = name.filter(|_| named).map_or(0., |w| 4. + w.size().x);
            week = week.filter(|w| end + word + name + 4. <= edge - w.size().x);
        }
        let room = (week.as_ref()).map_or(rect.right(), |w| edge - w.size().x - 1.);
        if let Some(strip) = strip.as_deref_mut().filter(|s| s.from == slot) {
            end = self.vacation_word(ui, strip, day, pos2(end + 4., number.y), room);
        }
        if names.holiday.is_some() || !names.special.is_empty() {
            // Beside the number, cut to the cell.
            let left = end + 4.;
            let words = day_words(ui, &names, &tone, sun, sat, fade, room - left - 3.);
            let cut = words.as_ref().is_none_or(|w| w.elided);
            if let Some(words) = words {
                end = left + words.size().x;
                let at = pos2(left, number.y - words.size().y / 2.);
                ui.painter().galley(at, words, tone.muted);
            }
            if cut {
                let line = Rect::from_min_max(rect.min, pos2(rect.right(), rect.top() + LINE));
                match strip.as_deref_mut() {
                    // It lies over the line and has the pointer.
                    Some(strip) if !strip.pointed() => strip.tell(line, &names.names()),
                    Some(_) => {}
                    None => {
                        ui.interact(line, ui.id().with(("day_names", day)), Sense::hover())
                            .on_hover_text(names.names());
                    }
                }
            }
        }
        // The buttons take the place of what stands at the end.
        let buttons = self.buttons_come(ui, rect)
            && beside(ui, rect, button_side(rect), strip.as_deref(), closes).is_some();
        if buttons {
            return;
        }
        let mut edge = edge;
        if let Some(week) = week {
            edge -= week.size().x;
            let at = pos2(edge, number.y - week.size().y / 2.);
            ui.painter().galley(at, week, tone.faint);
        }
        // The first day of each lunar month, faint, at the end too.
        if let Some((month, leap)) = crate::holidays::lunar_month_start(day) {
            let faint = tone.faint.gamma_multiply(0.75);
            let text = format!("{} {month}.1", if leap { "윤" } else { "음" });
            let text = (ui.painter()).layout_no_wrap(text, FontId::proportional(10.), faint);
            let gap = if weekday == 0 { 4. } else { 0. };
            let at = pos2(edge - gap - text.size().x, number.y - text.size().y / 2.);
            if at.x > end + 4. {
                ui.painter().galley(at, text, faint);
            }
        }
    }

    /// The word of a vacation, at `at` (its left end) in its first cell of a
    /// row. Returns where it ends.
    fn vacation_word(
        &mut self,
        ui: &egui::Ui,
        strip: &mut Strip,
        day: NaiveDate,
        at: egui::Pos2,
        right: f32,
    ) -> f32 {
        let Some(vacation) = self.extra.vacations.on(strip.first) else {
            return at.x;
        };
        let mut job = egui::text::LayoutJob::simple_singleline(
            vacation.word().into(),
            FontId::proportional(11.),
            Color32::WHITE,
        );
        job.wrap = egui::text::TextWrapping::truncate_at_width((right - at.x - 3.).max(1.));
        let word = ui.fonts(|f| f.layout_job(job));
        let place = Rect::from_min_size(at - Vec2::new(0., word.size().y / 2.), word.size());
        strip.word = Some(place.expand2(Vec2::new(3., 3.)));
        if self.extra.vacations.writing(ui.ctx().viewport_id(), day) {
            return place.right();
        }
        if strip.pointed() && !self.extra.vacations.dragging() {
            let box_ = place.expand2(Vec2::new(3., 2.));
            ui.painter()
                .rect_filled(box_, 4., Color32::from_white_alpha(45));
        }
        let cut = word.elided;
        ui.painter().galley(place.min, word, Color32::WHITE);
        if cut {
            strip.tell(place, vacation.word());
        }
        place.right() + 2.
    }

    /// [휴] and [+].
    fn day_buttons(
        &mut self,
        ui: &mut egui::Ui,
        slot: usize,
        day: NaiveDate,
        rect: Rect,
        strip: Option<&Strip>,
    ) {
        let side = button_side(rect);
        let ends = strip.is_some_and(|s| s.ends_at(slot));
        let Some([off, plus]) = self.button_places(ui, day, rect, side, strip, ends) else {
            return;
        };
        let (ink, bg) = (ui::t(ui).ink, ui::t(ui).bg);
        for (place, id) in [(off, slot + 26000), (plus, slot + 25000)] {
            // Solid, so they stand out over the lunar date and the green.
            ui.painter().rect(
                place,
                6.,
                bg,
                Stroke::new(1.2_f32, ui::accent(ui)),
                egui::StrokeKind::Inside,
            );
            let tip = match (place == plus, strip.is_some()) {
                (true, _) => "이 날짜에 새 스티커",
                (_, true) => "휴가에서 빼기",
                _ => "휴가",
            };
            let r = ui
                .interact(place, ui.id().with(("day_button", id)), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(tip);
            r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, tip));
            if r.hovered() {
                let fill = ui::t(ui).hover;
                ui.painter().rect_filled(place.shrink(1.2), 5., fill);
            }
            let ink = ink.gamma_multiply(if r.hovered() { 0.95 } else { 0.6 });
            if place == plus {
                icons::paint_icon(
                    ui.painter(),
                    place.shrink(side * 0.18),
                    icons::Icon::Plus,
                    ink,
                );
            } else {
                ui.painter().text(
                    place.center(),
                    egui::Align2::CENTER_CENTER,
                    "휴",
                    FontId::proportional(side * 0.53),
                    ink,
                );
            }
            if r.clicked() {
                if place == plus {
                    self.new_sticker_on(day);
                } else {
                    self.toggle_vacation(day);
                }
                // Two weeks begin with that of the chosen day: choosing one
                // here would move the next day off from under the pointer.
                if place == plus || self.prefs.cal_weeks != 2 {
                    self.day = day;
                }
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use egui::Pos2;

    fn d(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }

    #[test]
    fn a_week_is_numbered_by_its_thursday() {
        assert_eq!(week_of(d("2026-12-27")), 53);
        assert_eq!(week_of(d("2027-01-03")), 1);
        assert_eq!(week_of(d("2027-12-26")), 52);
        // 2025 began on a Wednesday: its first row is in week 1 already.
        assert_eq!(week_of(d("2024-12-29")), 1);
    }

    /// Sundays and holidays are red also where the program's own color is
    /// brown or indigo, and are not taken for Saturdays and 패데.
    #[test]
    fn red_days_are_red_and_blue_ones_blue_in_every_look() {
        let red = |c: Color32| c.r() > c.g().max(c.b()).saturating_add(60);
        let blue = |c: Color32| c.b() > c.r().saturating_add(60);
        for (look, dark) in [(0, false), (1, false), (2, false), (0, true)] {
            for theme in 0..=crate::calendar_dock::THEMES.len() {
                let mut a = App::sample(d("2026-12-25"));
                (a.light_theme, a.dark) = (look, dark);
                (a.cal.theme, a.cal.painting) = (theme, true);
                let ctx = egui::Context::default();
                let _ = ctx.run(Default::default(), |ctx| {
                    a.theme(ctx);
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let (_, sun, sat, _) = a.calendar_tone(ui);
                        for sun in [sun, ui::red(ui)] {
                            assert!(red(sun), "{sun:?} {look} {dark} {theme}");
                        }
                        assert!(blue(sat), "{sat:?} {look} {dark} {theme}");
                    });
                });
            }
        }
    }

    /// The tip of a button comes when the mouse has rested on it for half a
    /// second. In its first frame it lay over the button, where there was not
    /// much room below: the button blinked, and what was pressed was lost.
    #[test]
    fn a_press_counts_also_in_the_moment_the_tip_comes() {
        let day = d("2026-12-15");
        let mut tips = 0;
        for (height, wait) in (560..=900).step_by(10).flat_map(|h| [(h, 29), (h, 45)]) {
            let mut a = App::sample(day);
            a.data.notes = vec![].into();
            let ctx = egui::Context::default();
            let mut time = 0.;
            let mut frame = |a: &mut App, events: Vec<egui::Event>| {
                time += 1. / 60.;
                let size = Vec2::new(860., height as f32);
                let input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                    time: Some(time),
                    events,
                    ..Default::default()
                };
                let out = ctx.run(input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| a.calendar_grid(ui));
                });
                texts(&out)
            };
            let at = |texts: &[(String, Rect)], text: &str| {
                let found = texts.iter().find(|t| t.0 == text);
                found.map(|t| t.1.center())
            };
            let number = (0..3).map(|_| frame(&mut a, vec![])).last();
            let cell = at(&number.unwrap(), "15").unwrap() + Vec2::new(30., 30.);
            frame(&mut a, vec![egui::Event::PointerMoved(cell)]);
            let off = at(&frame(&mut a, vec![]), "휴").unwrap();
            frame(&mut a, vec![egui::Event::PointerMoved(off)]);
            for k in 0..wait {
                let shown = frame(&mut a, vec![]);
                assert!(at(&shown, "휴").is_some(), "frame {k} of {height}");
                tips += usize::from(at(&shown, "휴가").is_some());
            }
            let [press, release] = crate::picture::Camera::click(off);
            frame(&mut a, press);
            for k in 0..4 {
                let shown = frame(&mut a, vec![]);
                assert!(at(&shown, "휴").is_some(), "held for {k} of {height}");
            }
            frame(&mut a, release);
            assert!(a.extra.vacations.on(day).is_some(), "{height}");
        }
        assert!(tips > 0, "the tip came");
    }

    /// The week stands at the end of its Sunday, on the line of the number,
    /// clear of all else there: names, a vacation, the lunar mark, buttons.
    #[test]
    fn the_week_number_touches_nothing() {
        for (width, font, weeks) in [
            (340., 9., 0),
            (480., 9., 0),
            (600., 11.5, 0),
            (860., 14., 2),
            (1300., 18., 1),
        ] {
            for (named, vacation) in [(false, false), (true, false), (false, true), (true, true)] {
                let mut a = App::sample(d("2026-12-13"));
                a.month = d("2026-12-01");
                a.prefs.cal_font = font;
                a.prefs.cal_weeks = weeks;
                a.data.notes = vec![].into();
                a.extra.my_days.clear();
                if named {
                    a.extra.my_days.push(crate::anniversary::MyDay {
                        id: 100,
                        name: "아주 긴 이름을 가진 우리의 기념일과 또 다른 날".into(),
                        date: d("2026-12-13"),
                        ..Default::default()
                    });
                }
                if vacation {
                    let v = crate::vacation::Vacation {
                        first: d("2026-12-11"),
                        last: d("2026-12-13"),
                        name: String::new(),
                    };
                    a.extra.vacations.list = vec![v];
                }
                a.own_days_changed();
                let ctx = egui::Context::default();
                let size = Vec2::new(width, 760.);
                let mut texts = vec![];
                for _ in 0..2 {
                    texts = grid_frame(&mut a, &ctx, size, vec![]);
                }
                let what = format!("{width} {named} {vacation}");
                let (_, cells) = a.cal_cells.values().next().unwrap();
                let cell = cells.iter().find(|c| c.1 == d("2026-12-13")).unwrap().0;
                let line = cell.with_max_y(cell.top() + LINE);
                let inside: Vec<_> = texts.iter().filter(|t| line.contains_rect(t.1)).collect();
                let find = |s: &str| inside.iter().find(|t| t.0 == s).map(|t| t.1);
                let number = find("13").expect(&what);
                match find("W51") {
                    Some(week) => {
                        assert!((week.center().y - number.center().y).abs() < 1.5, "{what}");
                        assert!(cell.right() - week.right() < 11., "{what}");
                        for other in inside.iter().filter(|t| t.0 != "W51") {
                            assert!(other.1.right() + 2. <= week.left(), "{what} {}", other.0);
                        }
                    }
                    None => assert!(
                        width < 400. || (width < 640. && (named || vacation)),
                        "{what}"
                    ),
                }
                // The buttons take its place.
                let over = egui::Event::PointerMoved(cell.center() + Vec2::new(0., 10.));
                for events in [vec![over], vec![]] {
                    texts = grid_frame(&mut a, &ctx, size, events);
                }
                let shown = |s: &str| texts.iter().any(|t| t.0 == s && line.contains_rect(t.1));
                assert!(!(shown("휴") && shown("W51")), "{what}");
                assert!(width < 640. || vacation || shown("휴"), "{what}");
            }
        }
    }

    /// The names stay in their cell, whatever its width: cut where they have
    /// to be, and never red but for the holidays.
    #[test]
    fn the_names_of_days_stay_in_their_cells() {
        for width in [300., 440., 480., 900.] {
            let mut a = App::sample(d("2026-12-21"));
            a.month = d("2026-12-01");
            a.extra.my_days.push(crate::anniversary::MyDay {
                id: 100,
                name: "아주 긴 이름을 가진 기념일".into(),
                date: d("2026-12-25"),
                ..Default::default()
            });
            a.own_days_changed();
            a.data.notes = vec![].into();
            let ctx = egui::Context::default();
            let mut texts = vec![];
            for _ in 0..2 {
                texts = grid_frame(&mut a, &ctx, Vec2::new(width, 700.), vec![]);
            }
            let (_, cells) = a.cal_cells.values().next().unwrap();
            for (date, name) in [
                ("2026-12-18", "패데"),
                ("2026-12-21", "월급"),
                ("2026-12-24", "TAI"),
                ("2026-12-25", "성탄절·아주 긴 이름을 가진 기념일"),
            ] {
                let cell = cells.iter().find(|c| c.1 == d(date)).unwrap().0;
                match texts.iter().find(|t| t.0 == name) {
                    Some((_, ink)) => assert!(cell.contains_rect(*ink), "{name} {width}"),
                    None => assert!(width < 400., "{name} {width}"),
                }
            }
        }
    }

    /// Draws the grid alone; returns its texts.
    pub(crate) fn grid_frame(
        a: &mut App,
        ctx: &egui::Context,
        size: Vec2,
        events: Vec<egui::Event>,
    ) -> Vec<(String, Rect)> {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
            events,
            ..Default::default()
        };
        let out = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| a.calendar_grid(ui));
        });
        texts(&out)
    }

    /// The texts of a frame, with where their ink is.
    pub(crate) fn texts(out: &egui::FullOutput) -> Vec<(String, Rect)> {
        fn walk(shape: &egui::Shape, into: &mut Vec<(String, Rect)>) {
            match shape {
                egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, into)),
                egui::Shape::Text(t) => {
                    let ink = t.galley.mesh_bounds.translate(t.pos.to_vec2());
                    into.push((t.galley.job.text.clone(), ink));
                }
                _ => {}
            }
        }
        let mut all = vec![];
        out.shapes.iter().for_each(|s| walk(&s.shape, &mut all));
        all
    }
}

/// Pictures of the calendars, to look at while working on them.
#[cfg(test)]
mod pictures {
    use super::*;
    use crate::picture::Camera;
    use eframe::egui::vec2;

    fn d(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }

    fn sample() -> App {
        let mut a = App::sample(d("2026-12-23"));
        a.start_fresh();
        a.month = d("2026-12-01");
        a.day = d("2026-12-23");
        for (title, day, long, color) in [
            ("보고서", "2026-12-21", 3, 0),
            ("고객 미팅", "2026-12-21", 1, 1),
            ("연말 정산 서류", "2026-12-24", 4, 4),
            ("회식", "2026-12-21", 1, 5),
            ("설계 검토", "2026-12-22", 2, 3),
            ("출장", "2026-12-30", 5, 6),
            ("교육", "2026-12-08", 9, 2),
            ("점검", "2026-12-21", 1, 7),
            ("장보기", "2026-12-21", 1, 0),
        ] {
            let i = a.data.notes.len();
            let mut n = Note::new(title, Some(d(day)), i);
            n.duration = long;
            n.color = PALETTE[color];
            a.data.notes.push(n);
        }
        // Over a weekend, over the month's end, on a day with other names.
        for (first, last, name) in [
            ("2026-12-11", "2026-12-14", "제주도 가족 여행"),
            ("2026-12-21", "2026-12-21", "휴가"),
            ("2026-12-24", "2026-12-25", "휴가"),
            ("2026-12-31", "2027-01-04", "휴가"),
        ] {
            a.extra.vacations.list.push(crate::vacation::Vacation {
                first: d(first),
                last: d(last),
                name: name.into(),
            });
        }
        a.own_days_changed();
        a
    }

    /// The main window on `page`, with the pointer at `at`.
    fn main(a: &mut App, page: usize, size: Vec2, at: Option<egui::Pos2>, file: &str) {
        a.page = page;
        let mut cam = Camera::new(size);
        for _ in 0..4 {
            let events = at.map(egui::Event::PointerMoved).into_iter().collect();
            cam.frame(events, |ctx| {
                a.theme(ctx);
                a.main_ui(ctx);
            });
        }
        cam.save("", file);
    }

    /// The calendar window.
    fn window(a: &mut App, size: Vec2, file: &str) {
        a.cal.read_place(&crate::storage::SettingsRec {
            cal_state: 1,
            cal_px: Some([0., 0., size.x, size.y]),
            ..Default::default()
        });
        let mut cam = Camera::new(vec2(100., 100.));
        for _ in 0..4 {
            cam.frame(vec![], |ctx| {
                a.theme(ctx);
                a.calendar_dock(ctx);
            });
        }
        cam.save("OhMemoJang · 캘린더", file);
    }

    /// A vacation being carried, and its word being written.
    #[test]
    #[ignore]
    fn vacation_pictures() {
        let mut a = sample();
        a.page = 5;
        let mut cam = Camera::new(vec2(1440., 860.));
        let mut frame = |a: &mut App, events: Vec<egui::Event>, file: &str| {
            cam.frame(events, |ctx| {
                a.theme(ctx);
                a.main_ui(ctx);
            });
            if !file.is_empty() {
                cam.save("", file);
            }
        };
        let to = egui::Event::PointerMoved;
        for _ in 0..3 {
            frame(&mut a, vec![], "");
        }
        let (from, over) = (egui::pos2(1150., 266.), egui::pos2(700., 420.));
        let [press, release] = Camera::click(from);
        frame(&mut a, vec![to(from)], "");
        frame(&mut a, press, "");
        frame(&mut a, vec![to(over - Vec2::splat(20.))], "");
        frame(&mut a, vec![to(over)], "");
        frame(&mut a, vec![], "vacation_carried");
        a.extra.vacations.rest();
        frame(&mut a, release, "");
        let word = egui::pos2(1120., 266.);
        for events in [vec![to(word)]].into_iter().chain(Camera::click(word)) {
            frame(&mut a, events, "");
        }
        frame(&mut a, vec![], "");
        frame(&mut a, vec![], "vacation_written");
    }

    /// The small calendar of the dialogs.
    #[test]
    #[ignore]
    fn month_picture() {
        let a = sample();
        let mut cam = Camera::new(vec2(300., 290.));
        let (mut month, mut day) = (a.month, a.day);
        cam.frame(vec![], |ctx| {
            a.theme(ctx);
            egui::CentralPanel::default().show(ctx, |ui| ui::month_grid(ui, &mut month, &mut day));
        });
        cam.save("", "month_grid");
    }

    #[test]
    #[ignore]
    fn settings_pictures() {
        for dark in [false, true] {
            let mut a = sample();
            a.dark = dark;
            a.settings = true;
            a.settings_from = 5;
            a.desktop.settings_tab = crate::settings::CALENDAR;
            a.extra.my_holidays.push(crate::holidays::MyHoliday {
                date: d("2026-04-14"),
                name: "창립기념일".into(),
                yearly: true,
            });
            a.extra.my_days[0].lead = vec![1];
            a.extra.my_days[3].off = true;
            a.extra.my_days.push(crate::anniversary::MyDay {
                id: 100,
                name: "어머니 생신".into(),
                date: d("1960-05-03"),
                every: 0,
                lead: vec![0, 7],
                ..Default::default()
            });
            a.extra.day_form = crate::anniversary::Form::open_for(100);
            let size = vec2(1100., 1300.);
            main(
                &mut a,
                5,
                size,
                None,
                if dark { "days_dark" } else { "days" },
            );
        }
    }

    #[test]
    #[ignore]
    fn calendar_pictures() {
        let wide = vec2(1440., 860.);
        let mut a = sample();
        main(&mut a, 0, wide, None, "cal_home");
        // Over a day without a vacation, and over one with it.
        main(&mut a, 0, wide, Some(egui::pos2(930., 450.)), "cal_hover");
        main(
            &mut a,
            0,
            wide,
            Some(egui::pos2(750., 580.)),
            "cal_hover_off",
        );
        main(&mut a, 5, wide, None, "cal_page");
        // On a tall screen.
        main(&mut a, 0, vec2(2200., 1380.), None, "cal_home_tall");
        window(&mut a, vec2(860., 720.), "cal_window");
        a.prefs.cal_font = 14.;
        a.prefs.cal_weeks = 2;
        main(&mut a, 5, wide, None, "cal_two_weeks");
        a.prefs.cal_font = 9.;
        a.prefs.cal_weeks = 0;
        a.dark = true;
        main(&mut a, 0, vec2(1100., 700.), None, "cal_home_dark");
        window(&mut a, vec2(860., 720.), "cal_window_dark");
        a.dark = false;
        a.light_theme = 2;
        a.prefs.cal_font = 11.5;
        window(&mut a, vec2(860., 720.), "cal_window_tiles");
        window(&mut a, vec2(480., 420.), "cal_window_small");
    }
}
