//! The "클립보드" page: search, filter and the state of the recording on one
//! line, a virtualized list (a click shows an item, 복사 or a double click
//! puts it back on the clipboard), a detail pane and the settings.
use super::{ClipboardHistory, Cmd, Confirm, Detail, ItemMeta, Settings};
use crate::icons::Icon;
use crate::ui;
use chrono::{Local, TimeZone};
use eframe::egui::{
    self, Align2, Color32, FontId, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Vec2,
};

pub(super) const ROW_H: f32 = 60.0;
pub(super) const ROW_GAP: f32 = 6.0;
/// The buttons at the end of a row.
const BUTTONS_W: f32 = 120.;
const FILTERS: [&str; 5] = ["전체", "텍스트", "링크", "표", "이미지"];

fn kind_label(kind: &str) -> (&'static str, Color32) {
    match kind {
        "link" => ("링크", ui::ACCENT),
        "table" => ("표", Color32::from_rgb(46, 125, 90)),
        "image" => ("이미지", Color32::from_rgb(140, 90, 170)),
        _ => ("텍스트", Color32::from_rgb(120, 119, 115)),
    }
}

fn local_time(ms: i64) -> String {
    let Some(t) = Local.timestamp_millis_opt(ms).single() else {
        return String::new();
    };
    if t.date_naive() == Local::now().date_naive() {
        t.format("오늘 %H:%M:%S").to_string()
    } else {
        t.format("%m-%d %H:%M").to_string()
    }
}

fn megabytes(bytes: i64) -> String {
    if bytes < 1 << 20 {
        format!("{} KB", (bytes + 1023) >> 10)
    } else {
        format!("{:.1} MB", bytes as f64 / (1 << 20) as f64)
    }
}

enum Act {
    Restore(i64),
    Sticker(i64),
    Delete(i64),
    Select(i64),
    Pin(i64, bool),
}

impl ClipboardHistory {
    pub fn ui(&mut self, ui: &mut egui::Ui) {
        let now = ui.input(|i| i.time);
        if self.live.is_none() {
            ui::empty_state(ui, Icon::Menu, "클립보드 기록을 쓸 수 없어요", "");
            return;
        }
        if self.needs_refresh {
            self.refresh();
        }
        if self.search != self.sent_search {
            if now - self.search_edited > 0.25 {
                self.refresh();
            } else {
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(260));
            }
        }
        self.header(ui, now);
        self.confirm_bar(ui);
        if let Some((msg, at)) = self.status.clone() {
            if now - at < 6.0 {
                ui.label(RichText::new(msg).size(12.5).color(ui::accent(ui)));
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(500));
            } else {
                self.status = None;
            }
        }
        if !self.notice.is_empty() {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(&self.notice)
                        .size(12.5)
                        .color(Color32::from_rgb(200, 70, 60)),
                );
                if ui.small_button("닫기").clicked() {
                    self.notice.clear();
                }
            });
        }
        ui.add_space(4.0);
        let mut acts: Vec<Act> = vec![];
        self.detail_panel(ui);
        self.list(ui, &mut acts);
        for a in acts {
            match a {
                Act::Select(id) => {
                    self.sel = Some(id);
                    self.open_detail(id);
                }
                Act::Restore(id) => self.restore(id, now),
                Act::Sticker(id) => {
                    if let Some(item) = self.items.iter().find(|m| m.id == id) {
                        self.send(Cmd::Take(item.clone()));
                    }
                }
                // The list reloads in its new order once the worker saved it.
                Act::Pin(id, on) => {
                    if let Some(m) = self.items.iter_mut().find(|m| m.id == id) {
                        m.pinned = on;
                    }
                    self.send(Cmd::Pin(id, on));
                }
                Act::Delete(id) => {
                    self.send(Cmd::Delete(id));
                    self.comment_drafts.remove(&id);
                    self.items.retain(|m| m.id != id);
                    self.textures.remove(&id);
                    if self.detail.as_ref().is_some_and(|d| d.id == id) {
                        self.detail = None;
                        self.full = None;
                    }
                }
            }
        }
    }

    /// Shows the detail of an item; the previous one is released.
    fn open_detail(&mut self, id: i64) {
        if self.detail.as_ref().is_some_and(|d| d.id == id) {
            return;
        }
        self.detail = Some(Detail {
            id,
            text: None,
            table: None,
        });
        self.full = None;
        self.send(Cmd::Detail(id));
        if self.items.iter().any(|m| m.id == id && m.kind == "image") {
            self.send(Cmd::Full(id));
        }
    }

    fn restore(&mut self, id: i64, now: f64) {
        self.send(Cmd::Restore(id));
        self.status = Some(("복사 중…".into(), now));
    }

    fn header(&mut self, ui: &mut egui::Ui, now: f64) {
        let row = Vec2::new(ui.available_width(), 32.);
        let from_right = egui::Layout::right_to_left(egui::Align::Center);
        ui.allocate_ui_with_layout(row, from_right, |ui| {
            let gear =
                crate::icons::toggle_icon(ui, Icon::Settings, "설정·지우기", self.settings_open);
            if gear.clicked() {
                self.settings_open = !self.settings_open;
            }
            self.state_chip(ui);
            let left = egui::Layout::left_to_right(egui::Align::Center).with_main_wrap(true);
            ui.with_layout(left, |ui| {
                let r = ui::search_field(
                    ui,
                    &mut self.search,
                    "clipboard_record_search",
                    "기록 검색",
                    200.,
                );
                if r.changed() {
                    self.search_edited = now;
                }
                self.search_focused = r.has_focus();
                for (i, name) in FILTERS.iter().enumerate() {
                    if ui::pill(ui, self.filter == i, name).clicked() && self.filter != i {
                        self.filter = i;
                        self.needs_refresh = true;
                    }
                }
            });
        });
        ui.add_space(4.0);
        ui::divider(ui);
        ui.add_space(4.0);
        if self.settings_open {
            self.settings_card(ui);
        }
    }

    /// Whether copies are recorded now; a click pauses or goes on.
    fn state_chip(&mut self, ui: &mut egui::Ui) {
        let s = &self.settings;
        let dark = ui.visuals().dark_mode;
        let (text, tip, light_fill, light_ink, dark_fill, dark_ink) = if !s.enabled {
            let c = ui::t(ui);
            let tip = "클릭하면 복사한 내용을 기록하기 시작해요";
            ("○ 꺼짐", tip, c.field, c.muted, c.field, c.muted)
        } else if s.paused {
            (
                "● 멈춤",
                "클릭하면 다시 기록해요",
                Color32::from_rgb(250, 236, 200),
                Color32::from_rgb(140, 100, 20),
                Color32::from_rgb(79, 63, 36),
                Color32::from_rgb(244, 205, 126),
            )
        } else {
            (
                "● 기록 중",
                "클릭하면 잠시 멈춰요\n비밀번호를 복사하기 전에 눌러 두세요",
                Color32::from_rgb(214, 238, 222),
                Color32::from_rgb(30, 100, 60),
                Color32::from_rgb(35, 69, 51),
                Color32::from_rgb(148, 222, 174),
            )
        };
        let (fill, ink) = if dark {
            (dark_fill, dark_ink)
        } else {
            (light_fill, light_ink)
        };
        let r = ui::chip(ui, text, fill, ink)
            .interact(Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(tip);
        if r.clicked() {
            let pause = self.settings.enabled && !self.settings.paused;
            self.set_state(true, pause);
        }
    }

    pub(super) fn set_state(&mut self, enabled: bool, paused: bool) {
        let was = self.settings.collecting();
        self.settings.enabled = enabled;
        self.settings.paused = paused;
        self.apply_collecting(was);
    }

    fn settings_card(&mut self, ui: &mut egui::Ui) {
        crate::settings::group(ui, "", |ui| {
            let mut on = self.settings.enabled;
            let explain = "다른 프로그램에서 복사한 글·링크·표·그림을 이 PC에만 모아 둬요. \
                비밀번호도 기록될 수 있고, 파일은 암호화하지 않아요";
            if ui::toggle_row(ui, &mut on, "복사한 내용 기록하기", explain).changed() {
                self.set_state(on, false);
            }
            self.clipboy_switch(ui);
            let mut own = !self.settings.ignore_own_copy;
            if ui::toggle_row(ui, &mut own, "OhMemoJang에서 복사한 것도 기록", "").changed()
            {
                self.settings.ignore_own_copy = !own;
                self.own_copy_changed();
            }
            ui::divider(ui);
            let mut rules = self.wanted.clone().unwrap_or(self.settings.clone());
            let before = rules.clone();
            ui::setting(
                ui,
                "보관 개수",
                "고정한 것은 세지 않아요",
                |ui| {
                    let count = |n: Option<usize>| match n {
                        Some(n) => format!("최근 {n}개"),
                        None => "제한 없음".to_owned(),
                    };
                    let now = rules.count_limit.then_some(rules.max_items);
                    let choices =
                        std::iter::once(None).chain(Settings::ITEM_CHOICES.into_iter().map(Some));
                    egui::ComboBox::from_id_salt("cb_max")
                        .selected_text(count(now))
                        .show_ui(ui, |ui| {
                            for n in choices {
                                if ui.selectable_label(now == n, count(n)).clicked() {
                                    rules.count_limit = n.is_some();
                                    rules.max_items = n.unwrap_or(rules.max_items);
                                }
                            }
                        });
                },
            );
            let explain = "지난 기록은 매일 낮 12시에 지워요. 고정한 것은 남아요.\n\
                모두 합쳐 256MB가 넘으면 오래된 그림부터 지워요";
            ui::setting(ui, "보관 기간", explain, |ui| {
                let days = |n: Option<u32>| match n {
                    Some(n) => format!("{n}일"),
                    None => "제한 없음".to_owned(),
                };
                let now = rules.period_limit.then_some(rules.retention_days);
                let choices =
                    std::iter::once(None).chain(Settings::DAY_CHOICES.into_iter().map(Some));
                egui::ComboBox::from_id_salt("cb_days")
                    .selected_text(days(now))
                    .show_ui(ui, |ui| {
                        for n in choices {
                            if ui.selectable_label(now == n, days(n)).clicked() {
                                rules.period_limit = n.is_some();
                                rules.retention_days = n.unwrap_or(rules.retention_days);
                            }
                        }
                    });
            });
            if rules != before {
                self.want_rules(rules);
            }
            ui::setting(ui, "지우기", "", |ui| {
                ui.horizontal(|ui| {
                    if ui.button("전체").clicked() {
                        self.confirm = Some(Confirm::All);
                    }
                    self.delete_before(ui);
                });
            });
            self.counts(ui);
        });
    }

    /// Everything copied before a day that is picked in a small calendar.
    fn delete_before(&mut self, ui: &mut egui::Ui) {
        use chrono::Datelike;
        let today = Local::now().date_naive();
        let mut day = self.before.unwrap_or(today);
        let mut month = self
            .before_month
            .unwrap_or(today)
            .with_day(1)
            .unwrap_or(today);
        ui.menu_button("날짜 이전…", |ui| {
            ui.set_width(250.);
            ui::month_grid(ui, &mut month, &mut day);
            let label = format!("{} 이전 지우기", day.format("%-m월 %-d일"));
            if ui::primary(ui, &label).clicked() {
                if let Some(t) = (day.and_hms_opt(0, 0, 0))
                    .and_then(|t| Local.from_local_datetime(&t).earliest())
                {
                    self.confirm = Some(Confirm::Before(
                        t.timestamp_millis(),
                        t.format("%Y년 %-m월 %-d일").to_string(),
                    ));
                }
                ui.close_menu();
            }
        });
        self.before = Some(day);
        self.before_month = Some(month);
    }

    /// How much is stored, and what could not be.
    fn counts(&self, ui: &mut egui::Ui) {
        use std::sync::atomic::Ordering::Relaxed;
        let mut text = format!("{}건 · {}", self.stats.0, megabytes(self.stats.1));
        if let Some(l) = &self.live {
            let c = &l.shared.counters;
            let missed = [
                ("다른 프로그램이 쓰는 중", &c.missed_locked),
                ("너무 큼", &c.oversize),
                ("모르는 형식", &c.unsupported),
                ("너무 빠름", &c.dropped_backlog),
                ("저장 오류", &c.store_errors),
            ];
            let missed: Vec<String> = missed
                .into_iter()
                .map(|(why, n)| (why, n.load(Relaxed)))
                .filter(|(_, n)| *n > 0)
                .map(|(why, n)| format!("{why} {n}"))
                .collect();
            if !missed.is_empty() {
                text.push_str(&format!(" · 기록하지 못함: {}", missed.join(", ")));
            }
        }
        ui::hint(ui, text);
    }

    fn confirm_bar(&mut self, ui: &mut egui::Ui) {
        let Some(c) = self.confirm.clone() else {
            return;
        };
        let (text, yes) = match &c {
            Confirm::All => ("기록을 모두 지울까요?".to_owned(), "지우기"),
            Confirm::Before(_, day) => (format!("{day} 이전 기록을 지울까요?"), "지우기"),
            Confirm::Limit(n) => (
                format!("이렇게 바꾸면 지난 기록 {n}개가 지금 지워져요."),
                "지우고 바꾸기",
            ),
        };
        crate::settings::group(ui, "", |ui| {
            ui.label(RichText::new(text).strong());
            ui::hint(
                ui,
                match &c {
                    Confirm::Before(..) => "되돌릴 수 없어요. 고정하거나 코멘트를 단 것은 남아요",
                    Confirm::All => "고정한 것도 함께 지워요. 되돌릴 수 없어요",
                    _ => "되돌릴 수 없어요",
                },
            );
            ui.add_space(4.);
            let (yes, no) = ui
                .horizontal(|ui| {
                    let yes = ui::primary(ui, yes).clicked();
                    (yes, ui.button("취소").clicked())
                })
                .inner;
            if yes {
                match c {
                    Confirm::All => {
                        let watermark = self.live.as_ref().map_or(0, |l| {
                            l.shared.seq.load(std::sync::atomic::Ordering::Relaxed)
                        });
                        self.send(Cmd::DeleteAll { watermark });
                    }
                    Confirm::Before(ms, _) => self.send(Cmd::DeleteBefore(ms)),
                    Confirm::Limit(_) => {
                        if let Some(rules) = &self.wanted {
                            self.send(Cmd::Policy {
                                policy: rules.policy(),
                                sure: true,
                            });
                        }
                    }
                }
                self.detail = None;
                self.confirm = None;
            } else if no {
                self.wanted = None;
                self.confirm = None;
            }
        });
    }

    fn detail_panel(&mut self, ui: &mut egui::Ui) {
        let Some(d) = self.detail.clone() else { return };
        let meta = self.items.iter().find(|m| m.id == d.id).cloned();
        let mut close = false;
        let big = self.detail_big;
        let height = if big {
            ui.available_height() * 0.75
        } else {
            300.0
        };
        egui::TopBottomPanel::bottom(if big { "clipboard_detail_big" } else { "clipboard_detail" })
            .resizable(true)
            .default_height(height)
            .min_height(90.0)
            .show_inside(ui, |ui| {
                ui.horizontal(|ui| {
                    if let Some(m) = &meta {
                        ui.label(RichText::new(format!("상세 · {}", kind_label(&m.kind).0)).strong());
                        ui::hint(ui, format!("{} · {}", local_time(m.captured_ms), megabytes(m.bytes)));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if crate::icons::icon_button(ui, Icon::Close, "상세 닫기").clicked() {
                            close = true;
                        }
                        if ui.small_button(if big { "작게" } else { "크게" }).clicked() {
                            self.detail_big = !big;
                        }
                    });
                });
                egui::ScrollArea::both().id_salt("clip_detail_scroll").auto_shrink([false, false]).show(ui, |ui| {
                    if let Some((rows, total_rows, total_cols)) = &d.table {
                        egui::Grid::new("clip_table").striped(true).spacing([14.0, 4.0]).show(ui, |ui| {
                            for row in rows {
                                for cell in row {
                                    ui.label(cell);
                                }
                                ui.end_row();
                            }
                        });
                        let shown = rows.len();
                        if shown < *total_rows || rows.iter().any(|r| r.len() < *total_cols) {
                            ui::hint(
                                ui,
                                format!("{total_rows}×{total_cols} 표의 앞부분이에요. 복사하면 전체가 복사돼요"),
                            );
                        }
                    } else if let Some((id, tex)) = &self.full {
                        if *id == d.id {
                            let size = tex.size_vec2();
                            let k = (ui.available_width() / size.x).clamp(0.05, 1.0);
                            ui.image((tex.id(), size * k));
                        }
                    } else if let Some(t) = &d.text {
                        ui.label(t);
                    } else if let Some(tex) = self.textures.get(&d.id) {
                        ui.image((tex.id(), tex.size_vec2()));
                        ui::hint(ui, "큰 미리보기를 불러오는 중…");
                    } else {
                        ui::hint(ui, "불러오는 중…");
                    }
                });
            });
        if close {
            self.detail = None;
            self.full = None;
        }
    }

    fn list(&mut self, ui: &mut egui::Ui, acts: &mut Vec<Act>) {
        if self.items.is_empty() {
            if !self.loading {
                let searching = !self.search.trim().is_empty() || self.filter != 0;
                let (title, hint) = if searching {
                    ("찾는 기록이 없어요", "")
                } else if self.settings.collecting() {
                    (
                        "아직 기록이 없어요",
                        "다른 프로그램에서 복사하면 여기에 모여요",
                    )
                } else {
                    (
                        "다른 프로그램에서 복사한 것을 여기 모아 둘 수 있어요",
                        "이 PC에만 저장하고, 비밀번호도 기록될 수 있어요",
                    )
                };
                ui::empty_state(ui, Icon::Copy, title, hint);
                if !searching && !self.settings.collecting() {
                    ui.vertical_centered(|ui| {
                        if ui::primary(ui, "기록 시작").clicked() {
                            self.set_state(true, false);
                        }
                    });
                }
            }
            self.keep_comments(None);
            return;
        }
        // Arrow keys and Enter, unless the search box is being typed in.
        let typing = self.search_focused || ui.ctx().wants_keyboard_input();
        if !typing {
            let (down, up, enter) = ui.input(|i| {
                (
                    i.key_pressed(egui::Key::ArrowDown),
                    i.key_pressed(egui::Key::ArrowUp),
                    i.key_pressed(egui::Key::Enter),
                )
            });
            let last = self.items.len() - 1;
            let at = self
                .sel
                .and_then(|id| self.items.iter().position(|m| m.id == id));
            let next = match (down, up, at) {
                (true, _, None) => Some(0),
                (true, _, Some(s)) => Some((s + 1).min(last)),
                (_, true, Some(s)) => Some(s.saturating_sub(1)),
                _ => None,
            };
            if let Some(n) = next {
                let id = self.items[n].id;
                self.sel = Some(id);
                acts.push(Act::Select(id));
                let (off, view) = self.scroll;
                let top = n as f32 * (ROW_H + ROW_GAP);
                if top < off {
                    self.scroll_to = Some(top);
                } else if top + ROW_H > off + view {
                    self.scroll_to = Some((top + ROW_H - view).max(0.0));
                }
            }
            if let Some(id) = self.sel.filter(|_| enter && at.is_some()) {
                acts.push(Act::Restore(id));
            }
        }
        let mut area = egui::ScrollArea::vertical()
            .id_salt("clipboard_list")
            .auto_shrink([false, false]);
        if let Some(y) = self.scroll_to.take() {
            area = area.vertical_scroll_offset(y);
        }
        ui.spacing_mut().item_spacing.y = ROW_GAP;
        let mut want_more = false;
        let mut thumbs: Vec<i64> = vec![];
        let out = area.show_rows(ui, ROW_H, self.items.len(), |ui, range| {
            if range.end + 5 >= self.items.len() {
                want_more = true;
            }
            for i in range {
                let m = &self.items[i];
                row(
                    ui,
                    m,
                    self.sel == Some(m.id),
                    self.textures.get(&m.id),
                    &mut self.comment_drafts,
                    acts,
                );
                if m.has_thumb
                    && !self.textures.contains_key(&m.id)
                    && !self.thumb_asked.contains(&m.id)
                {
                    thumbs.push(m.id);
                }
            }
        });
        self.scroll = (out.state.offset.y, out.inner_rect.height());
        let focused = ui.memory(|m| m.focused());
        self.keep_comments(focused);
        for id in thumbs {
            self.thumb_asked.insert(id);
            self.send(Cmd::Thumb(id));
        }
        if want_more {
            self.load_more();
        }
    }
}

fn row(
    ui: &mut egui::Ui,
    m: &ItemMeta,
    selected: bool,
    tex: Option<&egui::TextureHandle>,
    drafts: &mut std::collections::HashMap<i64, (String, egui::Id)>,
    acts: &mut Vec<Act>,
) {
    let c = ui::t(ui);
    let (rect, resp) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), ROW_H), Sense::click());
    // What lies on the row must not move the place of the next one.
    let ui = &mut ui.new_child(egui::UiBuilder::new().max_rect(rect));
    let painter = ui.painter_at(rect);
    let fill = if selected {
        c.accent_soft
    } else if ui.rect_contains_pointer(rect) {
        c.hover
    } else {
        if ui::variant(ui) == 2 {
            c.field
        } else if ui::paper(ui) {
            Color32::WHITE
        } else {
            c.bg
        }
    };
    painter.rect_filled(rect, if ui::variant(ui) == 2 { 12.0 } else { 10.0 }, fill);
    painter.rect_stroke(
        rect.shrink(0.5),
        12.0,
        Stroke::new(1.0_f32, if selected { ui::accent(ui) } else { c.line }),
        StrokeKind::Inside,
    );
    if selected && ui::variant(ui) == 2 {
        let bar = Rect::from_min_size(rect.min + Vec2::new(0., 12.), Vec2::new(4., ROW_H - 24.));
        painter.rect_filled(bar, 2., ui::accent(ui));
    }
    // A compact colored tile gives each content type a recognizable silhouette.
    let paper = ui::paper(ui);
    // Keep the type aligned in a margin column, like a notebook index.
    let gutter = Rect::from_min_size(rect.min + Vec2::splat(1.), Vec2::new(65., ROW_H - 2.));
    painter.rect_filled(
        gutter,
        egui::CornerRadius {
            nw: 9,
            sw: 9,
            ne: 0,
            se: 0,
        },
        if selected {
            ui::workspace_highlight(ui)
        } else {
            c.sidebar
        },
    );
    let left = Rect::from_center_size(gutter.center(), Vec2::splat(44.));
    let (label, base_tint) = kind_label(&m.kind);
    let base_tint = if m.kind == "link" {
        ui::accent(ui)
    } else {
        base_tint
    };
    let tint = if ui.visuals().dark_mode {
        match m.kind.as_str() {
            "link" => Color32::from_rgb(255, 165, 137),
            "table" => Color32::from_rgb(123, 207, 161),
            "image" => Color32::from_rgb(205, 165, 231),
            _ => c.muted,
        }
    } else {
        base_tint
    };
    match (m.kind.as_str(), tex) {
        ("image", Some(t)) => {
            let s = t.size_vec2();
            let k = (left.width() / s.x).min(left.height() / s.y);
            let r = Rect::from_center_size(left.center(), s * k);
            painter.image(
                t.id(),
                r,
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                Color32::WHITE,
            );
        }
        _ => {
            let tile_fill = if ui.visuals().dark_mode {
                Color32::from_rgba_unmultiplied(tint.r(), tint.g(), tint.b(), 35)
            } else {
                Color32::from_rgba_unmultiplied(tint.r(), tint.g(), tint.b(), 24)
            };
            if !paper {
                painter.rect_filled(left, 9.0, tile_fill);
            }
            painter.text(
                left.center(),
                Align2::CENTER_CENTER,
                label,
                FontId::proportional(12.0),
                tint,
            );
        }
    }
    let text_left = left.right() + 24.;
    // Right side, in order: comment, pin, sticker, 복사, 삭제. Shown while the
    // pointer is on the row, so a resting list shows only what was copied.
    let edit_id = ui.id().with(("clip_comment", m.id));
    let writing = drafts.contains_key(&m.id) || ui.memory(|mem| mem.has_focus(edit_id));
    let active = selected || writing || ui.rect_contains_pointer(rect);
    let comment_shown = active || !m.comment.is_empty();
    let pin_shown = active || m.pinned;
    let buttons_w = if active { BUTTONS_W } else { 10.0 };
    let comment_w = (rect.width() * 0.22).clamp(110.0, 200.0);
    let pin_w = 30.0;
    // The place of the comment and the pin is the same with and without the
    // buttons, or a comment would jump under the pointer.
    let extra_w = comment_w + pin_w + 12.0;
    let right_edge = rect.right() - BUTTONS_W - extra_w;
    let text_right = if comment_shown {
        right_edge
    } else if pin_shown {
        rect.right() - BUTTONS_W - pin_w
    } else {
        rect.right() - buttons_w
    };
    let clip = Rect::from_min_max(
        Pos2::new(text_left, rect.top()),
        Pos2::new(text_right.max(text_left + 20.0), rect.bottom()),
    );
    let tp = painter.with_clip_rect(clip);
    tp.text(
        Pos2::new(text_left, rect.top() + 11.0),
        Align2::LEFT_TOP,
        &m.summary,
        FontId::proportional(14.0),
        c.ink,
    );
    let mut sub = local_time(m.captured_ms);
    if !m.meta.is_empty() {
        sub.push_str(&format!(" · {}", m.meta));
    }
    sub.push_str(&format!(" · {}", megabytes(m.bytes)));
    if m.reduced {
        sub.push_str(" · 일부 형식만 저장됨");
    }
    tp.text(
        Pos2::new(text_left, rect.top() + 34.0),
        Align2::LEFT_TOP,
        sub,
        FontId::proportional(11.5),
        c.muted,
    );
    // Comment: a small text box, stored when the typing ends (`keep_comments`).
    let comment_rect = Rect::from_min_size(
        Pos2::new(right_edge + 4.0, rect.center().y - 13.0),
        Vec2::new(comment_w, 26.0),
    );
    let mut hit_button = false;
    if comment_shown {
        let mut text = match drafts.get(&m.id) {
            Some((text, _)) => text.clone(),
            None => m.comment.clone(),
        };
        let edit = ui.put(
            comment_rect,
            egui::TextEdit::singleline(&mut text)
                .id(edit_id)
                .hint_text("코멘트")
                .font(FontId::proportional(12.5))
                .margin(egui::Margin::symmetric(6, 4)),
        );
        if edit.has_focus() || edit.changed() {
            drafts.insert(m.id, (text, edit_id));
        }
        hit_button |= edit.hovered();
    }
    // Pin: keeps the item at the top (and out of automatic cleanup).
    if pin_shown {
        let pin_rect = Rect::from_center_size(
            Pos2::new(comment_rect.right() + 6.0 + pin_w / 2.0, rect.center().y),
            Vec2::splat(26.0),
        );
        let pin = ui
            .interact(pin_rect, ui.id().with(("clip_pin", m.id)), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(if m.pinned {
                "고정 풀기"
            } else {
                "맨 위에 고정하고 지우지 않기"
            });
        if pin.hovered() {
            painter.rect_filled(pin_rect, 6.0, c.pressed);
            hit_button = true;
        }
        crate::icons::paint_icon(
            &painter,
            pin_rect.shrink(5.0),
            Icon::Pin,
            if m.pinned { ui::accent(ui) } else { c.faint },
        );
        if pin.clicked() {
            acts.push(Act::Pin(m.id, !m.pinned));
        }
    }
    // Buttons at the right end: sticker, copy, delete.
    if active {
        let r = Rect::from_center_size(
            Pos2::new(rect.right() - BUTTONS_W + 13., rect.center().y),
            Vec2::splat(26.),
        );
        let b = ui
            .interact(r, ui.id().with(("clip_sticker", m.id)), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text("스티커로 띄우기");
        if b.hovered() {
            painter.rect_filled(r, 6., c.pressed);
            hit_button = true;
        }
        crate::icons::paint_icon(&painter, r.shrink(4.5), Icon::StickyPlus, c.ink);
        // A double click makes one sticker, too.
        if b.clicked() && !b.double_clicked() {
            acts.push(Act::Sticker(m.id));
        }
    }
    let buttons: &[(&str, bool)] = if active {
        &[("복사", false), ("삭제", true)]
    } else {
        &[]
    };
    for (n, (name, is_delete)) in buttons.iter().enumerate() {
        let r = Rect::from_min_size(
            Pos2::new(
                rect.right() - 92.0 + n as f32 * 44.0,
                rect.center().y - 13.0,
            ),
            Vec2::new(40.0, 26.0),
        );
        let b = ui
            .interact(r, ui.id().with(("clip_btn", m.id, n)), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if b.hovered() {
            painter.rect_filled(r, 6.0, c.pressed);
            hit_button = true;
        }
        painter.text(
            r.center(),
            Align2::CENTER_CENTER,
            *name,
            FontId::proportional(12.0),
            if *is_delete {
                Color32::from_rgb(200, 80, 68)
            } else {
                c.ink
            },
        );
        if b.clicked() {
            acts.push(if *is_delete {
                Act::Delete(m.id)
            } else {
                Act::Restore(m.id)
            });
        }
    }
    if resp.double_clicked() && !hit_button {
        acts.push(Act::Restore(m.id));
        return;
    }
    if resp.clicked() && !hit_button {
        acts.push(Act::Select(m.id));
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand);
}
