//! The boundary for other windows that list projects (M5-6).
//!
//! This build has one host, the main window, and no detached project list.
//! A port with one (an existing detached window) gives that window a
//! `CardHost` with its own `HostId` and calls `revamp_card_host_ui` inside
//! the window's own drawing when its list is set to cards. Nothing here
//! makes or changes a window.
//!
//! Hosts share the data: memos, projects, statuses, the project color
//! provider and the numbers on the cards (`revamp_cards`, the main view's
//! calculation). Each keeps its own state: the selected project and memo,
//! search and filters, folded statuses, scroll, card size, the memos it is
//! dragging, and its popups (all under its own egui ID). A change a host
//! asks for is applied once by `revamp_host_command`, on the App's own
//! paths (undo included); every host sees it on its next frame, and no
//! host's selection is moved by another's change. A read-only host's
//! policy refuses changes, and its controls are shown disabled.
//!
//! Smart folders and classification rules are not offered to hosts. The
//! porting guide is in `docs/catalog-revamp/M5-6.md`.
// The entry points are a port's: this build only calls them in tests.
#![cfg_attr(not(test), allow(dead_code))]

use super::cards::{
    columns, CardInputs, CardSettings, Density, Grid, GridRow, CARD_GAP, HEADER_ROW,
};
use super::nav::{NavPrefs, ProjectStatus};
use super::projects::ProjectLocation;
use super::style::ProjectColors;
use super::*;
use crate::icons::{self, Icon};
use std::rc::Rc;

/// Which window draws a project list.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(crate) struct HostId(pub u16);

/// The main window (it keeps its state in `Catalog`).
pub(crate) const MAIN_HOST: HostId = HostId(0);

/// What a host's own policy lets it change.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) enum Access {
    #[default]
    Edit,
    /// Watching only: no completing, adding or moving.
    ReadOnly,
}

/// How a host lists projects: its own list (the default) or compact cards.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) enum ListMode {
    #[default]
    List,
    Cards,
}

/// One host's own state: nothing in it is shared.
pub(crate) struct CardHost {
    pub id: HostId,
    pub access: Access,
    pub mode: ListMode,
    pub selected_project: Option<usize>,
    pub selected_note: Option<usize>,
    /// The search as typed.
    pub query: String,
    /// The host's filters (기간·스티커·일정·중요), group order and folded
    /// statuses (`set_starred`, its status headers).
    pub(super) nav: NavPrefs,
    /// Compact cards; the width is the host's (`set_min_width`).
    pub(super) settings: CardSettings,
    /// Memos the host's own list is dragging (set by the host).
    pub dragging: Option<Vec<usize>>,
    cache: Option<(u64, Rc<Grid>)>,
}

impl CardHost {
    pub(crate) fn new(id: HostId, access: Access) -> Self {
        Self {
            id,
            access,
            mode: ListMode::List,
            selected_project: None,
            selected_note: None,
            query: String::new(),
            nav: NavPrefs::default(),
            settings: CardSettings {
                density: Density::Compact,
                width: 180,
                ..CardSettings::default()
            },
            dragging: None,
            cache: None,
        }
    }

    /// The host's own egui ID: its widgets, scroll and popups never meet
    /// another host's.
    pub(crate) fn salt(&self) -> egui::Id {
        egui::Id::new(("catalog_card_host", self.id.0))
    }

    fn editable(&self) -> bool {
        self.access == Access::Edit
    }

    /// The narrowest a card may be (180–400 pt): the host's own size.
    pub(crate) fn set_min_width(&mut self, width: u16) {
        self.settings.width = width;
        self.settings = self.settings.sanitized();
    }

    /// The host's own 중요 filter.
    pub(crate) fn set_starred(&mut self, on: bool) {
        self.nav.starred = on;
    }
}

/// What a host asks the App to change.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum CardCommand {
    /// Complete or reopen a memo (a period memo asks which day, as
    /// everywhere).
    Complete { note: usize, done: bool },
    /// A new memo at a project's root, selected in that host.
    NewMemo { project: usize },
    /// Memos to a project's root; their general folders stay.
    Move { notes: Vec<usize>, project: usize },
}

/// Why a command was not applied (nothing changed).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Refused {
    /// The host's policy is read-only.
    ReadOnly,
    /// A memo or project that is gone, hidden or not a place for memos.
    Invalid,
}

impl App {
    /// A host's cards: the shared numbers for its own search, filters and
    /// size, worked out again only when one of them changed.
    pub(super) fn revamp_host_grid(&mut self, host: &mut CardHost, today: NaiveDate) -> Rc<Grid> {
        let index = self.revamp_index();
        let query = host.query.trim().to_lowercase();
        let nav = host.nav.sanitized();
        let inputs = CardInputs {
            nav: &nav,
            query: &query,
            branch: host.selected_project.map(ProjectBranch::Project),
            settings: host.settings.sanitized(),
            reads: self.data.notes.revision(),
            found: None,
        };
        let key = self.revamp_card_key(today, &inputs);
        if let Some((at, grid)) = &host.cache {
            if *at == key {
                return grid.clone();
            }
        }
        let grid = Rc::new(self.revamp_cards(&index, today, &inputs));
        host.cache = Some((key, grid.clone()));
        grid
    }

    /// Apply a host's command once, on the App's own paths. Nothing of any
    /// other host (the main window included) moves with it.
    pub(crate) fn revamp_host_command(
        &mut self,
        host: &mut CardHost,
        command: CardCommand,
    ) -> Result<(), Refused> {
        if !host.editable() {
            return Err(Refused::ReadOnly);
        }
        match command {
            CardCommand::Complete { note, done } => {
                if !self.catalog_actionable(note) {
                    return Err(Refused::Invalid);
                }
                self.done_at(note, None, done);
            }
            CardCommand::NewMemo { project } => {
                let place = ProjectLocation::root(Some(project));
                if !self.valid_project_location(place) {
                    return Err(Refused::Invalid);
                }
                let id = self.revamp_create_project_memo(place);
                host.selected_note = Some(id);
            }
            CardCommand::Move { notes, project } => {
                let place = ProjectLocation::root(Some(project));
                if notes.is_empty()
                    || !self.valid_project_location(place)
                    || !notes.iter().all(|&id| self.catalog_actionable(id))
                {
                    return Err(Refused::Invalid);
                }
                self.catalog_move_to_project(&notes, place);
            }
        }
        Ok(())
    }

    /// The color edge of a host's card: the provider's color (`colors`: the
    /// host's own store, else this workspace's), else the theme's.
    pub(crate) fn revamp_host_card_color(
        &self,
        ui: &egui::Ui,
        colors: Option<&dyn ProjectColors>,
        p: usize,
    ) -> egui::Color32 {
        let color = match colors {
            Some(colors) => colors.project_color(p),
            None => self.catalog.project_color(p),
        };
        let mark = |c| super::style::mark(super::style::rgb(c), ui::t(ui).bg);
        color.map_or(ui::t(ui).line_strong, mark)
    }

    /// A host's compact cards, inside the host's own window. Returns the
    /// one change the user asked for this frame (to hand to
    /// `revamp_host_command`); clicks that only select or fold stay in the
    /// host. A read-only host shows its controls disabled.
    pub(crate) fn revamp_card_host_ui(
        &mut self,
        ui: &mut egui::Ui,
        host: &mut CardHost,
        colors: Option<&dyn ProjectColors>,
    ) -> Option<CardCommand> {
        let grid = self.revamp_host_grid(host, Local::now().date_naive());
        let this: &App = self;
        let mut command = None;
        ui.push_id(host.salt(), |ui| {
            if grid.cards() == 0 {
                ui::hint(ui, "보이는 프로젝트가 없어요");
                return;
            }
            let settings = host.settings.sanitized();
            let width = (ui.available_width() - 4.).max(1.);
            let cols = columns(width, f32::from(settings.width));
            let card_w = ((width - CARD_GAP * (cols as f32 - 1.)) / cols as f32).max(1.);
            let card_h = settings.height(0.);
            let rows = super::cards::grid_rows(&grid, cols, card_h);
            let total = rows.last().map_or(0., |(_, y, h)| y + h);
            let released = ui.input(|i| i.pointer.any_released());
            let pointer = ui.input(|i| i.pointer.interact_pos());
            egui::ScrollArea::vertical()
                .id_salt("cards")
                .auto_shrink([false, false])
                .show_viewport(ui, |ui, view| {
                    let origin = ui.min_rect().min;
                    ui.set_height(total);
                    for &(row, y, h) in &rows {
                        if y + h < view.min.y || y > view.max.y {
                            continue;
                        }
                        let top = origin + Vec2::new(0., y);
                        match row {
                            GridRow::Header(k) => {
                                let (status, cards, folded) = &grid.sections[k];
                                let rect =
                                    egui::Rect::from_min_size(top, Vec2::new(width, HEADER_ROW));
                                let label = format!("{} {}", status.title(), cards.len());
                                let r = ui.interact(
                                    rect,
                                    ui.id().with(("status", status.code())),
                                    Sense::click(),
                                );
                                r.widget_info(|| {
                                    egui::WidgetInfo::selected(
                                        egui::WidgetType::CollapsingHeader,
                                        true,
                                        !folded,
                                        &label,
                                    )
                                });
                                ui.painter().text(
                                    egui::pos2(rect.left() + 4., rect.center().y),
                                    egui::Align2::LEFT_CENTER,
                                    format!("{} {label}", if *folded { "▸" } else { "▾" }),
                                    egui::FontId::proportional(13.),
                                    ui::t(ui).ink,
                                );
                                if r.clicked() {
                                    fold(&mut host.nav, *status);
                                }
                            }
                            GridRow::Cards(k, first) => {
                                for (c, card) in
                                    grid.sections[k].1.iter().skip(first).take(cols).enumerate()
                                {
                                    let rect = egui::Rect::from_min_size(
                                        top + Vec2::new(c as f32 * (card_w + CARD_GAP), 0.),
                                        Vec2::new(card_w, card_h),
                                    );
                                    if let Some(c) =
                                        this.revamp_host_card(ui, rect, card, host, colors)
                                    {
                                        command = Some(c);
                                    }
                                    // The host's own drag ends on a card: its root.
                                    if host.editable()
                                        && released
                                        && pointer.is_some_and(|p| rect.contains(p))
                                    {
                                        if let Some(notes) = host.dragging.take() {
                                            command = Some(CardCommand::Move {
                                                notes,
                                                project: card.project,
                                            });
                                        }
                                    }
                                }
                            }
                        }
                    }
                });
            if released {
                // Released anywhere else: the drag is over.
                host.dragging = None;
            }
        });
        command
    }

    /// One compact card of a host.
    fn revamp_host_card(
        &self,
        ui: &mut egui::Ui,
        rect: egui::Rect,
        card: &super::cards::Card,
        host: &mut CardHost,
        colors: Option<&dyn ProjectColors>,
    ) -> Option<CardCommand> {
        let p = card.project;
        let tone = ui::t(ui);
        let selected = host.selected_project == Some(p);
        ui.painter().rect(
            rect,
            8.,
            if selected { tone.accent_soft } else { tone.bg },
            Stroke::new(1.0_f32, if selected { ui::accent(ui) } else { tone.line }),
            egui::StrokeKind::Inside,
        );
        let edge = self.revamp_host_card_color(ui, colors, p);
        ui.painter().rect_filled(
            egui::Rect::from_min_size(
                rect.min + Vec2::new(2., 8.),
                Vec2::new(4., (rect.height() - 16.).max(0.)),
            ),
            2.,
            edge,
        );
        if host.dragging.is_some() && host.editable() && ui.rect_contains_pointer(rect) {
            ui.painter().rect_stroke(
                rect,
                8.,
                Stroke::new(2_f32, ui::accent(ui)),
                egui::StrokeKind::Inside,
            );
        }
        let inner = rect.shrink2(Vec2::new(12., 8.));
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .id_salt(("card", p))
                .max_rect(inner)
                .layout(egui::Layout::top_down(egui::Align::LEFT)),
        );
        child.set_clip_rect(inner.intersect(ui.clip_rect()));
        let ui = &mut child;
        ui.spacing_mut().item_spacing.y = 2.;
        let mut command = None;
        let head = egui::Rect::from_min_size(ui.cursor().min, Vec2::new(ui.available_width(), 28.));
        ui.allocate_rect(head, Sense::hover());
        let mut tools = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(head)
                .layout(egui::Layout::right_to_left(egui::Align::Center)),
        );
        let add = tools
            .add_enabled_ui(host.editable(), |ui| {
                icons::small_icon(ui, Icon::Plus, "이 프로젝트에 새 메모")
            })
            .inner
            .on_disabled_hover_text("읽기 전용 창 — 메모를 만들 수 없어요");
        if add.clicked() {
            command = Some(CardCommand::NewMemo { project: p });
        }
        let name_rect = egui::Rect::from_min_max(
            head.min,
            egui::pos2(
                (tools.min_rect().left() - 4.).max(head.left() + 20.),
                head.bottom(),
            ),
        );
        let mut name_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(name_rect)
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        let name = &self.data.projects[p];
        if name_ui
            .add(
                egui::Label::new(RichText::new(name).strong())
                    .truncate()
                    .sense(Sense::click()),
            )
            .on_hover_text(format!("{name} — {}", card.status.title()))
            .clicked()
        {
            host.selected_project = Some(p);
        }
        let percent = card
            .rate()
            .map_or_else(|| "—".to_string(), |r| format!("{:.0}%", r * 100.));
        ui.label(
            RichText::new(format!(
                "{percent} · 미완료 {} · 완료 {}",
                card.active, card.done
            ))
            .small(),
        );
        ui.label(
            RichText::new(format!("기한 초과 {}", card.overdue))
                .small()
                .color(if card.overdue > 0 {
                    ui.visuals().error_fg_color
                } else {
                    tone.muted
                }),
        );
        command
    }
}

/// Fold or open a status in a host's own list.
fn fold(nav: &mut NavPrefs, status: ProjectStatus) {
    if let Some(at) = nav.fold_status.iter().position(|&c| c == status.code()) {
        nav.fold_status.remove(at);
    } else {
        nav.fold_status.push(status.code());
    }
}

#[cfg(test)]
mod tests {
    use super::super::appearance::tests::app;
    use super::super::style::{ProjectColorCommands, Rgb};
    use super::*;
    use egui::accesskit::Role;
    use std::cell::RefCell;

    fn today() -> NaiveDate {
        Local::now().date_naive()
    }

    /// The fixture of `appearance::tests::app` in the project view: 알파
    /// (memos 0, 1), 베타 (memo 2); memos 3–5 in no project.
    fn shared() -> App {
        let mut app = app();
        app.catalog.tab = PROJECT_TAB;
        app
    }

    fn card(app: &mut App, host: &mut CardHost, p: usize) -> super::super::cards::Card {
        app.revamp_host_grid(host, today())
            .sections
            .iter()
            .flat_map(|(_, cards, _)| cards)
            .find(|c| c.project == p)
            .cloned()
            .expect("the card")
    }

    fn frame(
        app: &mut App,
        ctx: &egui::Context,
        hosts: &mut [&mut CardHost],
        width: f32,
        events: Vec<egui::Event>,
    ) -> (egui::FullOutput, Vec<Option<CardCommand>>) {
        let mut asked = Vec::new();
        let out = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    Vec2::new(width * hosts.len() as f32, 600.),
                )),
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.horizontal_top(|ui| {
                        for host in hosts.iter_mut() {
                            ui.allocate_ui(Vec2::new(width, 580.), |ui| {
                                asked.push(app.revamp_card_host_ui(ui, host, None));
                            });
                        }
                    });
                });
            },
        );
        (out, asked)
    }

    fn named(out: &egui::FullOutput) -> Vec<(Role, String, egui::Rect, bool)> {
        let update = out
            .platform_output
            .accesskit_update
            .as_ref()
            .expect("accesskit is on");
        update
            .nodes
            .iter()
            .map(|(_, node)| {
                let b = node.bounds().unwrap_or_default();
                (
                    node.role(),
                    node.label().unwrap_or_default().to_string(),
                    egui::Rect::from_min_max(
                        egui::pos2(b.x0 as f32, b.y0 as f32),
                        egui::pos2(b.x1 as f32, b.y1 as f32),
                    ),
                    node.is_disabled(),
                )
            })
            .collect()
    }

    /// The main window's own state, which no other host may move.
    fn main_state(app: &App) -> (Option<usize>, Option<ProjectBranch>, String, bool) {
        (
            app.catalog.selected,
            app.catalog.project_branch,
            app.catalog.revamp.query[PROJECT_TAB].clone(),
            app.catalog.dragging.is_some(),
        )
    }

    #[test]
    fn d01_one_command_from_one_host_shows_in_every_host() {
        let mut app = shared();
        let mut a = CardHost::new(HostId(1), Access::Edit);
        let mut b = CardHost::new(HostId(2), Access::Edit);
        let before = (card(&mut app, &mut a, 0), card(&mut app, &mut b, 0));
        assert_eq!(before.0, before.1, "the same numbers");
        assert_eq!((before.0.active, before.0.done), (2, 0));
        // Host A completes memo 0: applied once, both see it.
        app.revamp_host_command(
            &mut a,
            CardCommand::Complete {
                note: 0,
                done: true,
            },
        )
        .unwrap();
        let after = (card(&mut app, &mut a, 0), card(&mut app, &mut b, 0));
        assert_eq!((after.0.active, after.0.done), (1, 1));
        assert_eq!(after.0, after.1);
        // A new memo from host B: one memo, selected in B only.
        let count = app.data.notes.len();
        let main = main_state(&app);
        app.revamp_host_command(&mut b, CardCommand::NewMemo { project: 1 })
            .unwrap();
        assert_eq!(app.data.notes.len(), count + 1);
        assert_eq!(b.selected_note, Some(count));
        assert_eq!(a.selected_note, None);
        assert_eq!(
            main_state(&app),
            main,
            "the main window keeps its selection"
        );
        assert_eq!(
            card(&mut app, &mut a, 1).active,
            card(&mut app, &mut b, 1).active
        );
        // The main view's cards show the same numbers.
        app.catalog.nav.views[PROJECT_TAB].layout = super::super::nav::LAYOUT_CARDS;
        let grid = app.revamp_card_grid(today());
        let main_card = grid
            .sections
            .iter()
            .flat_map(|(_, c, _)| c)
            .find(|c| c.project == 1)
            .unwrap();
        assert_eq!(main_card.active, card(&mut app, &mut a, 1).active);
        // Moving through a host is one undoable command.
        app.revamp_host_command(
            &mut a,
            CardCommand::Move {
                notes: vec![3, 4],
                project: 0,
            },
        )
        .unwrap();
        assert_eq!(app.project_note_location(3), ProjectLocation::root(Some(0)));
        app.catalog_history(false);
        assert_eq!(app.project_note_location(3), ProjectLocation::root(None));
        assert_eq!(app.project_note_location(4), ProjectLocation::root(None));
    }

    /// A host's own project color store (as M4's V10).
    struct HostColors(RefCell<BTreeMap<usize, Rgb>>);

    impl ProjectColors for HostColors {
        fn project_color(&self, id: usize) -> Option<Rgb> {
            self.0.borrow().get(&id).copied()
        }
    }

    #[test]
    fn d02_one_color_source_for_the_main_window_and_every_host() {
        let mut app = shared();
        let ctx = egui::Context::default();
        let look = |app: &App, colors: Option<&dyn ProjectColors>| {
            let mut seen = None;
            let _ = ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    seen = Some((
                        app.revamp_card_color(ui, 0),
                        app.revamp_host_card_color(ui, None, 0),
                        app.revamp_host_card_color(ui, colors, 0),
                    ));
                });
            });
            seen.expect("drawn")
        };
        let memo_colors: Vec<_> = app.data.notes.iter().map(|n| n.color).collect();
        app.catalog.set_project_color(0, Some([10, 120, 200]));
        let (main, host, same) = look(&app, None);
        assert_eq!(main, egui::Color32::from_rgb(10, 120, 200));
        assert_eq!((host, same), (main, main), "one provider, one color");
        // A port with its own store: the host draws that store's color and
        // the workspace's store is not touched.
        let store = HostColors(RefCell::new(BTreeMap::from([(0, [200, 30, 30])])));
        assert_eq!(
            look(&app, Some(&store)).2,
            egui::Color32::from_rgb(200, 30, 30)
        );
        assert_eq!(app.catalog.project_color(0), Some([10, 120, 200]));
        // The memo color policy is unchanged by any of it.
        assert_eq!(
            app.data.notes.iter().map(|n| n.color).collect::<Vec<_>>(),
            memo_colors
        );
    }

    #[test]
    fn d03_selection_search_folding_and_drags_stay_in_their_host() {
        let mut app = shared();
        app.catalog.selected = Some(5);
        let main = main_state(&app);
        let mut a = CardHost::new(HostId(1), Access::Edit);
        let mut b = CardHost::new(HostId(2), Access::Edit);
        a.mode = ListMode::Cards;
        b.mode = ListMode::Cards;
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        frame(&mut app, &ctx, &mut [&mut a, &mut b], 300., vec![]);
        let (out, _) = frame(&mut app, &ctx, &mut [&mut a, &mut b], 300., vec![]);
        // Host A: its search, a click on 베타, a fold, a drag begun.
        let texts = super::super::appearance::tests::texts(&out);
        let beta = texts
            .iter()
            .find(|(t, r)| t == "베타" && r.left() < 300.)
            .expect("베타 in host A")
            .1;
        let click = |at: egui::Pos2| {
            vec![
                egui::Event::PointerMoved(at),
                egui::Event::PointerButton {
                    pos: at,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: Default::default(),
                },
                egui::Event::PointerButton {
                    pos: at,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: Default::default(),
                },
            ]
        };
        frame(
            &mut app,
            &ctx,
            &mut [&mut a, &mut b],
            300.,
            click(beta.center()),
        );
        assert_eq!(a.selected_project, Some(1));
        a.query = "알파".into();
        a.set_starred(true);
        a.set_min_width(240);
        a.dragging = Some(vec![3]);
        frame(&mut app, &ctx, &mut [&mut a, &mut b], 300., vec![]);
        assert_eq!(a.revamp_cards_count(&mut app), 1, "its own search");
        // Host B and the main window: untouched.
        assert_eq!(b.selected_project, None);
        assert!(b.query.is_empty() && !b.nav.starred && b.dragging.is_none());
        assert_eq!(b.settings.width, 180, "its own card size");
        assert_eq!(b.revamp_cards_count(&mut app), 2);
        assert_eq!(main_state(&app), main);
        assert_ne!(a.salt(), b.salt(), "their own widget IDs");
        // A's drag ends on A's own 알파 card: one move, B still idle.
        let (out, _) = frame(&mut app, &ctx, &mut [&mut a, &mut b], 300., vec![]);
        let alpha = super::super::appearance::tests::texts(&out)
            .into_iter()
            .find(|(t, r)| t == "알파" && r.left() < 300.)
            .expect("알파 in host A")
            .1;
        let (_, asked) = frame(
            &mut app,
            &ctx,
            &mut [&mut a, &mut b],
            300.,
            vec![
                egui::Event::PointerMoved(alpha.center()),
                egui::Event::PointerButton {
                    pos: alpha.center(),
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: Default::default(),
                },
            ],
        );
        assert_eq!(
            asked[0],
            Some(CardCommand::Move {
                notes: vec![3],
                project: 0
            })
        );
        assert_eq!(asked[1], None);
        assert!(a.dragging.is_none());
        app.revamp_host_command(&mut a, asked[0].clone().unwrap())
            .unwrap();
        assert_eq!(app.project_note_location(3), ProjectLocation::root(Some(0)));
        assert_eq!(main_state(&app), main);
    }

    #[test]
    fn d04_a_read_only_compact_host_keeps_its_policy_and_its_layout() {
        let mut app = shared();
        let mut host = CardHost::new(HostId(3), Access::ReadOnly);
        host.mode = ListMode::Cards;
        let before: Vec<_> = app
            .data
            .notes
            .iter()
            .map(|n| (n.done, n.project, n.title.clone()))
            .collect();
        for command in [
            CardCommand::Complete {
                note: 0,
                done: true,
            },
            CardCommand::NewMemo { project: 0 },
            CardCommand::Move {
                notes: vec![3],
                project: 0,
            },
        ] {
            assert_eq!(
                app.revamp_host_command(&mut host, command),
                Err(Refused::ReadOnly)
            );
        }
        let after: Vec<_> = app
            .data
            .notes
            .iter()
            .map(|n| (n.done, n.project, n.title.clone()))
            .collect();
        assert_eq!(after, before, "nothing changed");
        // Drawn: the controls are there, disabled; a drag ends with nothing.
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        frame(&mut app, &ctx, &mut [&mut host], 240., vec![]);
        let (out, _) = frame(&mut app, &ctx, &mut [&mut host], 240., vec![]);
        let adds: Vec<_> = named(&out)
            .into_iter()
            .filter(|(role, l, ..)| *role == Role::Button && l == "이 프로젝트에 새 메모")
            .collect();
        assert_eq!(adds.len(), 2, "one per card");
        assert!(adds.iter().all(|(.., disabled)| *disabled));
        host.dragging = Some(vec![3]);
        let at = adds[0].2.center() + Vec2::new(-40., 20.);
        let (_, asked) = frame(
            &mut app,
            &ctx,
            &mut [&mut host],
            240.,
            vec![
                egui::Event::PointerMoved(at),
                egui::Event::PointerButton {
                    pos: at,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: Default::default(),
                },
            ],
        );
        assert_eq!(asked, [None]);
        assert!(host.dragging.is_none(), "released: over");
        // A narrow host: one column of compact cards, none overlapping.
        let (out, _) = frame(&mut app, &ctx, &mut [&mut host], 240., vec![]);
        let cards: Vec<egui::Rect> = named(&out)
            .into_iter()
            .filter(|(role, l, ..)| *role == Role::Button && l == "이 프로젝트에 새 메모")
            .map(|(_, _, r, _)| r)
            .collect();
        assert!(cards
            .windows(2)
            .all(|w| (w[0].left() - w[1].left()).abs() < 1.));
        assert!(cards.windows(2).all(|w| w[1].top() >= w[0].bottom()));
        // Invalid commands are refused for an editable host too.
        let mut edit = CardHost::new(HostId(4), Access::Edit);
        assert_eq!(
            app.revamp_host_command(
                &mut edit,
                CardCommand::Move {
                    notes: vec![99],
                    project: 0
                }
            ),
            Err(Refused::Invalid)
        );
        app.extra.hidden_projects.insert(1);
        assert_eq!(
            app.revamp_host_command(&mut edit, CardCommand::NewMemo { project: 1 }),
            Err(Refused::Invalid)
        );
    }

    impl CardHost {
        fn revamp_cards_count(&mut self, app: &mut App) -> usize {
            app.revamp_host_grid(self, today()).cards()
        }
    }

    #[test]
    fn the_main_window_is_host_zero_and_a_new_host_lists_by_default() {
        let host = CardHost::new(HostId(7), Access::default());
        assert_eq!(host.mode, ListMode::List, "the existing list unless chosen");
        assert_eq!(host.access, Access::Edit);
        assert_eq!(host.settings.density, Density::Compact);
        assert_ne!(host.id, MAIN_HOST);
        // The workspace's provider is the one hosts use unless given theirs.
        let mut app = shared();
        app.catalog.set_project_color(1, Some([1, 2, 3]));
        assert_eq!(app.catalog.project_color(1), Some([1, 2, 3]));
    }
}
