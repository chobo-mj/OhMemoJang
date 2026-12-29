//! Frame cost of the heavy pages with many memos. Run by hand:
//! `cargo test --release perf_bench -- --ignored --nocapture`
use super::*;
use std::time::Instant;

fn busy_app(count: usize) -> App {
    let today = NaiveDate::from_ymd_opt(2026, 11, 17).unwrap();
    let mut a = App::sample(today);
    let template = a.data.notes[0].clone();
    a.extra.wiki_tabs = vec!["하나".into(), "둘".into()];
    for k in 0..count {
        let mut n = template.clone();
        n.title = format!("메모 {k} 제목이에요");
        n.body = "본문 내용이에요. 여러 줄\n두 번째 줄 ".repeat(8);
        n.date = Some(today + chrono::Duration::days((k % 60) as i64 - 20));
        n.created = today.and_hms_opt(9, 0, 0).unwrap() - chrono::Duration::minutes(k as i64);
        n.wiki = k % 3 == 0;
        n.wiki_tab = if n.wiki { Some(k % 2) } else { None };
        n.project = Some(k % 2);
        n.deleted = false;
        a.data.notes.push(n);
    }
    a
}

fn frames(label: &str, a: &mut App, n: usize, show: impl FnMut(&mut App, &mut egui::Ui)) {
    frames_with(label, a, n, |_, _| Vec::new(), show);
}

/// Private bytes and working set of this process (MiB); the frames of a
/// scenario never allocate for this.
#[cfg(all(windows, feature = "catalog-revamp"))]
fn memory_mib() -> (f64, f64) {
    #[repr(C)]
    #[derive(Default)]
    struct Counters {
        cb: u32,
        page_faults: u32,
        peak_working_set: usize,
        working_set: usize,
        quota_peak_paged: usize,
        quota_paged: usize,
        quota_peak_nonpaged: usize,
        quota_nonpaged: usize,
        private: usize,
        peak_private: usize,
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentProcess() -> isize;
        fn K32GetProcessMemoryInfo(process: isize, counters: *mut Counters, cb: u32) -> i32;
    }
    let mut c = Counters {
        cb: std::mem::size_of::<Counters>() as u32,
        ..Default::default()
    };
    // SAFETY: a plain query of this process into a struct of the size given.
    let ok = unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut c, c.cb) } != 0;
    let mib = |b: usize| b as f64 / (1024. * 1024.);
    if ok {
        (mib(c.private), mib(c.working_set))
    } else {
        (0., 0.)
    }
}

#[cfg(all(not(windows), feature = "catalog-revamp"))]
fn memory_mib() -> (f64, f64) {
    (0., 0.)
}

/// `frames` with extra input per measured frame (`events(app, frame)`),
/// after the pointer moves of `frames`. Prints the index and projection
/// builds of the measured frames and the process memory after them.
fn frames_with(
    label: &str,
    a: &mut App,
    n: usize,
    mut events: impl FnMut(&mut App, usize) -> Vec<egui::Event>,
    mut show: impl FnMut(&mut App, &mut egui::Ui),
) {
    let ctx = egui::Context::default();
    if let Ok(bytes) = std::fs::read("C:/Windows/Fonts/malgun.ttf") {
        let mut fonts = egui::FontDefinitions::default();
        fonts
            .font_data
            .insert("malgun".into(), egui::FontData::from_owned(bytes).into());
        fonts
            .families
            .get_mut(&egui::FontFamily::Proportional)
            .unwrap()
            .insert(0, "malgun".into());
        ctx.set_fonts(fonts);
    }
    crate::ui::apply(
        &ctx,
        crate::ui::Palette::light(1),
        egui::FontFamily::Proportional,
        14.,
    );
    let mut run = |a: &mut App, moved: bool, extra: Vec<egui::Event>| {
        let mut events = if moved {
            vec![egui::Event::PointerMoved(egui::pos2(
                300. + (a.data.notes.len() % 7) as f32,
                300.,
            ))]
        } else {
            vec![]
        };
        events.extend(extra);
        let out = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1200., 800.),
                )),
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| show(a, ui));
            },
        );
        let t = Instant::now();
        let prims = ctx.tessellate(out.shapes, out.pixels_per_point);
        (
            t.elapsed(),
            prims
                .iter()
                .map(|p| match &p.primitive {
                    egui::epaint::Primitive::Mesh(m) => m.vertices.len(),
                    _ => 0,
                })
                .sum::<usize>(),
        )
    };
    for _ in 0..3 {
        run(a, false, Vec::new());
    }
    #[cfg(feature = "catalog-revamp")]
    let builds = a.bench_counters();
    let mut samples = Vec::with_capacity(n);
    let mut tess = std::time::Duration::ZERO;
    let mut prims = 0;
    for i in 0..n {
        let extra = events(a, i);
        let start = Instant::now();
        let (t, p) = run(a, i % 2 == 0, extra);
        samples.push(start.elapsed().as_secs_f64() * 1000.);
        tess += t;
        prims = p;
    }
    samples.sort_by(f64::total_cmp);
    let p95 = samples[n.saturating_mul(95).div_ceil(100).saturating_sub(1)];
    println!(
        "{label}: p50 {:.2}, p95 {p95:.2} ms/frame (tessellate {:.2}, {prims} vertices)",
        samples[n / 2],
        tess.as_secs_f64() * 1000. / n as f64
    );
    #[cfg(feature = "catalog-revamp")]
    {
        let now = a.bench_counters();
        let (private, working) = memory_mib();
        println!(
            "  builds over {n} frames: index {}, projection {} · memory private {private:.0} MiB, working set {working:.0} MiB",
            now.0 - builds.0,
            now.1 - builds.1
        );
    }
}

/// 20,000 memos, 1,000 folders (open, 20-deep chains), 200 projects (open):
/// the expanded benchmark fixture.
fn expanded_app() -> App {
    let today = NaiveDate::from_ymd_opt(2026, 11, 17).unwrap();
    let mut app = App::sample(today);
    app.page = 4;
    app.data.projects = (0..200).map(|id| format!("프로젝트 {id}")).collect();
    app.expand_benchmark_projects();
    app.catalog.folders = (0..1000)
        .map(|id| crate::catalog::Folder {
            title: format!("폴더 {id}"),
            parent: (id % 20 != 0).then(|| id - 1),
            open: true,
            deleted: false,
        })
        .collect();
    app.catalog.assignments = (0..10_000).map(|id| (id, id % 1000)).collect();
    app.data.notes = (0..20_000)
        .map(|id| {
            let mut note = Note::new(&format!("메모 {id}"), Some(today), id);
            note.created =
                today.and_hms_opt(9, 0, 0).unwrap() - chrono::Duration::minutes(id as i64);
            note.project = (id % 3 != 0).then_some(id % 200);
            note.wiki = id % 7 == 0;
            note.wiki_tab = note.wiki.then_some(0);
            note.done = id % 5 == 0;
            note.completed = note.done.then_some(note.created);
            note
        })
        .collect::<Vec<_>>()
        .into();
    app
}

/// M5-0: the M4 baseline M5 is compared against — idle, an expanded list,
/// scrolling, changing the selection, editing one memo, moving one memo,
/// search and filter, many memo windows open; both views, 1,500 and 20,000
/// memos. Each line also gives the index and projection builds of the
/// measured frames and the process memory.
#[cfg(feature = "catalog-revamp")]
#[test]
#[ignore]
fn m5_baseline_frame_costs() {
    use crate::catalog::{FOLDER_TAB, PROJECT_TAB};
    let (start_private, _) = memory_mib();
    println!("process memory before the fixtures: private {start_private:.0} MiB");
    for count in [1500, 20_000] {
        for (tab, name) in [(FOLDER_TAB, "folders"), (PROJECT_TAB, "projects")] {
            let mut a = busy_app(count);
            a.page = 4;
            a.catalog.tab = tab;
            frames_with(
                &format!("m5-0 {name} {count} idle"),
                &mut a,
                40,
                |_, _| Vec::new(),
                |a, ui| a.catalog_ui(ui),
            );
        }
    }
    let wheel = |_: &mut App, _: usize| {
        vec![
            egui::Event::PointerMoved(egui::pos2(200., 400.)),
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0., -48.),
                modifiers: egui::Modifiers::NONE,
            },
        ]
    };
    for (tab, name) in [(FOLDER_TAB, "folders"), (PROJECT_TAB, "projects")] {
        let mut app = expanded_app();
        app.catalog.tab = tab;
        let label = |what: &str| format!("m5-0 expanded {name} 20000 {what}");
        frames_with(
            &label("idle"),
            &mut app,
            40,
            |_, _| Vec::new(),
            |a, ui| a.catalog_ui(ui),
        );
        frames_with(&label("scroll"), &mut app, 40, wheel, |a, ui| {
            a.catalog_ui(ui)
        });
        // The preview follows a selection changed every frame.
        frames_with(
            &label("selection change"),
            &mut app,
            40,
            |a, i| {
                a.catalog.selected = Some(if i % 2 == 0 { 1 } else { 2 });
                Vec::new()
            },
            |a, ui| a.catalog_ui(ui),
        );
        // One memo's title edited every frame with its preview open.
        app.catalog.selected = Some(1);
        frames_with(
            &label("edit one memo"),
            &mut app,
            40,
            |a, i| {
                a.data.notes[1].title = format!("메모 1 수정 {i}");
                Vec::new()
            },
            |a, ui| a.catalog_ui(ui),
        );
        app.catalog.selected = None;
        // One memo moved between two places every frame.
        frames_with(
            &label("classification change"),
            &mut app,
            40,
            move |a, i| {
                if tab == FOLDER_TAB {
                    a.catalog.assign_notes(&[1], Some(i % 2));
                } else {
                    a.data.notes[1].project = Some(i % 2);
                }
                Vec::new()
            },
            |a, ui| a.catalog_ui(ui),
        );
        app.bench_view(0, false, "메모 1");
        frames_with(
            &label("search"),
            &mut app,
            40,
            |_, _| Vec::new(),
            |a, ui| a.catalog_ui(ui),
        );
        app.bench_view(0, false, "");
        frames_with(
            &label("중요 filter changed every frame"),
            &mut app,
            40,
            |a, i| {
                a.bench_starred(i % 2 == 0);
                Vec::new()
            },
            |a, ui| a.catalog_ui(ui),
        );
        app.bench_starred(false);
        for id in 0..30 {
            app.studio.open(id * 7, None);
        }
        frames_with(
            &label("30 memo windows open"),
            &mut app,
            40,
            |_, _| Vec::new(),
            |a, ui| a.catalog_ui(ui),
        );
    }
}

/// M6: what M5.6 added, on the large fixture (20,000 memos, 1,000 folders 20
/// deep, 200 projects, 10,000 unfiled): every memo selected, a selection
/// growing every frame, the move dialog filtering its 1,200 places by what
/// is typed (initials too), and a search by initials changed every frame.
#[cfg(feature = "catalog-revamp")]
#[test]
#[ignore]
fn m6_frame_costs() {
    use crate::catalog::{FOLDER_TAB, PROJECT_TAB};
    for (tab, name) in [(FOLDER_TAB, "folders"), (PROJECT_TAB, "projects")] {
        let mut app = expanded_app();
        app.catalog.tab = tab;
        let label = |what: &str| format!("m6 expanded {name} 20000 {what}");
        // The order the selection is taken from.
        frames_with(
            &label("idle"),
            &mut app,
            40,
            |_, _| Vec::new(),
            |a, ui| a.catalog_ui(ui),
        );
        app.bench_select(usize::MAX);
        frames_with(
            &label("every memo selected"),
            &mut app,
            40,
            |_, _| Vec::new(),
            |a, ui| a.catalog_ui(ui),
        );
        frames_with(
            &label("selection growing every frame"),
            &mut app,
            40,
            |a, i| {
                a.bench_select(50 * (i + 1));
                Vec::new()
            },
            |a, ui| a.catalog_ui(ui),
        );
        app.bench_select(0);
        frames_with(
            &label("move dialog typed every frame"),
            &mut app,
            40,
            |a, i| {
                a.bench_picker(Some(["ㄱ", "ㄱㄹ", "폴더 1", "ㅍㄷ 2"][i % 4]));
                Vec::new()
            },
            |a, ui| a.catalog_ui(ui),
        );
        app.bench_picker(None);
        frames_with(
            &label("search by initials changed every frame"),
            &mut app,
            40,
            |a, i| {
                a.bench_view(0, false, if i % 2 == 0 { "ㅁㅁ" } else { "ㅁㅁ 1" });
                Vec::new()
            },
            |a, ui| a.catalog_ui(ui),
        );
        app.bench_view(0, false, "");
    }
}

#[test]
#[ignore]
fn catalog_large_frame_costs() {
    let baseline = std::env::var_os("OHMEMOJANG_PERF_BASELINE").is_some();
    for count in [1500, 20_000] {
        let mut a = busy_app(count);
        a.page = 4;
        a.catalog.tab = crate::catalog::FOLDER_TAB;
        frames(&format!("folders {count}"), &mut a, 40, |a, ui| {
            a.catalog_ui(ui)
        });
        let mut a = busy_app(count);
        a.page = 4;
        a.catalog.tab = crate::catalog::ALL_MEMOS_TAB;
        frames(&format!("all memos {count}"), &mut a, 40, |a, ui| {
            a.catalog_ui(ui)
        });
        if !baseline {
            let mut a = busy_app(count);
            a.page = 4;
            a.catalog.tab = crate::catalog::PROJECT_TAB;
            frames(&format!("projects {count}"), &mut a, 40, |a, ui| {
                a.catalog_ui(ui)
            });
        }
    }
}

/// Complement the unchanged, mostly unfiled/collapsed baseline. Build the
/// fixture outside the timer and measure browsing with and without an editor.
#[test]
#[ignore]
fn expanded_catalog_frame_costs() {
    let mut app = expanded_app();

    for (tab, name) in [
        (crate::catalog::FOLDER_TAB, "folders"),
        (crate::catalog::PROJECT_TAB, "projects"),
    ] {
        app.catalog.tab = tab;
        for selected in [None, Some(1)] {
            app.catalog.selected = selected;
            let label = format!("expanded {name} 20000 preview={}", selected.is_some());
            let revision = app.data.notes.revision();
            frames(&label, &mut app, 40, |a, ui| a.catalog_ui(ui));
            println!(
                "  notes revision delta (incl. warmup): {}",
                app.data.notes.revision() - revision
            );
        }
    }
    // M2: hidden general folders (marks only; the shipping view ignores them).
    #[cfg(feature = "catalog-revamp")]
    {
        app.catalog.tab = crate::catalog::FOLDER_TAB;
        app.catalog.selected = None;
        // Every other 20-deep chain: 500 folders and 5,000 filed memos.
        app.catalog.hidden_folders = (0..1000).step_by(40).collect();
        frames(
            "expanded folders 20000 hidden=500",
            &mut app,
            40,
            |a, ui| a.catalog_ui(ui),
        );
        let mut hide = false;
        frames(
            "expanded folders 20000 hide/reveal 20 every frame",
            &mut app,
            40,
            |a, ui| {
                hide = !hide;
                if hide {
                    a.catalog.hidden_folders.insert(20);
                } else {
                    a.catalog.hidden_folders.remove(&20);
                }
                a.catalog_ui(ui)
            },
        );
        // M4: three panes with the smart groups open, the search, and the
        // project view's statuses with detailed statistics.
        app.catalog.hidden_folders.clear();
        app.catalog.folder_selected = Some(0);
        app.bench_view(1, false, "");
        frames(
            "expanded folders 20000 three panes",
            &mut app,
            40,
            |a, ui| a.catalog_ui(ui),
        );
        app.bench_view(0, false, "");
        app.bench_smart(true);
        frames(
            "expanded folders 20000 smart groups open",
            &mut app,
            40,
            |a, ui| a.catalog_ui(ui),
        );
        let mut hide = false;
        frames(
            "expanded folders 20000 smart groups open, hide/reveal every frame",
            &mut app,
            40,
            |a, ui| {
                hide = !hide;
                if hide {
                    a.catalog.hidden_folders.insert(20);
                } else {
                    a.catalog.hidden_folders.remove(&20);
                }
                a.catalog_ui(ui)
            },
        );
        app.bench_smart(false);
        app.bench_view(0, false, "메모 1");
        frames("expanded folders 20000 search", &mut app, 40, |a, ui| {
            a.catalog_ui(ui)
        });
        let mut typing = false;
        frames(
            "expanded folders 20000 search changed every frame",
            &mut app,
            40,
            |a, ui| {
                typing = !typing;
                a.bench_view(0, false, if typing { "메모 12" } else { "메모 1" });
                a.catalog_ui(ui)
            },
        );
        app.catalog.tab = crate::catalog::PROJECT_TAB;
        app.bench_view(0, true, "");
        app.bench_statuses();
        frames(
            "expanded projects 20000 statuses + details",
            &mut app,
            40,
            |a, ui| a.catalog_ui(ui),
        );
    }
}

/// M5-1: user smart folders over 20,000 memos — 20 open in the tree and
/// one with 8 conditions selected in three panes (warm frames reuse the
/// results), and the cold evaluation of all of them.
#[cfg(feature = "catalog-revamp")]
#[test]
#[ignore]
fn m5_smart_folder_frame_costs() {
    use crate::catalog::{FOLDER_TAB, PROJECT_TAB};
    for (tab, name) in [(FOLDER_TAB, "folders"), (PROJECT_TAB, "projects")] {
        let mut app = expanded_app();
        app.catalog.tab = tab;
        app.bench_mine(20, 8);
        let before = app.bench_mine_evaluations();
        frames(
            &format!("m5-1 expanded {name} 20000 smart folders 20×8 open"),
            &mut app,
            40,
            |a, ui| a.catalog_ui(ui),
        );
        println!(
            "  queries evaluated (incl. warmup): {}",
            app.bench_mine_evaluations() - before
        );
        app.bench_view(1, false, "");
        app.bench_select_mine(Some(3));
        frames(
            &format!("m5-1 expanded {name} 20000 smart folder 8 conditions selected, three panes"),
            &mut app,
            40,
            |a, ui| a.catalog_ui(ui),
        );
        app.bench_view(0, false, "");
        app.bench_select_mine(None);
        // Cold: every result worked out again in one frame.
        let mut costs = Vec::new();
        for _ in 0..5 {
            app.bench_mine_cold();
            let start = Instant::now();
            app.bench_projection();
            costs.push(start.elapsed().as_secs_f64() * 1000.);
        }
        costs.sort_by(f64::total_cmp);
        println!(
            "m5-1 expanded {name} 20000 smart folders 20×8 cold: median {:.2} ms, max {:.2} ms",
            costs[2], costs[4]
        );
    }
}

/// M5-2: every group ordering its own memos by four keys (expanded
/// 20,000 memos), warm and with a filter changed every frame (a rebuild
/// with every group sorted).
#[cfg(feature = "catalog-revamp")]
#[test]
#[ignore]
fn m5_sort_frame_costs() {
    use crate::catalog::{FOLDER_TAB, PROJECT_TAB};
    for (tab, name) in [(FOLDER_TAB, "folders"), (PROJECT_TAB, "projects")] {
        let mut app = expanded_app();
        app.catalog.tab = tab;
        app.bench_sorts();
        frames(
            &format!("m5-2 expanded {name} 20000 every group sorted by 4 keys"),
            &mut app,
            40,
            |a, ui| a.catalog_ui(ui),
        );
        frames_with(
            &format!("m5-2 expanded {name} 20000 sorted groups, 중요 filter changed every frame"),
            &mut app,
            40,
            |a, i| {
                a.bench_starred(i % 2 == 0);
                Vec::new()
            },
            |a, ui| a.catalog_ui(ui),
        );
    }
}

/// M5-5: project cards — 200 and 1,000 projects over 20,000 memos, idle,
/// scrolling, every density, an edit every frame (the grid worked out
/// again), and the first grid.
#[cfg(feature = "catalog-revamp")]
#[test]
#[ignore]
fn m5_card_frame_costs() {
    use crate::catalog::PROJECT_TAB;
    for projects in [200, 1000] {
        let mut app = expanded_app();
        app.catalog.tab = PROJECT_TAB;
        if projects > 200 {
            app.data.projects = (0..projects).map(|id| format!("프로젝트 {id}")).collect();
            for (id, n) in app.data.notes.untracked_mut().iter_mut().enumerate() {
                n.project = (id % 3 != 0).then_some(id % projects);
            }
            app.expand_benchmark_projects();
        }
        app.bench_view(crate::catalog::bench_cards_layout(), false, "");
        let start = Instant::now();
        app.bench_card_grid();
        println!(
            "m5-5 cards {projects} projects 20000 memos: first grid {:.1} ms",
            start.elapsed().as_secs_f64() * 1000.
        );
        for density in 0..3 {
            app.bench_card_density(density);
            frames(
                &format!("m5-5 cards {projects} projects 20000 density {density} idle"),
                &mut app,
                40,
                |a, ui| a.catalog_ui(ui),
            );
        }
        app.bench_card_density(1);
        frames_with(
            &format!("m5-5 cards {projects} projects 20000 scroll"),
            &mut app,
            40,
            |_, i| {
                vec![
                    egui::Event::PointerMoved(egui::pos2(300., 400.)),
                    egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point,
                        delta: egui::vec2(0., if i % 20 < 10 { -120. } else { 120. }),
                        modifiers: Default::default(),
                    },
                ]
            },
            |a, ui| a.catalog_ui(ui),
        );
        frames_with(
            &format!("m5-5 cards {projects} projects 20000 edit one memo every frame"),
            &mut app,
            40,
            |a, i| {
                a.data.notes[1].title = format!("메모 1 · {i}");
                Vec::new()
            },
            |a, ui| a.catalog_ui(ui),
        );
    }
}

/// M5-7: the work summary line over 20,000 memos — idle (cached), and an
/// edit every frame (worked out again each time).
#[cfg(feature = "catalog-revamp")]
#[test]
#[ignore]
fn m5_summary_frame_costs() {
    use crate::catalog::{FOLDER_TAB, PROJECT_TAB};
    for (tab, name) in [(FOLDER_TAB, "folders"), (PROJECT_TAB, "projects")] {
        let mut app = expanded_app();
        app.catalog.tab = tab;
        app.bench_summary(true);
        frames(
            &format!("m5-7 expanded {name} 20000 summary on, idle"),
            &mut app,
            40,
            |a, ui| a.catalog_ui(ui),
        );
        frames_with(
            &format!("m5-7 expanded {name} 20000 summary on, edit one memo every frame"),
            &mut app,
            40,
            |a, i| {
                a.data.notes[1].done = i % 2 == 0;
                Vec::new()
            },
            |a, ui| a.catalog_ui(ui),
        );
        app.bench_summary(false);
        frames_with(
            &format!("m5-7 expanded {name} 20000 summary off, edit one memo every frame"),
            &mut app,
            40,
            |a, i| {
                a.data.notes[1].done = i % 2 == 0;
                Vec::new()
            },
            |a, ui| a.catalog_ui(ui),
        );
    }
}

/// M5-3: suggestions for the unfiled memos of 20,000 with 50 rules (the
/// first run after the icon; SPEC goal 200 ms).
#[cfg(feature = "catalog-revamp")]
#[test]
#[ignore]
fn m5_rule_suggestion_costs() {
    let mut app = busy_app(20_000);
    app.page = 4;
    app.catalog.tab = crate::catalog::FOLDER_TAB;
    app.bench_rules(50);
    let mut costs = Vec::new();
    let mut seen = (0, 0);
    for _ in 0..5 {
        let start = Instant::now();
        seen = app.bench_suggest();
        costs.push(start.elapsed().as_secs_f64() * 1000.);
    }
    costs.sort_by(f64::total_cmp);
    println!(
        "m5-3 suggestions 20000 memos ({} unfiled active looked at), 50 rules: median {:.1} ms, max {:.1} ms, {} rows",
        seen.1, costs[2], costs[4], seen.0
    );
}

/// M5-4: activity times — the 최근 작업 groups filled (20,000 memos with
/// times, smart groups open), the save of one changed memo, an idle save,
/// and what the times add to the database.
#[cfg(feature = "catalog-revamp")]
#[test]
#[ignore]
fn m5_activity_costs() {
    let mut app = expanded_app();
    app.catalog.tab = crate::catalog::FOLDER_TAB;
    let base = NaiveDate::from_ymd_opt(2026, 11, 17)
        .unwrap()
        .and_hms_opt(9, 0, 0)
        .unwrap();
    let dir = std::env::temp_dir().join(format!("ohmemojang-m54-bench-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let fresh = dir.with_extension("plain");
    let _ = std::fs::remove_dir_all(&fresh);
    // Two fresh databases: without any time, then with all three times on
    // every memo (the most they can add).
    app.prefs.data_path = fresh.display().to_string();
    app.autosave(0., true);
    let size =
        |dir: &std::path::Path| std::fs::metadata(dir.join("data.db")).map_or(0, |m| m.len());
    let before = size(&fresh);
    let record = |app: &App| {
        serde_json::to_vec(&crate::storage::note_record(&app.data.notes[7])).map_or(0, |v| v.len())
    };
    let plain = record(&app);
    for (k, n) in app.data.notes.untracked_mut().iter_mut().enumerate() {
        let at = base - chrono::Duration::minutes(k as i64);
        n.content_modified_at = Some(at);
        n.last_accessed_at = Some(at);
        n.membership_changed_at = Some(at);
    }
    app.saving = Default::default();
    app.prefs.data_path = dir.display().to_string();
    app.autosave(1., true);
    let after = size(&dir);
    println!(
        "m5-4 database 20000 memos, fresh files: {} → {} bytes with three times on every memo (+{} per memo; one record {} → {} bytes)",
        before,
        after,
        after.saturating_sub(before) / 20_000,
        plain,
        record(&app)
    );
    let _ = std::fs::remove_dir_all(&fresh);
    // One changed memo: its content print and record.
    let mut one = Vec::new();
    let mut idle = Vec::new();
    for k in 0..5 {
        app.data.notes[7].title = format!("메모 7 수정 {k}");
        app.saving.request();
        let start = Instant::now();
        app.autosave(10. + 10. * k as f64, false);
        one.push(start.elapsed().as_secs_f64() * 1000.);
        app.saving.request();
        let start = Instant::now();
        app.autosave(15. + 10. * k as f64, false);
        idle.push(start.elapsed().as_secs_f64() * 1000.);
    }
    one.sort_by(f64::total_cmp);
    idle.sort_by(f64::total_cmp);
    println!(
        "m5-4 autosave 20000 memos: one memo changed median {:.2} ms, idle median {:.2} ms; stamped: {}",
        one[2],
        idle[2],
        app.data.notes[7].content_modified_at != Some(base - chrono::Duration::minutes(7))
    );
    app.bench_smart(true);
    frames(
        "m5-4 expanded folders 20000 smart groups open, 최근 작업 filled",
        &mut app,
        40,
        |a, ui| a.catalog_ui(ui),
    );
    drop(app);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[ignore]
fn page_frame_costs() {
    for count in [50, 1500] {
        println!("--- {count} memos");
        let mut a = busy_app(count);
        frames("wiki", &mut a, 60, |a, ui| a.wiki(ui));
        let mut a = busy_app(count);
        frames("calendar grid", &mut a, 60, |a, ui| {
            a.calendar_grid(ui);
        });
        let mut a = busy_app(count);
        frames("calendar day detail", &mut a, 60, |a, ui| {
            a.calendar_day_detail(ui)
        });
    }
}

#[test]
#[ignore]
fn wiki_with_open_memos() {
    let mut a = busy_app(1500);
    let wikis: Vec<usize> = (0..a.data.notes.len())
        .filter(|&i| a.data.notes[i].wiki)
        .collect();
    a.extra.wiki_panes = [Some(wikis[0]), Some(wikis[1])];
    a.extra.wiki_blank = false;
    frames("wiki, two memos open", &mut a, 60, |a, ui| a.wiki(ui));
}

/// The whole program with many memos (`N=5000`): a frame of each page and
/// window with the pointer moving, and what goes through all memos at once.
#[test]
#[ignore]
fn whole_program_costs() {
    use crate::program_tests::Program;
    use chrono::Duration;
    let count = std::env::var("N").ok().and_then(|n| n.parse().ok());
    let count: usize = count.unwrap_or(5000);
    println!("--- {count} memos");
    let now = Local::now().naive_local();
    let mut a = busy_app(count);
    a.day = now.date();
    a.month = now.date().with_day(1).unwrap();
    a.data.links = (6..count).step_by(3).map(|k| (k, k + 1)).collect();
    for (k, n) in a.data.notes.iter_mut().enumerate().skip(6) {
        n.date = Some(now.date() + Duration::days(k as i64 % 60 - 30));
        n.done = k % 2 == 0;
        n.completed = n.done.then(|| now - Duration::minutes(97 * k as i64));
        n.parents.extend((k % 5 == 0).then_some(k / 2));
        n.journal_comments = vec![format!("{}\n댓글", now.format("%Y-%m-%d %H:%M:%S"))];
        n.reminder = (k % 9 == 0).then(|| now + Duration::hours(k as i64));
    }
    for k in 0..100 {
        let first = now.date() + Duration::days(k * 5 - 250);
        a.extra.vacations.list.push(crate::vacation::Vacation {
            first,
            last: first + Duration::days(2),
            ..Default::default()
        });
    }
    a.own_days_changed();
    let ms = |t: Instant| t.elapsed().as_secs_f64() * 1000.;
    let main = main_viewport();
    let mut p = Program::new(a);
    let t = Instant::now();
    p.app.autosave(0., true);
    println!("the first save: {:.0} ms", ms(t));
    let frames = |what: &str, p: &mut Program, window| {
        p.settle(3.);
        let mut all = vec![];
        for k in 0..40 {
            let at = egui::pos2(700. + 3. * k as f32, 300.);
            p.send(window, vec![egui::Event::PointerMoved(at)]);
            let t = Instant::now();
            p.frame();
            all.push(ms(t));
        }
        all.sort_by(f64::total_cmp);
        println!("{what}: {:.1} ms a frame, at most {:.1}", all[20], all[39]);
    };
    for page in [0, 5, 2, 3, 4, 1, 6, 7] {
        p.app.open_page(page);
        frames(&format!("page {page}"), &mut p, main);
    }
    p.app.open_page(6);
    p.settle(1.);
    p.app.extra.journal_export = Some(crate::journal_export::Export::new(now.date()));
    frames("the export of the journal", &mut p, main);
    p.app.extra.journal_export = None;
    let from = now.date() - Duration::days(400);
    let t = Instant::now();
    let (text, done) = p.app.journal_markdown(from, now.date(), true);
    println!(
        "journal of {done}: {:.0} ms, {} KB",
        ms(t),
        text.len() / 1024
    );
    p.app.main_open = false;
    p.app.show_calendar();
    p.settle(1.);
    let calendar = p.windows()[0].0;
    frames("the calendar window", &mut p, calendar);
    p.app.cal.state = crate::calendar_dock::DockState::Hidden;
    p.app.put_in_project_dock(0, true);
    p.app.put_in_project_dock(1, true);
    p.app.open_project_dock();
    p.settle(1.);
    let dock = p.windows()[0].0;
    frames("the project notebook", &mut p, dock);
    p.app.project_dock.prefs.open = false;
    for i in 6..12 {
        p.app.open_sticker(i, None);
    }
    p.settle(1.);
    let memo = crate::studio::viewport(6);
    frames("six stickers, the pointer on one", &mut p, memo);
    for (what, color) in [("a color", [200, 220, 255]), ("another", [255, 220, 200])] {
        let t = Instant::now();
        p.app.color_project(0, Some(color));
        let set = ms(t);
        let t = Instant::now();
        p.app.autosave(1000., true);
        println!(
            "{what} for a project: {set:.1} ms, saved in {:.0} ms",
            ms(t)
        );
    }
    let t = Instant::now();
    let saved = p.app.snapshot(std::path::Path::new("."));
    println!("everything as one record: {:.0} ms", ms(t));
    let t = Instant::now();
    p.app.restore(&saved);
    println!("and back: {:.0} ms", ms(t));
}
