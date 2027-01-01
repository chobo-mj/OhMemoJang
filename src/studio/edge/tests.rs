use super::*;
use crate::studio::{daily_day, daily_now, Menu, MenuKind};
use egui::{pos2, vec2};

fn display() -> Screen {
    Screen::sample(Rect::from_min_size(Pos2::ZERO, vec2(1200., 800.)), 1.)
}
fn sample() -> App {
    let mut a = App::sample(daily_day(daily_now()));
    a.desktop.edge.enabled = true;
    a.extra.tutorial = 0;
    a.studio.windows.clear();
    for (id, mode) in [Mode::Swatch, Mode::Title, Mode::Sticker]
        .into_iter()
        .enumerate()
    {
        let mut w = Window::new(mode);
        w.last_pos = Some(pos2(140., 220.));
        a.data.notes[id].topmost = false;
        a.data.notes[id].locked = false;
        a.data.notes[id].deleted = false;
        a.studio.windows.insert(id, w);
        commit(&mut a.studio.windows, id, &display().key(Side::Top), id);
    }
    a
}
fn step(app: &mut App, state: &mut Runtime, time: f64, x: f32, y: f32) {
    step_with_hit(app, state, time, pos2(x, y), Some(17));
}
fn step_with_hit(app: &mut App, state: &mut Runtime, time: f64, pos: Pos2, hit: Option<isize>) {
    let ctx = egui::Context::default();
    state.strip_hwnd = Some(17);
    let _ = ctx.run(egui::RawInput::default(), |ctx| {
        app.edge_input(
            ctx,
            state,
            time,
            Pointer {
                pos,
                hit,
                down: false,
                front: None,
            },
            |_| false,
        );
    });
}
fn runtime() -> Runtime {
    Runtime {
        screens: vec![display()],
        ..Default::default()
    }
}

#[test]
fn a_fullscreen_window_blocks_the_synthetic_pointer_until_it_leaves() {
    let mut app = sample();
    let mut state = runtime();
    let ctx = egui::Context::default();
    let _ = ctx.run(Default::default(), |ctx| {
        app.edge_input(
            ctx,
            &mut state,
            1.,
            Pointer {
                pos: pos2(110., 0.),
                hit: None,
                down: false,
                front: None,
            },
            |_| true,
        );
    });
    assert!(state.lane.is_none());
    step(&mut app, &mut state, 1.3, 112., 0.);
    assert!(state.lane.is_some());
}
#[test]
fn physical_thresholds_and_corner_exclusions_are_half_open() {
    let cfg = Settings::default();
    assert!(!cfg.enabled);
    let mut s = display();
    for scale in [1., 1.25, 1.5, 2.] {
        s.scale = scale;
        for (p, side) in [
            (pos2(60., 0.), Side::Top),
            (pos2(1199., 60.), Side::Right),
            (pos2(60., 799.), Side::Bottom),
            (pos2(0., 60.), Side::Left),
        ] {
            assert_eq!(s.zone(p, cfg.wake_px.into()), Some(side));
            assert_ne!(s.zone(p + side.inward(), cfg.wake_px.into()), Some(side));
        }
        for x in [0., 59., 1140., 1199.] {
            for y in [0., 59., 740., 799.] {
                assert_eq!(s.zone(pos2(x, y), 100.), None);
            }
        }
        assert_eq!(
            s.zone(pos2(99., 250.), cfg.drop_px.into()),
            Some(Side::Left)
        );
        assert_eq!(s.zone(pos2(100., 250.), cfg.drop_px.into()), None);
        assert_eq!(s.zone(pos2(1200., 200.), 100.), None);
    }
}

#[test]
fn config_accepts_old_data_clamps_inputs_and_keeps_independent_shapes() {
    let rec: crate::storage::SettingsRec = serde_json::from_str("{}").unwrap();
    assert_eq!(rec.edge, Settings::default());
    let cfg:Settings=serde_json::from_str(r#"{"manual":true,"sides":[190,18],"ends":[20,230],"wake_px":0,"drop_px":150,"show_title":false}"#).unwrap();
    let cfg = cfg.normalized();
    assert_eq!((cfg.wake_px, cfg.drop_px), (1, 150));
    assert_eq!(Settings::default().drop_px, 100);
    let mut max = cfg;
    (max.drop_px, max.wake_px) = (255, 255);
    let max = max.normalized();
    assert_eq!((max.wake_px, max.drop_px), (100, 200));
    let saved = serde_json::to_string(&max).unwrap();
    assert_eq!(
        serde_json::from_str::<Settings>(&saved)
            .unwrap()
            .normalized(),
        max
    );
    assert_eq!(
        display().zone(pos2(199., 350.), max.drop_px.into()),
        Some(Side::Left)
    );
    assert_eq!(display().zone(pos2(200., 350.), max.drop_px.into()), None);
    assert!(!cfg.show_title);
    assert_eq!(cfg.size(Side::Left), vec2(190., 18.));
    assert_eq!(cfg.size(Side::Bottom), vec2(20., 230.));
    let mut desktop = crate::desktop::Desktop {
        edge: cfg,
        ..Default::default()
    };
    let mut rec = crate::storage::SettingsRec::default();
    rec.read_desktop(&desktop);
    desktop.edge = Settings::default();
    rec.write_desktop(&mut desktop);
    assert_eq!(desktop.edge, cfg);
}
#[test]
fn all_four_strips_reserve_sixty_physical_pixels_even_when_crowded() {
    let mut s = display();
    s.work = s.work.translate(vec2(-1200., -320.));
    s.scale = 2.;
    for side in [Side::Left, Side::Top, Side::Bottom, Side::Right] {
        for count in [1, 3, 12, 1000] {
            let layout = Layout::new(&s, side, Settings::default(), count, 1.).unwrap();
            assert!(layout.count > 0 && layout.count <= count);
            assert!(s.work.contains_rect(layout.rect));
            assert_eq!(side.axis(layout.rect.min), side.axis(s.work.min) + 60.);
            assert!(side.axis(layout.rect.max) <= side.axis(s.work.max) - 60.);
            for k in 0..layout.count {
                let tab = layout.slot(k);
                assert_eq!(layout.insertion(tab.center(), true), k);
                let size = vec2(580., 440.);
                assert!(s
                    .work
                    .contains_rect(Rect::from_min_size(layout.body(k, size, s.work), size)));
            }
        }
    }
}
#[test]
fn sticker_delays_round_trip_and_apply_to_hover_and_switching() {
    let mut app = sample();
    let cfg = &mut app.desktop.edge;
    cfg.show_after = Some(0.6);
    cfg.preview_hide_after = Some(1.2);
    cfg.edit_hide_after = Some(5.);
    let json = serde_json::to_string(cfg).unwrap();
    let loaded: Settings = serde_json::from_str(&json).unwrap();
    assert_eq!(loaded.normalized(), *cfg);
    let mut reveal = Reveal::default();
    reveal.update(Some(0), false, 1., loaded);
    reveal.update(Some(0), false, 1.5, loaded);
    assert_eq!(reveal.current, None);
    reveal.update(Some(0), false, 1.61, loaded);
    assert_eq!(reveal.current, Some(0));
    reveal.update(Some(1), false, 1.7, loaded);
    assert_eq!(reveal.current, Some(0));
    reveal.update(Some(1), false, 2.31, loaded);
    assert_eq!(reveal.current, Some(1));
    reveal.update(None, false, 3.4, loaded);
    assert_eq!(reveal.current, Some(1));
    reveal.update(None, false, 3.6, loaded);
    assert_eq!(reveal.current, None);
    cfg.show_after = Some(0.);
    reveal.update(Some(2), false, 4., *cfg);
    assert_eq!(reveal.current, Some(2));
    let invalid: Settings = serde_json::from_str(
        r#"{"enabled":true,"show_after":-1,"preview_hide_after":99,"edit_hide_after":"bad"}"#,
    )
    .unwrap();
    let fixed = invalid.normalized();
    assert!(fixed.enabled);
    assert_eq!(
        (
            fixed.show_after,
            fixed.preview_hide_after,
            fixed.edit_hide_after
        ),
        (Some(0.), Some(3.), None)
    );
}

#[test]
fn folded_memos_reveal_at_sticker_size_and_only_latest_hover_is_visible() {
    let mut a = sample();
    let mut state = runtime();
    for (id, x) in [(0, 85.), (1, 190.), (2, 300.), (1, 190.), (0, 85.)] {
        let now = state.touched + 0.01;
        step(&mut a, &mut state, now, x, 0.);
        step(&mut a, &mut state, now + 0.15, x, 0.);
        step(&mut a, &mut state, now + 0.27, x, 0.);
        assert_eq!(state.reveal.current, Some(id));
        assert_eq!(a.studio.windows[&id].mode, Mode::Sticker);
        assert_eq!(a.studio.windows[&id].sticker_size, Vec2::splat(360.));
    }
    let t = state.touched;
    step(&mut a, &mut state, t + 0.01, 190., 0.);
    assert_eq!(state.reveal.current, Some(1));
    step(&mut a, &mut state, t + 0.02, 300., 0.);
    assert_eq!(state.reveal.current, Some(2));
    step(&mut a, &mut state, t + 0.68, 600., 430.);
    assert_eq!(state.reveal.current, None);
}

#[test]
fn preview_popup_and_click_cannot_wake_a_dormant_edge() {
    let mut a = sample();
    let mut state = runtime();
    state.main_blocked = true;
    step(&mut a, &mut state, 0., 100., 0.);
    assert!(state.lane.is_none());
    state.main_blocked = false;
    step(&mut a, &mut state, 0.3, 100., 0.);
    assert!(state.lane.is_none());
    a.desktop.reminder_target = Some(1);
    step(&mut a, &mut state, 0.4, 101., 0.);
    assert!(state.lane.is_none());
    a.desktop.reminder_target = None;
    let ctx = egui::Context::default();
    let _ = ctx.run(Default::default(), |ctx| {
        a.edge_input(
            ctx,
            &mut state,
            0.5,
            Pointer {
                pos: pos2(110., 0.),
                hit: None,
                down: true,
                front: None,
            },
            |_| false,
        )
    });
    assert!(state.lane.is_none());
    step(&mut a, &mut state, 0.6, 110., 0.);
    assert!(state.lane.is_none());
    step(&mut a, &mut state, 0.7, 115., 0.);
    assert!(state.lane.is_some());
}

#[test]
fn menus_child_dialogs_and_editing_hold_their_owner() {
    let mut a = sample();
    let mut state = runtime();
    state.activate(display().key(Side::Top), 0.);
    state.reveal.current = Some(1);
    a.studio.windows.get_mut(&1).unwrap().menu = Some(Menu::new(MenuKind::More, Rect::ZERO));
    step(&mut a, &mut state, 5., 90., 0.);
    assert_eq!(state.reveal.current, Some(1));
    assert!(state.lane.is_none());
    a.studio.windows.get_mut(&1).unwrap().menu = None;
    a.open_schedule(1);
    step(&mut a, &mut state, 10., 800., 300.);
    assert_eq!(state.reveal.current, Some(1));
    a.desktop.schedule = None;
    a.studio.windows.get_mut(&1).unwrap().edge_busy = true;
    step(&mut a, &mut state, 13., 200., 200.);
    assert_eq!(state.reveal.current, Some(1));
    a.studio.windows.get_mut(&1).unwrap().edge_busy = false;
    step(&mut a, &mut state, 14., 530., 200.);
    assert_eq!(state.reveal.current, None);
}

#[test]
fn daily_rollover_and_arrangement_leave_tab_order_and_modes_alone() {
    let mut a = sample();
    let today = daily_day(daily_now());
    let lane = display().key(Side::Top);
    a.desktop.daily_today = true;
    a.desktop.daily_shown = Some(today - chrono::Duration::days(1));
    for id in 0..=3 {
        a.data.notes[id].date = Some(today);
        a.data.notes[id].done = false;
    }
    let ctx = egui::Context::default();
    let _ = ctx.run(Default::default(), |ctx| {
        a.daily_today(ctx);
        a.apply_arrangement(ctx);
    });
    assert_eq!(group(&a.studio.windows, &lane, None), [0, 1, 2]);
    assert_eq!(a.studio.windows[&0].mode, Mode::Swatch);
    assert_eq!(a.studio.windows[&2].mode, Mode::Sticker);
    assert!(a.studio.windows[&3].open);
}

#[test]
fn session_roundtrip_uses_committed_order_after_move_cancel_and_restore() {
    let mut a = sample();
    let from = display().key(Side::Top);
    let to = Lane {
        monitor: "B".into(),
        side: Side::Right,
    };
    commit(&mut a.studio.windows, 2, &from, 0);
    assert_eq!(group(&a.studio.windows, &from, None), [2, 0, 1]);
    let mut state = runtime();
    state.drag = Some(TabDrag {
        id: 0,
        source: from.clone(),
        origin: Pos2::ZERO,
        started: true,
        owner: 1,
    });
    state.dismiss();
    assert_eq!(group(&a.studio.windows, &from, None), [2, 0, 1]);
    commit(&mut a.studio.windows, 0, &to, 0);
    let session = a.studio.windows[&0].session(0);
    let bytes = serde_json::to_vec(&session).unwrap();
    let restored = Window::from_session(&serde_json::from_slice(&bytes).unwrap());
    assert!(to.owns(restored.dock.as_ref().unwrap()));
    assert_eq!(group(&a.studio.windows, &from, None), [2, 1]);
    a.studio.open(0, None);
    assert!(a.studio.windows[&0].dock.is_none());
}
#[test]
fn pin_close_lock_and_disable_release_docked_windows() {
    let mut a = sample();
    a.desktop.edge.auto_hide = false;
    a.data.notes[0].topmost = true;
    a.studio.windows.get_mut(&1).unwrap().open = false;
    a.data.notes[2].locked = true;
    a.update_edges(&egui::Context::default());
    assert!(a.studio.windows.values().all(|w| w.dock.is_none()));
    assert!(a.studio.windows[&0].open && a.data.notes[0].topmost);
    assert_eq!(a.studio.windows[&0].mode, Mode::Sticker);
    let mut a = sample();
    a.desktop.edge.enabled = false;
    a.studio.windows.get_mut(&2).unwrap().last_pos = Some(Pos2::ZERO);
    a.update_edges(&egui::Context::default());
    assert_eq!(a.studio.windows[&2].place, Some(pos2(140., 220.)));
    assert!(a
        .studio
        .windows
        .values()
        .all(|w| w.open && w.dock.is_none()));
}

#[test]
fn settings_drags_resize_only_the_grabbed_preview_and_title_switch_hides_text() {
    let mut settings: Settings = serde_json::from_str(r#"{"manual":true}"#).unwrap();
    let ctx = egui::Context::default();
    let draw = |cfg: &mut Settings, events: Vec<egui::Event>| {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(620., 900.))),
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| cfg.details(ui));
            },
        )
    };
    for (index, side) in [Side::Left, Side::Top].into_iter().enumerate() {
        let output = draw(&mut settings, vec![]);
        let handles: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Circle(c) if c.radius == 5. => Some(c.center),
                _ => None,
            })
            .collect();
        assert_eq!(handles.len(), 2);
        let other = if index == 0 { Side::Top } else { Side::Left };
        let other_size = settings.size(other);
        let size = settings.size(side);
        let at = handles[index];
        let end = at + vec2(17., 23.);
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            pressed,
            button: egui::PointerButton::Primary,
            modifiers: Default::default(),
        };
        draw(
            &mut settings,
            vec![egui::Event::PointerMoved(at), button(at, true)],
        );
        draw(&mut settings, vec![egui::Event::PointerMoved(end)]);
        draw(&mut settings, vec![button(end, false)]);
        assert_eq!(settings.size(side), size + vec2(17., 23.));
        assert_eq!(settings.size(other), other_size);
    }
    let titles = |show| {
        let output = ctx.run(Default::default(), |ctx| {
            let p = ctx.layer_painter(egui::LayerId::background());
            for size in [vec2(24., 120.), vec2(120., 24.)] {
                super::settings::paint_tab(
                    &p,
                    Rect::from_min_size(pos2(20., 20.), size),
                    egui::Color32::YELLOW,
                    "AB",
                    show,
                    false,
                );
            }
        });
        output
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => Some(t.galley.job.text.clone()),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(titles(true), ["A", "B", "AB"]);
    assert!(titles(false).is_empty());
}

/// A tab carried over the taskbar, or past a border, has the scale Windows
/// gives a window there: with another one it would change its size twice in
/// every frame.
#[test]
fn a_carried_tab_has_the_scale_of_the_monitor_it_is_on() {
    let rect =
        |x: f32, y: f32, w: f32, h: f32| Rect::from_min_size(Pos2::new(x, y), Vec2::new(w, h));
    let screen = |full: Rect, scale: f32| Screen {
        full,
        work: Rect::from_min_max(full.min, full.max - Vec2::new(0., 96.)),
        scale,
        ..display()
    };
    let screens = [
        screen(rect(0., 0., 2880., 1800.), 2.),
        screen(rect(2880., 0., 1920., 1080.), 1.),
    ];
    let at = |x, y| {
        scale_near(
            &screens,
            Rect::from_center_size(Pos2::new(x, y), Vec2::new(60., 200.)),
        )
    };
    assert_eq!(at(1400., 900.), 2.);
    assert_eq!(at(1400., 1760.), 2., "over the taskbar");
    assert_eq!(at(1400., 1990.), 2., "below everything");
    assert_eq!(at(2875., 500.), 2., "most of it is still on the left one");
    assert_eq!(at(2890., 500.), 1.);
}
#[test]
fn a_drag_release_can_change_monitors_but_a_corner_rolls_back() {
    let mut app = sample();
    let mut state = runtime();
    let lane = display().key(Side::Top);
    let mut screen = display();
    screen.id = "B".into();
    screen.scale = 1.5;
    screen.work = screen.work.translate(vec2(-1200., 0.));
    state.screens.push(screen.clone());
    for p in [pos2(-1., 0.), pos2(-1., 300.)] {
        state.activate(lane.clone(), 0.);
        state.drag = Some(TabDrag {
            id: 0,
            origin: pos2(70., 10.),
            source: lane.clone(),
            started: true,
            owner: 1,
        });
        step(&mut app, &mut state, 1., p.x, p.y);
        let dock = app.studio.windows[&0].dock.as_ref().unwrap();
        if p.y == 0. {
            assert!(lane.owns(dock));
        } else {
            assert!(screen.key(Side::Right).owns(dock));
        }
    }
}

#[test]
fn hover_and_session_save_never_replace_the_original_fold_or_position() {
    for (id, x, mode) in [(0, 85., Mode::Swatch), (1, 190., Mode::Title)] {
        let mut app = sample();
        let mut state = runtime();
        let before = app.studio.windows[&id].session(id);
        for t in [0., 0.15, 0.3] {
            step(&mut app, &mut state, t, x, 0.);
        }
        let w = app.studio.windows.get_mut(&id).unwrap();
        assert_eq!(w.mode, Mode::Sticker);
        w.last_pos = Some(pos2(60., 24.));
        assert!(w.session(id) == before);
        let mut restored = Window::from_session(&w.session(id));
        restored.leave_edge(true);
        assert_eq!(restored.mode, mode);
        assert_eq!(restored.place, Some(pos2(140., 220.)));
        app.desktop.edge.enabled = false;
        app.update_edges(&egui::Context::default());
        let w = &app.studio.windows[&id];
        assert_eq!(w.mode, mode);
        assert!(!w.sticker_preferred);
        assert_eq!(w.place, Some(pos2(140., 220.)));
    }
}

#[test]
fn explicit_pin_keeps_the_expanded_sticker_and_its_new_position() {
    let mut app = sample();
    let w = app.studio.windows.get_mut(&0).unwrap();
    w.begin_preview();
    w.last_pos = Some(pos2(60., 24.));
    w.edge_busy = true;
    w.leave_edge(false);
    assert!(w.on_desktop() && !w.edge_busy);
    assert_eq!(w.mode, Mode::Sticker);
    assert_eq!(w.session(0).px, Some([60., 24.]));
    assert_eq!(w.session(0).mode, 3);
    assert!(w.session(0).dock.is_none());
}

#[test]
fn a_menu_survives_layout_refresh_and_editing_blocks_strip_input() {
    let mut app = sample();
    let mut state = runtime();
    state.activate(display().key(Side::Top), 0.);
    state.reveal.current = Some(2);
    app.studio.windows.get_mut(&2).unwrap().menu = Some(Menu::new(MenuKind::More, Rect::ZERO));
    state.checked = Some(1.);
    state.last_layout = Some(app.desktop.edge);
    app.desktop.edge_off.clear();
    state.refresh(1., &app.desktop);
    step(&mut app, &mut state, 1., 85., 0.);
    assert_eq!(state.reveal.current, Some(2));
    let w = app.studio.windows.get_mut(&2).unwrap();
    w.menu = None;
    w.edge_busy = true;
    step(&mut app, &mut state, 2., 190., 0.);
    assert!(state.lane.is_none() && state.strip_hwnd.is_none());
    assert_eq!(state.reveal.current, Some(2));
    app.studio.windows.get_mut(&2).unwrap().edge_busy = false;
    step(&mut app, &mut state, 2.2, 190., 0.);
    step(&mut app, &mut state, 2.4, 190., 0.);
    assert_eq!(state.reveal.current, Some(2));
    step(&mut app, &mut state, 2.41, 191., 0.);
    assert_eq!(state.reveal.current, Some(1));
}

#[test]
fn a_main_popup_takes_down_an_already_active_strip() {
    let mut app = sample();
    let mut state = runtime();
    step(&mut app, &mut state, 0., 85., 0.);
    step(&mut app, &mut state, 0.15, 85., 0.);
    assert!(state.reveal.pending.is_some());
    state.main_blocked = true;
    step(&mut app, &mut state, 0.4, 85., 0.);
    assert!(state.lane.is_none() && state.reveal.pending.is_none());
    state.main_blocked = false;
    step(&mut app, &mut state, 0.7, 85., 0.);
    assert!(state.lane.is_none());
    step(&mut app, &mut state, 0.8, 85., 150.);
    step(&mut app, &mut state, 0.9, 85., 0.);
    assert!(state.lane.is_some());
}

#[test]
fn main_context_menu_does_not_permanently_disable_wake() {
    let mut app = sample();
    let ctx = egui::Context::default();
    let menu = egui::Id::new("main_context");
    app.main_open = true;
    app.settings = false;
    let _ = ctx.run(Default::default(), |ctx| {
        crate::float::open_at(ctx, menu, pos2(40., 40.), 200.);
        crate::float::menu(ctx, menu, |ui| {
            ui.label("menu");
        });
        crate::float::close(ctx, menu);
        assert!(crate::float::shown_in(ctx));
        app.main_window(ctx);
        assert!(!app.studio.edge.main_blocked);
        assert!(!crate::float::shown_in(ctx));
    });
}

#[test]
fn hidden_projects_and_closed_owners_leave_no_ghost_drag_or_dialog() {
    let mut app = sample();
    app.extra.search_mode = true;
    app.extra.include_hidden = true;
    app.extra.hidden_projects.insert(7);
    for i in 0..3 {
        app.data.notes[i].project = Some(7);
    }
    let today = daily_day(daily_now());
    let mut picker = crate::extras::Picker::new(0, today, chrono::NaiveTime::default());
    picker.owner = super::super::viewport(0);
    app.extra.scope_owner = picker.owner;
    app.extra.completion_scope = Some((0, today, false));
    app.extra.picker = Some(picker);
    app.studio.edge.reveal.current = Some(0);
    app.studio.windows.get_mut(&0).unwrap().menu = Some(Menu::new(MenuKind::More, Rect::ZERO));
    app.update_edges(&egui::Context::default());
    assert!(app
        .studio
        .windows
        .values()
        .all(|w| !w.open && w.dock.is_none() && w.menu.is_none()));
    assert!(!app.edge_modal());
    assert!(app.studio.edge.reveal.current.is_none());
}

#[test]
fn moving_onto_a_visible_tab_works_even_with_one_pixel_drop_range() {
    let mut app = sample();
    app.desktop.edge.drop_px = 1;
    let mut state = runtime();
    let lane = display().key(Side::Top);
    state.activate(lane.clone(), 0.);
    state.drag = Some(TabDrag {
        id: 2,
        origin: pos2(310., 12.),
        source: lane.clone(),
        started: true,
        owner: 1,
    });
    step(&mut app, &mut state, 1., 90., 12.);
    assert_eq!(group(&app.studio.windows, &lane, None), [2, 0, 1]);
    step(&mut app, &mut state, 1.3, 90., 12.);
    assert!(state.reveal.current.is_none());
}

#[test]
fn unplugged_monitor_appends_tabs_in_order_without_shuffling_existing_tabs() {
    let mut app = sample();
    let dest = display().key(Side::Top);
    let mut source = dest.clone();
    source.monitor = "removed".into();
    commit(&mut app.studio.windows, 1, &source, 0);
    commit(&mut app.studio.windows, 0, &source, 1);
    recover_lanes(&mut app.studio.windows, &[display()], Some(999));
    assert_eq!(group(&app.studio.windows, &dest, None), [2, 1, 0]);
    assert!(app.studio.windows.values().all(|w| !w.on_desktop()));
    // They come back in their order once the monitor is there again.
    let mut second = display();
    (second.id, second.name) = ("removed".into(), "B".into());
    recover_lanes(&mut app.studio.windows, &[display(), second.clone()], None);
    assert_eq!(group(&app.studio.windows, &source, None), [1, 0]);
    assert_eq!(group(&app.studio.windows, &dest, None), [2]);
    // Too narrow for tabs on top: they go to another side.
    let mut narrow = display();
    narrow.work.max.x = 120.;
    recover_lanes(&mut app.studio.windows, &[narrow.clone()], None);
    assert_eq!(
        group(&app.studio.windows, &narrow.key(Side::Right), None).len(),
        3
    );
    // No room on any side: windows again.
    let mut tiny = narrow;
    tiny.work.max.y = 120.;
    recover_lanes(&mut app.studio.windows, &[tiny], None);
    assert!(app.studio.windows.values().all(Window::on_desktop));
}

#[test]
fn a_side_turned_off_takes_no_memos_and_its_tabs_move_to_another_one() {
    let mut app = sample();
    let screen = display();
    app.set_edge_side(&screen, Side::Top, false);
    assert_eq!(app.desktop.edge_off.len(), 1);
    let mut off = display();
    off.off[Side::Top as usize] = true;
    // Neither a drop nor the pointer finds the side.
    assert_eq!(off.zone(pos2(600., 0.), 100.), None);
    assert_eq!(off.zone(pos2(0., 400.), 100.), Some(Side::Left));
    // Its tabs move, in their order, and stay when it is turned on again.
    recover_lanes(&mut app.studio.windows, &[off.clone()], None);
    assert_eq!(
        group(&app.studio.windows, &off.key(Side::Right), None),
        [0, 1, 2]
    );
    app.set_edge_side(&screen, Side::Top, true);
    assert!(app.desktop.edge_off.is_empty());
    recover_lanes(&mut app.studio.windows, &[display()], None);
    assert_eq!(
        group(&app.studio.windows, &off.key(Side::Right), None),
        [0, 1, 2]
    );
    // The nearest side that is on, for "가장자리로 숨기기".
    assert_eq!(off.nearest(pos2(500., 10.)), Some(Side::Left));
    assert_eq!(display().nearest(pos2(600., 10.)), Some(Side::Top));
    off.off = [true; 4];
    assert_eq!(off.nearest(pos2(600., 10.)), None);
}

#[test]
fn the_sides_of_every_monitor_can_be_clicked_in_the_picture() {
    use super::panel::Panel;
    let mut screens = [display(), display(), display()];
    for (k, s) in screens.iter_mut().enumerate() {
        s.id = k.to_string();
        s.full = s.full.translate(vec2(1200. * k as f32, 0.));
    }
    screens[1].off[Side::Bottom as usize] = true;
    screens[0].panel[Side::Left as usize].push((Panel::Calendar, false));
    screens[2].panel[Side::Right as usize].push((Panel::Notebook, false));
    // The outer strips and the six inner targets have separate hit areas.
    for width in [330., 700.] {
        for whose in [
            None,
            Some(Panel::Calendar),
            Some(Panel::Notebook),
            Some(Panel::Folders),
        ] {
            for (k, s) in screens.iter().enumerate() {
                for side in Side::ALL {
                    if whose.is_some() && !side.vertical() {
                        continue;
                    }
                    let can = whose.is_some() || s.panel[side as usize].is_empty();
                    use super::settings::Target;
                    let target = whose.map_or(Target::Stickers, Target::One);
                    let got = pressed_in_picture(&screens, width, whose, k, side);
                    assert_eq!(
                        got,
                        can.then_some((k, side, target)),
                        "{width} {whose:?} {k} {side:?}"
                    );
                }
            }
        }
    }
}

fn pressed_in_picture(
    screens: &[Screen],
    width: f32,
    whose: Option<super::panel::Panel>,
    k: usize,
    side: Side,
) -> Option<(usize, Side, super::settings::Target)> {
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let look = super::settings::Look {
        highlight: None,
        stickers: true,
        colors: [egui::Color32::RED; 3],
    };
    let draw = |events: Vec<egui::Event>| {
        let mut clicked = None;
        let out = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 600.))),
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    if let Some(c) = super::settings::sides_map(ui, screens, look, |_, _| 0) {
                        clicked = Some(c);
                    }
                });
            },
        );
        (clicked, out.platform_output.accesskit_update.unwrap().nodes)
    };
    let (_, nodes) = draw(vec![]);
    let mut name = format!("모니터 {} {}", k + 1, side.name());
    if let Some(panel) = whose {
        name.push_str(&format!(" {}", panel.name()));
    }
    let node = nodes
        .iter()
        .find(|(_, n)| n.label() == Some(name.as_str()))
        .unwrap_or_else(|| panic!("{name}"));
    let b = node.1.bounds().unwrap();
    let size = vec2((b.x1 - b.x0) as f32, (b.y1 - b.y0) as f32);
    assert!(size.min_elem() >= 16., "{name}: {size}");
    let at = pos2((b.x0 + b.x1) as f32 / 2., (b.y0 + b.y1) as f32 / 2.);
    let button = |pressed| egui::Event::PointerButton {
        pos: at,
        pressed,
        button: egui::PointerButton::Primary,
        modifiers: Default::default(),
    };
    draw(vec![egui::Event::PointerMoved(at)]);
    draw(vec![button(true)]);
    draw(vec![button(false)]).0
}

#[test]
fn switching_workspaces_invalidates_drag_and_delayed_actions() {
    let mut app = sample();
    app.studio.drag = Some(StickerDrag {
        note: 2,
        mode: Mode::Sticker,
        shift: false,
        origin: Pos2::ZERO,
        always_restore: false,
        started: 0.,
        saw_down: true,
        carry: None,
    });
    app.pending_date_drop = Some((2, daily_day(daily_now())));
    app.completed_stickers.push(2);
    app.drafts.push(2);
    app.restore(&crate::storage::Saved::default());
    assert!(app.studio.drag.is_none() && app.pending_date_drop.is_none());
    assert!(app.completed_stickers.is_empty() && app.drafts.is_empty());
}

#[test]
fn a_local_alarm_suppresses_wake_but_a_system_notification_does_not() {
    let mut app = sample();
    app.desktop.popup = true;
    app.alarms.due.push(2);
    let mut state = runtime();
    step(&mut app, &mut state, 1., 101., 0.);
    assert!(state.lane.is_none());
    app.alarms.toasted.push(2);
    step(&mut app, &mut state, 1.2, 102., 0.);
    assert!(state.lane.is_some());
}

#[test]
fn a_one_pixel_wake_expands_only_until_the_active_strip_hides() {
    let mut app = sample();
    let cfg = app.desktop.edge;
    assert_eq!(cfg.wake_px, 1);
    let mut state = runtime();
    let lane = display().key(Side::Top);
    let layout = Layout::new(&display(), Side::Top, cfg, 3, 1.).unwrap();
    let gap = pos2((layout.slot(0).right() + layout.slot(1).left()) / 2., 23.);
    assert!(!layout.slot(0).contains(gap) && !layout.slot(1).contains(gap));
    let tail = pos2(layout.rect.right() + 80., 23.);
    // A gap can be transparent to hit testing. Beyond the last tab there
    // is no strip HWND at all, even when the underlying preview has focus.
    step_with_hit(&mut app, &mut state, 0., tail, None);
    assert!(state.lane.is_none());
    step_with_hit(&mut app, &mut state, 0.1, pos2(80., 0.), None);
    for time in [0.3, 0.6] {
        step(&mut app, &mut state, time, layout.slot(0).right(), 12.);
        assert!(state.reveal.current.is_none() && state.reveal.pending.is_none());
    }
    for (time, point) in [(1., gap), (2., tail), (3., pos2(1190., 23.))] {
        state.main_hovered = time == 2.;
        step_with_hit(&mut app, &mut state, time, point, None);
        assert_eq!(state.lane.as_ref(), Some(&lane));
        assert!(state.reveal.current.is_none() && state.reveal.pending.is_none());
        assert_eq!(app.desktop.edge, cfg);
    }
    // A brief excursion past the inner edge is covered by the leave delay.
    step_with_hit(&mut app, &mut state, 3.2, pos2(600., 24.), None);
    assert!(state.lane.is_some());
    step_with_hit(&mut app, &mut state, 3.3, tail, None);
    step_with_hit(&mut app, &mut state, 3.9, pos2(600., 24.), None);
    assert!(state.lane.is_none());
    step_with_hit(&mut app, &mut state, 4., pos2(80., 1.), None);
    assert!(state.lane.is_none());
    state.main_hovered = true;
    step_with_hit(&mut app, &mut state, 4.1, pos2(80., 0.), None);
    assert!(state.lane.is_none());
    state.main_hovered = false;
    step_with_hit(&mut app, &mut state, 4.2, pos2(81., 0.), None);
    assert_eq!(state.lane.as_ref(), Some(&lane));
}

#[test]
fn retention_uses_physical_tab_depth_on_each_edge_without_crossing_displays() {
    let cfg: Settings =
        serde_json::from_str(r#"{"manual":true,"sides":[90,18],"ends":[20,70]}"#).unwrap();
    let mut screen = display();
    screen.work = screen.work.translate(vec2(-1200., -100.));
    screen.scale = 1.5;
    for (side, edge, depth) in [
        (Side::Left, pos2(-1200., 635.), 135.),
        (Side::Right, pos2(-1., 635.), 135.),
        (Side::Top, pos2(-65., -100.), 105.),
        (Side::Bottom, pos2(-65., 699.), 105.),
    ] {
        let layout = Layout::new(&screen, side, cfg, 1, 1.).unwrap();
        let inward = side.inward();
        let last = edge + inward * (depth - 1.);
        assert_eq!(layout.depth(), depth);
        assert!(layout.keeps_open(screen.work, last, 1));
        assert!(!layout.keeps_open(screen.work, edge + inward * depth, 1));
        assert!(!layout.keeps_open(screen.work, edge - inward, 1));
        assert_ne!(screen.zone(last, depth), Some(side));
    }
}

#[test]
fn wider_user_wake_distance_is_preserved_and_restored_after_leave() {
    let mut app = sample();
    app.desktop.edge.wake_px = 50;
    let mut state = runtime();
    for t in [0., 1.] {
        step_with_hit(&mut app, &mut state, t, pos2(650., 49.), None);
        assert!(state.lane.is_some());
    }
    // It lay there until now; from here on the leave delay counts.
    for t in [2., 2.5] {
        step_with_hit(&mut app, &mut state, t, pos2(650., 50.), None);
    }
    assert!(state.lane.is_none());
    step_with_hit(&mut app, &mut state, 3., pos2(650., 49.), None);
    assert!(state.lane.is_some());
    assert_eq!(app.desktop.edge.wake_px, 50);
}
