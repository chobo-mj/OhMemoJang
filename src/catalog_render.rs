//! What the development project and folder views draw with: the look
//! resolved from the view styles once a frame, inherited folder colors,
//! styled group rows, and the icon toolbar with its More menu.
use super::index::Index;
use super::projects::ProjectLocation;
use super::style::{self, ColorMode, GroupLook, GroupRow, GroupStyle, ProjectColors, Rgb};
use super::visibility::Topology;
use super::*;
use crate::icons::{self, Icon};
use std::rc::Rc;

/// One view's fonts, density and color display, resolved for drawing.
#[derive(Clone)]
pub(super) struct Look {
    pub view: style::ViewStyle,
    /// The group row look without a color.
    pub group: GroupLook,
    /// The group title in the weight the view does not use, for groups
    /// whose own style chooses the other weight.
    pub group_other_weight: (egui::FontId, bool),
    pub memo: ui::RowText,
    pub row: f32,
    pub gap: f32,
    pub indent: f32,
}

impl Default for Look {
    fn default() -> Self {
        let view = style::ViewStyle::default();
        let group = GroupLook {
            title: egui::FontId::proportional(view.group_size),
            faux_bold: false,
            count: egui::FontId::proportional(view.meta_size),
            icon: view.icon_size,
            mode: ColorMode::Icon,
            color: None,
            text: None,
        };
        Self {
            group_other_weight: (group.title.clone(), true),
            memo: ui::RowText {
                title: egui::FontId::proportional(view.memo_size),
                meta: egui::FontId::proportional(view.meta_size),
                faux_bold: false,
                color: None,
            },
            row: view.row_height,
            gap: view.row_gap,
            indent: view.indent,
            group,
            view,
        }
    }
}

impl Look {
    /// The look of one group: its color, and its own title size and weight.
    /// A title size is kept within what the view's row height shows.
    pub(super) fn group_for(&self, color: Option<Rgb>, own: Option<&GroupStyle>) -> GroupLook {
        let mut group = self.group.clone();
        group.color = color.map(style::rgb);
        if let Some(own) = own {
            if own.bold.is_some_and(|bold| bold != self.view.group_bold) {
                (group.title, group.faux_bold) = self.group_other_weight.clone();
            }
            if let Some(size) = own.title_size.filter(|s| s.is_finite()) {
                group.title.size = size.clamp(10., style::text_for_row(self.row).clamp(10., 22.));
            }
        }
        group
    }
}

/// A font of the list: the named one if it is installed, else the UI font.
/// Bold uses the "<name> Bold" face when there is one; otherwise the text is
/// drawn twice, slightly offset (returned `true`).
fn row_font(
    ui: &egui::Ui,
    families: &[egui::FontFamily],
    name: &str,
    size: f32,
    bold: bool,
    ui_font: &str,
) -> (egui::FontId, bool) {
    let has = |n: &str| families.contains(&egui::FontFamily::Name(n.into()));
    let chosen = if name.is_empty() {
        None
    } else if has(name) {
        Some(name)
    } else {
        // Not installed: the UI font, and the settings page says so.
        None
    };
    if bold {
        let face = format!("{} Bold", chosen.unwrap_or(ui_font));
        if has(&face) {
            return (
                egui::FontId::new(size, egui::FontFamily::Name(face.into())),
                false,
            );
        }
    }
    let family = match chosen {
        Some(name) => egui::FontFamily::Name(name.into()),
        None => egui::TextStyle::Body.resolve(ui.style()).family,
    };
    (egui::FontId::new(size, family), bold)
}

/// Each live folder's color: its own, else (unless it opts out) its display
/// parent's. Deleted folders have none.
pub(super) fn folder_colors(
    top: &Topology,
    styles: &BTreeMap<usize, GroupStyle>,
) -> Vec<Option<Rgb>> {
    let mut out = vec![None; top.children.len()];
    for (f, _) in top.preorder() {
        let own = styles.get(&f);
        out[f] = own.and_then(|s| s.color).or_else(|| {
            if own.is_some_and(|s| s.no_inherit) {
                None
            } else {
                top.parent(f).and_then(|p| out[p])
            }
        });
    }
    out
}

/// The color a project branch shows, read from any project color provider
/// (the public map, or a host's store): the project's, also for the folders
/// inside it, which inherit it. Nothing for the unfiled branch.
pub(super) fn branch_color(
    colors: &impl ProjectColors,
    folders: &[ProjectFolder],
    branch: ProjectBranch,
) -> Option<Rgb> {
    let project = match branch {
        ProjectBranch::Project(id) => Some(id),
        ProjectBranch::Folder(id) => folders.get(id).map(|f| f.project),
        ProjectBranch::Unfiled => None,
    }?;
    colors.project_color(project)
}

/// A toolbar command of the project and folder views.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Tool {
    NewMemo,
    NewFolder,
    Top,
    Manual,
    Manage,
    Style,
    Completed,
    Wiki,
    Sort,
    Dates,
    Select,
    Count,
    MoveFolder,
    Project,
    Done,
    Colors,
    Trash,
    Targets,
    Undo,
    Redo,
    Settings,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Button,
    Toggle(bool),
    Menu,
    /// A setting with a text description (stays a checkbox).
    Check(bool),
    /// Text only: the selected count.
    Info,
}

/// One toolbar entry as drawn this frame.
pub(super) struct Spec {
    pub tool: Tool,
    pub icon: Icon,
    /// The command's name, used in the More menu.
    pub name: String,
    /// The tooltip and accessible name: what a click does now.
    pub tip: String,
    pub enabled: bool,
    pub why: &'static str,
    kind: Kind,
}

impl Spec {
    fn new(tool: Tool, icon: Icon, name: impl Into<String>, tip: impl Into<String>) -> Self {
        Self {
            tool,
            icon,
            name: name.into(),
            tip: tip.into(),
            enabled: true,
            why: "",
            kind: Kind::Button,
        }
    }
    fn kind(mut self, kind: Kind) -> Self {
        self.kind = kind;
        self
    }
    fn enabled(mut self, enabled: bool, why: &'static str) -> Self {
        self.enabled = enabled;
        self.why = why;
        self
    }
    fn width(&self, ui: &egui::Ui) -> f32 {
        let text = |text: &str| {
            ui.painter()
                .layout_no_wrap(
                    text.into(),
                    egui::TextStyle::Body.resolve(ui.style()),
                    Color32::WHITE,
                )
                .size()
                .x
        };
        match self.kind {
            Kind::Check(_) => {
                text(&self.name)
                    + ui.spacing().icon_width
                    + ui.spacing().icon_spacing
                    + ui.spacing().button_padding.x * 2.
            }
            Kind::Info => text(&self.name),
            _ => 28.,
        }
    }
}

/// What a toolbar click asks for; carried out after drawing.
pub(super) enum Act {
    Tool(Tool),
    Oldest(bool),
    Batch(BatchAction),
}

pub(super) const TOOL_SPACING: f32 = 4.;

impl App {
    /// The resolved look of a project (`PROJECT_TAB`) or folder view.
    pub(super) fn revamp_resolve_look(&self, ui: &egui::Ui, tab: usize) -> Look {
        let project = tab == PROJECT_TAB;
        let view = self.catalog.styles.views[tab.min(1)].sanitized();
        let families = ui.fonts(|f| f.families());
        let ui_font = self.desktop.font.as_str();
        let (title, faux) = row_font(
            ui,
            &families,
            &view.group_font,
            view.group_size,
            view.group_bold,
            ui_font,
        );
        let other = row_font(
            ui,
            &families,
            &view.group_font,
            view.group_size,
            !view.group_bold,
            ui_font,
        );
        let (memo, memo_faux) = row_font(
            ui,
            &families,
            &view.memo_font,
            view.memo_size,
            view.memo_bold,
            ui_font,
        );
        let meta = egui::FontId::new(
            view.meta_size,
            egui::TextStyle::Body.resolve(ui.style()).family,
        );
        let bg = ui::t(ui).bg;
        Look {
            group: GroupLook {
                title,
                faux_bold: faux,
                count: meta.clone(),
                icon: view.icon_size,
                mode: ColorMode::from_code(view.color_mode, project),
                color: None,
                text: view.group_text.map(style::rgb),
            },
            group_other_weight: other,
            memo: ui::RowText {
                title: memo,
                meta,
                faux_bold: memo_faux,
                color: view.memo_text.map(|c| style::readable(style::rgb(c), bg)),
            },
            row: view.row_height,
            gap: view.row_gap,
            indent: view.indent,
            view,
        }
    }

    /// Recompute the inherited folder colors when folders or styles changed.
    pub(super) fn revamp_refresh_folder_colors(&mut self, index: &Index) {
        let key = crate::lists::key((
            self.catalog.revamp.index_epoch(),
            self.catalog.styles.revision,
        ));
        if self
            .catalog
            .revamp
            .folder_colors
            .as_ref()
            .is_none_or(|(k, _)| *k != key)
        {
            let colors = folder_colors(&index.topology, &self.catalog.styles.folders);
            self.catalog.revamp.folder_colors = Some((key, Rc::new(colors)));
        }
    }

    pub(super) fn revamp_folder_color(&self, f: usize) -> Option<Rgb> {
        self.catalog
            .revamp
            .folder_colors
            .as_ref()
            .and_then(|(_, colors)| colors.get(f).copied().flatten())
    }

    /// The color a project branch shows, from the catalog's own provider.
    pub(super) fn revamp_branch_color(&self, branch: ProjectBranch) -> Option<Rgb> {
        branch_color(&self.catalog, &self.catalog.project_folders, branch)
    }

    /// The folder row of the folder view, drawn with the view's look. Returns
    /// the row, its chevron and whether the row's hide icon was clicked.
    pub(super) fn revamp_folder_row(
        &mut self,
        ui: &mut egui::Ui,
        f: usize,
        selected: bool,
        count: usize,
    ) -> (egui::Response, egui::Rect, bool) {
        let look = self.catalog.revamp.look.clone();
        let (rect, _) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), look.row), Sense::hover());
        let r = ui.interact(
            rect,
            ui.id().with(("folder_row", f)),
            Sense::click_and_drag(),
        );
        // Hide sits on top of the row; it shows while the pointer is
        // anywhere on the row (also over the icon itself) or on focus.
        let show_hide = (r.contains_pointer() || r.has_focus()) && !self.catalog.view_read_only();
        let group = look.group_for(
            self.revamp_folder_color(f),
            self.catalog.styles.folders.get(&f),
        );
        let count_text = (look.view.counts && count > 0).then(|| count.to_string());
        let chevron = style::paint_group(
            ui,
            rect,
            &GroupRow {
                selected,
                hovered: r.hovered(),
                open: Some(self.catalog.folders[f].open),
                icon: Icon::Folder,
                title: &self.catalog.folders[f].title,
                count: count_text.as_deref(),
                reserve: if show_hide { 26. } else { 0. },
            },
            &group,
        );
        let mut hide = false;
        if show_hide {
            let tone = ui::t(ui);
            let side = if look.row < 28. { 20. } else { 22. };
            let hide_rect = egui::Rect::from_center_size(
                egui::pos2(rect.right() - 16., rect.center().y),
                Vec2::splat(side),
            );
            let h = ui.interact(hide_rect, ui.id().with(("folder_hide", f)), Sense::click());
            h.widget_info(|| {
                egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "폴더 숨기기")
            });
            if h.hovered() {
                ui.painter().rect_filled(hide_rect, 5., tone.hover);
            }
            icons::paint_icon(
                ui.painter(),
                hide_rect.shrink(4.),
                Icon::EyeOff,
                if h.hovered() { tone.ink } else { tone.muted },
            );
            if h.on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text("폴더 숨기기 — 하위 폴더도 이 보기에서만 숨깁니다 (삭제 아님)")
                .clicked()
            {
                hide = true;
            }
        }
        (r, chevron, hide)
    }

    /// A group row of the styled views (project branches, the unfiled row,
    /// status and date groups). Returns the row and whether its chevron was
    /// clicked.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn revamp_group_row(
        &self,
        ui: &mut egui::Ui,
        id: egui::Id,
        selected: bool,
        open: Option<bool>,
        icon: Icon,
        title: &str,
        count: Option<String>,
        group: &GroupLook,
    ) -> (egui::Response, bool) {
        let (rect, _) = ui.allocate_exact_size(
            Vec2::new(ui.available_width(), self.catalog.revamp.look.row),
            Sense::hover(),
        );
        let r = ui.interact(rect, id, Sense::click_and_drag());
        let chevron = style::paint_group(
            ui,
            rect,
            &GroupRow {
                selected,
                hovered: r.hovered(),
                open,
                icon,
                title,
                count: count.as_deref(),
                reserve: 0.,
            },
            group,
        );
        r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, title));
        let toggled = open.is_some()
            && r.clicked()
            && r.interact_pointer_pos()
                .is_some_and(|p| chevron.expand(4.).contains(p));
        (r, toggled)
    }

    /// The location the project view creates in: the selected branch.
    pub(super) fn revamp_project_target(&self) -> Option<ProjectLocation> {
        self.catalog
            .project_branch
            .and_then(|branch| self.project_branch_location(branch))
            .filter(|&location| self.valid_project_location(location))
    }

    /// The toolbar entries of the current view, in order.
    pub(super) fn revamp_tools(&self) -> Vec<Spec> {
        let folder_view = self.catalog.tab == FOLDER_TAB;
        let options = self.catalog.revamp.options_of(self.catalog.tab);
        let selecting = self.catalog.selection.active;
        let n = self.catalog.selection.items.len();
        let any = n > 0;
        let on_off = |on: bool| if on { "켜짐" } else { "꺼짐" };
        let mut tools = Vec::new();
        if folder_view {
            let parent = self
                .catalog
                .folder_selected
                .and_then(|f| self.catalog.folders.get(f));
            tools.push(Spec::new(
                Tool::NewFolder,
                Icon::FolderPlus,
                if parent.is_some() {
                    "새 하위 폴더"
                } else {
                    "새 폴더"
                },
                match parent {
                    Some(p) => format!("새 하위 폴더 — ‘{}’ 아래에 만듭니다", p.title),
                    None => "새 폴더 — 최상위에 만듭니다".into(),
                },
            ));
            tools.push(
                Spec::new(
                    Tool::Top,
                    Icon::Home,
                    "최상위",
                    "최상위 — 폴더 선택을 풀고 새 폴더를 최상위에 만듭니다",
                )
                .kind(Kind::Toggle(self.catalog.folder_selected.is_none())),
            );
            tools.push(
                Spec::new(
                    Tool::Manual,
                    Icon::Arrange,
                    "수동 정렬",
                    format!(
                        "수동 정렬 — {} (켜면 메모를 끌어 순서를 바꿉니다)",
                        on_off(self.catalog.folder_manual)
                    ),
                )
                .kind(Kind::Toggle(self.catalog.folder_manual)),
            );
        } else {
            tools.push(Spec::new(
                Tool::NewMemo,
                Icon::StickyPlus,
                "새 메모",
                "새 메모 — 선택한 프로젝트 위치에 만듭니다",
            ));
            tools.push(
                Spec::new(
                    Tool::NewFolder,
                    Icon::FolderPlus,
                    "새 하위 폴더",
                    "새 하위 폴더 — 선택한 프로젝트 위치 아래에 만듭니다",
                )
                .enabled(
                    self.revamp_project_target()
                        .is_some_and(|loc| loc.project.is_some()),
                    "프로젝트나 프로젝트 폴더를 먼저 선택하세요",
                ),
            );
            tools.push(Spec::new(
                Tool::Manage,
                Icon::ProjectManage,
                "프로젝트 관리",
                "프로젝트 관리 — 프로젝트 관리 창을 엽니다",
            ));
        }
        if !selecting {
            let (target, why) = if folder_view {
                (
                    self.catalog
                        .folder_selected
                        .and_then(|f| self.catalog.folders.get(f))
                        .map(|f| f.title.clone()),
                    "폴더를 먼저 선택하세요",
                )
            } else {
                (
                    match self.catalog.project_branch {
                        Some(ProjectBranch::Project(id))
                            if self.catalog_valid_project(Some(id)) =>
                        {
                            self.data.projects.get(id).cloned()
                        }
                        _ => None,
                    },
                    "프로젝트를 먼저 선택하세요",
                )
            };
            tools.push(
                Spec::new(
                    Tool::Style,
                    Icon::Palette,
                    "색상 및 스타일",
                    match &target {
                        Some(name) => format!("색상 및 스타일 — ‘{name}’"),
                        None => "색상 및 스타일".into(),
                    },
                )
                .enabled(target.is_some(), why),
            );
        }
        tools.push(
            Spec::new(
                Tool::Completed,
                Icon::Check,
                "완료 그룹 펼치기",
                format!("완료 그룹 전체 펼치기/접기 — {}", on_off(options.completed)),
            )
            .kind(Kind::Toggle(options.completed)),
        );
        tools.push(
            Spec::new(
                Tool::Wiki,
                Icon::Book,
                "위키 그룹 펼치기",
                format!("위키 그룹 전체 펼치기/접기 — {}", on_off(options.wiki)),
            )
            .kind(Kind::Toggle(options.wiki)),
        );
        tools.push(
            Spec::new(
                Tool::Sort,
                Icon::Sort,
                "정렬",
                format!(
                    "정렬 — {}",
                    if options.oldest {
                        "오래된순"
                    } else {
                        "최근순"
                    }
                ),
            )
            .kind(Kind::Menu)
            .enabled(
                !folder_view || !self.catalog.folder_manual,
                "수동 정렬 중에는 끌어 놓은 순서를 따릅니다",
            ),
        );
        tools.push(
            Spec::new(
                Tool::Dates,
                Icon::Calendar,
                "미분류 날짜별",
                "미분류 메모를 날짜별로 묶기",
            )
            .kind(Kind::Check(options.dates)),
        );
        tools.push(
            Spec::new(
                Tool::Select,
                Icon::SelectMulti,
                "여러 개 선택",
                if selecting {
                    "여러 개 선택 — 켜짐 (누르면 선택 종료)"
                } else {
                    "여러 개 선택 — 꺼짐"
                },
            )
            .kind(Kind::Toggle(selecting)),
        );
        if selecting {
            tools.push(
                Spec::new(Tool::Count, Icon::SelectMulti, format!("{n}개 선택"), "")
                    .kind(Kind::Info),
            );
            let none = "메모를 먼저 선택하세요";
            tools.push(
                Spec::new(
                    Tool::MoveFolder,
                    Icon::MoveFolder,
                    "폴더 이동",
                    format!("폴더 이동 — 선택한 메모 {n}개"),
                )
                .kind(Kind::Menu)
                .enabled(any, none),
            );
            tools.push(
                Spec::new(
                    Tool::Project,
                    Icon::Grid,
                    "프로젝트 지정",
                    format!("프로젝트 지정 — 선택한 메모 {n}개"),
                )
                .kind(Kind::Menu)
                .enabled(any, none),
            );
            tools.push(
                Spec::new(
                    Tool::Done,
                    Icon::CircleCheck,
                    "완료 상태",
                    format!("완료 상태 바꾸기 — 선택한 메모 {n}개"),
                )
                .kind(Kind::Menu)
                .enabled(any, none),
            );
            if !folder_view {
                tools.push(
                    Spec::new(
                        Tool::Colors,
                        Icon::Palette,
                        "프로젝트 색 적용",
                        format!(
                            "프로젝트 색 적용 — 선택한 메모 {n}개의 메모 색을 확인 후 바꿉니다"
                        ),
                    )
                    .enabled(any, none),
                );
            }
            tools.push(
                Spec::new(
                    Tool::Trash,
                    Icon::Trash,
                    "휴지통으로 이동",
                    format!("휴지통으로 이동 — 선택한 메모 {n}개"),
                )
                .enabled(any, none),
            );
            if !folder_view {
                tools.push(
                    Spec::new(
                        Tool::Targets,
                        Icon::Folder,
                        "폴더 이동 대상 목록",
                        format!(
                            "폴더 이동 대상 목록 — {} (메모를 끌어 놓을 폴더를 보여 줍니다)",
                            on_off(self.catalog.folder_drop_list)
                        ),
                    )
                    .kind(Kind::Toggle(self.catalog.folder_drop_list)),
                );
            }
        }
        tools.push(
            Spec::new(Tool::Undo, Icon::Undo, "실행 취소", "실행 취소 (Ctrl+Z)")
                .enabled(!self.catalog.undo.is_empty(), "되돌릴 작업이 없습니다"),
        );
        tools.push(
            Spec::new(
                Tool::Redo,
                Icon::Redo,
                "다시 실행",
                "다시 실행 (Ctrl+Shift+Z)",
            )
            .enabled(!self.catalog.redo.is_empty(), "다시 실행할 작업이 없습니다"),
        );
        tools
    }

    /// How many leading entries fit in `width` beside the pinned settings
    /// button (and the More button when some do not fit).
    pub(super) fn revamp_tools_fit(widths: &[f32], width: f32) -> usize {
        let pinned = 28. + TOOL_SPACING;
        let total: f32 = widths.iter().map(|w| w + TOOL_SPACING).sum();
        if total + pinned <= width {
            return widths.len();
        }
        let room = width - pinned - (28. + TOOL_SPACING);
        let mut used = 0.;
        widths
            .iter()
            .take_while(|&&w| {
                used += w + TOOL_SPACING;
                used <= room
            })
            .count()
    }

    /// The toolbar of the project and folder views: every action is an icon
    /// with a tooltip; what does not fit goes into More, and the view
    /// settings stay pinned at the right end.
    pub(super) fn revamp_toolbar(&mut self, ui: &mut egui::Ui) {
        let tools = self.revamp_tools();
        let widths: Vec<f32> = tools.iter().map(|spec| spec.width(ui)).collect();
        let shown = Self::revamp_tools_fit(&widths, ui.available_width());
        let mut act = None;
        let mut dates = self.catalog.revamp.options_of(self.catalog.tab).dates;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = TOOL_SPACING;
            for spec in &tools[..shown] {
                if let Some(a) = self.revamp_tool_inline(ui, spec, &mut dates) {
                    act = Some(a);
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if icons::icon_button(
                    ui,
                    Icon::Settings,
                    "보기 설정 — 이 보기의 글꼴·밀도·색 표시",
                )
                .clicked()
                {
                    act = Some(Act::Tool(Tool::Settings));
                }
                if shown < tools.len() {
                    let rest = &tools[shown..];
                    let (_, inner) = icons::icon_menu_button(
                        ui,
                        Icon::More,
                        &format!("추가 작업 — {}개", rest.len()),
                        true,
                        "",
                        |ui| {
                            let mut picked = None;
                            for spec in rest {
                                if let Some(a) = self.revamp_tool_overflow(ui, spec, &mut dates) {
                                    picked = Some(a);
                                }
                            }
                            if picked.is_some() {
                                ui.close_menu();
                            }
                            picked
                        },
                    );
                    if let Some(Some(a)) = inner {
                        act = Some(a);
                    }
                }
            });
        });
        let options = self.catalog.revamp.options_of_mut(self.catalog.tab);
        if options.dates != dates {
            options.dates = dates;
            self.catalog.dragging = None;
        }
        if matches!(act, Some(Act::Tool(Tool::Select))) {
            // Space, arrows and Shift then work on the list right away.
            ui.ctx()
                .memory_mut(|m| m.request_focus(catalog_list_focus()));
        }
        if let Some(act) = act {
            self.revamp_act(act);
        }
    }

    fn revamp_tool_inline(&self, ui: &mut egui::Ui, spec: &Spec, dates: &mut bool) -> Option<Act> {
        match spec.kind {
            Kind::Info => {
                ui.label(&spec.name);
                None
            }
            Kind::Check(_) => {
                ui.checkbox(dates, &spec.name).on_hover_text(&spec.tip);
                None
            }
            Kind::Menu => {
                let (_, inner) = icons::icon_menu_button(
                    ui,
                    spec.icon,
                    &spec.tip,
                    spec.enabled,
                    spec.why,
                    |ui| {
                        let picked = self.revamp_tool_menu(ui, spec.tool);
                        if picked.is_some() {
                            ui.close_menu();
                        }
                        picked
                    },
                );
                inner.flatten()
            }
            Kind::Button | Kind::Toggle(_) => {
                let r = ui
                    .add_enabled_ui(spec.enabled, |ui| match spec.kind {
                        Kind::Toggle(on) => icons::toggle_icon(ui, spec.icon, &spec.tip, on),
                        _ => icons::icon_button(ui, spec.icon, &spec.tip),
                    })
                    .inner;
                let r = if spec.enabled {
                    r
                } else {
                    r.on_disabled_hover_text(format!("{} — {}", spec.tip, spec.why))
                };
                r.clicked().then_some(Act::Tool(spec.tool))
            }
        }
    }

    fn revamp_tool_overflow(
        &self,
        ui: &mut egui::Ui,
        spec: &Spec,
        dates: &mut bool,
    ) -> Option<Act> {
        match spec.kind {
            Kind::Info => {
                ui.label(&spec.name);
                None
            }
            Kind::Check(on) => {
                if icons::menu_item(ui, spec.icon, &spec.name, Some(on))
                    .on_hover_text(&spec.tip)
                    .clicked()
                {
                    *dates = !on;
                    ui.close_menu();
                }
                None
            }
            Kind::Menu => {
                ui.add_enabled_ui(spec.enabled, |ui| {
                    ui.menu_button(&spec.name, |ui| {
                        let picked = self.revamp_tool_menu(ui, spec.tool);
                        if picked.is_some() {
                            ui.close_menu();
                        }
                        picked
                    })
                    .inner
                    .flatten()
                })
                .inner
            }
            Kind::Button | Kind::Toggle(_) => {
                let on = match spec.kind {
                    Kind::Toggle(on) => Some(on),
                    _ => None,
                };
                let r = ui
                    .add_enabled_ui(spec.enabled, |ui| {
                        icons::menu_item(ui, spec.icon, &spec.name, on)
                    })
                    .inner;
                let r = if spec.enabled {
                    r.on_hover_text(&spec.tip)
                } else {
                    r.on_disabled_hover_text(format!("{} — {}", spec.tip, spec.why))
                };
                r.clicked().then_some(Act::Tool(spec.tool))
            }
        }
    }

    /// The commands of a toolbar menu: icon and name each.
    fn revamp_tool_menu(&self, ui: &mut egui::Ui, tool: Tool) -> Option<Act> {
        let mut act = None;
        match tool {
            Tool::Sort => {
                let oldest = self.catalog.revamp.options_of(self.catalog.tab).oldest;
                if icons::menu_item(ui, Icon::ChevronDown, "최근순", Some(!oldest)).clicked() {
                    act = Some(Act::Oldest(false));
                }
                if icons::menu_item(ui, Icon::ChevronUp, "오래된순", Some(oldest)).clicked() {
                    act = Some(Act::Oldest(true));
                }
            }
            Tool::MoveFolder => {
                if icons::menu_item(ui, Icon::Unlink, "폴더 분류 해제", None).clicked() {
                    act = Some(Act::Batch(BatchAction::Folder(None)));
                }
                egui::ScrollArea::vertical()
                    .id_salt("revamp_move_folder")
                    .max_height(320.)
                    .show(ui, |ui| {
                        for id in self.catalog_folder_targets() {
                            if icons::menu_item(
                                ui,
                                Icon::Folder,
                                &self.catalog_folder_path(id),
                                None,
                            )
                            .clicked()
                            {
                                act = Some(Act::Batch(BatchAction::Folder(Some(id))));
                            }
                        }
                    });
            }
            Tool::Project => {
                if icons::menu_item(ui, Icon::Unlink, "미분류로 이동", None).clicked() {
                    act = Some(Act::Batch(BatchAction::Project(None)));
                }
                egui::ScrollArea::vertical()
                    .id_salt("revamp_assign_project")
                    .max_height(320.)
                    .show(ui, |ui| {
                        for (id, name) in self.data.projects.iter().enumerate() {
                            if self.catalog_valid_project(Some(id))
                                && icons::menu_item(ui, Icon::Grid, name, None).clicked()
                            {
                                act = Some(Act::Batch(BatchAction::Project(Some(id))));
                            }
                        }
                    });
            }
            Tool::Done => {
                if icons::menu_item(ui, Icon::CircleCheck, "완료로 표시", None).clicked() {
                    act = Some(Act::Batch(BatchAction::Complete(true)));
                }
                if icons::menu_item(ui, Icon::Circle, "미완료로 표시", None).clicked() {
                    act = Some(Act::Batch(BatchAction::Complete(false)));
                }
            }
            _ => {}
        }
        act
    }

    /// Carry out a toolbar command with the existing functions.
    pub(super) fn revamp_act(&mut self, act: Act) {
        match act {
            Act::Oldest(oldest) => {
                let options = self.catalog.revamp.options_of_mut(self.catalog.tab);
                if options.oldest != oldest {
                    options.oldest = oldest;
                    self.catalog.dragging = None;
                }
            }
            Act::Batch(action) => self.catalog_batch_action(self.catalog_batch_ids(), action),
            Act::Tool(tool) => self.revamp_tool(tool),
        }
    }

    pub(super) fn revamp_tool(&mut self, tool: Tool) {
        match tool {
            Tool::NewMemo => {
                self.revamp_new_project_memo();
            }
            Tool::NewFolder => {
                if self.catalog.tab == FOLDER_TAB {
                    self.catalog.create_folder();
                } else if let Some(target) = self.revamp_project_target() {
                    if target.project.is_some() {
                        self.create_project_folder(target);
                    }
                }
            }
            Tool::Top => {
                if self.catalog.folder_selected.is_some() {
                    self.catalog.folder_selected = None;
                    self.catalog.selection.clear();
                }
            }
            Tool::Manual => self.catalog.folder_manual = !self.catalog.folder_manual,
            Tool::Manage => self.extra.project_manager = true,
            Tool::Style => self.revamp_open_style_dialog(),
            Tool::Completed => self
                .catalog
                .revamp
                .options_of_mut(self.catalog.tab)
                .toggle_all(super::index::Bucket::Completed),
            Tool::Wiki => self
                .catalog
                .revamp
                .options_of_mut(self.catalog.tab)
                .toggle_all(super::index::Bucket::Wiki),
            Tool::Select => {
                if self.catalog.selection.active {
                    self.catalog.selection.clear();
                } else {
                    self.catalog.selection.active = true;
                }
            }
            Tool::Colors => self.revamp_open_color_apply(self.catalog_batch_ids()),
            Tool::Trash => self.catalog_batch_action(self.catalog_batch_ids(), BatchAction::Trash),
            Tool::Targets => self.catalog.folder_drop_list = !self.catalog.folder_drop_list,
            Tool::Undo => self.catalog_history(false),
            Tool::Redo => self.catalog_history(true),
            Tool::Settings => {
                self.catalog.revamp.settings_view = self.catalog.tab.min(FOLDER_TAB);
                self.settings = true;
                self.desktop.settings_tab = super::appearance::SETTINGS_TAB;
            }
            Tool::Sort
            | Tool::Dates
            | Tool::Count
            | Tool::MoveFolder
            | Tool::Project
            | Tool::Done => {}
        }
    }

    /// "새 메모" of the project view: made in the selected location; a
    /// project with a color gives the new memo that color when the view's
    /// option is on. Existing memos keep theirs.
    pub(super) fn revamp_new_project_memo(&mut self) -> usize {
        let target = self.revamp_project_target();
        let id = self.add_note(None);
        let location = target.unwrap_or(ProjectLocation::root(None));
        self.place_project_note(id, location);
        if self.catalog.styles.views[PROJECT_TAB].project_color_new_memos {
            if let Some(color) = location.project.and_then(|p| self.catalog.project_color(p)) {
                self.data.notes[id].color = style::rgb(color);
            }
        }
        let root = location
            .project
            .map_or(ProjectBranch::Unfiled, ProjectBranch::Project);
        self.catalog.project_expanded.insert(root);
        if let Some(folder) = location.folder {
            self.catalog
                .project_expanded
                .insert(ProjectBranch::Folder(folder));
        }
        self.catalog.selected = Some(id);
        self.catalog.selected_day = None;
        id
    }
}

#[cfg(test)]
mod tests {
    use super::super::appearance::tests::{app, texts};
    use super::super::style::ProjectColorCommands;
    use super::*;
    use egui::accesskit::{Role, Toggled};

    #[test]
    fn tools_overflow_from_the_end_and_keep_room_for_more_and_settings() {
        let widths = [28.; 10];
        let all = 10. * (28. + TOOL_SPACING) + 28. + TOOL_SPACING;
        assert_eq!(App::revamp_tools_fit(&widths, all), 10);
        assert_eq!(App::revamp_tools_fit(&widths, all - 1.), 8);
        assert_eq!(App::revamp_tools_fit(&widths, 70.), 0);
    }

    struct Node {
        label: String,
        rect: egui::Rect,
        toggled: Option<Toggled>,
        disabled: bool,
    }

    fn run(
        app: &mut App,
        ctx: &egui::Context,
        width: f32,
        events: Vec<egui::Event>,
    ) -> egui::FullOutput {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    Vec2::new(width, 800.),
                )),
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| app.catalog_ui(ui));
            },
        )
    }

    /// Accessible nodes of a role, by egui ID.
    fn nodes(out: &egui::FullOutput, role: Role) -> HashMap<u64, Node> {
        let update = out
            .platform_output
            .accesskit_update
            .as_ref()
            .expect("accesskit is on");
        update
            .nodes
            .iter()
            .filter(|(_, node)| node.role() == role)
            .map(|(id, node)| {
                let b = node.bounds().unwrap_or_default();
                (
                    id.0,
                    Node {
                        label: node.label().unwrap_or_default().to_string(),
                        rect: egui::Rect::from_min_max(
                            egui::pos2(b.x0 as f32, b.y0 as f32),
                            egui::pos2(b.x1 as f32, b.y1 as f32),
                        ),
                        toggled: node.toggled(),
                        disabled: node.is_disabled(),
                    },
                )
            })
            .collect()
    }

    fn by_label<'a>(buttons: &'a HashMap<u64, Node>, start: &str) -> &'a Node {
        buttons
            .values()
            .find(|n| n.label.starts_with(start))
            .unwrap_or_else(|| {
                let mut all: Vec<_> = buttons.values().map(|n| n.label.as_str()).collect();
                all.sort_unstable();
                panic!("no button ‘{start}’ among {all:?}")
            })
    }

    /// Buttons that are tabs: text is their meaning (SPEC 3.5).
    const TABS: [&str; 4] = ["프로젝트 보기", "폴더 보기", "전체 메모 보기", "관계 보드"];

    /// Every button has a name and shows no text of its own.
    fn icon_only(out: &egui::FullOutput) -> HashMap<u64, Node> {
        icon_only_where(out, |_| true)
    }

    /// `icon_only` for the buttons `keep` picks (a dialog drawn over the
    /// view puts its own text over the view's buttons).
    fn icon_only_where(out: &egui::FullOutput, keep: impl Fn(&Node) -> bool) -> HashMap<u64, Node> {
        let buttons = nodes(out, Role::Button);
        let shown = texts(out);
        for node in buttons
            .values()
            .filter(|n| !TABS.contains(&n.label.as_str()) && keep(n))
        {
            let inner = node.rect.shrink(1.);
            if let Some((text, _)) = shown
                .iter()
                .find(|(t, r)| !t.trim().is_empty() && inner.contains(r.center()))
            {
                panic!("button ‘{}’ shows text ‘{text}’", node.label);
            }
            if node.rect.width() > 0. {
                assert!(
                    !node.label.trim().is_empty(),
                    "unnamed button at {:?}",
                    node.rect
                );
            }
        }
        buttons
    }

    fn settle(app: &mut App, ctx: &egui::Context, width: f32) -> egui::FullOutput {
        run(app, ctx, width, Vec::new());
        run(app, ctx, width, Vec::new())
    }

    #[test]
    fn v07_every_view_action_is_an_icon_with_a_name_and_no_text_buttons_remain() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut app = app();
        let out = settle(&mut app, &ctx, 1200.);
        let buttons = icon_only(&out);
        for (label, toggled, disabled) in [
            ("새 폴더 — 최상위에 만듭니다", None, false),
            ("최상위 — ", Some(Toggled::True), false),
            ("수동 정렬 — 꺼짐", Some(Toggled::False), false),
            ("색상 및 스타일", None, true),
            (
                "완료 그룹 전체 펼치기/접기 — 꺼짐",
                Some(Toggled::False),
                false,
            ),
            (
                "위키 그룹 전체 펼치기/접기 — 꺼짐",
                Some(Toggled::False),
                false,
            ),
            ("정렬 — 최근순", None, false),
            ("여러 개 선택 — 꺼짐", Some(Toggled::False), false),
            ("실행 취소 (Ctrl+Z)", None, true),
            ("다시 실행 (Ctrl+Shift+Z)", None, true),
            ("보기 설정 — ", None, false),
            ("숨긴 폴더 관리 — 0개 숨김", None, false),
        ] {
            let node = by_label(&buttons, label);
            assert_eq!(
                (node.toggled, node.disabled),
                (toggled, disabled),
                "{label}"
            );
        }
        // Selecting in the folder view; a memo in the preview.
        app.catalog.folder_selected = Some(0);
        app.catalog.selection.active = true;
        app.catalog.selection.items.extend([0, 5]);
        app.catalog.selected = Some(5);
        let out = settle(&mut app, &ctx, 1200.);
        let buttons = icon_only(&out);
        for label in [
            "새 하위 폴더 — ‘A’ 아래에 만듭니다",
            "폴더 이동 — 선택한 메모 2개",
            "프로젝트 지정 — 선택한 메모 2개",
            "완료 상태 바꾸기 — 선택한 메모 2개",
            "휴지통으로 이동 — 선택한 메모 2개",
            "여러 개 선택 — 켜짐",
            "독립 편집창 열기",
        ] {
            assert!(!by_label(&buttons, label).disabled, "{label}");
        }
        assert!(
            texts(&out).iter().any(|(t, _)| t == "2개 선택"),
            "count stays text"
        );
        // The project view while selecting.
        app.catalog.tab = PROJECT_TAB;
        app.catalog.project_branch = Some(ProjectBranch::Project(0));
        app.catalog.selected = None;
        let out = settle(&mut app, &ctx, 1200.);
        let buttons = icon_only(&out);
        for label in [
            "새 메모 — ",
            "새 하위 폴더 — 선택한 프로젝트 위치",
            "프로젝트 관리 — ",
            "프로젝트 색 적용 — 선택한 메모 ",
            "폴더 이동 대상 목록 — 꺼짐",
        ] {
            by_label(&buttons, label);
        }
        // The dialogs: confirm and cancel are icons whose names say what
        // happens; colors are named choices.
        app.catalog.selection.clear();
        app.revamp_open_style_dialog();
        let out = settle(&mut app, &ctx, 1200.);
        let buttons = icon_only_where(&out, DIALOG);
        by_label(&buttons, "적용 — 이 색과 글꼴 설정을 저장합니다");
        by_label(&buttons, "취소 — 바꾸지 않고 닫습니다");
        by_label(&buttons, "기본값 복원 — ");
        let swatches = nodes(&out, Role::RadioButton);
        assert!(swatches.values().any(|n| n.label == "색 #E57373"));
        app.catalog.revamp.style_dialog = None;
        app.catalog.set_project_color(0, Some(style::PALETTE[0]));
        app.revamp_open_color_apply(vec![0, 1, 2]);
        let out = settle(&mut app, &ctx, 1200.);
        let buttons = icon_only_where(&out, DIALOG);
        by_label(&buttons, "적용 — 메모 2개의 색을 바꿉니다");
        by_label(&buttons, "취소 — 메모 색을 바꾸지 않고 닫습니다");
        app.catalog.revamp.color_apply = None;
        app.catalog.tab = FOLDER_TAB;
        app.catalog.folder_selected = Some(0);
        app.revamp_open_style_dialog();
        let out = settle(&mut app, &ctx, 1200.);
        icon_only_where(&out, DIALOG);
        // The completion range asked by the toolbar's Done menu.
        app.catalog.revamp.style_dialog = None;
        app.catalog.batch_completion = Some((vec![0], true));
        let out = settle(&mut app, &ctx, 1200.);
        let buttons = icon_only_where(&out, DIALOG);
        by_label(&buttons, "적용 — 메모 1개를 고른 범위로 완료 처리합니다");
        by_label(&buttons, "취소 — 바꾸지 않고 닫습니다");
        assert!(nodes(&out, Role::RadioButton)
            .values()
            .any(|n| n.label == "기준 회차 이후 모두"));
        run(
            &mut app,
            &ctx,
            1200.,
            key(egui::Key::Escape, egui::Modifiers::NONE),
        );
        assert!(app.catalog.batch_completion.is_none(), "Esc cancels");
        // A locked memo in the preview: unlocking is an icon too.
        app.catalog.revamp.style_dialog = None;
        app.data.notes[5].locked = true;
        app.catalog.selected = Some(5);
        let out = settle(&mut app, &ctx, 1200.);
        by_label(&icon_only(&out), "잠금 해제하기 — ");
    }

    const DIALOG: fn(&Node) -> bool = |n| {
        ["적용 — ", "취소 — ", "기본값 복원 — "]
            .iter()
            .any(|p| n.label.starts_with(p))
    };

    #[test]
    fn v05_colored_rows_keep_text_contrast_in_every_theme() {
        let family = egui::FontFamily::Proportional;
        for theme in 0..4 {
            for (mode, color) in [(4, 0), (4, 22), (5, 0), (5, 19), (6, 3), (6, 23), (1, 10)] {
                let ctx = egui::Context::default();
                match theme {
                    3 => ui::apply(&ctx, true, false, family.clone(), 14.),
                    v => ui::apply_light(&ctx, v, family.clone(), 14.),
                }
                let mut app = app();
                let view = style::ViewStyle {
                    color_mode: mode,
                    ..Default::default()
                };
                app.catalog.set_view_style(FOLDER_TAB, view);
                app.catalog.set_group_style(
                    false,
                    0,
                    GroupStyle {
                        color: Some(style::PALETTE[color]),
                        ..Default::default()
                    },
                );
                settle(&mut app, &ctx, 1100.);
                let out = settle(&mut app, &ctx, 1100.);
                let title = super::super::appearance::tests::shapes(&out)
                    .into_iter()
                    .find_map(|s| match s {
                        egui::Shape::Text(t) if t.galley.text() == "A" => Some(t.clone()),
                        _ => None,
                    })
                    .expect("the colored folder row");
                let ink = title.galley.job.sections[0].format.color;
                let tone = {
                    let mut tone = None;
                    let _ = ctx.run(Default::default(), |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| tone = Some(ui::t(ui)));
                    });
                    tone.unwrap()
                };
                let c = style::rgb(style::PALETTE[color]);
                let bg = match mode {
                    4 => c,
                    5 => style::soft(tone.bg, c),
                    _ => tone.bg,
                };
                assert!(
                    style::contrast(ink, bg) >= style::MIN_CONTRAST,
                    "theme {theme} mode {mode} color {color}: {}",
                    style::contrast(ink, bg)
                );
            }
        }
    }

    #[test]
    fn v07_toolbar_glyphs_follow_the_spec_mapping() {
        let mut app = app();
        let glyphs = |app: &App| -> Vec<(Tool, Icon)> {
            app.revamp_tools()
                .iter()
                .map(|s| (s.tool, s.icon))
                .collect()
        };
        app.catalog.selection.active = true;
        let mut all = glyphs(&app);
        app.catalog.tab = PROJECT_TAB;
        all.extend(glyphs(&app));
        app.catalog.selection.active = false;
        all.extend(glyphs(&app));
        for (tool, icon) in [
            (Tool::NewMemo, Icon::StickyPlus),
            (Tool::NewFolder, Icon::FolderPlus),
            (Tool::Top, Icon::Home),
            (Tool::Manual, Icon::Arrange),
            (Tool::Manage, Icon::ProjectManage),
            (Tool::Style, Icon::Palette),
            (Tool::Completed, Icon::Check),
            (Tool::Wiki, Icon::Book),
            (Tool::Sort, Icon::Sort),
            (Tool::Select, Icon::SelectMulti),
            (Tool::MoveFolder, Icon::MoveFolder),
            (Tool::Project, Icon::Grid),
            (Tool::Done, Icon::CircleCheck),
            (Tool::Colors, Icon::Palette),
            (Tool::Trash, Icon::Trash),
            (Tool::Undo, Icon::Undo),
            (Tool::Redo, Icon::Redo),
        ] {
            assert!(all.contains(&(tool, icon)), "{tool:?} is {icon:?}");
        }
    }

    fn key(key: egui::Key, modifiers: egui::Modifiers) -> Vec<egui::Event> {
        vec![
            egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers,
            },
            egui::Event::Key {
                key,
                physical_key: None,
                pressed: false,
                repeat: false,
                modifiers,
            },
        ]
    }

    fn focused_label(ctx: &egui::Context, out: &egui::FullOutput) -> String {
        let Some(id) = ctx.memory(|m| m.focused()) else {
            return String::new();
        };
        nodes(out, Role::Button)
            .remove(&id.value())
            .map(|n| n.label)
            .unwrap_or_default()
    }

    #[test]
    fn v08_tab_order_enter_space_escape_and_disabled_actions() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut app = app();
        settle(&mut app, &ctx, 1200.);
        let mut order = Vec::new();
        for _ in 0..16 {
            run(
                &mut app,
                &ctx,
                1200.,
                key(egui::Key::Tab, egui::Modifiers::NONE),
            );
            let out = run(&mut app, &ctx, 1200., Vec::new());
            order.push(focused_label(&ctx, &out));
        }
        let expected = [
            "새 폴더 — 최상위에 만듭니다",
            "최상위 — 폴더 선택을 풀고 새 폴더를 최상위에 만듭니다",
            "수동 정렬 — 꺼짐 (켜면 메모를 끌어 순서를 바꿉니다)",
            "완료 그룹 전체 펼치기/접기 — 꺼짐",
            "위키 그룹 전체 펼치기/접기 — 꺼짐",
            "정렬 — 최근순",
        ];
        let toolbar: Vec<&str> = order
            .iter()
            .map(String::as_str)
            .filter(|l| expected.contains(l))
            .collect();
        assert_eq!(toolbar, expected, "left to right: {order:?}");
        for disabled in ["색상 및 스타일", "실행 취소", "다시 실행"] {
            assert!(
                !order.iter().any(|l| l.starts_with(disabled)),
                "{disabled} is skipped: {order:?}"
            );
        }
        // Back to 수동 정렬 with Shift+Tab, then Space switches it.
        let manual = "수동 정렬 — 꺼짐 (켜면 메모를 끌어 순서를 바꿉니다)";
        for _ in 0..24 {
            let out = run(&mut app, &ctx, 1200., Vec::new());
            if focused_label(&ctx, &out) == manual {
                break;
            }
            run(
                &mut app,
                &ctx,
                1200.,
                key(egui::Key::Tab, egui::Modifiers::SHIFT),
            );
        }
        run(
            &mut app,
            &ctx,
            1200.,
            key(egui::Key::Space, egui::Modifiers::NONE),
        );
        assert!(app.catalog.folder_manual, "Space toggles");
        let out = run(&mut app, &ctx, 1200., Vec::new());
        assert_eq!(
            nodes(&out, Role::Button)
                .values()
                .find(|n| n.label.starts_with("수동 정렬"))
                .and_then(|n| n.toggled),
            Some(Toggled::True),
            "the on state is told"
        );
        // Shift+Tab twice reaches 새 폴더; Enter makes exactly one folder.
        let folders = app.catalog.folders.len();
        for _ in 0..24 {
            let out = run(&mut app, &ctx, 1200., Vec::new());
            if focused_label(&ctx, &out).starts_with("새 폴더") {
                break;
            }
            run(
                &mut app,
                &ctx,
                1200.,
                key(egui::Key::Tab, egui::Modifiers::SHIFT),
            );
        }
        run(
            &mut app,
            &ctx,
            1200.,
            key(egui::Key::Enter, egui::Modifiers::NONE),
        );
        assert_eq!(app.catalog.folders.len(), folders + 1, "one folder");
        // Esc closes the style dialog without storing anything.
        app.catalog.folder_selected = Some(0);
        app.revamp_open_style_dialog();
        if let Some(dialog) = app.catalog.revamp.style_dialog.as_mut() {
            dialog.draft.color = Some(style::PALETTE[2]);
        }
        settle(&mut app, &ctx, 1200.);
        run(
            &mut app,
            &ctx,
            1200.,
            key(egui::Key::Escape, egui::Modifiers::NONE),
        );
        assert!(app.catalog.revamp.style_dialog.is_none());
        assert!(app.catalog.styles.folders.is_empty(), "nothing stored");
        // Ctrl+Z on the list undoes; a toolbar Undo with nothing to undo
        // does nothing.
        app.catalog_history(false);
        assert_eq!(app.catalog.folders.len(), folders + 1);
    }

    #[test]
    fn v09_narrow_windows_keep_settings_and_hidden_folders_and_move_the_rest_to_more() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut app = app();
        app.catalog.selection.active = true;
        app.catalog.selection.items.insert(0);
        for width in [300., 420., 640.] {
            let out = settle(&mut app, &ctx, width);
            let buttons = icon_only(&out);
            let settings = by_label(&buttons, "보기 설정 — ");
            assert!(
                settings.rect.right() <= width,
                "settings stays inside at {width}"
            );
            by_label(&buttons, "숨긴 폴더 관리 — ");
            if width < 600. {
                let more = by_label(&buttons, "추가 작업 — ");
                assert!(more.rect.right() <= width);
            } else {
                assert!(
                    !buttons.values().any(|n| n.label.starts_with("추가 작업")),
                    "everything fits at {width}"
                );
                by_label(&buttons, "다시 실행");
            }
            // Toolbar entries never overlap.
            let mut row: Vec<_> = buttons
                .values()
                .filter(|n| (n.rect.center().y - settings.rect.center().y).abs() < 2.)
                .map(|n| n.rect)
                .collect();
            row.sort_by(|a, b| a.left().total_cmp(&b.left()));
            for pair in row.windows(2) {
                assert!(
                    pair[0].right() <= pair[1].left() + 0.5,
                    "{pair:?} at {width}"
                );
            }
        }
        // More shows the rest as icon + name commands, and they work.
        let out = settle(&mut app, &ctx, 300.);
        let more = by_label(&nodes(&out, Role::Button), "추가 작업 — ").rect;
        let click = |pressed| egui::Event::PointerButton {
            pos: more.center(),
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        run(
            &mut app,
            &ctx,
            300.,
            vec![egui::Event::PointerMoved(more.center())],
        );
        run(&mut app, &ctx, 300., vec![click(true)]);
        run(&mut app, &ctx, 300., vec![click(false)]);
        let out = run(&mut app, &ctx, 300., Vec::new());
        let menu = nodes(&out, Role::Button);
        let undo = by_label(&menu, "실행 취소");
        assert!(undo.disabled, "disabled in the menu too");
        let select = by_label(&menu, "여러 개 선택");
        assert_eq!(select.toggled, Some(Toggled::True));
        let at = select.rect.center();
        run(&mut app, &ctx, 300., vec![egui::Event::PointerMoved(at)]);
        run(
            &mut app,
            &ctx,
            300.,
            vec![egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        run(
            &mut app,
            &ctx,
            300.,
            vec![egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        assert!(!app.catalog.selection.active, "the More command ran");
    }
}
