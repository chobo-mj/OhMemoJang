//! The settings: groups of short names with their controls beside them. What
//! a setting does in detail shows when the pointer rests on its "?".
//!
//! A page can also be opened as a small dialog over the window it concerns
//! ([`App::settings_here`]), so nobody has to leave a memo or the calendar
//! for the main window.
use crate::icons::Icon;
use crate::ui::{segmented, setting};
use crate::*;

pub const GENERAL: usize = 0;
pub const LOOK: usize = 1;
pub const MEMO: usize = 2;
pub const CALENDAR: usize = 3;
pub const ALARM: usize = 4;
pub const SHORTCUTS: usize = 5;
pub const DATA: usize = 6;
/// The memo list's own look (with `catalog-revamp`); the others follow it.
pub const LISTS: usize = 7;
/// 화면 끝 숨기기.
pub const EDGE: usize = LISTS + cfg!(feature = "catalog-revamp") as usize;
const ABOUT: usize = EDGE + 1;
// Keep the identifiers of existing saved pages stable.
pub const ROSTER: usize = ABOUT + 1;

/// The pages in the order they are listed: number, name, icon.
fn pages() -> Vec<(usize, &'static str, Icon)> {
    let mut all = vec![
        (GENERAL, "일반", Icon::Settings),
        (LOOK, "화면", Icon::Palette),
        (MEMO, "메모", Icon::Sticky),
        (CALENDAR, "캘린더", Icon::Calendar),
        (ROSTER, "근무표", Icon::Grid),
        (ALARM, "알람", Icon::Alarm),
        (SHORTCUTS, "단축키", Icon::Grid),
        (DATA, "백업", Icon::Folder),
    ];
    if cfg!(feature = "catalog-revamp") {
        all.push((LISTS, "목록 모양", Icon::Notes));
    }
    all.push((EDGE, "화면 끝 숨기기", Icon::EdgeIn));
    all.push((ABOUT, "정보", Icon::Help));
    all
}

/// The dialog that shows one page over another window.
const HERE: &str = "settings_here";

impl App {
    /// Opens a page of the settings over the window it is asked for in.
    pub fn settings_here(&mut self, ctx: &egui::Context, page: usize) {
        self.desktop.settings_dialog = Some(page);
        self.desktop.last_action.clear();
        crate::ui::raise(ctx, HERE);
    }
    pub fn settings_dialog(&mut self, ctx: &egui::Context) {
        let Some(page) = self.desktop.settings_dialog else {
            return;
        };
        let name = pages().iter().find(|p| p.0 == page).map_or("설정", |p| p.1);
        let mut open = true;
        crate::ui::dialog(
            ctx,
            HERE,
            &format!("{name} 설정"),
            [560., 620.],
            false,
            &mut open,
            |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink(false)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width() - 10.);
                        self.settings_page(ui, page);
                        self.settings_result(ui);
                    });
            },
        );
        if !open {
            self.desktop.settings_dialog = None;
        }
    }

    /// What the last button on a settings page did.
    fn settings_result(&self, ui: &mut egui::Ui) {
        if !self.desktop.last_action.is_empty() {
            ui.add_space(12.);
            ui.colored_label(crate::ui::accent(ui), &self.desktop.last_action);
        }
    }

    pub fn ppt_settings(&mut self, ui: &mut egui::Ui) {
        let all = pages();
        if !all.iter().any(|p| p.0 == self.desktop.settings_tab) {
            self.desktop.settings_tab = GENERAL;
        }
        let rect = ui.available_rect_before_wrap();
        let list = egui::Rect::from_min_size(rect.min, Vec2::new(150., rect.height()));
        let page = egui::Rect::from_min_max(egui::pos2(list.right() + 28., rect.top()), rect.max);
        ui.allocate_new_ui(egui::UiBuilder::new().max_rect(list), |ui| {
            ui.spacing_mut().item_spacing.y = 2.;
            for (k, name, icon) in all {
                let on = self.desktop.settings_tab == k;
                let entry = sidebar::Entry::new(icon, name, on);
                if entry.show(ui, list.width(), 1.).clicked() && !on {
                    self.desktop.settings_tab = k;
                    self.desktop.last_action.clear();
                }
            }
        });
        ui.allocate_new_ui(egui::UiBuilder::new().max_rect(page), |ui| {
            egui::ScrollArea::vertical()
                .id_salt(("settings_page", self.desktop.settings_tab))
                .auto_shrink(false)
                .show(ui, |ui| {
                    ui.set_width((ui.available_width() - 12.).max(1.));
                    self.settings_page(ui, self.desktop.settings_tab);
                    self.settings_result(ui);
                    ui.add_space(20.);
                });
        });
    }

    pub(crate) fn settings_page(&mut self, ui: &mut egui::Ui, page: usize) {
        #[cfg(feature = "catalog-revamp")]
        if page == LISTS {
            self.catalog_view_settings(ui);
            return;
        }
        if page == ABOUT {
            ui.set_max_width(ui.available_width().min(560.));
            self.about(ui);
            return;
        }
        card_grid(ui, |ui| match page {
            GENERAL => self.general_settings(ui),
            LOOK => self.look_settings(ui),
            MEMO => self.memo_settings(ui),
            CALENDAR => self.calendar_settings(ui),
            ROSTER => group(ui, "근무표", |ui| {
                crate::ui::hint(ui, "근무표 연동 후 사용할 수 있어요.");
            }),
            ALARM => self.alarm_settings(ui),
            SHORTCUTS => self.shortcut_settings(ui),
            DATA => self.data_settings(ui),
            EDGE => self.edge_settings(ui),
            _ => {}
        });
    }

    fn general_settings(&mut self, ui: &mut egui::Ui) {
        group(ui, "", |ui| {
            toggle_row(
                ui,
                &mut self.desktop.autostart,
                "Windows 시작 시 자동 실행",
                "트레이에서 시작하고, 열어 둔 스티커와 캘린더가 제자리에 다시 떠요",
            );
            if self.desktop.autostart && crate::system::autostart_turned_off_in_windows() {
                crate::ui::hint(ui, "⚠ Windows 설정의 시작 프로그램에서 꺼져 있어요");
            }
            setting(
                ui,
                "첫 화면",
                "프로그램을 켰을 때 처음 보여 줄 화면",
                |ui| {
                    let shown: Vec<_> = crate::PAGES
                        .into_iter()
                        .filter(|p| !self.prefs.hidden_pages.contains(&p.0))
                        .flat_map(|(page, name, _)| match page {
                            2 => vec![(2, "할 일 · 오늘"), (3, "할 일 · 다음")],
                            _ => vec![(page, name)],
                        })
                        .collect();
                    let now = shown.iter().find(|p| p.0 == self.prefs.start_page);
                    egui::ComboBox::from_id_salt("start_page")
                        .selected_text(now.map_or("내 작업실", |p| p.1))
                        .width(180.)
                        .show_ui(ui, |ui| {
                            for (page, name) in shown {
                                ui.selectable_value(&mut self.prefs.start_page, page, name);
                            }
                        });
                },
            );
            setting(
                ui,
                "메뉴에 표시",
                "누르면 왼쪽 메뉴에서 숨기거나 다시 보여요",
                |ui| {
                    ui.horizontal_wrapped(|ui| {
                        for (page, name, _) in crate::PAGES.into_iter().filter(|p| p.0 != 0) {
                            let shown = !self.prefs.hidden_pages.contains(&page);
                            if crate::ui::pill(ui, shown, name).clicked() {
                                if shown {
                                    self.prefs.hidden_pages.insert(page);
                                    if crate::page_shown(page, self.prefs.start_page) {
                                        self.prefs.start_page = 0;
                                    }
                                } else {
                                    self.prefs.hidden_pages.remove(&page);
                                }
                            }
                        }
                    });
                },
            );
        });
        group(ui, "", |ui| {
            setting(
                ui,
                "표 붙여넣기",
                "엑셀이나 웹에서 복사한 표를 메모에 붙일 때의 모양. 텍스트는 칸 사이를 탭으로 나눠요",
                |ui| {
                    let mut as_text = usize::from(self.prefs.paste_table_text);
                    if segmented(ui, &mut as_text, &["표", "텍스트"]) {
                        self.prefs.paste_table_text = as_text == 1;
                        crate::composer::set_paste_tables_as_text(self.prefs.paste_table_text);
                    }
                },
            );
            setting(
                ui,
                "휴지통 비우기",
                "이 기간이 지난 메모를 자동으로 지워요",
                |ui| {
                    segmented(
                        ui,
                        &mut self.desktop.retention,
                        &["7일", "30일", "90일", "1년", "안 함"],
                    );
                },
            );
            setting(
                ui,
                "메모 다시 잠그기",
                "비밀번호로 연 메모를 정한 시간 뒤에 다시 잠가요. Windows를 잠그면(Win+L) 언제나 바로 잠가요",
                |ui| {
                    segmented(
                        ui,
                        &mut self.desktop.auto_lock,
                        &["1분", "5분", "15분", "Windows 잠글 때"],
                    );
                },
            );
        });
    }

    fn look_settings(&mut self, ui: &mut egui::Ui) {
        group(ui, "테마", |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::splat(10.);
                for (k, name) in ["종이", "산호", "남색", "어둡게", "조금 어둡게"]
                    .into_iter()
                    .enumerate()
                {
                    let (dark, brighter) = (k >= 3, k == 4);
                    let on = if self.dark {
                        dark && self.dark_brighter == brighter
                    } else {
                        self.light_theme.min(2) == k
                    };
                    if theme_card(ui, k, name, on).clicked() {
                        self.dark = dark;
                        self.dark_brighter = brighter;
                        if !dark {
                            self.light_theme = k;
                        }
                    }
                }
            });
        });
        group(ui, "", |ui| {
            setting(ui, "글꼴", "", |ui| {
                font_choice(ui, "main_font", &mut self.desktop.font);
            });
            setting(ui, "글자 크기", "", |ui| {
                ui.add(
                    egui::Slider::new(&mut self.desktop.font_size, 8.0..=16.0)
                        .integer()
                        .suffix(" pt"),
                );
            });
            setting(ui, "목록 간격", "", |ui| {
                segmented(ui, &mut self.desktop.row_spacing, &["좁게", "기본", "넓게"]);
            });
        });
        #[cfg(windows)]
        self.emoji_settings(ui);
        group(ui, "내 작업실", |ui| {
            toggle_row(
                ui,
                &mut self.desktop.show_preview,
                "본문 첫 줄도 보기",
                "캘린더와 함께 볼 때 제목 아래에 본문 한 줄을 보여 줘요",
            );
            toggle_row(
                ui,
                &mut self.desktop.hide_completed,
                "완료한 메모 숨기기",
                "",
            );
            toggle_row(ui, &mut self.desktop.hide_locked, "잠긴 메모 숨기기", "");
        });
    }

    #[cfg(windows)]
    fn emoji_settings(&mut self, ui: &mut egui::Ui) {
        group(ui, "이모지", |ui| {
            toggle_row(ui, &mut self.desktop.color_emoji, "컬러 이모지", "Win + . 키로 입력한 이모지를 Windows 기본 색상으로 표시해요. 끄면 모든 화면에서 같은 모양과 크기를 유지한 채 흑백으로 보여요.");
            setting(
                ui,
                "이모지 크기",
                "글자 크기에 맞춰 표시해요. 기본값은 100%예요.",
                |ui| {
                    ui.add(
                        egui::Slider::new(&mut self.desktop.emoji_size, 80..=150)
                            .step_by(5.)
                            .suffix("%"),
                    );
                },
            );
            ui.horizontal(|ui| {
                ui.label("오늘 할 일  📌  ✅  ❤️  👍🏻");
                if self.desktop.emoji_size != 100 && ui.small_button("기본 크기").clicked() {
                    self.desktop.emoji_size = 100;
                }
            });
        });
    }

    fn memo_settings(&mut self, ui: &mut egui::Ui) {
        group(ui, "새 메모", |ui| {
            setting(ui, "크기", "", |ui| {
                let presets = [
                    Vec2::new(340., 240.),
                    Vec2::splat(360.),
                    Vec2::new(460., 440.),
                ];
                let mut preset = presets
                    .iter()
                    .position(|s| *s == self.desktop.sticker_size)
                    .unwrap_or(3);
                if segmented(ui, &mut preset, &["작게", "보통", "크게", "직접"]) {
                    match presets.get(preset) {
                        Some(size) => self.desktop.sticker_size = *size,
                        // Off the presets, so that the numbers below count.
                        None => self.desktop.size_probe = true,
                    }
                }
            });
            setting(ui, "", "", |ui| {
                ui.horizontal(|ui| {
                    let size = &mut self.desktop.sticker_size;
                    let least = crate::studio::STICKER_MIN;
                    for (v, least) in [(&mut size.x, least.x), (&mut size.y, 220.)] {
                        ui.add(
                            egui::DragValue::new(v)
                                .range(least..=900.)
                                .speed(2.)
                                .fixed_decimals(0),
                        );
                    }
                    if ui
                        .add_enabled(!self.desktop.size_probe, egui::Button::new("창으로 맞추기"))
                        .on_hover_text("견본 메모의 가장자리를 끌어 크기를 정해요")
                        .clicked()
                    {
                        self.desktop.size_probe = true;
                    }
                });
            });
            setting(ui, "색", "", |ui| {
                ui.vertical(|ui| {
                    let mut mode = usize::from(self.desktop.cycle_color);
                    segmented(ui, &mut mode, &["한 가지", "번갈아"]);
                    self.desktop.cycle_color = mode == 1;
                    if self.desktop.cycle_color {
                        color_turns(ui, &mut self.desktop.color_turn);
                    } else {
                        crate::desktop::color_choices(ui, &mut self.desktop.default_color);
                    }
                });
            });
            let monitors = studio::edge::screens().len();
            if monitors >= 2 {
                setting(
                    ui,
                    "띄울 모니터",
                    "자동: 지금 쓰고 있는 모니터",
                    |ui| {
                        monitor_choice(ui, &mut self.desktop.new_monitor, monitors);
                    },
                );
            }
            toggle_row(
                ui,
                &mut self.desktop.new_right,
                "오른쪽에 차례로 띄우기",
                "화면 오른쪽 가장자리에 위에서부터 놓여요",
            );
            toggle_row(
                ui,
                &mut self.desktop.always_sticker,
                "항상 스티커로 열기",
                "큰 편집 창은 메모의 ⋯ › 크게 로 열어요",
            );
            setting(ui, "다시 열 때 위치", "", |ui| {
                segmented(
                    ui,
                    &mut self.prefs.sticker_reopen_position,
                    &["그 자리", "오른쪽", "왼쪽", "가운데"],
                );
            });
        });
        group(ui, "글과 그림", |ui| {
            setting(ui, "글꼴", "", |ui| {
                font_choice(ui, "note_font", &mut self.desktop.note_font);
            });
            setting(ui, "글자 크기", "", |ui| {
                ui.add(
                    egui::Slider::new(&mut self.desktop.note_font_size, 8.0..=30.0)
                        .integer()
                        .suffix(" pt"),
                );
            });
            setting(
                ui,
                "투명도",
                "낮추면 스티커 뒤가 비쳐 보여요",
                |ui| {
                    ui.add(
                        egui::Slider::new(&mut self.desktop.opacity, 20.0..=100.0)
                            .integer()
                            .suffix("%"),
                    );
                },
            );
            setting(ui, "그림 붙여넣기", "", |ui| {
                segmented(
                    ui,
                    &mut self.desktop.image_scale,
                    &["25%", "50%", "75%", "100%", "너비"],
                );
            });
        });
        // The standalone memo dialog has no sidebar to reach 화면.
        #[cfg(windows)]
        if self.desktop.settings_dialog == Some(MEMO) {
            self.emoji_settings(ui);
        }
        group(ui, "스티커", |ui| {
            toggle_row(
                ui,
                &mut self.prefs.keep_stickers_on_desktop,
                "바탕화면 보기(Win+D)에도 표시",
                "",
            );
            toggle_row(
                ui,
                &mut self.desktop.memo_front,
                "메인 창을 열면 함께 앞으로",
                "스티커와 접은 메모가 메인 창 바로 뒤에 모여요",
            );
            toggle_row(ui, &mut self.desktop.taskbar, "작업표시줄에 표시", "");
            toggle_row(
                ui,
                &mut self.desktop.auto_toolbar,
                "도구는 마우스를 올릴 때만",
                "",
            );
            toggle_row(
                ui,
                &mut self.prefs.completion_effect,
                "완료 축하 효과",
                "스티커에서 완료를 누르면 그림과 응원 문구가 잠시 나타나요.",
            );
            if self.prefs.completion_effect {
                setting(
                    ui,
                    "효과 표시 시간",
                    "‘완료하면 닫기’를 켜면 효과가 끝난 뒤 스티커가 닫혀요.",
                    |ui| {
                        segmented(
                            ui,
                            &mut self.prefs.completion_length,
                            &["1.1초", "2.2초", "3.3초"],
                        );
                    },
                );
            }
            toggle_row(
                ui,
                &mut self.prefs.close_completed_sticker,
                "완료하면 닫기",
                "",
            );
            if self.prefs.close_completed_sticker {
                toggle_row(
                    ui,
                    &mut self.prefs.rearrange_completed_stickers,
                    "완료하면 남은 스티커 정렬",
                    "순서를 유지해 오른쪽에 제목만 보기로 모아요",
                );
            }
            if toggle_row(
                ui,
                &mut self.desktop.daily_today,
                "매일 오늘 메모 띄우기",
                "새벽 5시가 지나면 오늘 메모와 끝내지 못한 메모를 제목만 보기로 오른쪽에 모아요",
            )
            .changed()
                && self.desktop.daily_today
            {
                self.desktop.daily_shown = None;
            }
            let monitors = studio::edge::screens().len();
            if monitors >= 2 {
                setting(
                    ui,
                    "정렬할 모니터",
                    "스티커를 정렬할 때 모을 모니터",
                    |ui| {
                        ui.horizontal_wrapped(|ui| {
                            monitor_choice(ui, &mut self.desktop.arrange_monitor, monitors);
                            if ui.button("번호 보기").clicked() {
                                self.desktop.monitor_pick = true;
                            }
                        });
                    },
                );
            }
        });
        group(ui, "접기", |ui| {
            // Not both: a memo would have nothing left to fold to.
            let mut steps = if self.desktop.skip_title {
                1
            } else if self.desktop.skip_swatch {
                2
            } else {
                0
            };
            setting(
                ui,
                "접는 모양",
                "접기를 누를 때마다 차례로 바뀌어요",
                |ui| {
                    if segmented(ui, &mut steps, &["제목 → 상자", "상자만", "제목만"]) {
                        self.desktop.skip_title = steps == 1;
                        self.desktop.skip_swatch = steps == 2;
                    }
                },
            );
            setting(ui, "제목 줄 너비", "", |ui| {
                ui.horizontal(|ui| {
                    ui.add(
                        egui::DragValue::new(&mut self.desktop.title_width)
                            .range(crate::studio::TITLE_MIN..=crate::studio::TITLE_MAX)
                            .speed(2.)
                            .fixed_decimals(0),
                    );
                    if ui
                        .add_enabled(
                            !self.desktop.title_probe,
                            egui::Button::new("창으로 맞추기"),
                        )
                        .clicked()
                    {
                        self.desktop.title_probe = true;
                    }
                });
            });
            setting(ui, "상자 크기", "", |ui| {
                ui.horizontal(|ui| {
                    let size = &mut self.desktop.swatch_size;
                    for v in [&mut size.x, &mut size.y] {
                        ui.add(
                            egui::DragValue::new(v)
                                .range(crate::studio::SWATCH_MIN..=crate::studio::SWATCH_MAX)
                                .speed(1.)
                                .fixed_decimals(0),
                        );
                    }
                    if ui
                        .add_enabled(
                            !self.desktop.swatch_probe,
                            egui::Button::new("창으로 맞추기"),
                        )
                        .clicked()
                    {
                        self.desktop.swatch_probe = true;
                    }
                });
            });
            toggle_row(
                ui,
                &mut self.desktop.magnet,
                "서로 붙이기",
                "접은 메모를 끌면 가까운 다른 접은 메모의 가장자리에 붙어요",
            );
            if self.desktop.magnet {
                setting(ui, "붙는 거리", "", |ui| {
                    ui.add(
                        egui::Slider::new(
                            &mut self.desktop.magnet_pt,
                            crate::magnet::SNAP_MIN..=crate::magnet::SNAP_MAX,
                        )
                        .integer(),
                    );
                });
            }
            toggle_row(
                ui,
                &mut self.desktop.unpin_minimized,
                "상자로 접으면 ‘항상 위에’ 풀기",
                "",
            );
        });
    }

    fn calendar_settings(&mut self, ui: &mut egui::Ui) {
        group(ui, "", |ui| {
            setting(
                ui,
                "보기",
                "1주·2주는 고른 날짜가 있는 주부터 보여요",
                |ui| {
                    segmented(ui, &mut self.prefs.cal_weeks, &["한 달", "1주", "2주"]);
                },
            );
            setting(ui, "글자 크기", "", |ui| {
                ui.add(
                    egui::Slider::new(&mut self.prefs.cal_font, 9.0..=18.0)
                        .step_by(0.5)
                        .suffix(" pt"),
                );
            });
            setting(ui, "분리한 캘린더 테마", "", |ui| {
                segmented(
                    ui,
                    &mut self.cal.theme,
                    &["기본", "종이", "세이지", "나이트"],
                );
            });
            toggle_row(ui, &mut self.prefs.cal_hide_done, "완료한 일정 숨기기", "");
            toggle_row(ui, &mut self.prefs.cal_strike, "완료한 일정에 취소선", "");
            toggle_row(
                ui,
                &mut self.prefs.drop_schedule_choice,
                "끌어 놓을 때 종류 묻기",
                "메모를 날짜에 놓으면 ‘당일 일정’과 ‘이날까지 업무’ 중에 골라요. Shift를 누른 채 놓으면 묻지 않고 ‘이날까지 업무’가 돼요",
            );
        });
        group(ui, "바탕화면에 고정했을 때", |ui| {
            toggle_row(
                ui,
                &mut self.prefs.stand_input,
                "캘린더에서 바로 편집",
                "끄면 배경처럼 보기만 하고, 고정 풀기 단추만 눌려요",
            );
            if self.prefs.stand_input {
                ui.horizontal_wrapped(|ui| {
                    for (on, name) in [
                        (&mut self.prefs.stand_new_memo, "새 메모"),
                        (&mut self.prefs.stand_range, "기간 만들기"),
                        (&mut self.prefs.stand_drop, "스티커 놓기"),
                        (&mut self.prefs.stand_band, "일정 열기"),
                        (&mut self.prefs.stand_move, "일정 옮기기"),
                    ] {
                        if crate::ui::pill(ui, *on, name).clicked() {
                            *on = !*on;
                        }
                    }
                });
            }
        });
        self.my_holidays_settings(ui);
        self.my_days_settings(ui);
    }

    /// The user's own days off: shown red in the calendar, like holidays.
    fn my_holidays_settings(&mut self, ui: &mut egui::Ui) {
        group_with_tip(
            ui,
            "내 휴일",
            "캘린더에 빨간 날로 표시해요",
            |ui| {
                let mut remove = None;
                for (k, h) in self.extra.my_holidays.iter().enumerate() {
                    ui.horizontal(|ui| {
                        let day = if h.yearly {
                            h.date.format("매년 %-m월 %-d일")
                        } else {
                            h.date.format("%Y년 %-m월 %-d일")
                        };
                        ui.label(day.to_string());
                        let room = (ui.available_width() - 38.).max(24.);
                        ui.add_sized(
                            [room, 24.],
                            egui::Label::new(RichText::new(&h.name).strong()).truncate(),
                        )
                        .on_hover_text(&h.name);
                        if icons::small_icon(ui, Icon::Close, "삭제").clicked() {
                            remove = Some(k);
                        }
                    });
                }
                if let Some(k) = remove {
                    let day = self.extra.my_holidays.remove(k);
                    self.own_days_changed();
                    self.say_undoable(
                        format!("‘{}’ 휴일을 지웠어요", crate::shorten(&day.name, 20)),
                        crate::message::Undo::DayOff(day),
                    );
                }
                let (date, name, yearly) = &mut self.extra.holiday_form;
                let mut add = false;
                ui.horizontal_wrapped(|ui| {
                    let name_width = (ui.available_width() - 280.).clamp(80., 150.);
                    for (text, width, hint) in [
                        (&mut *date, 100., "12-31"),
                        (&mut *name, name_width, "창립기념일"),
                    ] {
                        let field = egui::TextEdit::singleline(text);
                        let field = ui.add(field.desired_width(width).hint_text(hint));
                        add |= field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    }
                    let mut once = usize::from(!*yearly);
                    crate::ui::segmented(ui, &mut once, &["매년", "한 번"]);
                    *yearly = once == 0;
                    add |= icons::icon_button(ui, Icon::Plus, "추가").clicked();
                });
                if add {
                    let today = Local::now().date_naive();
                    match crate::anniversary::read_date(date, !*yearly, today) {
                        Some(d) if !name.trim().is_empty() => {
                            self.extra.my_holidays.push(crate::holidays::MyHoliday {
                                date: d,
                                name: name.trim().to_owned(),
                                yearly: *yearly,
                            });
                            self.extra.my_holidays.sort_by_key(|h| h.date);
                            self.own_days_changed();
                            self.extra.holiday_form = (String::new(), String::new(), false);
                        }
                        Some(_) => self.desktop.last_action = "휴일 이름을 적어 주세요".into(),
                        None => {
                            self.desktop.last_action =
                                "날짜는 12-31이나 2026-12-31처럼 적어 주세요".into()
                        }
                    }
                }
            },
        );
    }

    fn alarm_settings(&mut self, ui: &mut egui::Ui) {
        group(ui, "", |ui| {
            let mut on = !self.desktop.mute;
            toggle_row(
                ui,
                &mut on,
                "알람 받기",
                "프로그램이 꺼져 있던 동안 지난 알람은 다음에 켤 때 알려 드려요",
            );
            self.desktop.mute = !on;
            ui.add_enabled_ui(on, |ui| {
                toggle_row(
                    ui,
                    &mut self.desktop.toast_center,
                    "Windows 알림으로",
                    "알림에서 열기 · 5분 뒤 · 확인을 바로 고를 수 있고, 놓친 알림은 알림 센터에 남아요",
                );
                toggle_row(
                    ui,
                    &mut self.desktop.popup,
                    "막히면 팝업으로",
                    "Windows 알림을 껐거나 회사 정책으로 막혔을 때 화면 오른쪽 아래에 팝업으로 알려 드려요",
                );
                setting(ui, "소리", "", |ui| {
                    ui.horizontal(|ui| {
                        let mut sound = usize::from(!self.desktop.sound);
                        if segmented(ui, &mut sound, &["켜기", "끄기"]) {
                            self.desktop.sound = sound == 0;
                        }
                        if ui.button("들어 보기").clicked() {
                            crate::system::alert_sound();
                        }
                    });
                });
            });
        });
    }

    fn data_settings(&mut self, ui: &mut egui::Ui) {
        let dir = crate::storage::data_dir(&self.prefs.data_path);
        group(ui, "백업", |ui| {
            ui.horizontal(|ui| {
                if crate::ui::primary(ui, "지금 백업").clicked() {
                    self.autosave(0., true);
                    self.desktop.last_action = if !self.saving.error.is_empty()
                        || self.saving_dir().as_ref() != Some(&dir)
                    {
                        "저장 상태를 확인할 수 없어 백업하지 않았어요".into()
                    } else {
                        match crate::storage::backup(&dir) {
                            Ok(p) => format!("백업했어요: {}", p.display()),
                            Err(e) => format!("백업하지 못했어요: {e}"),
                        }
                    };
                }
                if ui.button("백업에서 복원…").clicked() {
                    self.restore_from_backup(ui.ctx(), &dir);
                }
                crate::ui::tip(
                    ui,
                    "하루에 한 번 자동으로도 백업해요.\n복원하기 전에 지금 데이터를 한 번 더 백업하니 안심하세요.\n백업 폴더의 data.db를 고르면 돼요.",
                );
            });
        });
        group(ui, "저장 위치", |ui| {
            if self.folder_change_ui(ui) {
                return;
            }
            self.data_location_field(ui);
            let place = if self.data_path_pending() {
                format!("Enter나 ‘적용’을 누르면 바뀌어요 · 지금: {}", dir.display())
            } else {
                format!("지금: {}", dir.display())
            };
            crate::ui::hint(ui, place);
            if !self.saving.error.is_empty() {
                ui.colored_label(crate::ui::accent(ui), &self.saving.error);
            }
            ui.add_space(4.);
            ui.horizontal(|ui| {
                if ui.button("쓰지 않는 그림 정리…").clicked() {
                    self.shelve_unused_images(&dir);
                }
                crate::ui::tip(
                    ui,
                    "어떤 메모와 백업에서도 쓰지 않는 그림을 images\\unused 폴더로 옮겨요. 지우지는 않아요.\n다른 PC로 옮길 때는 저장 폴더 전체를 복사하세요.",
                );
            });
        });
    }

    fn about(&mut self, ui: &mut egui::Ui) {
        crate::ui::banner(ui, 260.);
        crate::ui::hint(ui, format!("버전 {}", env!("CARGO_PKG_VERSION")));
        ui.add_space(12.);
        ui.horizontal(|ui| {
            if ui.button("사용법").clicked() {
                self.open_guide();
                self.settings = false;
            }
            if ui.button("튜토리얼 다시 하기").clicked() {
                self.tutorial_start();
            }
        });
        ui.add_space(14.);
        ui.label(RichText::new("만든 사람 : 오민재 (minjae1.oh)").strong());
        crate::ui::hint(ui, "불편한 점이나 버그를 알려 주시면 빠르게 고칠게요.");
        ui.collapsing(
            "기본 제공 글꼴 저작권 및 라이선스 (SIL OFL 1.1)",
            |ui| {
                for (name, license) in [
                    (
                        "개구쟁이 · Gaegu",
                        include_str!("../assets/fonts/Gaegu-OFL.txt"),
                    ),
                    (
                        "감자꽃 · Gamja Flower",
                        include_str!("../assets/fonts/GamjaFlower-OFL.txt"),
                    ),
                    (
                        "고운돋움 · Gowun Dodum",
                        include_str!("../assets/fonts/GowunDodum-OFL.txt"),
                    ),
                    ("주아 · Jua", include_str!("../assets/fonts/Jua-OFL.txt")),
                    (
                        "하이멜로디 · Hi Melody",
                        include_str!("../assets/fonts/HiMelody-OFL.txt"),
                    ),
                ] {
                    ui.collapsing(name, |ui| {
                        ui.label(license);
                    });
                }
            },
        );
    }
}

/// Leave room for long labels while keeping switches close to their names.
pub(crate) fn toggle_row(
    ui: &mut egui::Ui,
    on: &mut bool,
    label: &str,
    tip: &str,
) -> egui::Response {
    let width = ui.available_width().min(272.);
    ui.allocate_ui_with_layout(
        Vec2::new(width, 26.),
        egui::Layout::top_down(egui::Align::Min),
        |ui| crate::ui::toggle_row(ui, on, label, tip),
    )
    .inner
}

const CARD_GAP: f32 = 16.;
const CARD_MIN: f32 = 430.;
const CARD_MAX: f32 = 470.;

const CARD_GRID: &str = "settings_card_grid";

struct CardGrid {
    width: f32,
    next: egui::mutex::Mutex<Vec<egui::Pos2>>,
}

/// Keep column positions on this scope only. Each frame packs cards using their
/// actual heights, including any controls just expanded by the user.
pub(crate) fn card_grid(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    let available = ui.available_width();
    let columns = ((available + CARD_GAP) / (CARD_MIN + CARD_GAP))
        .floor()
        .clamp(1., 4.) as usize;
    let width = ((available + CARD_GAP) / columns as f32 - CARD_GAP)
        .floor()
        .clamp(1., CARD_MAX);
    let origin = ui.available_rect_before_wrap().min;
    let next = (0..columns)
        .map(|i| origin + Vec2::new(i as f32 * (width + CARD_GAP), 0.))
        .collect();
    let grid = CardGrid {
        width,
        next: egui::mutex::Mutex::new(next),
    };
    let info = egui::UiStackInfo::default().with_tag_value(CARD_GRID, grid);
    ui.scope_builder(egui::UiBuilder::new().ui_stack_info(info), add);
}

/// A block of settings that belong together, with a name if it needs one.
pub(crate) fn group(ui: &mut egui::Ui, title: &str, add: impl FnOnce(&mut egui::Ui)) {
    group_with_tip(ui, title, "", add);
}

/// A group whose title has a "?" that explains it.
pub(crate) fn group_with_tip(
    ui: &mut egui::Ui,
    title: &str,
    tip: &str,
    add: impl FnOnce(&mut egui::Ui),
) {
    let card = |ui: &mut egui::Ui| {
        let tone = crate::ui::t(ui);
        let width = ui.available_width();
        egui::Frame::NONE
            .fill(ui.visuals().faint_bg_color)
            .stroke(egui::Stroke::new(1.0_f32, tone.line))
            .corner_radius(10.)
            .inner_margin(egui::Margin::symmetric(16, 12))
            .show(ui, |ui| {
                ui.set_width(width - 34.);
                ui.spacing_mut().item_spacing.y = 8.;
                if !title.is_empty() {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(title).size(14.).strong().color(tone.ink));
                        crate::ui::tip(ui, tip);
                    });
                }
                add(ui);
            });
    };
    let stack = ui.stack().clone();
    if let Some(grid) = stack.tags().get_downcast::<CardGrid>(CARD_GRID) {
        let (column, origin) = grid
            .next
            .lock()
            .iter()
            .copied()
            .enumerate()
            .min_by(|(_, a), (_, b)| a.y.total_cmp(&b.y))
            .unwrap();
        let rect = egui::Rect::from_min_size(origin, Vec2::new(grid.width, 0.));
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(rect)
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        child.spacing_mut().item_spacing = Vec2::new(6., 8.);
        card(&mut child);
        let used = child.min_rect();
        grid.next.lock()[column].y = used.bottom() + CARD_GAP;
        // The parent reserves the union, even if the last card ends higher.
        ui.expand_to_include_rect(used);
    } else {
        card(ui);
        ui.add_space(12.);
    }
}

/// A theme as a small picture of the main window in its colors.
fn theme_card(ui: &mut egui::Ui, k: usize, name: &str, on: bool) -> egui::Response {
    let look = if k >= 3 {
        crate::ui::theme_tone(true, k == 4)
    } else {
        crate::ui::light_tone(k)
    };
    let mark = crate::ui::accent_for(if k >= 3 { 1 } else { k });
    let here = crate::ui::t(ui);
    let (rect, r) = ui.allocate_exact_size(Vec2::new(96., 78.), egui::Sense::click());
    r.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::RadioButton, true, on, name));
    let picture = egui::Rect::from_min_size(rect.min, Vec2::new(96., 56.));
    let p = ui.painter();
    p.rect_filled(picture, 7., look.bg);
    let side = egui::Rect::from_min_size(picture.min, Vec2::new(26., 56.));
    p.rect_filled(
        side,
        egui::CornerRadius {
            nw: 7,
            sw: 7,
            ne: 0,
            se: 0,
        },
        look.sidebar,
    );
    let bar = |x: f32, y: f32, w: f32, h: f32, c: Color32| {
        p.rect_filled(
            egui::Rect::from_min_size(picture.min + Vec2::new(x, y), Vec2::new(w, h)),
            1.5,
            c,
        );
    };
    bar(5., 9., 16., 5., mark);
    bar(5., 19., 14., 3., look.muted);
    bar(5., 26., 16., 3., look.muted);
    bar(34., 9., 30., 5., look.ink);
    for row in 0..3 {
        bar(34., 21. + 10. * row as f32, 52., 5., look.field);
    }
    let edge = if on {
        egui::Stroke::new(2.0_f32, crate::ui::accent(ui))
    } else {
        egui::Stroke::new(1.0_f32, here.line_strong)
    };
    p.rect_stroke(picture, 7., edge, egui::StrokeKind::Outside);
    p.text(
        rect.center_bottom() - Vec2::new(0., 8.),
        egui::Align2::CENTER_CENTER,
        name,
        egui::FontId::proportional(12.),
        if on { here.ink } else { here.muted },
    );
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// One of the monitors by its number, or none in particular.
fn monitor_choice(ui: &mut egui::Ui, chosen: &mut Option<usize>, monitors: usize) {
    let mut at = chosen.filter(|m| *m < monitors).map_or(0, |m| m + 1);
    let names: Vec<String> = std::iter::once("자동".to_string())
        .chain((1..=monitors).map(|k| k.to_string()))
        .collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    if segmented(ui, &mut at, &names) {
        *chosen = at.checked_sub(1);
    }
}

fn font_choice(ui: &mut egui::Ui, id: &str, value: &mut String) {
    egui::ComboBox::from_id_salt(id)
        .selected_text(value.as_str())
        .width(200.)
        .truncate()
        .show_ui(ui, |ui| {
            for name in crate::fonts::choices() {
                ui.selectable_value(value, name.clone(), name);
            }
        });
}

/// The palette new memos take in turn; the ringed color comes next. A
/// click makes that color the next one.
fn color_turns(ui: &mut egui::Ui, turn: &mut usize) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::splat(6.);
        for (k, &c) in PALETTE.iter().enumerate() {
            let (rect, r) = ui.allocate_exact_size(Vec2::splat(24.), egui::Sense::click());
            ui.painter().circle_filled(rect.center(), 11., c);
            ui.painter().circle_stroke(
                rect.center(),
                11.,
                egui::Stroke::new(1.0_f32, Color32::from_black_alpha(30)),
            );
            if k == *turn % PALETTE.len() {
                ui.painter().circle_stroke(
                    rect.center(),
                    12.5,
                    egui::Stroke::new(2.0_f32, crate::ui::accent(ui)),
                );
            }
            if r.on_hover_text("다음 새 메모를 이 색부터")
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                *turn = k;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cards_repack_when_expanded_and_scroll_to_the_tallest_column() {
        let ctx = egui::Context::default();
        for heights in [[80., 350., 60.], [350., 80., 60.]] {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    Vec2::new(960., 180.),
                )),
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let output = egui::ScrollArea::vertical().show(ui, |ui| {
                        let mut cards = Vec::new();
                        card_grid(ui, |ui| {
                            for height in heights {
                                group(ui, "", |ui| {
                                    cards.push(ui.allocate_space(Vec2::new(80., height)).1);
                                });
                            }
                        });
                        cards
                    });
                    let cards = output.inner;
                    let short = usize::from(heights[0] > heights[1]);
                    let tall = 1 - short;
                    assert_eq!(cards[2].left(), cards[short].left());
                    // Each frame adds 12 points of padding and a 1 point stroke per side.
                    assert_eq!(cards[2].top() - cards[short].bottom(), CARD_GAP + 26.);
                    assert_eq!(output.content_size.y, cards[tall].height() + 26.);
                });
            });
        }
    }

    #[test]
    fn settings_cards_fit_and_wrap_in_the_available_pane() {
        let mut app = App::sample(Local::now().date_naive());
        app.desktop.edge.enabled = true;
        let ctx = egui::Context::default();
        ctx.set_fonts(crate::program_fonts());
        let mut errors = Vec::new();
        for width in [390., 430., 640., 876., 1322., 1800.] {
            for (page, name, _) in pages() {
                let out = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            Vec2::new(width, 2500.),
                        )),
                        ..Default::default()
                    },
                    |ctx| {
                        app.theme(ctx);
                        egui::CentralPanel::default()
                            .frame(egui::Frame::NONE)
                            .show(ctx, |ui| {
                                app.settings_page(ui, page);
                                if ui.min_rect().width() > width + 1. {
                                    errors.push((name, width, ui.min_rect().width()));
                                }
                            });
                    },
                );
                #[cfg(feature = "catalog-revamp")]
                if page == LISTS && width == 876. {
                    let texts = crate::date_line::tests::texts(&out);
                    let at = |s: &str| texts.iter().find(|t| t.0 == s).unwrap().1;
                    let rows = at("행과 아이콘");
                    assert!((rows.left() - at("밀도").left()).abs() <= 2.);
                    assert!(rows.top() < at("보조 글자").top());
                    assert!(at("미리보기").top() > at("구분선").bottom());
                }
                if page == EDGE {
                    let texts = crate::date_line::tests::texts(&out);
                    let at = |s: &str| {
                        texts
                            .iter()
                            .find(|t| t.0 == s)
                            .unwrap_or_else(|| panic!("{s} missing at {width}"))
                            .1
                    };
                    let titles = ["숨길 자리", "스티커", "캘린더 · 수첩 · 폴더", "탭"].map(at);
                    let columns = titles
                        .iter()
                        .filter(|r| (r.top() - titles[0].top()).abs() < 1.)
                        .count();
                    assert_eq!(
                        columns,
                        if width >= 1768. {
                            4
                        } else if width >= 1322. {
                            3
                        } else if width >= 876. {
                            2
                        } else {
                            1
                        }
                    );
                    for title in &titles[columns..] {
                        assert!(titles[..columns]
                            .iter()
                            .any(|t| (t.left() - title.left()).abs() <= 2.));
                    }
                    if columns == 2 {
                        assert!((titles[2].left() - titles[1].left()).abs() <= 2.);
                        assert!(titles[2].top() < titles[3].top());
                    }
                    for (label, choice) in [("가장자리에 대면", "탭 보이기"), ("높이", "원래 크기")]
                    {
                        if (at(label).center().y - at(choice).center().y).abs() > 2. {
                            errors.push((
                                label,
                                width,
                                at(label).center().y - at(choice).center().y,
                            ));
                        }
                    }
                }
            }
        }
        assert!(errors.is_empty(), "{errors:?}");
    }

    #[cfg(windows)]
    #[test]
    fn standalone_memo_dialog_shares_emoji_controls() {
        let mut a = App::sample(NaiveDate::from_ymd_opt(2026, 12, 29).unwrap());
        let ctx = egui::Context::default();
        a.desktop.emoji_size = 150;
        a.settings_here(&ctx, MEMO);
        let windows = crate::ui::tests::windows_with_texts(&ctx, |ctx| a.settings_dialog(ctx));
        let [(size, texts)] = &windows[..] else {
            panic!("one dialog")
        };
        assert_eq!(texts.iter().filter(|t| t.0 == "컬러 이모지").count(), 1);
        crate::ui::tests::assert_apart(texts, size.x);
    }

    /// The names of one's own days can be long: they widened the page, and the
    /// bells and switches at its right end were gone.
    #[test]
    fn a_long_name_of_a_day_leaves_the_switches_in_sight() {
        let long = "부서 사람들과 함께 정한 이번 해의 마지막 쉬는 날 ".repeat(2);
        let mut a = App::sample(NaiveDate::from_ymd_opt(2026, 12, 29).unwrap());
        a.extra.my_holidays.push(crate::holidays::MyHoliday {
            date: a.day,
            name: long.clone(),
            yearly: true,
        });
        a.extra.my_days.push(crate::anniversary::MyDay {
            id: 100,
            name: long,
            date: a.day,
            lead: vec![0, 1, 3, 7],
            ..Default::default()
        });
        let ctx = egui::Context::default();
        a.settings_here(&ctx, CALENDAR);
        let windows = crate::ui::tests::windows_with_texts(&ctx, |ctx| a.settings_dialog(ctx));
        let [(size, texts)] = &windows[..] else {
            panic!("one dialog");
        };
        assert!(texts.iter().any(|t| t.0 == "내 기념일"), "{texts:?}");
        crate::ui::tests::assert_apart(texts, size.x);
    }
}
