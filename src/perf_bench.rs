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
        n.title = format!("메모 {k} 제목입니다");
        n.body = "본문 내용입니다. 여러 줄\n두 번째 줄 ".repeat(8);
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

fn frames(label: &str, a: &mut App, n: usize, mut show: impl FnMut(&mut App, &mut egui::Ui)) {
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
    crate::ui::apply(&ctx, false, false, egui::FontFamily::Proportional, 14.);
    let mut run = |a: &mut App, moved: bool| {
        let events = if moved {
            vec![egui::Event::PointerMoved(egui::pos2(
                300. + (a.data.notes.len() % 7) as f32,
                300.,
            ))]
        } else {
            vec![]
        };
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
        run(a, false);
    }
    let mut samples = Vec::with_capacity(n);
    let mut tess = std::time::Duration::ZERO;
    let mut prims = 0;
    for i in 0..n {
        let start = Instant::now();
        let (t, p) = run(a, i % 2 == 0);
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
