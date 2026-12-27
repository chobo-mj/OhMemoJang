//! The top line of the days in the calendar grid: the week's number, the day,
//! what the day is called, and the buttons that come with the pointer.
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
    fn cell(&self, slot: usize) -> (NaiveDate, Rect) {
        let at = Vec2::new(
            (slot % 7) as f32 * self.col,
            (slot / 7) as f32 * self.height,
        );
        (
            self.first + Duration::days(slot as i64),
            Rect::from_min_size(self.all.min + at, Vec2::new(self.col, self.height)),
        )
    }
}

/// Where the bands of the memos begin, below the line.
pub const LINE: f32 = 33.;
/// The day's number, from the cell's corner; the week's is above it.
const NUMBER: f32 = 21.;
const WEEK: f32 = 5.5;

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

impl App {
    pub(crate) fn date_lines(&mut self, ui: &mut egui::Ui, grid: Grid) {
        for slot in 0..grid.rows * 7 {
            let (day, rect) = grid.cell(slot);
            if ui.is_rect_visible(rect) {
                self.date_line(ui, slot, day, rect);
            }
        }
    }

    fn date_line(&mut self, ui: &mut egui::Ui, slot: usize, day: NaiveDate, rect: Rect) {
        let (tone, sun, sat, today_mark) = self.calendar_tone(ui);
        let weekday = day.weekday().num_days_from_sunday();
        // Days of the months before and after: faint, but a memo or a
        // schedule can be added on them like on any other day.
        let other_month = self.prefs.cal_weeks == 0 && day.month() != self.month.month();
        let fade = if other_month { 0.45 } else { 1. };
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
        // Under the names of the weekdays, which stand further in there.
        let roomy = ui::variant(ui) == 2 && ui.ctx().viewport_id() != crate::main_viewport();
        let number = rect.min + Vec2::new(if roomy { 19. } else { 17. }, NUMBER);
        if weekday == 0 {
            ui.painter().text(
                pos2(number.x, rect.top() + WEEK),
                egui::Align2::CENTER_CENTER,
                format!("W{}", week_of(day)),
                FontId::proportional(7.5),
                tone.faint,
            );
        }
        let today = day == Local::now().date_naive();
        if today {
            ui.painter().circle_filled(number, 10.5, today_mark);
        }
        ui.painter().text(
            number,
            egui::Align2::CENTER_CENTER,
            day.day().to_string(),
            FontId::proportional(12.5),
            if today { Color32::WHITE } else { datecolor },
        );
        let mut end = number.x + if today { 10.5 } else { 8. };
        if *names != Default::default() {
            // Beside the number, cut to the cell.
            let left = end + 4.;
            let words = day_words(ui, &names, &tone, sun, sat, fade, rect.right() - left - 3.);
            if let Some(words) = words {
                end = left + words.size().x;
                let line = Rect::from_min_max(rect.min, pos2(end, rect.top() + LINE));
                let at = pos2(left, number.y - words.size().y / 2.);
                let cut = words.elided;
                ui.painter().galley(at, words, tone.muted);
                if cut {
                    ui.interact(line, ui.id().with(("day_names", day)), Sense::hover())
                        .on_hover_text(names.names());
                }
            }
        }
        // The first day of each lunar month, faint, in the top right.
        if let Some((month, leap)) = crate::holidays::lunar_month_start(day) {
            let faint = tone.faint.gamma_multiply(0.75);
            let text = format!("{} {month}.1", if leap { "윤" } else { "음" });
            let text = (ui.painter()).layout_no_wrap(text, FontId::proportional(10.), faint);
            let at = rect.right_top() + Vec2::new(-6. - text.size().x, 9.);
            if at.x > end + 4. {
                ui.painter().galley(at, text, faint);
            }
        }
        if ui.rect_contains_pointer(rect)
            && self.stand_allows(crate::calendar_dock::StandFeature::NewMemo)
        {
            let plus =
                Rect::from_min_size(rect.right_top() + Vec2::new(-26., 5.), Vec2::splat(22.));
            // Solid under the + so it stands out over the lunar date.
            ui.painter().rect(
                plus,
                6.,
                tone.bg,
                Stroke::new(1.2_f32, ui::accent(ui)),
                egui::StrokeKind::Inside,
            );
            crate::views::overlay(ui, plus, slot + 25000, |ui| {
                if icons::small_icon(ui, icons::Icon::Plus, "이 날짜에 새 스티커").clicked()
                {
                    self.new_sticker_on(day);
                    self.day = day;
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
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

    /// The week's number is clear of the number below it, whatever the font
    /// of the calendar and its size, and clear of the bands.
    #[test]
    fn the_week_number_touches_nothing() {
        for (size, font, weeks) in [
            (Vec2::new(480., 420.), 9., 0),
            (Vec2::new(860., 720.), 14., 2),
            (Vec2::new(1300., 800.), 18., 1),
        ] {
            let mut a = App::sample(d("2026-12-27"));
            a.month = d("2026-12-01");
            a.prefs.cal_font = font;
            a.prefs.cal_weeks = weeks;
            let ctx = egui::Context::default();
            let mut texts = vec![];
            for _ in 0..2 {
                texts = grid_frame(&mut a, &ctx, size, vec![]);
            }
            let find = |s: &str| texts.iter().find(|t| t.0 == s).map(|t| t.1);
            let (week, number) = (find("W53").unwrap(), find("27").unwrap());
            assert!(week.bottom() <= number.top(), "{week:?} {number:?}");
            assert!((week.center().x - number.center().x).abs() < 1.);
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
    fn texts(out: &egui::FullOutput) -> Vec<(String, Rect)> {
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
        main(&mut a, 5, wide, None, "cal_page");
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
