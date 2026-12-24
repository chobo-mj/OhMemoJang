use super::*;
use crate::studio::{daily_day, daily_now, Menu, MenuKind};
use egui::{pos2, vec2};

fn display() -> Screen {
    Screen {
        id: "A".into(),
        work: Rect::from_min_size(Pos2::ZERO, vec2(1200., 800.)),
        scale: 1.,
        primary: true,
    }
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
    let ctx = egui::Context::default();
    state.strip_hwnd = Some(17);
    let _ = ctx.run(egui::RawInput::default(), |ctx| {
        app.edge_input(
            ctx,
            state,
            time,
            Pointer {
                pos: pos2(x, y),
                hit: Some(17),
                down: false,
            },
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
    assert_eq!((cfg.wake_px, cfg.drop_px), (1, 100));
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
            },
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
    a.studio.windows.get_mut(&1).unwrap().menu = Some(Menu::new(MenuKind::More, Pos2::ZERO));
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
    a.data.notes[0].topmost = true;
    a.studio.windows.get_mut(&0).unwrap().sticker();
    a.studio.windows.get_mut(&1).unwrap().open = false;
    a.data.notes[2].locked = true;
    a.update_edges(&egui::Context::default());
    assert!(a.studio.windows.values().all(|w| w.dock.is_none()));
    assert!(a.studio.windows[&0].open && a.data.notes[0].topmost);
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
                egui::CentralPanel::default().show(ctx, |ui| cfg.ui(ui));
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
