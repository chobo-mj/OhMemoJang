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
    /// The projects in a window of their own.
    Notebook,
    Style,
    Favorite,
    ExpandAll,
    CollapseAll,
    Completed,
    Wiki,
    Sort,
    Filter,
    View,
    Presets,
    Select,
    /// 자동분류: where the unfiled memos could go.
    AutoSort,
    Count,
    /// 이동…: the move dialog for the selected memos (M5.6).
    MoveFolder,
    Done,
    Colors,
    Unlink,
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
    /// A menu that shows an on state (filters in use).
    MenuOn(bool),
    /// Text only: the selected count.
    Info,
    /// An icon with its name (the selection's commands, M5.6).
    Labeled,
    /// A menu shown as an icon with its name.
    LabeledMenu,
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
    /// Used often enough to be a button of its own.
    fn at_hand(&self) -> bool {
        match self.tool {
            Tool::NewMemo
            | Tool::NewFolder
            | Tool::Sort
            | Tool::Filter
            | Tool::View
            | Tool::Select
            | Tool::AutoSort => true,
            // Only when there is something to undo.
            Tool::Undo => self.enabled,
            _ => false,
        }
    }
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
        match self.kind {
            Kind::Info => {
                ui.painter()
                    .layout_no_wrap(
                        self.name.clone(),
                        egui::TextStyle::Body.resolve(ui.style()),
                        Color32::WHITE,
                    )
                    .size()
                    .x
            }
            Kind::Labeled | Kind::LabeledMenu => labeled_width(ui, &self.name),
            _ => 28.,
        }
    }
}

/// A change of the project cards' settings (M5-5).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum CardChange {
    /// `cards::Density::ALL` index.
    Density(u8),
    Width(u16),
    Rows(u8),
    Description,
}

/// A change of what the view remembers, asked from a toolbar menu.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum NavAct {
    Kanban,
    BodySearch,
    Descendants,
    SkipArchive,
    Labels,
    BothUnfiled,
    Sort(u8),
    GroupSort(u8),
    Status(u8),
    Period(u8),
    Kind(u8),
    Schedule(u8),
    Starred,
    ClearFilters,
    Layout(u8),
    Details,
    Empty,
    Smart,
    Dates,
    /// Make a user smart folder (M5-1).
    NewMine,
    /// Open the sort dialog of a group (M5-2).
    GroupOrder(super::sort::SortScope),
    /// The classification rules (M5-3).
    Rules,
    /// Project card settings (M5-5).
    Card(CardChange),
    /// The work summary line (M5-7).
    Summary,
    /// 최근 작업 groups (M5-4): show or hide one, their periods.
    RecentShow(u8),
    RecentDays(u16),
    RecentOpened(u16),
    RecentStale(u16),
    SearchScope(u8),
    Builtin(usize),
    Preset(usize),
    SavePreset,
    DeletePreset(usize),
}

/// What a toolbar click asks for; carried out after drawing.
pub(super) enum Act {
    Tool(Tool),
    Nav(NavAct),
    Batch(BatchAction),
}

/// Text the toolbar edits while it is drawn (taken out of the view state).
#[derive(Default)]
pub(super) struct Edits {
    pub query: String,
    pub preset_name: String,
}

pub(super) const TOOL_SPACING: f32 = 4.;

/// The group toggles of the view menu (on the toolbar before M5.6): tool,
/// icon, name.
const VIEW_TOGGLES: [(Tool, Icon, &str); 2] = [
    (Tool::Completed, Icon::Check, "완료 그룹 펼치기"),
    (Tool::Wiki, Icon::Book, "위키 그룹 펼치기"),
];

/// The width of a toolbar control with an icon and a name.
fn labeled_width(ui: &egui::Ui, name: &str) -> f32 {
    ui.painter()
        .layout_no_wrap(
            name.to_string(),
            egui::TextStyle::Button.resolve(ui.style()),
            Color32::WHITE,
        )
        .size()
        .x
        + 38.
}

/// Paint an icon and a name over a control's rectangle, hovered and
/// focused like the icon buttons, outlined so it reads as a button.
fn paint_labeled(ui: &egui::Ui, r: &egui::Response, icon: Icon, name: &str, enabled: bool) {
    let tone = ui::t(ui);
    let rect = r.rect;
    if enabled && (r.hovered() || r.has_focus()) {
        ui.painter().rect_filled(rect, 6., tone.hover);
    }
    ui.painter().rect_stroke(
        rect,
        6.,
        egui::Stroke::new(
            1.0_f32,
            if r.has_focus() {
                ui::accent(ui)
            } else {
                tone.line
            },
        ),
        egui::StrokeKind::Inside,
    );
    let ink = if enabled {
        ui.visuals().text_color()
    } else {
        ui.visuals().weak_text_color()
    };
    icons::paint_icon(
        ui.painter(),
        egui::Rect::from_center_size(
            egui::pos2(rect.left() + 15., rect.center().y),
            Vec2::splat(16.),
        ),
        icon,
        ink,
    );
    let galley = ui.painter().layout_no_wrap(
        name.to_string(),
        egui::TextStyle::Button.resolve(ui.style()),
        ink,
    );
    ui.painter().galley(
        egui::pos2(rect.left() + 28., rect.center().y - galley.size().y / 2.),
        galley,
        ink,
    );
}

fn on_off(on: bool) -> &'static str {
    if on {
        "켜짐"
    } else {
        "꺼짐"
    }
}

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
        let details = self.catalog.nav.views[FOLDER_TAB].details;
        let below = self.catalog.revamp.row_subtree.unwrap_or(count);
        let count_text = (look.view.counts && (count > 0 || (details && below > 0))).then(|| {
            if details && below != count {
                format!("{count} · 하위 {below}")
            } else {
                count.to_string()
            }
        });
        let chevron = style::paint_group(
            ui,
            rect,
            &GroupRow {
                selected: selected
                    && self.catalog.revamp.smart[FOLDER_TAB].is_none()
                    && self.catalog.revamp.mine[FOLDER_TAB].is_none(),
                hovered: r.hovered(),
                open: (!self.revamp_searching()).then_some(self.catalog.folders[f].open),
                icon: Icon::Folder,
                title: &self.catalog.folders[f].title,
                count: count_text.as_deref(),
                reserve: if show_hide { 26. } else { 0. },
            },
            &group,
        );
        if let Some(text) = self
            .catalog
            .nav
            .group_note(super::nav::NodeKey::Folder(f))
            .map(|n| n.text.clone())
            .filter(|t| !t.trim().is_empty())
        {
            r.clone().on_hover_text(text);
        }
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
                .on_hover_text("폴더 숨기기 — 하위 폴더도 이 보기에서만 숨겨요 (삭제 아님)")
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
        self.revamp_group_row_reserving(ui, id, selected, open, icon, title, count, group, 0.)
    }

    /// `revamp_group_row` keeping `reserve` points free at its right end
    /// (for a small icon drawn over the row afterwards).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn revamp_group_row_reserving(
        &self,
        ui: &mut egui::Ui,
        id: egui::Id,
        selected: bool,
        open: Option<bool>,
        icon: Icon,
        title: &str,
        count: Option<String>,
        group: &GroupLook,
        reserve: f32,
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
                reserve,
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

    /// The group a toolbar command works on: the selected real group.
    fn revamp_selected_key(&self) -> Option<super::nav::NodeKey> {
        let tab = self.catalog.tab.min(1);
        if self.catalog.revamp.smart[tab].is_some() || self.catalog.revamp.mine[tab].is_some() {
            return None;
        }
        if tab == FOLDER_TAB {
            self.catalog
                .folder_selected
                .filter(|&f| self.catalog.folders.get(f).is_some_and(|f| !f.deleted))
                .map(super::nav::NodeKey::Folder)
        } else {
            self.revamp_project_target()
                .and_then(|l| match (l.project, l.folder) {
                    (Some(p), None) => Some(super::nav::NodeKey::Project(p)),
                    (Some(_), Some(f)) => Some(super::nav::NodeKey::ProjectFolder(f)),
                    _ => None,
                })
        }
    }

    /// What the filters keep, for the filter button's name.
    fn revamp_filter_summary(&self, nav: &super::nav::NavPrefs) -> String {
        use super::nav::*;
        let mut parts = Vec::new();
        if nav.status != 0 {
            parts.push(STATUS_FILTERS[nav.status as usize]);
        }
        if nav.period != 0 {
            parts.push(PERIODS[nav.period as usize]);
        }
        if nav.kind != 0 {
            parts.push(KINDS[nav.kind as usize]);
        }
        if nav.schedule != 0 {
            parts.push(SCHEDULES[nav.schedule as usize]);
        }
        if nav.both_unfiled {
            parts.push("미지정만");
        }
        if nav.starred {
            parts.push("중요만");
        }
        parts.join(" · ")
    }

    /// The toolbar entries of the current view, in order.
    pub(super) fn revamp_tools(&self) -> Vec<Spec> {
        use super::nav::{GROUP_SORTS, LAYOUTS, SORTS};
        let tab = self.catalog.tab.min(1);
        let folder_view = tab == FOLDER_TAB;
        let nav = self.catalog.nav.views[tab].sanitized();
        let selecting = self.catalog.selection.active;
        let n = self.catalog.selection.items.len();
        let any = n > 0;
        let mut tools = Vec::new();
        tools.push(Spec::new(
            Tool::NewMemo,
            Icon::StickyPlus,
            "새 메모",
            if self.revamp_smart_defaults().is_some() {
                "새 메모 — 이 목록의 폴더·프로젝트·중요를 그대로 넣어요".into()
            } else if folder_view {
                match self
                    .catalog
                    .folder_selected
                    .and_then(|f| self.catalog.folders.get(f))
                    .filter(|_| {
                        self.catalog.revamp.smart[FOLDER_TAB].is_none()
                            && self.catalog.revamp.mine[FOLDER_TAB].is_none()
                    }) {
                    Some(f) => format!("새 메모 — ‘{}’ 폴더에 만들어요", f.title),
                    None => "새 메모 — 미분류로 만들어요".into(),
                }
            } else if self.catalog.revamp.smart[PROJECT_TAB].is_some()
                || self.catalog.revamp.mine[PROJECT_TAB].is_some()
            {
                "새 메모 — 미분류로 만들어요".into()
            } else {
                "새 메모 — 선택한 프로젝트 위치에 만들어요".into()
            },
        ));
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
                    Some(p) => format!("새 하위 폴더 — ‘{}’ 아래에 만들어요", p.title),
                    None => "새 폴더 — 최상위에 만들어요".into(),
                },
            ));
            tools.push(
                Spec::new(
                    Tool::Top,
                    Icon::Home,
                    "최상위",
                    "최상위 — 폴더 선택을 풀고 새 폴더를 최상위에 만들어요",
                )
                .kind(Kind::Toggle(self.catalog.folder_selected.is_none())),
            );
            tools.push(
                Spec::new(
                    Tool::Manual,
                    Icon::Arrange,
                    "수동 정렬",
                    format!(
                        "수동 정렬 — {} (켜면 메모를 끌어 순서를 바꿔요)",
                        on_off(self.catalog.folder_manual)
                    ),
                )
                .kind(Kind::Toggle(self.catalog.folder_manual)),
            );
        } else {
            tools.push(
                Spec::new(
                    Tool::NewFolder,
                    Icon::FolderPlus,
                    "새 하위 폴더",
                    "새 하위 폴더 — 선택한 프로젝트 위치 아래에 만들어요",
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
                "프로젝트 관리 — 프로젝트 관리 창을 열어요",
            ));
            tools.push(Spec::new(
                Tool::Notebook,
                Icon::Detach,
                "프로젝트 수첩",
                "프로젝트 수첩 — 고른 프로젝트를 작은 창으로 띄워요",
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
        let key = self.revamp_selected_key();
        let favorite = key.is_some_and(|k| self.catalog.nav.is_favorite(tab, k));
        // While selecting, the toolbar is the selection's (M5.6): browsing
        // tools wait until it ends.
        if !selecting {
            tools.push(
                Spec::new(
                    Tool::Favorite,
                    Icon::Star,
                    "즐겨찾기",
                    match key {
                        Some(k) => format!(
                            "즐겨찾기 — ‘{}’ {}",
                            self.revamp_key_name(k),
                            if favorite { "해제" } else { "추가" }
                        ),
                        None => "즐겨찾기".into(),
                    },
                )
                .kind(Kind::Toggle(favorite))
                .enabled(key.is_some(), "그룹을 먼저 선택하세요"),
            );
            tools.push(Spec::new(
                Tool::ExpandAll,
                Icon::ExpandAll,
                "모두 펼치기",
                "모두 펼치기 — 이 보기의 모든 그룹",
            ));
            tools.push(Spec::new(
                Tool::CollapseAll,
                Icon::CollapseAll,
                "모두 접기",
                "모두 접기 — 이 보기의 모든 그룹",
            ));
        }
        // 완료·위키 그룹 펼치기 live in the view menu (M5.6).
        let manual = folder_view && self.catalog.folder_manual;
        tools.push(
            Spec::new(Tool::Sort, Icon::Sort, "정렬", {
                let memos = if manual {
                    "수동 순서"
                } else {
                    SORTS[nav.sort as usize]
                };
                if nav.group_sort == 0 {
                    format!("정렬 — {memos}")
                } else {
                    format!(
                        "정렬 — {memos} · 그룹 {}",
                        GROUP_SORTS[nav.group_sort as usize]
                    )
                }
            })
            .kind(Kind::Menu),
        );
        let summary = self.revamp_filter_summary(&nav);
        tools.push(
            Spec::new(
                Tool::Filter,
                Icon::Filter,
                "필터",
                if summary.is_empty() {
                    "필터 — 꺼짐".to_string()
                } else {
                    format!("필터 — 켜짐 ({summary})")
                },
            )
            .kind(Kind::MenuOn(!summary.is_empty())),
        );
        tools.push(
            Spec::new(
                Tool::View,
                Icon::SplitView,
                "보기 모드",
                format!(
                    "보기 모드 — {} · 세부 통계 {}",
                    LAYOUTS[nav.layout as usize]
                        .split(" — ")
                        .next()
                        .unwrap_or_default(),
                    on_off(nav.details)
                ),
            )
            .kind(Kind::Menu),
        );
        if !selecting {
            tools.push(
                Spec::new(
                    Tool::Presets,
                    Icon::Preset,
                    "보기 프리셋",
                    "보기 프리셋 — 필터·정렬 묶음을 적용하거나 저장해요",
                )
                .kind(Kind::Menu),
            );
        }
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
        if !selecting {
            tools.push(Spec::new(
                Tool::AutoSort,
                Icon::AutoSort,
                "자동분류",
                "자동분류 — 미분류 메모가 갈 프로젝트나 폴더를 찾아 옮겨요",
            ));
        }
        if selecting {
            tools.push(
                Spec::new(Tool::Count, Icon::SelectMulti, format!("{n}개 선택"), "")
                    .kind(Kind::Info),
            );
            let none = "메모를 먼저 선택하세요";
            // The selection's own commands carry their names (M5.6).
            tools.push(
                Spec::new(
                    Tool::MoveFolder,
                    Icon::MoveFolder,
                    "이동…",
                    format!("이동 — 선택한 메모 {n}개를 폴더나 프로젝트로 (M)"),
                )
                .kind(Kind::Labeled)
                .enabled(any, none),
            );
            tools.push(
                Spec::new(
                    Tool::Done,
                    Icon::CircleCheck,
                    "완료 처리",
                    format!("완료 상태 바꾸기 — 선택한 메모 {n}개"),
                )
                .kind(Kind::LabeledMenu)
                .enabled(any, none),
            );
            if !folder_view {
                tools.push(
                    Spec::new(
                        Tool::Colors,
                        Icon::Palette,
                        "프로젝트 색 적용",
                        format!("프로젝트 색 적용 — 선택한 메모 {n}개의 메모 색을 확인 후 바꿔요"),
                    )
                    .enabled(any, none),
                );
            }
            tools.push(
                Spec::new(
                    Tool::Unlink,
                    Icon::Unlink,
                    "분류 해제",
                    if folder_view {
                        format!("분류 해제 — 선택한 메모 {n}개의 폴더 분류만 풀어요")
                    } else {
                        format!("분류 해제 — 선택한 메모 {n}개를 프로젝트에서만 빼요")
                    },
                )
                .kind(Kind::Labeled)
                .enabled(any, none),
            );
            tools.push(
                Spec::new(
                    Tool::Trash,
                    Icon::Trash,
                    "휴지통",
                    format!("휴지통으로 이동 — 선택한 메모 {n}개"),
                )
                .kind(Kind::Labeled)
                .enabled(any, none),
            );
            if !folder_view {
                tools.push(
                    Spec::new(
                        Tool::Targets,
                        Icon::Folder,
                        "폴더 이동 대상 목록",
                        format!(
                            "폴더 이동 대상 목록 — {} (메모를 끌어 놓을 폴더를 보여 줘요)",
                            on_off(self.catalog.folder_drop_list)
                        ),
                    )
                    .kind(Kind::Toggle(self.catalog.folder_drop_list)),
                );
            }
        }
        tools.push(
            Spec::new(Tool::Undo, Icon::Undo, "실행 취소", "실행 취소 (Ctrl+Z)")
                .enabled(!self.catalog.undo.is_empty(), "되돌릴 작업이 없어요"),
        );
        tools.push(
            Spec::new(
                Tool::Redo,
                Icon::Redo,
                "다시 실행",
                "다시 실행 (Ctrl+Shift+Z)",
            )
            .enabled(!self.catalog.redo.is_empty(), "다시 실행할 작업이 없어요"),
        );
        if selecting {
            // The selection's commands come first, where the eye starts.
            let rank = |tool: Tool| match tool {
                Tool::Count => 0,
                Tool::MoveFolder => 1,
                Tool::Done => 2,
                Tool::Unlink => 3,
                Tool::Trash => 4,
                Tool::Colors => 5,
                Tool::Targets => 6,
                Tool::Select => 7,
                _ => 8,
            };
            tools.sort_by_key(|spec| rank(spec.tool));
        }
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

    /// The toolbar of the project and folder views, one row: every action
    /// is an icon with a tooltip; what does not fit goes into More. The
    /// view settings, the hidden folders (folder view) and the search stay
    /// at the right end.
    pub(super) fn revamp_toolbar(&mut self, ui: &mut egui::Ui) {
        let tab = self.catalog.tab.min(1);
        let folder_view = tab == FOLDER_TAB;
        let mut edits = Edits {
            query: std::mem::take(&mut self.catalog.revamp.query[tab]),
            preset_name: std::mem::take(&mut self.catalog.revamp.preset_name),
        };
        let total = ui.available_width();
        let hidden_count = if folder_view {
            self.catalog
                .revamp
                .cached_hidden_count()
                .unwrap_or_else(|| self.catalog_hidden_mask().iter().filter(|&&h| h).count())
        } else {
            0
        };
        let field = total >= 560.;
        let search_w = if field {
            (total * 0.2).clamp(140., 240.)
                + if edits.query.is_empty() {
                    0.
                } else {
                    22. + TOOL_SPACING
                }
        } else {
            28.
        };
        let eye_w = if folder_view {
            28. + TOOL_SPACING + if hidden_count > 0 { 20. } else { 0. }
        } else {
            0.
        };
        let mut act = None;
        if !field && self.catalog.revamp.search_open {
            // A narrow window: the search takes the row while it is open.
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = TOOL_SPACING;
                if icons::icon_button(ui, Icon::Close, "검색 닫기 — 검색어를 지워요").clicked()
                {
                    edits.query.clear();
                    self.catalog.revamp.search_open = false;
                }
                let w = ui.available_width();
                self.revamp_search_field(ui, &mut edits, w);
            });
        } else {
            let mut tools = self.revamp_tools();
            if self.catalog.nav.views[tab].labels {
                for s in &mut tools {
                    if matches!(s.tool, Tool::NewMemo | Tool::NewFolder) {
                        s.kind = Kind::Labeled;
                    }
                }
            }
            // A few at hand, the rest by name behind one button. While memos
            // are being selected all of them are about the selection.
            let first = |s: &Spec| self.catalog.selection.active || s.at_hand();
            tools.sort_by_key(|s| !first(s));
            let at_hand = tools.iter().filter(|s| first(s)).count();
            let room = total - eye_w - search_w - TOOL_SPACING;
            let fit = |tools: &[Spec]| {
                let widths: Vec<f32> = tools.iter().map(|spec| spec.width(ui)).collect();
                Self::revamp_tools_fit(&widths, room).min(at_hand)
            };
            // 자동분류 is looked for by its name, which stands beside its icon
            // where no other tool has to go for it.
            if let Some(k) = tools.iter().position(|s| s.tool == Tool::AutoSort) {
                tools[k].kind = Kind::Labeled;
                if fit(&tools) < at_hand {
                    tools[k].kind = Kind::Button;
                }
            }
            let shown = fit(&tools);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = TOOL_SPACING;
                for spec in &tools[..shown] {
                    if let Some(a) = self.revamp_tool_inline(ui, spec, &mut edits) {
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
                    if folder_view {
                        if hidden_count > 0 {
                            ui.label(
                                RichText::new(hidden_count.to_string())
                                    .size(12.)
                                    .color(ui::t(ui).muted),
                            );
                        }
                        let tooltip = if self.catalog.view_read_only() {
                            "숨긴 폴더 관리 — 저장된 설정을 읽을 수 없어 보기만 가능해요"
                                .to_string()
                        } else {
                            format!("숨긴 폴더 관리 — {hidden_count}개 숨김")
                        };
                        let r = icons::icon_button(ui, Icon::Eye, &tooltip);
                        #[cfg(test)]
                        {
                            self.catalog.revamp.hidden_button = Some(r.rect);
                        }
                        if r.clicked() {
                            self.revamp_open_hidden_dialog(hidden_count);
                        }
                    }
                    if field {
                        if !edits.query.is_empty()
                            && icons::small_icon(ui, Icon::Close, "검색 지우기").clicked()
                        {
                            edits.query.clear();
                        }
                        let w = (total * 0.2).clamp(140., 240.);
                        self.revamp_search_field(ui, &mut edits, w);
                    } else if icons::toggle_icon(
                        ui,
                        Icon::Search,
                        if edits.query.is_empty() {
                            "검색 — 그룹 이름과 메모 제목"
                        } else {
                            "검색 — 켜짐"
                        },
                        !edits.query.is_empty(),
                    )
                    .clicked()
                    {
                        self.catalog.revamp.search_open = true;
                    }
                    if shown < tools.len() {
                        let rest = &tools[shown..];
                        let (_, inner) =
                            icons::icon_menu_button(ui, Icon::More, "더 보기", true, "", |ui| {
                                let mut picked = None;
                                for spec in rest {
                                    if let Some(a) = self.revamp_tool_overflow(ui, spec, &mut edits)
                                    {
                                        picked = Some(a);
                                    }
                                }
                                if picked.is_some() {
                                    ui.close_menu();
                                }
                                picked
                            });
                        if let Some(Some(a)) = inner {
                            act = Some(a);
                        }
                    }
                });
            });
        }
        if edits.query != self.catalog.revamp.query[tab] {
            self.catalog.dragging = None;
        }
        self.catalog.revamp.query[tab] = std::mem::take(&mut edits.query);
        self.catalog.revamp.preset_name = std::mem::take(&mut edits.preset_name);
        if matches!(act, Some(Act::Tool(Tool::Select))) {
            // Space, arrows and Shift then work on the list right away.
            ui.ctx()
                .memory_mut(|m| m.request_focus(catalog_list_focus()));
        }
        if let Some(act) = act {
            self.revamp_act(act);
        }
    }

    fn revamp_search_field(&self, ui: &mut egui::Ui, edits: &mut Edits, width: f32) {
        let hint = if self.catalog.nav.views[self.revamp_tab()].body_search {
            "이름·제목·본문 검색"
        } else if self.catalog.tab == FOLDER_TAB {
            "폴더·메모 제목 검색"
        } else {
            "프로젝트·메모 제목 검색"
        };
        let r = ui::search_field(
            ui,
            &mut edits.query,
            ("catalog_view_search", self.catalog.tab),
            hint,
            width,
        )
        .on_hover_text(
            "제목·그룹 이름에서 찾아요 · 본문까지 찾으려면 필터에서 켜요 · 초성(ㄱㄱ)도 돼요 · 단축키 /",
        );
        if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            edits.query.clear();
        }
    }

    /// The search field's ID in a view.
    pub(super) fn revamp_search_id(tab: usize) -> egui::Id {
        egui::Id::new(("search_field", ("catalog_view_search", tab)))
    }

    /// `/` on the list (or with nothing focused) goes to the search field
    /// (M5.6); a narrow window opens its search row for it.
    pub(super) fn revamp_search_key(&mut self, ui: &egui::Ui) {
        let ctx = ui.ctx();
        if self.catalog_modal_open()
            || ctx.memory(|m| m.any_popup_open())
            || !ctx
                .memory(|m| m.focused())
                .is_none_or(|id| id == catalog_list_focus())
            || !ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Slash))
        {
            return;
        }
        // The typed slash belongs to the key, not to the field.
        ctx.input_mut(|i| i.events.retain(|e| !matches!(e, egui::Event::Text(_))));
        if ui.available_width() < 560. {
            self.catalog.revamp.search_open = true;
        }
        ctx.memory_mut(|m| m.request_focus(Self::revamp_search_id(self.catalog.tab)));
    }

    /// The search found no title or group name: searching the texts as well
    /// is one click away, right here (locked memos excepted).
    pub(super) fn revamp_body_search_hint(&mut self, ui: &mut egui::Ui, query: &str) {
        ui.horizontal(|ui| {
            ui::hint(ui, format!("‘{query}’ — 제목과 이름에는 없어요"));
            if ui.button("본문에서도 찾기").clicked() {
                self.revamp_nav_act(NavAct::BodySearch);
            }
        });
    }

    fn revamp_tool_inline(&self, ui: &mut egui::Ui, spec: &Spec, edits: &mut Edits) -> Option<Act> {
        match spec.kind {
            Kind::Info => {
                ui.label(&spec.name);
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
                        let picked = self.revamp_tool_menu(ui, spec.tool, edits);
                        if picked.is_some() {
                            ui.close_menu();
                        }
                        picked
                    },
                );
                inner.flatten()
            }
            Kind::MenuOn(on) => {
                let (_, inner) = icons::icon_menu_toggle(ui, spec.icon, &spec.tip, on, |ui| {
                    let picked = self.revamp_tool_menu(ui, spec.tool, edits);
                    if picked.is_some() {
                        ui.close_menu();
                    }
                    picked
                });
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
            Kind::Labeled => {
                let size = Vec2::new(labeled_width(ui, &spec.name), 28.);
                let r = ui
                    .add_enabled_ui(spec.enabled, |ui| {
                        let (_, r) = ui.allocate_exact_size(size, Sense::click());
                        r.widget_info(|| {
                            egui::WidgetInfo::labeled(
                                egui::WidgetType::Button,
                                spec.enabled,
                                &spec.tip,
                            )
                        });
                        paint_labeled(ui, &r, spec.icon, &spec.name, spec.enabled);
                        r
                    })
                    .inner;
                let r = if spec.enabled {
                    r.on_hover_text(&spec.tip)
                } else {
                    r.on_disabled_hover_text(format!("{} — {}", spec.tip, spec.why))
                };
                r.clicked().then_some(Act::Tool(spec.tool))
            }
            Kind::LabeledMenu => {
                let size = Vec2::new(labeled_width(ui, &spec.name), 28.);
                let inner = ui.add_enabled_ui(spec.enabled, |ui| {
                    let button = egui::Button::new("").frame(false).min_size(size);
                    let menu = egui::menu::menu_custom_button(ui, button, |ui| {
                        let picked = self.revamp_tool_menu(ui, spec.tool, edits);
                        if picked.is_some() {
                            ui.close_menu();
                        }
                        picked
                    });
                    // Painted where the named buttons are: disabled, it
                    // fades the same way.
                    paint_labeled(ui, &menu.response, spec.icon, &spec.name, spec.enabled);
                    menu
                });
                let r = inner.inner.response;
                r.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::WidgetType::Button, spec.enabled, &spec.tip)
                });
                if spec.enabled {
                    r.on_hover_text(&spec.tip);
                } else {
                    r.on_disabled_hover_text(format!("{} — {}", spec.tip, spec.why));
                }
                inner.inner.inner.flatten()
            }
        }
    }

    fn revamp_tool_overflow(
        &self,
        ui: &mut egui::Ui,
        spec: &Spec,
        edits: &mut Edits,
    ) -> Option<Act> {
        match spec.kind {
            Kind::Info => {
                ui.label(&spec.name);
                None
            }
            Kind::Menu | Kind::MenuOn(_) | Kind::LabeledMenu => {
                ui.add_enabled_ui(spec.enabled, |ui| {
                    ui.menu_button(&spec.name, |ui| {
                        let picked = self.revamp_tool_menu(ui, spec.tool, edits);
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
            Kind::Button | Kind::Toggle(_) | Kind::Labeled => {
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

    /// A choice of a menu: icon, name, and whether it is the current one.
    fn revamp_choice(ui: &mut egui::Ui, icon: Icon, name: &str, on: bool) -> bool {
        icons::menu_item(ui, icon, name, Some(on)).clicked()
    }

    /// The commands of a toolbar menu: icon and name each.
    fn revamp_tool_menu(&self, ui: &mut egui::Ui, tool: Tool, edits: &mut Edits) -> Option<Act> {
        use super::nav::*;
        let tab = self.catalog.tab.min(1);
        let nav = self.catalog.nav.views[tab].sanitized();
        let mut act = None;
        match tool {
            Tool::Sort => {
                let manual = tab == FOLDER_TAB && self.catalog.folder_manual;
                ui.label(RichText::new("메모").small().color(ui::t(ui).muted));
                ui.add_enabled_ui(!manual, |ui| {
                    for (k, name) in SORTS.iter().enumerate() {
                        let icon = [
                            Icon::ChevronDown,
                            Icon::ChevronUp,
                            Icon::Edit,
                            Icon::Calendar,
                        ][k];
                        if Self::revamp_choice(ui, icon, name, nav.sort as usize == k) {
                            act = Some(Act::Nav(NavAct::Sort(k as u8)));
                        }
                    }
                })
                .response
                .on_disabled_hover_text("수동 정렬 중에는 끌어 놓은 순서를 따라요");
                ui.separator();
                ui.label(RichText::new("그룹").small().color(ui::t(ui).muted));
                for (k, name) in GROUP_SORTS.iter().enumerate() {
                    if k == 3 && tab == FOLDER_TAB {
                        continue;
                    }
                    let icon = [Icon::Folder, Icon::Edit, Icon::Notes, Icon::CircleCheck][k];
                    if Self::revamp_choice(ui, icon, name, nav.group_sort as usize == k) {
                        act = Some(Act::Nav(NavAct::GroupSort(k as u8)));
                    }
                }
                // The selected group's own memo order (M5-2).
                if let Some((scope, policy)) = self.revamp_scope_sort() {
                    ui.separator();
                    let own = policy != super::sort::SortPolicy::View;
                    if icons::menu_item(ui, Icon::Sort, "이 그룹만 정렬…", Some(own))
                        .on_hover_text(format!("지금: {}", policy.summary()))
                        .clicked()
                    {
                        act = Some(Act::Nav(NavAct::GroupOrder(scope)));
                    }
                }
            }
            Tool::Filter => {
                let menu = |ui: &mut egui::Ui,
                            title: &str,
                            names: &[&str],
                            current: u8,
                            make: fn(u8) -> NavAct|
                 -> Option<Act> {
                    let mut out = None;
                    ui.menu_button(format!("{title} · {}", names[current as usize]), |ui| {
                        for (k, name) in names.iter().enumerate() {
                            if Self::revamp_choice(ui, Icon::Filter, name, current as usize == k) {
                                out = Some(Act::Nav(make(k as u8)));
                                ui.close_menu();
                            }
                        }
                    });
                    out
                };
                let status = NavAct::Status;
                act = act
                    .or(menu(ui, "상태", &STATUS_FILTERS, nav.status, status))
                    .or(menu(ui, "만든 날", &PERIODS, nav.period, NavAct::Period))
                    .or(menu(ui, "유형", &KINDS, nav.kind, NavAct::Kind))
                    .or(menu(ui, "일정", &SCHEDULES, nav.schedule, NavAct::Schedule))
                    .or(menu(
                        ui,
                        "검색 범위",
                        &SEARCH_SCOPES,
                        nav.search_scope,
                        NavAct::SearchScope,
                    ));
                for (icon, name, tip, on, toggle) in [
                    (
                        Icon::Search,
                        "본문에서도 찾기",
                        "검색할 때 본문과 다른 탭도 봐요. 잠긴 메모는 빼요",
                        nav.body_search,
                        NavAct::BodySearch,
                    ),
                    (
                        Icon::Folder,
                        "폴더도 프로젝트도 없는 메모만",
                        "아직 어디에도 넣지 않은 메모예요",
                        nav.both_unfiled,
                        NavAct::BothUnfiled,
                    ),
                    (
                        Icon::EyeOff,
                        "보관한 프로젝트 빼기",
                        "업무 요약, 스마트 그룹, 옮길 곳 목록에서 빼요",
                        nav.skip_archive,
                        NavAct::SkipArchive,
                    ),
                ] {
                    if icons::menu_item(ui, icon, name, Some(on))
                        .on_hover_text(tip)
                        .clicked()
                    {
                        act = Some(Act::Nav(toggle));
                    }
                }
                if icons::menu_item(ui, Icon::Star, "중요 메모만", Some(nav.starred)).clicked()
                {
                    act = Some(Act::Nav(NavAct::Starred));
                }
                ui.separator();
                if ui
                    .add_enabled_ui(nav.filtering(), |ui| {
                        icons::menu_item(ui, Icon::Close, "필터 모두 해제", None)
                    })
                    .inner
                    .clicked()
                {
                    act = Some(Act::Nav(NavAct::ClearFilters));
                }
            }
            Tool::View => {
                for (k, name) in LAYOUTS.iter().enumerate() {
                    if k == usize::from(super::nav::LAYOUT_CARDS) && tab != PROJECT_TAB {
                        continue;
                    }
                    let icon = [Icon::SplitView, Icon::Grid, Icon::Sidebar, Icon::Cards][k];
                    if Self::revamp_choice(
                        ui,
                        icon,
                        name,
                        nav.layout as usize == k
                            && !(k == usize::from(super::nav::LAYOUT_CARDS) && nav.kanban),
                    ) {
                        act = Some(Act::Nav(NavAct::Layout(k as u8)));
                    }
                }
                if tab == PROJECT_TAB {
                    if Self::revamp_choice(
                        ui,
                        Icon::Cards,
                        "칸반 — 상태마다 한 열, 끌어서 상태 바꾸기",
                        nav.layout == super::nav::LAYOUT_CARDS && nav.kanban,
                    ) {
                        act = Some(Act::Nav(NavAct::Kanban));
                    }
                    ui.menu_button("카드 설정", |ui| {
                        let cards = self.catalog.m5.cards.sanitized();
                        for (k, density) in super::cards::Density::ALL.into_iter().enumerate() {
                            if Self::revamp_choice(
                                ui,
                                Icon::Cards,
                                density.title(),
                                cards.density == density,
                            ) {
                                act = Some(Act::Nav(NavAct::Card(CardChange::Density(k as u8))));
                            }
                        }
                        ui.separator();
                        for width in [180, 240, 280, 320, 400] {
                            if Self::revamp_choice(
                                ui,
                                Icon::SplitView,
                                &format!("최소 폭 {width}pt"),
                                cards.width == width,
                            ) {
                                act = Some(Act::Nav(NavAct::Card(CardChange::Width(width))));
                            }
                        }
                        ui.separator();
                        for rows in [5, 7, 10] {
                            if Self::revamp_choice(
                                ui,
                                Icon::Notes,
                                &format!("상세형 메모 {rows}개"),
                                cards.detail_rows == rows,
                            ) {
                                act = Some(Act::Nav(NavAct::Card(CardChange::Rows(rows))));
                            }
                        }
                        if icons::menu_item(
                            ui,
                            Icon::Edit,
                            "상세형 설명 표시",
                            Some(cards.description),
                        )
                        .on_hover_text("프로젝트 설명(그룹 메모) 두 줄")
                        .clicked()
                        {
                            act = Some(Act::Nav(NavAct::Card(CardChange::Description)));
                        }
                    });
                }
                ui.separator();
                for (icon, name, on, what) in [
                    (
                        Icon::CircleCheck,
                        "세부 통계 표시",
                        nav.details,
                        NavAct::Details,
                    ),
                    (
                        Icon::Folder,
                        "3분할 목록에 하위 폴더까지",
                        nav.descendants,
                        NavAct::Descendants,
                    ),
                    (Icon::Edit, "단추에 이름 표시", nav.labels, NavAct::Labels),
                    (Icon::Folder, "빈 폴더 표시", nav.show_empty, NavAct::Empty),
                    (Icon::Filter, "스마트 그룹 표시", nav.smart, NavAct::Smart),
                    (Icon::Calendar, "미분류 날짜별", nav.dates, NavAct::Dates),
                ] {
                    if icons::menu_item(ui, icon, name, Some(on)).clicked() {
                        act = Some(Act::Nav(what));
                    }
                }
                // Moved here from the toolbar (M5.6).
                for (tool, icon, name) in VIEW_TOGGLES {
                    let on = if tool == Tool::Completed {
                        nav.completed
                    } else {
                        nav.wiki
                    };
                    if icons::menu_item(ui, icon, name, Some(on))
                        .on_hover_text("이 보기의 모든 그룹에서 한꺼번에 펼치거나 접어요")
                        .clicked()
                    {
                        act = Some(Act::Tool(tool));
                    }
                }
                if icons::menu_item(
                    ui,
                    Icon::Notes,
                    "업무 요약 표시",
                    Some(self.catalog.m5.summary),
                )
                .on_hover_text("진행 프로젝트·미완료·기한 초과·미분류 숫자 한 줄 — 누르면 그 목록")
                .clicked()
                {
                    act = Some(Act::Nav(NavAct::Summary));
                }
                ui.separator();
                if icons::menu_item(ui, Icon::Preset, "새 스마트 폴더…", None)
                    .on_hover_text("조건으로 메모를 모아 보는 가상 폴더 — 메모는 옮기지 않아요")
                    .clicked()
                {
                    act = Some(Act::Nav(NavAct::NewMine));
                }
                ui.menu_button("최근 작업 그룹", |ui| {
                    let recent = self.catalog.m5.recent.sanitized();
                    for (k, kind) in super::nav::Smart::RECENT.into_iter().enumerate() {
                        if icons::menu_item(ui, kind.icon(), kind.title(), Some(recent.shows(k)))
                            .on_hover_text(kind.rule())
                            .clicked()
                        {
                            act = Some(Act::Nav(NavAct::RecentShow(k as u8)));
                        }
                    }
                    ui.separator();
                    for (label, days, current) in [
                        ("기간 7일", 7, recent.days),
                        ("기간 30일", 30, recent.days),
                        ("기간 90일", 90, recent.days),
                    ] {
                        if Self::revamp_choice(ui, Icon::Calendar, label, current == days) {
                            act = Some(Act::Nav(NavAct::RecentDays(days)));
                        }
                    }
                    ui.separator();
                    for count in [20, 50, 100] {
                        if Self::revamp_choice(
                            ui,
                            Icon::History,
                            &format!("최근 열어본 {count}개"),
                            recent.opened == count,
                        ) {
                            act = Some(Act::Nav(NavAct::RecentOpened(count)));
                        }
                    }
                    ui.separator();
                    for days in [7, 30, 90] {
                        if Self::revamp_choice(
                            ui,
                            Icon::Alarm,
                            &format!("오래 방치: {days}일 넘게"),
                            recent.stale == days,
                        ) {
                            act = Some(Act::Nav(NavAct::RecentStale(days)));
                        }
                    }
                });
                if icons::menu_item(ui, Icon::CircleCheck, "분류 규칙…", None)
                    .on_hover_text("어떤 메모를 어디로 보낼지 정해요")
                    .clicked()
                {
                    act = Some(Act::Nav(NavAct::Rules));
                }
            }
            Tool::Presets => {
                for (k, (name, what)) in BUILTIN.iter().enumerate() {
                    if icons::menu_item(ui, Icon::Preset, name, None)
                        .on_hover_text(*what)
                        .clicked()
                    {
                        act = Some(Act::Nav(NavAct::Builtin(k)));
                    }
                }
                let mine: Vec<(usize, &Preset)> = self
                    .catalog
                    .nav
                    .presets
                    .iter()
                    .enumerate()
                    .filter(|(_, p)| p.view == tab)
                    .collect();
                if !mine.is_empty() {
                    ui.separator();
                    for &(at, preset) in &mine {
                        if icons::menu_item(ui, Icon::Star, &preset.name, None).clicked() {
                            act = Some(Act::Nav(NavAct::Preset(at)));
                        }
                    }
                    ui.menu_button("프리셋 삭제", |ui| {
                        for &(at, preset) in &mine {
                            if icons::menu_item(ui, Icon::Trash, &preset.name, None).clicked() {
                                act = Some(Act::Nav(NavAct::DeletePreset(at)));
                                ui.close_menu();
                            }
                        }
                    });
                }
                ui.separator();
                ui.horizontal(|ui| {
                    let field = ui.add(
                        egui::TextEdit::singleline(&mut edits.preset_name)
                            .char_limit(40)
                            .desired_width(150.)
                            .hint_text("새 프리셋 이름"),
                    );
                    let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    let named = !edits.preset_name.trim().is_empty();
                    let save = ui
                        .add_enabled_ui(named, |ui| {
                            icons::icon_button(
                                ui,
                                Icon::Check,
                                "저장 — 지금의 필터·정렬·밀도를 이 이름으로 저장해요",
                            )
                        })
                        .inner
                        .clicked();
                    if named && (save || enter) {
                        act = Some(Act::Nav(NavAct::SavePreset));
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
            Act::Nav(change) => self.revamp_nav_act(change),
            Act::Batch(action) => self.catalog_batch_action(self.catalog_batch_ids(), action),
            Act::Tool(tool) => self.revamp_tool(tool),
        }
    }

    pub(super) fn revamp_nav_act(&mut self, change: NavAct) {
        use super::nav::*;
        let tab = self.catalog.tab.min(1);
        match change {
            NavAct::Builtin(k) => {
                let undo = self.revamp_preset_undo();
                apply_builtin(k, self.revamp_nav_mut());
                self.toast = format!("보기 프리셋 ‘{}’ 적용", BUILTIN[k.min(4)].0);
                self.revamp_offer(undo);
            }
            NavAct::Preset(at) => {
                let Some(preset) = self
                    .catalog
                    .nav
                    .presets
                    .get(at)
                    .filter(|p| p.view == tab)
                    .cloned()
                else {
                    return;
                };
                let undo = self.revamp_preset_undo();
                preset.apply(self.revamp_nav_mut());
                if preset.both_unfiled {
                    self.revamp_show_unfiled();
                }
                if let Some(density) = preset
                    .density
                    .filter(|&d| (d as usize) < style::PRESETS.len())
                {
                    let mut view = self.catalog.styles.views[tab].clone();
                    view.apply_preset(density as usize);
                    self.catalog.set_view_style(tab, view);
                }
                self.toast = format!("보기 프리셋 ‘{}’ 적용", preset.name);
                self.revamp_offer(undo);
            }
            NavAct::SavePreset => {
                let name = self.catalog.revamp.preset_name.trim().to_string();
                if name.is_empty() {
                    return;
                }
                if self.catalog.view_read_only() {
                    self.toast =
                        "저장된 보기 설정을 이 버전이 읽을 수 없어 저장할 수 없어요".into();
                    return;
                }
                let preset = self.catalog.styles.views[tab].preset;
                let density = (preset < style::CUSTOM).then_some(preset);
                let snapshot =
                    Preset::capture(name.clone(), tab, &self.catalog.nav.views[tab], density);
                if self.catalog.nav.add_preset(snapshot) {
                    self.catalog.revamp.preset_name.clear();
                    self.toast = format!("보기 프리셋 ‘{name}’을(를) 저장했어요");
                } else {
                    self.toast = format!("프리셋은 {PRESET_LIMIT}개까지 저장할 수 있어요");
                }
            }
            NavAct::NewMine => self.revamp_new_mine(),
            NavAct::GroupOrder(scope) => self.revamp_open_sort(scope),
            NavAct::Rules => self.catalog.revamp.rules.manager = true,
            NavAct::Summary => {
                let on = !self.catalog.m5.summary;
                if self.catalog.m5.set_summary(on) {
                    self.saving.request();
                }
            }
            NavAct::Card(change) => {
                if self.catalog.m5.set_cards(|c| match change {
                    CardChange::Density(k) => {
                        c.density = super::cards::Density::ALL[usize::from(k).min(2)];
                    }
                    CardChange::Width(w) => c.width = w,
                    CardChange::Rows(n) => c.detail_rows = n,
                    CardChange::Description => c.description = !c.description,
                }) {
                    self.saving.request();
                }
            }
            NavAct::RecentShow(_)
            | NavAct::RecentDays(_)
            | NavAct::RecentOpened(_)
            | NavAct::RecentStale(_) => {
                if self.catalog.m5.set_recent(|r| match change {
                    NavAct::RecentShow(k) => r.shown ^= 1 << k,
                    NavAct::RecentDays(d) => r.days = d,
                    NavAct::RecentOpened(n) => r.opened = n,
                    NavAct::RecentStale(d) => r.stale = d,
                    _ => {}
                }) {
                    self.saving.request();
                }
            }
            NavAct::DeletePreset(at) => {
                let name = self
                    .catalog
                    .nav
                    .presets
                    .get(at)
                    .map(|p| p.name.clone())
                    .unwrap_or_default();
                self.catalog.nav.remove_preset(at);
                self.toast = format!("보기 프리셋 ‘{name}’을(를) 지웠어요");
            }
            other => {
                let nav = self.revamp_nav_mut();
                match other {
                    NavAct::Sort(k) => nav.sort = k,
                    NavAct::GroupSort(k) => nav.group_sort = k,
                    NavAct::Status(k) => nav.status = k,
                    NavAct::Period(k) => nav.period = k,
                    NavAct::Kind(k) => nav.kind = k,
                    NavAct::Schedule(k) => nav.schedule = k,
                    NavAct::SearchScope(k) => nav.search_scope = k,
                    NavAct::BodySearch => nav.body_search = !nav.body_search,
                    NavAct::Descendants => nav.descendants = !nav.descendants,
                    NavAct::SkipArchive => nav.skip_archive = !nav.skip_archive,
                    NavAct::Labels => nav.labels = !nav.labels,
                    NavAct::BothUnfiled => {
                        nav.both_unfiled = !nav.both_unfiled;
                        if nav.both_unfiled && nav.layout == super::nav::LAYOUT_CARDS {
                            nav.layout = super::nav::LAYOUT_THREE;
                        }
                    }
                    NavAct::Starred => nav.starred = !nav.starred,
                    NavAct::ClearFilters => {
                        nav.both_unfiled = false;
                        nav.status = 0;
                        nav.period = 0;
                        nav.kind = 0;
                        nav.schedule = 0;
                        nav.starred = false;
                    }
                    NavAct::Kanban => {
                        nav.kanban = true;
                        nav.layout = super::nav::LAYOUT_CARDS;
                        nav.both_unfiled = false;
                    }
                    NavAct::Layout(k) => {
                        nav.layout = k;
                        nav.kanban = false;
                        if k == super::nav::LAYOUT_CARDS {
                            nav.both_unfiled = false;
                        }
                    }
                    NavAct::Details => nav.details = !nav.details,
                    NavAct::Empty => nav.show_empty = !nav.show_empty,
                    NavAct::Smart => nav.smart = !nav.smart,
                    NavAct::Dates => nav.dates = !nav.dates,
                    _ => {}
                }
                if matches!(other, NavAct::BothUnfiled) && nav.both_unfiled {
                    self.revamp_show_unfiled();
                }
                if matches!(other, NavAct::Layout(_) | NavAct::Kanban) {
                    self.catalog.revamp.peek = false;
                    self.catalog.revamp.card_return = false;
                }
            }
        }
        self.catalog.dragging = None;
        self.saving.request();
    }

    /// Selects the view's unfiled memos and opens their group.
    fn revamp_show_unfiled(&mut self) {
        let node = if self.revamp_tab() == FOLDER_TAB {
            super::index::Location::Folder(None)
        } else {
            super::index::Location::Project(ProjectBranch::Unfiled)
        };
        self.revamp_select(node, true);
        self.catalog.revamp.folder_unfiled_open = true;
        self.catalog.project_expanded.insert(ProjectBranch::Unfiled);
    }

    pub(super) fn revamp_tool(&mut self, tool: Tool) {
        let tab = self.catalog.tab.min(1);
        match tool {
            Tool::NewMemo => {
                let id = if tab == FOLDER_TAB {
                    self.revamp_new_folder_memo()
                } else {
                    self.revamp_new_project_memo()
                };
                self.catalog.revamp.travel.created = Some(id);
            }
            Tool::NewFolder => {
                if self.catalog.tab == FOLDER_TAB {
                    // Shown while empty this session (M4.5 R07).
                    let id = self.catalog.create_folder();
                    self.catalog.revamp.fresh_folders.insert(id);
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
                self.catalog.revamp.smart[FOLDER_TAB] = None;
                self.catalog.revamp.mine[FOLDER_TAB] = None;
            }
            Tool::Manual => self.catalog.folder_manual = !self.catalog.folder_manual,
            Tool::Manage => self.extra.project_manager = true,
            Tool::Notebook => self.open_project_dock(),
            Tool::Style => self.revamp_open_style_dialog(),
            Tool::Favorite => {
                if let Some(key) = self.revamp_selected_key() {
                    self.revamp_toggle_favorite(key);
                }
            }
            Tool::ExpandAll => self.revamp_expand_all_undoable(true),
            Tool::CollapseAll => self.revamp_expand_all_undoable(false),
            Tool::Completed | Tool::Wiki => {
                let bucket = if tool == Tool::Completed {
                    super::index::Bucket::Completed
                } else {
                    super::index::Bucket::Wiki
                };
                let nav = self.revamp_nav_mut();
                if tool == Tool::Completed {
                    nav.completed = !nav.completed;
                } else {
                    nav.wiki = !nav.wiki;
                }
                self.catalog.revamp.options[tab].reset_bucket(bucket);
                self.catalog.dragging = None;
            }
            Tool::Select => {
                if self.catalog.selection.active {
                    self.catalog.selection.clear();
                } else {
                    self.catalog.selection.active = true;
                }
            }
            Tool::AutoSort => self.revamp_open_suggestions(),
            Tool::MoveFolder => self.revamp_open_picker(self.catalog_batch_ids()),
            Tool::Colors => self.revamp_open_color_apply(self.catalog_batch_ids()),
            Tool::Unlink => {
                let action = if tab == FOLDER_TAB {
                    BatchAction::Folder(None)
                } else {
                    BatchAction::Project(None)
                };
                self.catalog_batch_action(self.catalog_batch_ids(), action);
            }
            Tool::Trash => self.catalog_batch_action(self.catalog_batch_ids(), BatchAction::Trash),
            Tool::Targets => self.catalog.folder_drop_list = !self.catalog.folder_drop_list,
            Tool::Undo => self.catalog_history(false),
            Tool::Redo => self.catalog_history(true),
            Tool::Settings => {
                self.catalog.revamp.settings_view = self.catalog.tab.min(FOLDER_TAB);
                self.settings = true;
                self.desktop.settings_tab = super::appearance::SETTINGS_TAB;
            }
            Tool::Sort | Tool::Filter | Tool::View | Tool::Presets | Tool::Count | Tool::Done => {}
        }
    }

    /// "새 메모" of the project view: made in the selected location, in the
    /// color of its project. Existing memos keep theirs.
    /// A new memo at `location` with the project color policy: what every
    /// host shares (M5-6). Selecting and opening it is the host's own.
    pub(super) fn revamp_create_project_memo(&mut self, location: ProjectLocation) -> usize {
        let id = self.add_note(None);
        self.place_project_note(id, location);
        self.take_project_color(id);
        id
    }

    /// A memo with just a title at `location`, typed on a card's line
    /// (M5.6): no window opens and nothing is selected; the project color
    /// policy as for every new memo.
    pub(super) fn revamp_quick_project_memo(
        &mut self,
        location: ProjectLocation,
        title: &str,
    ) -> usize {
        let id = self.data.notes.len();
        let mut note = Note::new(title, None, id);
        note.body.clear();
        self.data.notes.push(note);
        self.note_new_color(id);
        self.place_project_note(id, location);
        self.take_project_color(id);
        self.saving.request();
        id
    }

    pub(super) fn revamp_new_project_memo(&mut self) -> usize {
        if let Some(id) = self.revamp_new_smart_memo() {
            return id;
        }
        // An ambiguous smart group has no destination.
        let target = if self.catalog.revamp.smart[PROJECT_TAB].is_some()
            || self.catalog.revamp.mine[PROJECT_TAB].is_some()
        {
            None
        } else {
            self.revamp_project_target()
        };
        let location = target.unwrap_or(ProjectLocation::root(None));
        let id = self.revamp_create_project_memo(location);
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
    const TABS: [&str; 4] = ["프로젝트", "폴더", "목록", "관계 보드"];

    /// Every button has a name and shows no text of its own.
    fn icon_only(out: &egui::FullOutput) -> HashMap<u64, Node> {
        icon_only_where(out, |_| true)
    }

    /// `icon_only` for the buttons `keep` picks (a dialog drawn over the
    /// view puts its own text over the view's buttons).
    fn icon_only_where(out: &egui::FullOutput, keep: impl Fn(&Node) -> bool) -> HashMap<u64, Node> {
        let buttons = nodes(out, Role::Button);
        // Shapes in paint order, each text with its index: a text painted
        // before an opaque frame that covers the button (a dialog drawn over
        // the view) is hidden behind it and is not the button's.
        let all = super::super::appearance::tests::shapes(out);
        let shown: Vec<(usize, String, egui::Rect)> = all
            .iter()
            .enumerate()
            .filter_map(|(at, s)| match s {
                egui::Shape::Text(t) => Some((
                    at,
                    t.galley
                        .rows
                        .iter()
                        .flat_map(|row| row.glyphs.iter().map(|g| g.chr))
                        .collect(),
                    t.galley.rect.translate(t.pos.to_vec2()),
                )),
                _ => None,
            })
            .collect();
        // 자동분류 has its name beside it: it is looked for by that.
        let named = |n: &Node| n.label.starts_with("자동분류 — ");
        for node in buttons
            .values()
            .filter(|n| !TABS.contains(&n.label.as_str()) && !named(n) && keep(n))
        {
            let inner = node.rect.shrink(1.);
            // A frame much larger than the button and mostly opaque (a
            // dialog window; not a shadow, a hover wash or the button's own
            // fill) hides whatever was painted before it.
            let front = all
                .iter()
                .rposition(|s| {
                    matches!(s, egui::Shape::Rect(r)
                        if r.fill.a() >= 0x60
                            && r.rect.contains_rect(node.rect)
                            && r.rect.area() > node.rect.area() * 4.)
                })
                .unwrap_or(0);
            if let Some((_, text, _)) = shown.iter().find(|(at, t, r)| {
                *at > front && !t.trim().is_empty() && inner.contains(r.center())
            }) {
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

    /// It takes no other tool's place for its name.
    #[test]
    fn sorting_tells_its_name_where_there_is_room() {
        for tab in [PROJECT_TAB, FOLDER_TAB] {
            let mut before = 0;
            for width in (300..=1100).step_by(20) {
                let ctx = egui::Context::default();
                ctx.enable_accesskit();
                let mut app = App::sample(chrono::Local::now().date_naive());
                app.catalog.tab = tab;
                let out = settle(&mut app, &ctx, width as f32);
                let all = nodes(&out, Role::Button);
                let tools = [
                    "새 ",
                    "정렬",
                    "필터",
                    "보기 모드",
                    "여러 개 선택",
                    "자동분류 — ",
                ];
                let there = |t: &&str| all.values().any(|n| n.label.starts_with(*t));
                let shown = tools.iter().filter(|t| there(t)).count();
                assert!(shown >= before, "{shown} tools at {width}, {before} before");
                before = shown;
                // The row of the unfiled memos has a wand of its own.
                let named = all
                    .values()
                    .any(|n| n.label.starts_with("자동분류 — ") && n.rect.width() > 40.);
                assert!(!named || shown == tools.len(), "at {width}");
                assert!(named || width < 700, "at {width}");
            }
        }
    }

    #[test]
    fn v07_every_view_action_is_an_icon_with_a_name_and_no_text_buttons_remain() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut app = app();
        let out = settle(&mut app, &ctx, 1200.);
        let buttons = icon_only(&out);
        for (label, toggled, disabled) in [
            ("새 폴더 — 최상위에 만들어요", None, false),
            ("정렬 — 최근순", None, false),
            ("여러 개 선택 — 꺼짐", Some(Toggled::False), false),
            ("더 보기", None, false),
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
        // What is used less often is in the menu, by name.
        let more = by_label(&buttons, "더 보기").rect;
        click_at(&mut app, &ctx, 1200., more.center());
        let menu = nodes(&run(&mut app, &ctx, 1200., Vec::new()), Role::Button);
        for (label, toggled, disabled) in [
            ("최상위", Some(Toggled::True), false),
            ("수동 정렬", Some(Toggled::False), false),
            ("색상 및 스타일", None, true),
            ("즐겨찾기", Some(Toggled::False), true),
            ("모두 펼치기", None, false),
            ("실행 취소", None, true),
            ("다시 실행", None, true),
        ] {
            let node = by_label(&menu, label);
            assert_eq!(
                (node.toggled, node.disabled),
                (toggled, disabled),
                "{label}"
            );
        }
        click_at(&mut app, &ctx, 1200., egui::pos2(700., 700.));
        // 완료·위키 그룹 펼치기 moved from the toolbar into the view menu
        // (M5.6), with their icons (VIEW_TOGGLES) and on states.
        assert!(!buttons
            .values()
            .any(|n| n.label.starts_with("완료 그룹") || n.label.starts_with("위키 그룹")));
        let view = by_label(&buttons, "보기 모드 — ").rect;
        click_at(&mut app, &ctx, 1200., view.center());
        let menu = nodes(&run(&mut app, &ctx, 1200., Vec::new()), Role::Button);
        for label in ["완료 그룹 펼치기", "위키 그룹 펼치기"] {
            assert_eq!(
                by_label(&menu, label).toggled,
                Some(Toggled::False),
                "{label}"
            );
        }
        click_at(
            &mut app,
            &ctx,
            1200.,
            by_label(&menu, "완료 그룹 펼치기").rect.center(),
        );
        assert!(
            app.catalog.nav.views[FOLDER_TAB].completed,
            "the menu item works"
        );
        app.catalog.nav.views[FOLDER_TAB].completed = false;
        // Selecting in the folder view; a memo in the preview. The
        // selection's commands lead with their names (M5.6, SPEC 3.5 as
        // changed); everything else stays an icon.
        app.catalog.folder_selected = Some(0);
        app.catalog.selection.active = true;
        app.catalog.selection.items.extend([0, 5]);
        app.catalog.selected = Some(5);
        let out = settle(&mut app, &ctx, 1200.);
        let buttons = icon_only_where(&out, |n| !named(n));
        for label in [
            "새 하위 폴더 — ‘A’ 아래에 만들어요",
            "여러 개 선택 — 켜짐",
            "크게 열기",
        ] {
            assert!(!by_label(&buttons, label).disabled, "{label}");
        }
        let all = nodes(&out, Role::Button);
        let shown = texts(&out);
        for (tip, name) in NAMED {
            let node = by_label(&all, tip);
            assert!(!node.disabled, "{tip}");
            assert!(
                shown
                    .iter()
                    .any(|(t, r)| t == name && node.rect.contains(r.center())),
                "‘{tip}’ shows ‘{name}’"
            );
        }
        for browsing in ["즐겨찾기", "모두 펼치기", "모두 접기", "보기 프리셋"] {
            assert!(
                !all.values().any(|n| n.label.starts_with(browsing)),
                "{browsing} waits while selecting"
            );
        }
        let count = shown
            .iter()
            .find(|(t, _)| t == "2개 선택")
            .expect("count stays text")
            .1;
        let moving = by_label(&all, "이동 — ").rect;
        let new_folder = by_label(&all, "새 하위 폴더 — ").rect;
        assert!(
            count.right() <= moving.left() && moving.right() <= new_folder.left(),
            "the selection's commands come first"
        );
        // The project view while selecting.
        app.catalog.tab = PROJECT_TAB;
        app.catalog.project_branch = Some(ProjectBranch::Project(0));
        app.catalog.selected = None;
        let out = settle(&mut app, &ctx, 1200.);
        let buttons = icon_only_where(&out, |n| !named(n));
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
        by_label(&buttons, "적용 — 이 색과 글꼴 설정을 저장해요");
        by_label(&buttons, "취소 — 바꾸지 않고 닫아요");
        by_label(&buttons, "기본값 복원 — ");
        let swatches = nodes(&out, Role::RadioButton);
        assert!(swatches.values().any(|n| n.label == "색 #E57373"));
        app.catalog.revamp.style_dialog = None;
        app.catalog.set_project_color(0, Some(style::PALETTE[0]));
        app.revamp_open_color_apply(vec![0, 1, 2]);
        let out = settle(&mut app, &ctx, 1200.);
        let buttons = icon_only_where(&out, DIALOG);
        by_label(&buttons, "적용 — 메모 2개의 색을 바꿔요");
        by_label(&buttons, "취소 — 메모 색을 바꾸지 않고 닫아요");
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
        by_label(&buttons, "적용 — 메모 1개를 고른 범위로 완료 처리해요");
        by_label(&buttons, "취소 — 바꾸지 않고 닫아요");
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
        // A locked memo in the preview says in words what can be done.
        app.catalog.revamp.style_dialog = None;
        app.data.notes[5].locked = true;
        app.catalog.selected = Some(5);
        let out = settle(&mut app, &ctx, 1200.);
        by_label(&nodes(&out, Role::Button), "잠금 해제");
    }

    /// The selection's named commands (M5.6): button name start, shown name.
    const NAMED: [(&str, &str); 4] = [
        ("이동 — 선택한 메모 2개", "이동…"),
        ("완료 상태 바꾸기 — 선택한 메모 2개", "완료 처리"),
        ("분류 해제 — 선택한 메모 2개", "분류 해제"),
        ("휴지통으로 이동 — 선택한 메모 2개", "휴지통"),
    ];

    /// One of the selection's named commands, whatever the count.
    fn named(n: &Node) -> bool {
        [
            "이동 — ",
            "완료 상태 바꾸기 — ",
            "분류 해제 — ",
            "휴지통으로 이동 — ",
        ]
        .iter()
        .any(|p| n.label.starts_with(p))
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
                    3 => ui::apply(&ctx, ui::Palette::dark(false), family.clone(), 14.),
                    v => ui::apply(&ctx, ui::Palette::light(v), family.clone(), 14.),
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
            (Tool::Notebook, Icon::Detach),
            (Tool::Style, Icon::Palette),
            (Tool::Sort, Icon::Sort),
            (Tool::Select, Icon::SelectMulti),
            (Tool::MoveFolder, Icon::MoveFolder),
            (Tool::Done, Icon::CircleCheck),
            (Tool::Colors, Icon::Palette),
            (Tool::Trash, Icon::Trash),
            (Tool::Undo, Icon::Undo),
            (Tool::Redo, Icon::Redo),
        ] {
            assert!(all.contains(&(tool, icon)), "{tool:?} is {icon:?}");
        }
        // The group toggles keep their glyphs in the view menu (M5.6).
        for (tool, icon) in [(Tool::Completed, Icon::Check), (Tool::Wiki, Icon::Book)] {
            assert!(
                VIEW_TOGGLES.iter().any(|&(t, i, _)| (t, i) == (tool, icon)),
                "{tool:?} is {icon:?}"
            );
            assert!(
                !all.iter().any(|&(t, _)| t == tool),
                "{tool:?} left the toolbar"
            );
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
            "새 폴더 — 최상위에 만들어요",
            "정렬 — 최근순",
            "필터 — 꺼짐",
            "여러 개 선택 — 꺼짐",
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
        // Back to 여러 개 선택 with Shift+Tab, then Space switches it.
        let manual = "여러 개 선택 — 꺼짐";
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
        assert!(app.catalog.selection.active, "Space toggles");
        let out = run(&mut app, &ctx, 1200., Vec::new());
        assert_eq!(
            nodes(&out, Role::Button)
                .values()
                .find(|n| n.label.starts_with("여러 개 선택"))
                .and_then(|n| n.toggled),
            Some(Toggled::True),
            "the on state is told"
        );
        app.revamp_tool(Tool::Select);
        // Shift+Tab reaches 새 폴더; Enter makes exactly one folder.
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
        // M4 added navigation tools (favorite, expand, filter, view mode,
        // presets, unfile): a wide window shows them all, narrow ones keep
        // settings, hidden folders and More.
        for width in [300., 420., 1200.] {
            let out = settle(&mut app, &ctx, width);
            // Every button but the selection's named commands is an icon;
            // none of them overlaps another.
            icon_only_where(&out, |n| !named(n));
            let buttons = nodes(&out, Role::Button);
            let settings = by_label(&buttons, "보기 설정 — ");
            assert!(
                settings.rect.right() <= width,
                "settings stays inside at {width}"
            );
            by_label(&buttons, "숨긴 폴더 관리 — ");
            if width < 600. {
                let more = by_label(&buttons, "더 보기");
                assert!(more.rect.right() <= width);
            } else {
                assert!(
                    !buttons.values().any(|n| n.label.starts_with("더 보기")),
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
        let more = by_label(&nodes(&out, Role::Button), "더 보기").rect;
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

    fn click_at(app: &mut App, ctx: &egui::Context, width: f32, at: egui::Pos2) {
        let press = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        run(
            app,
            ctx,
            width,
            vec![egui::Event::PointerMoved(at), press(true)],
        );
        run(app, ctx, width, vec![press(false)]);
        run(app, ctx, width, Vec::new());
    }

    #[test]
    fn m56_the_selection_moves_with_its_named_button() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut app = app();
        app.catalog.selection.active = true;
        app.catalog.selection.items.extend([0, 5]);
        let out = settle(&mut app, &ctx, 1200.);
        let moving = by_label(&nodes(&out, Role::Button), "이동 — 선택한 메모 2개").rect;
        click_at(&mut app, &ctx, 1200., moving.center());
        let mut ids = app
            .catalog
            .revamp
            .picker
            .as_ref()
            .expect("the move dialog opens")
            .ids
            .clone();
        ids.sort_unstable();
        assert_eq!(ids, [0, 5]);
    }

    #[test]
    fn m56_filters_in_use_show_as_chips_whose_x_turns_one_off() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut app = app();
        let chips = |out: &egui::FullOutput| -> Vec<String> {
            nodes(out, Role::Button)
                .into_values()
                .map(|n| n.label)
                .filter(|l| l.starts_with("필터 끄기") || l.starts_with("필터 모두 끄기"))
                .collect()
        };
        let out = settle(&mut app, &ctx, 1200.);
        assert!(chips(&out).is_empty(), "no filter, no chip");
        // Two filters: their names are text, each ✕ an icon with a name
        // (no text button: SPEC 3.5).
        app.catalog.nav.views[FOLDER_TAB].starred = true;
        app.catalog.nav.views[FOLDER_TAB].schedule = 3;
        let out = settle(&mut app, &ctx, 1200.);
        let buttons = icon_only(&out);
        let starred = by_label(&buttons, "필터 끄기 — 중요만").rect;
        by_label(&buttons, "필터 끄기 — 기한 초과");
        for name in ["중요만", "기한 초과"] {
            assert!(texts(&out).iter().any(|(t, _)| t == name), "{name}");
        }
        click_at(&mut app, &ctx, 1200., starred.center());
        let nav = &app.catalog.nav.views[FOLDER_TAB];
        assert!(!nav.starred, "that filter is off");
        assert_eq!(nav.schedule, 3, "the other stays");
        // Three panes show them above the list.
        app.catalog.nav.views[FOLDER_TAB].layout = super::super::nav::LAYOUT_THREE;
        let out = settle(&mut app, &ctx, 1200.);
        assert_eq!(chips(&out), ["필터 끄기 — 기한 초과"]);
        // Too little room: one chip for all, whose ✕ clears them.
        app.catalog.nav.views[FOLDER_TAB].layout = super::super::nav::LAYOUT_TWO;
        app.catalog.nav.views[FOLDER_TAB].starred = true;
        let out = settle(&mut app, &ctx, 300.);
        assert_eq!(chips(&out), ["필터 모두 끄기 — 기한 초과 · 중요만"]);
        let all = by_label(&nodes(&out, Role::Button), "필터 모두 끄기").rect;
        click_at(&mut app, &ctx, 300., all.center());
        assert!(!app.catalog.nav.views[FOLDER_TAB].filtering());
        // The cards narrowed by a filter say so too.
        app.catalog.tab = PROJECT_TAB;
        app.catalog.nav.views[PROJECT_TAB].layout = super::super::nav::LAYOUT_CARDS;
        app.catalog.nav.views[PROJECT_TAB].starred = true;
        let out = settle(&mut app, &ctx, 1200.);
        by_label(&icon_only(&out), "필터 끄기 — 중요만");
    }
}
