//! The color and style dialog of folders and projects, the dialog that
//! applies project colors to selected memos, and the view settings page of
//! the development project and folder views.
use super::batch::Edit;
use super::render::Look;
use super::style::{
    self, GroupRow, GroupStyle, ProjectColorCommands, ProjectColors, Rgb, ViewStyle, PALETTE,
};
use super::visibility::Topology;
use super::*;
use crate::icons::{self, Icon};

/// The settings page tab of the view settings (just before 정보).
pub(crate) const SETTINGS_TAB: usize = 7;

const READ_ONLY: &str =
    "이 버전이 읽을 수 없는 보기 설정이 저장되어 있어 색과 글꼴을 바꿀 수 없습니다. 저장된 설정은 그대로 보존됩니다.";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ColorChoice {
    /// Folders: the nearest colored parent's.
    Inherit,
    Own,
    None,
}

/// The color and style dialog of one folder or project, editing a draft
/// that is stored only on apply.
pub(super) struct StyleDialog {
    pub project: bool,
    pub id: usize,
    /// The group's own style. For projects the color lives in `color`.
    pub draft: GroupStyle,
    /// The project color (projects only).
    pub color: Option<Rgb>,
    /// The HEX field; a value that does not parse is never stored.
    pub hex: String,
    /// Folders: give the subfolders the same color setting.
    pub subtree: bool,
}

#[derive(Debug, Eq, PartialEq)]
pub(super) enum StyleCommand {
    Cancel,
    Apply,
}

struct StyleView<'a> {
    name: &'a str,
    look: &'a Look,
    /// The color the folder takes when it inherits.
    inherited: Option<Rgb>,
    descendants: usize,
}

impl StyleDialog {
    fn color(&self) -> Option<Rgb> {
        if self.project {
            self.color
        } else {
            self.draft.color
        }
    }

    fn choice(&self) -> ColorChoice {
        match self.color() {
            Some(_) => ColorChoice::Own,
            None if !self.project && !self.draft.no_inherit => ColorChoice::Inherit,
            None => ColorChoice::None,
        }
    }

    fn set_color(&mut self, color: Option<Rgb>) {
        if self.project {
            self.color = color;
        } else {
            self.draft.color = color;
        }
        if color.is_some() {
            self.draft.no_inherit = false;
        }
    }

    fn set_choice(&mut self, choice: ColorChoice, inherited: Option<Rgb>) {
        match choice {
            ColorChoice::Own => {
                let color = self.color().or(inherited).unwrap_or(PALETTE[10]);
                self.set_color(Some(color));
                self.hex = style::hex(color);
            }
            ColorChoice::Inherit => {
                self.set_color(None);
                self.draft.no_inherit = false;
                self.hex.clear();
            }
            ColorChoice::None => {
                self.set_color(None);
                self.draft.no_inherit = !self.project;
                self.hex.clear();
            }
        }
    }

    /// Whether the HEX field holds a value that can be stored (or nothing).
    fn hex_ok(&self) -> bool {
        self.hex.trim().is_empty() || style::parse_hex(&self.hex).is_some()
    }

    fn ui(&mut self, ui: &mut egui::Ui, view: &StyleView) -> Option<StyleCommand> {
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            return Some(StyleCommand::Cancel);
        }
        let mut command = None;
        ui.label(RichText::new(view.name).strong());
        ui::hint(
            ui,
            if self.project {
                "프로젝트 목록 표시에 쓰이고, 보기 설정에 따라 이 프로젝트에서 새로 만드는 메모의 기본 색이 됩니다. 기존 메모 색은 바뀌지 않습니다."
            } else {
                "폴더 목록 표시에만 쓰입니다. 메모 색·프로젝트 색·위키 색은 바뀌지 않습니다."
            },
        );
        ui.add_space(8.);
        ui::caption(ui, "색");
        let mut choice = self.choice();
        ui.horizontal_wrapped(|ui| {
            if !self.project {
                ui.radio_value(&mut choice, ColorChoice::Inherit, "상위 폴더 색 따르기");
            }
            ui.radio_value(&mut choice, ColorChoice::Own, "색 지정");
            ui.radio_value(
                &mut choice,
                ColorChoice::None,
                if self.project {
                    "색 없음 (테마 기본)"
                } else {
                    "색 없음"
                },
            );
        });
        if choice != self.choice() {
            self.set_choice(choice, view.inherited);
        }
        if choice == ColorChoice::Inherit {
            ui::hint(
                ui,
                match view.inherited {
                    Some(c) => format!("상위 폴더 색 {}을 따릅니다", style::hex(c)),
                    None => "색이 지정된 상위 폴더가 없어 테마 기본으로 표시합니다".into(),
                },
            );
        }
        if let Some(c) = swatches(ui, "style_swatches", self.color()) {
            self.set_color(Some(c));
            self.hex = style::hex(c);
        }
        ui.horizontal(|ui| {
            ui.label("HEX");
            let r = ui.add(
                egui::TextEdit::singleline(&mut self.hex)
                    .desired_width(96.)
                    .hint_text("#RRGGBB"),
            );
            if r.changed() {
                if let Some(c) = style::parse_hex(&self.hex) {
                    self.set_color(Some(c));
                }
            }
            if !self.hex_ok() {
                ui.colored_label(
                    ui.visuals().error_fg_color,
                    "#RRGGBB 형식의 6자리만 저장됩니다",
                );
            }
        });
        ui.add_space(8.);
        ui::caption(ui, "그룹 제목");
        let max = style::text_for_row(view.look.row).clamp(10., 22.);
        let mut own_size = self.draft.title_size.is_some();
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut own_size, "제목 크기 직접 지정");
            if own_size {
                let mut size = self
                    .draft
                    .title_size
                    .unwrap_or(view.look.group.title.size)
                    .clamp(10., max);
                ui.add(
                    egui::Slider::new(&mut size, 10.0..=max)
                        .step_by(0.5)
                        .suffix("pt"),
                );
                self.draft.title_size = Some(size);
            } else {
                self.draft.title_size = None;
            }
        });
        if own_size && max < 22. {
            ui::hint(
                ui,
                format!(
                    "행 높이 {}pt에서는 {max}pt까지 잘리지 않습니다 · 더 크게 하려면 보기 설정에서 행 높이를 높이세요",
                    view.look.row
                ),
            );
        }
        let mut weight = self.draft.bold;
        ui.horizontal_wrapped(|ui| {
            ui.label("굵기");
            ui.radio_value(&mut weight, None, "보기 기본");
            ui.radio_value(&mut weight, Some(false), "보통");
            ui.radio_value(&mut weight, Some(true), "굵게");
        });
        self.draft.bold = weight;
        if !self.project && view.descendants > 0 {
            ui.add_space(4.);
            ui.checkbox(
                &mut self.subtree,
                format!("하위 폴더 {}개에도 같은 색 설정 적용", view.descendants),
            );
        }
        ui.add_space(8.);
        ui::caption(ui, "미리보기");
        let shown = match self.choice() {
            ColorChoice::Inherit => view.inherited,
            _ => self.color(),
        };
        let (rect, _) = ui.allocate_exact_size(
            Vec2::new(ui.available_width(), view.look.row),
            Sense::hover(),
        );
        style::paint_group(
            ui,
            rect,
            &GroupRow {
                selected: false,
                hovered: false,
                open: Some(true),
                icon: Icon::Folder,
                title: view.name,
                count: Some(if self.project { "2/5" } else { "3" }),
                reserve: 0.,
            },
            &view.look.group_for(shown, Some(&self.draft)),
        );
        ui.add_space(10.);
        let hex_ok = self.hex_ok();
        ui.horizontal(|ui| {
            if icons::icon_button(
                ui,
                Icon::Restore2,
                "기본값 복원 — 이 그룹의 개별 색과 글꼴 설정을 지웁니다 (적용해야 저장)",
            )
            .clicked()
            {
                self.draft = GroupStyle {
                    other: std::mem::take(&mut self.draft.other),
                    ..Default::default()
                };
                self.color = None;
                self.hex.clear();
                self.subtree = false;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let apply = ui
                    .add_enabled_ui(hex_ok, |ui| {
                        icons::icon_button(ui, Icon::Check, "적용 — 이 색과 글꼴 설정을 저장합니다")
                    })
                    .inner
                    .on_disabled_hover_text("적용 — HEX 값을 #RRGGBB 형식으로 고치세요");
                if apply.clicked() {
                    command = Some(StyleCommand::Apply);
                }
                if icons::icon_button(ui, Icon::Close, "취소 — 바꾸지 않고 닫습니다").clicked()
                {
                    command = Some(StyleCommand::Cancel);
                }
            });
        });
        command
    }
}

/// The 24 palette colors as choices; returns the one clicked.
fn swatches(ui: &mut egui::Ui, id: &str, current: Option<Rgb>) -> Option<Rgb> {
    let mut picked = None;
    ui.push_id(id, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(4.);
            for color in PALETTE {
                let (rect, r) = ui.allocate_exact_size(Vec2::splat(22.), Sense::click());
                let on = current == Some(color);
                let name = format!("색 {}", style::hex(color));
                r.widget_info(|| {
                    egui::WidgetInfo::selected(egui::WidgetType::RadioButton, true, on, &name)
                });
                let fill = style::rgb(color);
                ui.painter().rect_filled(rect.shrink(1.), 5., fill);
                ui.painter().rect_stroke(
                    rect.shrink(1.),
                    5.,
                    Stroke::new(1.0_f32, Color32::from_black_alpha(40)),
                    egui::StrokeKind::Inside,
                );
                if on {
                    icons::paint_icon(
                        ui.painter(),
                        rect.shrink(5.),
                        Icon::Check,
                        style::on_color(fill),
                    );
                }
                if on || r.has_focus() || r.hovered() {
                    ui.painter().rect_stroke(
                        rect.expand(1.),
                        6.,
                        Stroke::new(2.0_f32, ui::accent(ui)),
                        egui::StrokeKind::Inside,
                    );
                }
                if r.on_hover_text(style::hex(color)).clicked() {
                    picked = Some(color);
                }
            }
        });
    });
    picked
}

/// Explicitly giving selected memos their project's color.
pub(super) struct ColorApply {
    pub ids: Vec<usize>,
}

/// What a project color apply would change.
#[derive(Debug, Default, PartialEq)]
pub(super) struct ColorPlan {
    pub changes: Vec<(usize, Color32, Color32)>,
    pub same: usize,
    /// Memos without a project, or in a project without a color.
    pub without: usize,
}

impl App {
    /// Open the color and style dialog of the selected folder (folder view)
    /// or project (project view).
    pub(super) fn revamp_open_style_dialog(&mut self) {
        if self.catalog.view_read_only() {
            self.toast = READ_ONLY.into();
            return;
        }
        let dialog = if self.catalog.tab == FOLDER_TAB {
            let Some(id) = self
                .catalog
                .folder_selected
                .filter(|&f| self.catalog.folders.get(f).is_some_and(|f| !f.deleted))
            else {
                return;
            };
            let draft = self
                .catalog
                .styles
                .folders
                .get(&id)
                .cloned()
                .unwrap_or_default();
            StyleDialog {
                project: false,
                id,
                hex: draft.color.map(style::hex).unwrap_or_default(),
                draft,
                color: None,
                subtree: false,
            }
        } else {
            let Some(ProjectBranch::Project(id)) = self.catalog.project_branch else {
                return;
            };
            if !self.catalog_valid_project(Some(id)) {
                return;
            }
            let color = self.catalog.project_color(id);
            StyleDialog {
                project: true,
                id,
                draft: self
                    .catalog
                    .styles
                    .projects
                    .get(&id)
                    .cloned()
                    .unwrap_or_default(),
                hex: color.map(style::hex).unwrap_or_default(),
                color,
                subtree: false,
            }
        };
        self.catalog.revamp.style_dialog = Some(dialog);
    }

    /// Store a dialog's draft against the folders and projects as they are
    /// now. Memo colors are never touched.
    pub(super) fn revamp_apply_style(&mut self, dialog: &StyleDialog) -> bool {
        if self.catalog.view_read_only() {
            self.toast = READ_ONLY.into();
            return false;
        }
        if dialog.project {
            if !self.catalog_valid_project(Some(dialog.id)) {
                self.toast = "프로젝트가 바뀌어 색상 및 스타일을 적용하지 않았습니다".into();
                return false;
            }
            let mut own = dialog.draft.clone();
            own.color = None;
            own.no_inherit = false;
            self.catalog.set_group_style(true, dialog.id, own);
            if self.catalog.project_color(dialog.id) != dialog.color {
                self.catalog.set_project_color(dialog.id, dialog.color);
            }
        } else {
            if !self
                .catalog
                .folders
                .get(dialog.id)
                .is_some_and(|f| !f.deleted)
            {
                self.toast = "폴더가 삭제되어 색상 및 스타일을 적용하지 않았습니다".into();
                return false;
            }
            self.catalog
                .set_group_style(false, dialog.id, dialog.draft.clone());
            if dialog.subtree {
                let top = Topology::new(&self.catalog.folders);
                for f in top.subtree(dialog.id).into_iter().skip(1) {
                    let mut own = self
                        .catalog
                        .styles
                        .folders
                        .get(&f)
                        .cloned()
                        .unwrap_or_default();
                    own.color = dialog.draft.color;
                    own.no_inherit = dialog.draft.no_inherit;
                    self.catalog.set_group_style(false, f, own);
                }
            }
        }
        self.catalog_changed();
        true
    }

    pub(super) fn revamp_open_color_apply(&mut self, ids: Vec<usize>) {
        if !ids.is_empty() {
            self.catalog.revamp.color_apply = Some(ColorApply { ids });
        }
    }

    /// The memo color changes a project color apply would make now.
    pub(super) fn revamp_color_plan(&self, ids: &[usize]) -> ColorPlan {
        let mut plan = ColorPlan::default();
        for &id in ids {
            if !self.catalog_actionable(id) {
                continue;
            }
            let note = &self.data.notes[id];
            match note
                .project
                .filter(|&p| self.catalog_valid_project(Some(p)))
                .and_then(|p| self.catalog.project_color(p))
            {
                Some(color) if note.color == style::rgb(color) => plan.same += 1,
                Some(color) => plan.changes.push((id, note.color, style::rgb(color))),
                None => plan.without += 1,
            }
        }
        plan
    }

    /// Apply project colors to memos, as one undoable step.
    pub(super) fn revamp_apply_project_colors(&mut self, ids: &[usize]) {
        let plan = self.revamp_color_plan(ids);
        if !plan.changes.is_empty() {
            self.catalog_apply_new(Edit::NoteColors(plan.changes));
        }
    }

    /// The style and color dialogs while they are open.
    pub(super) fn revamp_style_dialogs(&mut self, ctx: &egui::Context) {
        if let Some(mut dialog) = self.catalog.revamp.style_dialog.take() {
            let valid = if dialog.project {
                self.catalog_valid_project(Some(dialog.id))
            } else {
                self.catalog
                    .folders
                    .get(dialog.id)
                    .is_some_and(|f| !f.deleted)
            };
            if valid {
                let (name, inherited, descendants) = if dialog.project {
                    (self.data.projects[dialog.id].clone(), None, 0)
                } else {
                    let top = Topology::new(&self.catalog.folders);
                    (
                        self.catalog.folders[dialog.id].title.clone(),
                        top.parent(dialog.id)
                            .and_then(|p| self.revamp_folder_color(p)),
                        top.subtree(dialog.id).len().saturating_sub(1),
                    )
                };
                let look = self.catalog.revamp.look.clone();
                let view = StyleView {
                    name: &name,
                    look: &look,
                    inherited,
                    descendants,
                };
                let mut open = true;
                let command = ui::dialog(
                    ctx,
                    "catalog_style",
                    if dialog.project {
                        "프로젝트 색상 및 스타일"
                    } else {
                        "폴더 색상 및 스타일"
                    },
                    [460., 600.],
                    true,
                    &mut open,
                    |ui| dialog.ui(ui, &view),
                )
                .flatten()
                .or((!open).then_some(StyleCommand::Cancel));
                match command {
                    None => self.catalog.revamp.style_dialog = Some(dialog),
                    Some(StyleCommand::Apply) => {
                        self.revamp_apply_style(&dialog);
                    }
                    Some(StyleCommand::Cancel) => {}
                }
            }
        }
        if let Some(apply) = self.catalog.revamp.color_apply.take() {
            let plan = self.revamp_color_plan(&apply.ids);
            let mut open = true;
            let command = ui::dialog(
                ctx,
                "catalog_color_apply",
                "프로젝트 색 적용",
                [440., 260.],
                true,
                &mut open,
                |ui| color_apply_ui(ui, apply.ids.len(), &plan),
            )
            .flatten()
            .or((!open).then_some(StyleCommand::Cancel));
            match command {
                None => self.catalog.revamp.color_apply = Some(apply),
                Some(StyleCommand::Apply) => self.revamp_apply_project_colors(&apply.ids),
                Some(StyleCommand::Cancel) => {}
            }
        }
    }

    /// 설정 › 보기 설정: fonts, density and color display of the project
    /// and folder views, each kept on its own.
    pub(crate) fn catalog_view_settings(&mut self, ui: &mut egui::Ui) {
        let mut tab = self.catalog.revamp.settings_view.min(FOLDER_TAB);
        ui::segmented(ui, &mut tab, &["프로젝트 보기", "폴더 보기"]);
        self.catalog.revamp.settings_view = tab;
        ui::hint(
            ui,
            "목록의 그룹·메모 행에만 쓰입니다. 메모 본문, 스티커와 다른 화면의 글꼴은 바뀌지 않습니다.",
        );
        let read_only = self.catalog.view_read_only();
        if read_only {
            ui::hint(ui, READ_ONLY);
        }
        ui.add_space(8.);
        let mut view = self.catalog.styles.views[tab].clone();
        let families = ui.fonts(|f| f.families());
        ui.add_enabled_ui(!read_only, |ui| {
            view_editor(ui, &mut view, tab == PROJECT_TAB, &families);
            ui.add_space(8.);
            if icons::icon_button(
                ui,
                Icon::Restore2,
                "기본값 복원 — 이 보기의 글꼴·밀도·색 표시를 처음 값으로 되돌립니다",
            )
            .clicked()
            {
                view = ViewStyle {
                    other: std::mem::take(&mut view.other),
                    ..Default::default()
                };
            }
        });
        if self.catalog.set_view_style(tab, view) {
            self.catalog_changed();
        }
        ui.add_space(10.);
        crate::desktop::settings_group(ui, "미리보기", |ui| {
            let look = self.revamp_resolve_look(ui, tab);
            preview(ui, &look, tab == PROJECT_TAB);
        });
    }
}

fn color_apply_ui(ui: &mut egui::Ui, selected: usize, plan: &ColorPlan) -> Option<StyleCommand> {
    if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
        return Some(StyleCommand::Cancel);
    }
    let changing = plan.changes.len();
    ui.label(
        RichText::new(format!(
            "선택한 메모 {selected}개 중 {changing}개의 메모 색을 각 프로젝트 색으로 바꿉니다."
        ))
        .strong(),
    );
    ui::hint(
        ui,
        format!(
            "이미 같은 색 {}개와, 색이 없는 프로젝트·미분류 메모 {}개는 그대로 둡니다. 실행 취소(Ctrl+Z)로 되돌릴 수 있습니다.",
            plan.same, plan.without
        ),
    );
    ui.add_space(12.);
    let mut command = None;
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        let apply = ui
            .add_enabled_ui(changing > 0, |ui| {
                icons::icon_button(
                    ui,
                    Icon::Check,
                    &format!("적용 — 메모 {changing}개의 색을 바꿉니다"),
                )
            })
            .inner
            .on_disabled_hover_text("적용 — 바꿀 메모가 없습니다");
        if apply.clicked() {
            command = Some(StyleCommand::Apply);
        }
        if icons::icon_button(ui, Icon::Close, "취소 — 메모 색을 바꾸지 않고 닫습니다").clicked()
        {
            command = Some(StyleCommand::Cancel);
        }
    });
    command
}

fn font_row(
    ui: &mut egui::Ui,
    label: &str,
    id: &str,
    font: &mut String,
    size: &mut f32,
    bold: &mut bool,
) {
    ui.horizontal_wrapped(|ui| {
        ui.add_sized([72., 22.], egui::Label::new(label));
        egui::ComboBox::from_id_salt(id)
            .selected_text(if font.is_empty() {
                "기본 글꼴"
            } else {
                font.as_str()
            })
            .width(150.)
            .show_ui(ui, |ui| {
                ui.selectable_value(font, String::new(), "기본 글꼴");
                for name in crate::composer::font_choices() {
                    ui.selectable_value(font, name.to_string(), name);
                }
            });
        ui.add(
            egui::Slider::new(size, 10.0..=22.0)
                .step_by(0.5)
                .suffix("pt"),
        );
        ui.checkbox(bold, "굵게");
    });
}

fn text_color_row(ui: &mut egui::Ui, label: &str, id: &str, value: &mut Option<Rgb>) {
    let mut auto = value.is_none();
    ui.horizontal_wrapped(|ui| {
        ui.add_sized([72., 22.], egui::Label::new(label));
        ui.radio_value(&mut auto, true, "자동 (테마 대비)");
        ui.radio_value(&mut auto, false, "지정");
    });
    if auto {
        *value = None;
    } else {
        let current = value.get_or_insert(PALETTE[11]);
        if let Some(c) = swatches(ui, id, Some(*current)) {
            *current = c;
        }
    }
}

/// The controls of one view's style. Values out of range are clamped and
/// a row is never lower than its text and icon need.
fn view_editor(
    ui: &mut egui::Ui,
    view: &mut ViewStyle,
    project: bool,
    families: &[egui::FontFamily],
) {
    let before = view.clone();
    crate::desktop::settings_group(ui, "밀도", |ui| {
        let mut preset = (view.preset as usize).min(style::CUSTOM as usize);
        let names: Vec<&str> = style::PRESETS
            .iter()
            .map(|p| p.name)
            .chain(["사용자 지정"])
            .collect();
        if ui::segmented(ui, &mut preset, &names) {
            if preset < style::PRESETS.len() {
                view.apply_preset(preset);
            } else {
                view.preset = style::CUSTOM;
            }
        }
        let s = view.sanitized();
        ui::hint(
            ui,
            format!(
                "행 높이 {}pt · 그룹 제목 {}pt · 메모 제목 {}pt",
                s.row_height, s.group_size, s.memo_size
            ),
        );
    });
    ui.add_space(8.);
    crate::desktop::settings_group(ui, "글꼴", |ui| {
        font_row(
            ui,
            "그룹 제목",
            "view_group_font",
            &mut view.group_font,
            &mut view.group_size,
            &mut view.group_bold,
        );
        font_row(
            ui,
            "메모 제목",
            "view_memo_font",
            &mut view.memo_font,
            &mut view.memo_size,
            &mut view.memo_bold,
        );
        ui.horizontal(|ui| {
            ui.add_sized([72., 22.], egui::Label::new("보조 글자"));
            ui.add(
                egui::Slider::new(&mut view.meta_size, 9.0..=18.0)
                    .step_by(0.5)
                    .suffix("pt"),
            );
        });
        for name in [&view.group_font, &view.memo_font] {
            if !name.is_empty() && !families.contains(&egui::FontFamily::Name(name.as_str().into()))
            {
                ui::hint(
                    ui,
                    format!("‘{name}’ 글꼴이 설치되어 있지 않아 기본 글꼴로 표시합니다"),
                );
            }
        }
    });
    ui.add_space(8.);
    crate::desktop::settings_group(ui, "행과 아이콘", |ui| {
        let min = view.sanitized().min_row();
        let rows: [(&str, &mut f32, std::ops::RangeInclusive<f32>); 4] = [
            ("행 높이", &mut view.row_height, min..=56.0),
            ("행 간격", &mut view.row_gap, 0.0..=8.0),
            ("들여쓰기", &mut view.indent, 8.0..=28.0),
            ("아이콘", &mut view.icon_size, 12.0..=24.0),
        ];
        for (label, value, range) in rows {
            ui.horizontal(|ui| {
                ui.add_sized([72., 22.], egui::Label::new(label));
                ui.add(egui::Slider::new(value, range).step_by(1.).suffix("pt"));
            });
        }
    });
    ui.add_space(8.);
    crate::desktop::settings_group(ui, "색 표시", |ui| {
        let mut mode = (view.color_mode as usize).min(style::ColorMode::LABELS.len() - 1);
        let default = format!(
            "기본 ({})",
            if project {
                "왼쪽 막대"
            } else {
                "아이콘"
            }
        );
        let label = |k: usize| -> String {
            if k == 0 {
                default.clone()
            } else {
                style::ColorMode::LABELS[k].to_string()
            }
        };
        ui.horizontal(|ui| {
            ui.add_sized([72., 22.], egui::Label::new("표시 방식"));
            egui::ComboBox::from_id_salt("view_color_mode")
                .selected_text(label(mode))
                .width(150.)
                .show_ui(ui, |ui| {
                    for k in 0..style::ColorMode::LABELS.len() {
                        ui.selectable_value(&mut mode, k, label(k));
                    }
                });
        });
        view.color_mode = mode as u8;
        text_color_row(ui, "그룹 글자", "view_group_text", &mut view.group_text);
        text_color_row(ui, "메모 글자", "view_memo_text", &mut view.memo_text);
        ui::hint(
            ui,
            "글자 색은 배경과의 대비가 부족하면 읽을 수 있게 보정해 표시합니다.",
        );
    });
    ui.add_space(8.);
    crate::desktop::settings_group(ui, "표시 항목", |ui| {
        ui::toggle_row(
            ui,
            &mut view.counts,
            "개수",
            "그룹 옆에 메모 수를 표시합니다",
        );
        if project {
            ui::toggle_row(
                ui,
                &mut view.progress,
                "진행률",
                "프로젝트 옆에 완료/전체를 표시합니다",
            );
        }
        ui::toggle_row(
            ui,
            &mut view.dividers,
            "구분선",
            "최상위 그룹 사이에 선을 긋습니다",
        );
        if project {
            ui::toggle_row(
                ui,
                &mut view.project_color_new_memos,
                "새 메모에 프로젝트 색",
                "색이 지정된 프로젝트에서 ‘새 메모’로 만든 메모가 그 색을 가집니다. 기존 메모는 바뀌지 않습니다",
            );
        }
    });
    if *view != before {
        let sizes_changed = (
            view.group_size,
            view.memo_size,
            view.meta_size,
            view.row_height,
            view.row_gap,
            view.indent,
            view.icon_size,
        ) != (
            before.group_size,
            before.memo_size,
            before.meta_size,
            before.row_height,
            before.row_gap,
            before.indent,
            before.icon_size,
        );
        if sizes_changed && view.preset == before.preset {
            view.preset = view.matching_preset();
        }
        *view = view.sanitized();
    }
}

/// Sample rows drawn with `look`.
fn preview(ui: &mut egui::Ui, look: &Look, project: bool) {
    let rows: [(usize, &str, Option<Rgb>, &str); 2] = if project {
        [
            (0, "예시 프로젝트", Some(PALETTE[10]), "2/5"),
            (1, "하위 폴더", Some(PALETTE[10]), "3"),
        ]
    } else {
        [
            (0, "업무", Some(PALETTE[7]), "4"),
            (
                1,
                "아주 긴 폴더 이름은 개수 앞에서 줄임표로 끝납니다",
                None,
                "12",
            ),
        ]
    };
    ui.spacing_mut().item_spacing.y = look.gap;
    for (depth, title, color, count) in rows {
        ui.horizontal(|ui| {
            ui.add_space(depth as f32 * look.indent);
            let (rect, _) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), look.row), Sense::hover());
            style::paint_group(
                ui,
                rect,
                &GroupRow {
                    selected: false,
                    hovered: false,
                    open: Some(true),
                    icon: Icon::Folder,
                    title,
                    count: look.view.counts.then_some(count),
                    reserve: 0.,
                },
                &look.group_for(color, None),
            );
        });
    }
    for (k, title) in [
        "회의 메모",
        "긴 메모 제목도 행을 넘지 않고 끝을 줄여 표시합니다",
    ]
    .into_iter()
    .enumerate()
    {
        ui.horizontal(|ui| {
            ui.add_space(2. * look.indent);
            ui::list_row_with(
                ui,
                ui.id().with(("view_preview_memo", k)),
                false,
                Some(PALETTE_PREVIEW[k]),
                title,
                "12.20",
                look.row,
                &look.memo,
            );
        });
    }
}

const PALETTE_PREVIEW: [Color32; 2] = [
    Color32::from_rgb(0xFB, 0xCB, 0x77),
    Color32::from_rgb(0x72, 0xC7, 0xA5),
];

#[cfg(test)]
pub(super) mod tests {
    use super::super::projects::ProjectLocation;
    use super::super::render::{branch_color, folder_colors};
    use super::*;
    use std::cell::RefCell;

    fn today() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 20).unwrap()
    }

    fn folder(title: &str, parent: Option<usize>) -> Folder {
        Folder {
            title: title.into(),
            parent,
            open: true,
            deleted: false,
        }
    }

    /// Synthetic data only. Folders A/{B/{B1},C}, D with memo n in folder n
    /// (0..=4); memo 5 unfiled. Projects 알파 (0) with folder 0, 베타 (1):
    /// memos 0, 1 in 알파 (1 in its folder), 2 in 베타, 3 none.
    pub(crate) fn app() -> App {
        let mut app = App::sample(today());
        app.data.notes = (0..6)
            .map(|id| {
                let mut note = Note::new(&format!("메모 {id}"), Some(today()), id);
                note.created = today().and_hms_opt(12, 0, 0).unwrap();
                note
            })
            .collect::<Vec<_>>()
            .into();
        app.data.projects = vec!["알파".into(), "베타".into()];
        app.extra.hidden_projects.clear();
        app.extra.deleted_projects.clear();
        app.catalog.folders = vec![
            folder("A", None),
            folder("B", Some(0)),
            folder("B1", Some(1)),
            folder("C", Some(0)),
            folder("D", None),
        ];
        for id in 0..5 {
            app.catalog.assignments.insert(id, id);
        }
        app.catalog.project_folders = vec![ProjectFolder {
            project: 0,
            parent: None,
            title: "알파 하위".into(),
        }];
        app.place_project_note(0, ProjectLocation::root(Some(0)));
        app.place_project_note(
            1,
            ProjectLocation {
                project: Some(0),
                folder: Some(0),
            },
        );
        app.place_project_note(2, ProjectLocation::root(Some(1)));
        app.catalog.tab = FOLDER_TAB;
        app
    }

    /// Everything about memos that styles must never change.
    fn memo_state(app: &App) -> Vec<(Color32, Option<usize>, Option<usize>, bool)> {
        app.data
            .notes
            .iter()
            .map(|n| (n.color, n.project, n.folder, n.done))
            .collect()
    }

    pub(crate) fn frame(app: &mut App, ctx: &egui::Context, width: f32) -> egui::FullOutput {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    Vec2::new(width, 800.),
                )),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| app.catalog_ui(ui));
            },
        )
    }

    fn flatten<'a>(shape: &'a egui::Shape, out: &mut Vec<&'a egui::Shape>) {
        match shape {
            egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| flatten(s, out)),
            other => out.push(other),
        }
    }

    pub(crate) fn shapes(out: &egui::FullOutput) -> Vec<&egui::Shape> {
        let mut all = Vec::new();
        for clipped in &out.shapes {
            flatten(&clipped.shape, &mut all);
        }
        all
    }

    fn filled(out: &egui::FullOutput, color: Color32) -> usize {
        shapes(out)
            .into_iter()
            .filter(|s| matches!(s, egui::Shape::Rect(r) if r.fill == color))
            .count()
    }

    /// (visible text, rectangle) of every text drawn.
    pub(crate) fn texts(out: &egui::FullOutput) -> Vec<(String, egui::Rect)> {
        shapes(out)
            .into_iter()
            .filter_map(|s| match s {
                egui::Shape::Text(t) => Some((
                    t.galley
                        .rows
                        .iter()
                        .flat_map(|row| row.glyphs.iter().map(|g| g.chr))
                        .collect(),
                    t.galley.rect.translate(t.pos.to_vec2()),
                )),
                _ => None,
            })
            .collect()
    }

    fn open_dialog(app: &mut App) -> StyleDialog {
        app.revamp_open_style_dialog();
        app.catalog
            .revamp
            .style_dialog
            .take()
            .expect("the dialog opens")
    }

    #[test]
    fn v01_project_colors_set_change_and_reset_only_touch_that_project() {
        let mut app = app();
        app.catalog.tab = PROJECT_TAB;
        app.catalog
            .project_expanded
            .extend([ProjectBranch::Project(0), ProjectBranch::Project(1)]);
        let ctx = egui::Context::default();
        let memos = memo_state(&app);
        let (red, blue) = (PALETTE[0], PALETTE[11]);
        for color in [Some(red), Some(blue), None] {
            app.catalog.project_branch = Some(ProjectBranch::Project(0));
            let mut dialog = open_dialog(&mut app);
            assert!(dialog.project);
            dialog.color = color;
            assert!(app.revamp_apply_style(&dialog));
            assert_eq!(app.catalog.project_color(0), color);
            assert_eq!(app.catalog.project_color(1), None, "other project");
            assert_eq!(
                app.revamp_branch_color(ProjectBranch::Folder(0)),
                color,
                "a project's folders take its color"
            );
            assert_eq!(app.revamp_branch_color(ProjectBranch::Unfiled), None);
            frame(&mut app, &ctx, 1100.);
            let out = frame(&mut app, &ctx, 1100.);
            // The view default is a left bar: the project row and its folder.
            if let Some(c) = color {
                assert_eq!(filled(&out, style::rgb(c)), 2, "{c:?}");
            }
            for other in [red, blue].into_iter().filter(|&c| Some(c) != color) {
                assert_eq!(filled(&out, style::rgb(other)), 0, "{other:?} is gone");
            }
            assert_eq!(memo_state(&app), memos, "memo colors untouched");
        }
        assert_eq!(app.catalog.view_record(), None, "reset leaves nothing");
    }

    #[test]
    fn v02_new_memos_take_a_set_project_color_and_explicit_apply_is_undoable() {
        let mut app = app();
        app.catalog.tab = PROJECT_TAB;
        let red = PALETTE[0];
        app.catalog.set_project_color(0, Some(red));
        let memos = memo_state(&app);
        let mut made = Vec::new();
        for (branch, expect_project_color) in [
            (ProjectBranch::Project(0), true),
            (ProjectBranch::Folder(0), true),
            (ProjectBranch::Project(1), false),
        ] {
            app.catalog.project_branch = Some(branch);
            let id = app.revamp_new_project_memo();
            let expected = if expect_project_color {
                style::rgb(red)
            } else {
                Note::new("", None, id).color
            };
            assert_eq!(app.data.notes[id].color, expected, "{branch:?}");
            made.push(id);
        }
        assert_eq!(app.data.notes[made[1]].project, Some(0));
        let mut view = app.catalog.styles.views[PROJECT_TAB].clone();
        view.project_color_new_memos = false;
        assert!(app.catalog.set_view_style(PROJECT_TAB, view));
        app.catalog.project_branch = Some(ProjectBranch::Project(0));
        let off = app.revamp_new_project_memo();
        assert_eq!(app.data.notes[off].color, Note::new("", None, off).color);
        assert_eq!(
            memo_state(&app)[..memos.len()],
            memos[..],
            "existing memos keep their colors"
        );

        // Explicit apply: only memos of a colored project change, after the
        // dialog says how many, and one undo restores them.
        let ids = vec![0, 1, 2, 3];
        let plan = app.revamp_color_plan(&ids);
        assert_eq!(plan.changes.iter().map(|c| c.0).collect::<Vec<_>>(), [0, 1]);
        assert_eq!((plan.same, plan.without), (0, 2));
        app.revamp_open_color_apply(ids.clone());
        let ctx = egui::Context::default();
        frame(&mut app, &ctx, 1100.);
        let out = frame(&mut app, &ctx, 1100.);
        assert!(texts(&out)
            .iter()
            .any(|(t, _)| t.contains("선택한 메모 4개 중 2개의 메모 색을")));
        assert!(app.catalog_modal_open());
        app.catalog.revamp.color_apply = None;
        app.revamp_apply_project_colors(&ids);
        assert_eq!(app.data.notes[0].color, style::rgb(red));
        assert_eq!(app.data.notes[1].color, style::rgb(red));
        assert_eq!(app.data.notes[2].color, memos[2].0, "베타 has no color");
        app.catalog_history(false);
        assert_eq!(memo_state(&app)[..memos.len()], memos[..], "undone");
        app.catalog_history(true);
        assert_eq!(app.data.notes[0].color, style::rgb(red), "redone");
        // A memo recolored meanwhile refuses a stale undo.
        app.data.notes[0].color = Color32::BLACK;
        app.catalog_history(false);
        assert_eq!(app.data.notes[0].color, Color32::BLACK);
    }

    #[test]
    fn v03_folder_colors_inherit_by_priority_and_never_change_memos() {
        let mut app = app();
        let memos = memo_state(&app);
        let wiki_folders = app.extra.folders.len();
        let (red, blue, green) = (PALETTE[0], PALETTE[11], PALETTE[7]);
        let colors = |app: &App| {
            folder_colors(
                &Topology::new(&app.catalog.folders),
                &app.catalog.styles.folders,
            )
        };
        let set = |app: &mut App, f: usize, edit: &dyn Fn(&mut StyleDialog)| {
            app.catalog.folder_selected = Some(f);
            let mut dialog = open_dialog(app);
            edit(&mut dialog);
            assert!(app.revamp_apply_style(&dialog));
        };
        set(&mut app, 0, &|d| d.set_choice(ColorChoice::Own, None));
        set(&mut app, 0, &|d| d.set_color(Some(red)));
        assert_eq!(
            colors(&app),
            [Some(red), Some(red), Some(red), Some(red), None]
        );
        set(&mut app, 1, &|d| d.set_color(Some(blue)));
        assert_eq!(
            colors(&app),
            [Some(red), Some(blue), Some(blue), Some(red), None]
        );
        set(&mut app, 2, &|d| d.set_choice(ColorChoice::None, None));
        assert_eq!(colors(&app)[2], None, "B1 opts out");
        set(&mut app, 1, &|d| d.set_choice(ColorChoice::Inherit, None));
        assert_eq!(colors(&app)[..3], [Some(red), Some(red), None]);
        set(&mut app, 2, &|d| d.set_choice(ColorChoice::Inherit, None));
        assert_eq!(colors(&app)[2], Some(red), "follows again");
        // Batch: A's subfolders take A's setting as their own.
        set(&mut app, 0, &|d| {
            d.set_color(Some(green));
            d.subtree = true;
        });
        assert!((1..4).all(|f| app.catalog.styles.folders[&f].color == Some(green)));
        set(&mut app, 0, &|d| d.set_choice(ColorChoice::Inherit, None));
        assert_eq!(
            colors(&app),
            [None, Some(green), Some(green), Some(green), None]
        );
        // The drawn rows use the same colors.
        let ctx = egui::Context::default();
        frame(&mut app, &ctx, 1100.);
        assert_eq!(app.revamp_folder_color(2), Some(green));
        assert_eq!(app.revamp_folder_color(4), None);
        // Removing a folder removes its style; restoring cannot revive it.
        app.catalog.remove_folder(3);
        assert!(!app.catalog.styles.folders.contains_key(&3));
        assert_eq!(
            memo_state(&app),
            memos,
            "Note.color/project/wiki folder untouched"
        );
        assert_eq!(app.extra.folders.len(), wiki_folders);
        assert!(app.catalog.styles.project_colors.is_empty());
    }

    #[test]
    fn v04_each_view_keeps_its_own_fonts_and_density_across_a_restart() {
        let mut app = app();
        let body = (app.desktop.font.clone(), app.desktop.font_size);
        let mut project = ViewStyle::default();
        project.apply_preset(0);
        project.group_font = "굴림".into();
        project.group_bold = true;
        let mut folders = ViewStyle::default();
        folders.apply_preset(3);
        folders.memo_bold = true;
        folders.color_mode = 4;
        folders.dividers = true;
        assert!(app.catalog.set_view_style(PROJECT_TAB, project.clone()));
        assert!(app.catalog.set_view_style(FOLDER_TAB, folders.clone()));
        let ctx = egui::Context::default();
        let body_style = ctx.style().text_styles.clone();
        frame(&mut app, &ctx, 1100.);
        assert_eq!(app.catalog.revamp.look.row, 40.);
        app.catalog.tab = PROJECT_TAB;
        frame(&mut app, &ctx, 1100.);
        assert_eq!(app.catalog.revamp.look.row, 22.);
        assert_eq!(ctx.style().text_styles, body_style, "global text styles");
        let saved = app.snapshot(&std::env::temp_dir());
        let text = serde_json::to_string(&saved).unwrap();
        let read: crate::storage::Saved = serde_json::from_str(&text).unwrap();
        let mut restored = App::sample(today());
        restored.restore(&read);
        assert_eq!(restored.catalog.styles.views[PROJECT_TAB], project);
        assert_eq!(restored.catalog.styles.views[FOLDER_TAB], folders);
        assert_eq!((app.desktop.font.clone(), app.desktop.font_size), body);
        let record = restored.catalog.view_record().unwrap();
        assert!(record.get("project_view").is_some() && record.get("folder_view").is_some());
        assert_eq!(
            record,
            app.catalog.view_record().unwrap(),
            "stable on resave"
        );
    }

    #[test]
    fn v05_long_titles_scales_and_missing_fonts_stay_inside_their_rows() {
        let korean = "아주 긴 한국어 폴더 이름은 행 끝을 넘기지 않고 개수 앞에서 줄임표로 끝나야 합니다 정말로 깁니다";
        let english =
            "A remarkably long English folder title that must end in an ellipsis before the count";
        for ppp in [1.0, 1.25, 1.5, 2.0] {
            for preset in 0..4 {
                let ctx = egui::Context::default();
                ctx.set_pixels_per_point(ppp);
                let mut app = app();
                app.catalog.folders[0].title = korean.into();
                app.catalog.folders[1].title = english.into();
                let mut view = ViewStyle::default();
                view.apply_preset(preset);
                view.group_font = "설치되지 않은 글꼴".into();
                view.memo_font = "Missing Font".into();
                view.group_bold = true;
                assert!(app.catalog.set_view_style(FOLDER_TAB, view));
                frame(&mut app, &ctx, 900.);
                let out = frame(&mut app, &ctx, 900.);
                let look = app.catalog.revamp.look.clone();
                let body = egui::TextStyle::Body.resolve(&ctx.style()).family;
                assert_eq!(look.memo.title.family, body, "missing font falls back");
                let shown = texts(&out);
                let find = |start: &str| {
                    shown
                        .iter()
                        .find(|(t, _)| t.starts_with(start))
                        .unwrap_or_else(|| panic!("{start} at {ppp}/{preset}"))
                        .clone()
                };
                let (a, a_rect) = find("아주 긴");
                let (b, b_rect) = find("A remarkably");
                for (text, rect) in [(&a, a_rect), (&b, b_rect)] {
                    assert!(text.ends_with('…'), "{text} at {ppp}/{preset}");
                    assert!(rect.height() <= look.row + 0.5, "{ppp}/{preset}");
                    assert!(rect.right() <= 900. / 2., "stays in the folder column");
                }
                // A, its memo, then B: show_rows steps by row height + gap.
                let step = b_rect.center().y - a_rect.center().y;
                assert!(
                    (step - 2. * (look.row + look.gap)).abs() <= 1.,
                    "{step} vs {} at {ppp}/{preset}",
                    look.row + look.gap
                );
            }
        }
    }

    #[test]
    fn v06_old_and_broken_style_records_load_safely_and_are_kept() {
        let mut app = app();
        let memos = memo_state(&app);
        let ctx = egui::Context::default();
        app.catalog.load_view_record(None, 2);
        assert!(app.catalog.styles.is_default());
        assert_eq!(app.catalog.view_record(), None, "old saves stay as before");
        for raw in [
            serde_json::json!({"schema": 1, "hidden_folders": [], "folder_view": {"row_height": "tall"}}),
            serde_json::json!({"schema": 1, "hidden_folders": [], "project_colors": [[0, [300, 0, 0]]]}),
            serde_json::json!({"schema": 1, "hidden_folders": [], "folder_styles": {"x": 1}}),
        ] {
            app.catalog.load_view_record(Some(&raw), 2);
            assert!(app.catalog.styles.is_default(), "{raw}");
            assert_eq!(app.catalog.view_record(), Some(raw.clone()), "kept as is");
            frame(&mut app, &ctx, 1000.);
        }
        let raw = serde_json::json!({
            "schema": 1, "hidden_folders": [],
            "folder_view": {
                "group_size": 999.0, "memo_size": -3.0, "row_height": 5.0, "row_gap": 40.0,
                "indent": 1000.0, "icon_size": 0.0, "color_mode": 200, "preset": 77,
                "group_font": "없는 글꼴", "future": true
            },
            "folder_styles": [[0, {"title_size": 500.0, "color": [1, 2, 3]}], [99, {"color": [1, 1, 1]}]],
            "project_colors": [[0, [229, 115, 115]], [7, [1, 2, 3]]]
        });
        app.catalog.load_view_record(Some(&raw), 2);
        let view = app.catalog.styles.views[FOLDER_TAB].sanitized();
        assert_eq!((view.group_size, view.memo_size), (22., 10.));
        assert_eq!((view.row_gap, view.indent, view.icon_size), (8., 28., 12.));
        assert!(view.row_height >= view.min_row() && view.row_height <= 56.);
        assert_eq!((view.preset, view.color_mode), (style::CUSTOM, 0));
        assert_eq!(
            app.catalog
                .styles
                .folders
                .keys()
                .copied()
                .collect::<Vec<_>>(),
            [0]
        );
        assert_eq!(
            app.catalog
                .styles
                .project_colors
                .keys()
                .copied()
                .collect::<Vec<_>>(),
            [0]
        );
        frame(&mut app, &ctx, 1000.);
        let look = app.catalog.revamp.look.clone();
        let group = look.group_for(None, app.catalog.styles.folders.get(&0));
        assert!(
            group.title.size <= style::text_for_row(look.row),
            "never cut"
        );
        let record = app.catalog.view_record().unwrap();
        assert_eq!(record["folder_view"]["future"], true, "later fields kept");
        assert_eq!(memo_state(&app), memos);
    }

    fn press(pos: egui::Pos2) -> Vec<egui::Event> {
        [true, false]
            .into_iter()
            .map(|pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            })
            .collect()
    }

    fn settings_frame(
        app: &mut App,
        ctx: &egui::Context,
        events: Vec<egui::Event>,
    ) -> egui::FullOutput {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    Vec2::new(900., 2400.),
                )),
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| app.ppt_settings(ui));
            },
        )
    }

    #[test]
    fn v04_the_settings_page_edits_one_view_and_restores_its_defaults() {
        let mut app = app();
        // The toolbar gear opens 설정 › 보기 설정 on the current view.
        app.revamp_tool(super::super::render::Tool::Settings);
        assert!(app.settings);
        assert_eq!(app.desktop.settings_tab, SETTINGS_TAB);
        assert_eq!(app.catalog.revamp.settings_view, FOLDER_TAB);
        let ctx = egui::Context::default();
        settings_frame(&mut app, &ctx, Vec::new());
        let out = settings_frame(&mut app, &ctx, Vec::new());
        let shown = texts(&out);
        let at = |text: &str| {
            shown
                .iter()
                .find(|(t, _)| t == text)
                .unwrap_or_else(|| panic!("‘{text}’ is shown"))
                .1
                .center()
        };
        at("정보");
        assert!(at("보기 설정").x < at("정보").x, "before 정보");
        let slim = at("초슬림");
        settings_frame(&mut app, &ctx, vec![egui::Event::PointerMoved(slim)]);
        settings_frame(&mut app, &ctx, press(slim));
        assert_eq!(app.catalog.styles.views[FOLDER_TAB].preset, 0);
        assert_eq!(app.catalog.styles.views[FOLDER_TAB].row_height, 22.);
        assert_eq!(
            app.catalog.styles.views[PROJECT_TAB],
            ViewStyle::default(),
            "the other view keeps its own"
        );
        ctx.enable_accesskit();
        settings_frame(&mut app, &ctx, Vec::new());
        let out = settings_frame(&mut app, &ctx, Vec::new());
        let reset = out
            .platform_output
            .accesskit_update
            .as_ref()
            .unwrap()
            .nodes
            .iter()
            .find(|(_, n)| {
                n.label()
                    .is_some_and(|l| l.starts_with("기본값 복원 — 이 보기의"))
            })
            .and_then(|(_, n)| n.bounds())
            .expect("an icon reset");
        let center = egui::pos2(
            ((reset.x0 + reset.x1) / 2.) as f32,
            ((reset.y0 + reset.y1) / 2.) as f32,
        );
        settings_frame(&mut app, &ctx, vec![egui::Event::PointerMoved(center)]);
        settings_frame(&mut app, &ctx, press(center));
        assert_eq!(app.catalog.styles.views[FOLDER_TAB], ViewStyle::default());
        assert_eq!(app.catalog.view_record(), None);
    }

    /// A host's own project color store, seen by two displays (the main
    /// window and a detached project list) with their own view states.
    struct HostColors(RefCell<BTreeMap<usize, Rgb>>);

    impl ProjectColors for HostColors {
        fn project_color(&self, id: usize) -> Option<Rgb> {
            self.0.borrow().get(&id).copied()
        }
    }

    impl ProjectColorCommands for HostColors {
        fn set_project_color(&mut self, id: usize, color: Option<Rgb>) -> Option<Rgb> {
            let mut map = self.0.borrow_mut();
            match color {
                Some(c) => map.insert(id, c),
                None => map.remove(&id),
            }
        }
    }

    #[test]
    fn v10_one_host_color_source_updates_both_displays_with_their_own_view_state() {
        let app = app();
        let mut host = HostColors(RefCell::new(BTreeMap::from([(0, PALETTE[3])])));
        let main = ViewStyle {
            color_mode: 2,
            ..Default::default()
        };
        let mut detached = ViewStyle::default();
        detached.apply_preset(0);
        detached.color_mode = 4;
        let draw = |host: &HostColors, view: &ViewStyle| {
            let look = Look {
                view: view.sanitized(),
                ..Default::default()
            };
            let color = branch_color(host, &app.catalog.project_folders, ProjectBranch::Folder(0));
            (look.group_for(color, None).color, view.color_mode)
        };
        assert_eq!(draw(&host, &main), (Some(style::rgb(PALETTE[3])), 2));
        assert_eq!(draw(&host, &detached), (Some(style::rgb(PALETTE[3])), 4));
        assert_eq!(
            host.set_project_color(0, Some(PALETTE[12])),
            Some(PALETTE[3])
        );
        for view in [&main, &detached] {
            assert_eq!(
                draw(&host, view).0,
                Some(style::rgb(PALETTE[12])),
                "both redraw"
            );
        }
        assert_ne!(main, detached, "view states stay separate");
        assert!(
            app.catalog.styles.project_colors.is_empty(),
            "one source: the host's"
        );
        host.set_project_color(0, None);
        assert_eq!(draw(&host, &main).0, None, "no color: the theme's");
    }
}
