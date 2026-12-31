//! Example data for the usage guide's screenshots. Run by hand:
//! `OHMEMO_STAGE=<dir> cargo test --release guide_stage -- --ignored`
//! then start the program on that data folder and take the pictures.
use super::*;
use crate::composer::{Format, Span};
use crate::storage::SessionRec;

fn note(a: &mut App, title: &str, body: &str, date: Option<NaiveDate>, project: usize) -> usize {
    let i = a.data.notes.len();
    let mut n = Note::new(title, date, i);
    n.body = body.into();
    n.document.tabs[0].body = body.into();
    n.project = Some(project);
    a.data.notes.push(n);
    i
}

fn strike(a: &mut App, i: usize, range: std::ops::Range<usize>) {
    a.data.notes[i].document.tabs[0].spans.push(Span {
        range,
        format: Format {
            strike: true,
            ..Default::default()
        },
    });
}

fn sticker(note: usize, x: f32, y: f32, mode: u8) -> SessionRec {
    SessionRec {
        dock: None,
        note,
        mode,
        sticker_preferred: true,
        pos: Some([x, y]),
        px: None,
        full_size: [340., 330.],
        sticker_size: [340., 330.],
        title_width: 260.,
        swatch_size: [56., 56.],
        closed: false,
    }
}

/// The program with a few days of somebody's work in it; `shop` and `meet`
/// are the memos shown as stickers.
fn staged(today: NaiveDate) -> (App, usize, usize) {
    let day = |n: i64| Some(today + chrono::Duration::days(n));
    let mut a = App::sample(today);
    a.start_fresh();
    a.data.projects = vec!["개인 업무".into(), "회사".into(), "집안일".into()];
    let shop = note(
        &mut a,
        "장보기 목록",
        "- 우유\n- 계란\n- 식빵\n☑ 세탁소 들르기\n☐ 택배 보내기",
        Some(today),
        2,
    );
    strike(&mut a, shop, 2..4);
    a.data.notes[shop].color = PALETTE[0];
    let meet = note(
        &mut a,
        "주간 회의 준비",
        "1. 지난주 실적 정리\n2. 발표 자료 확인\n  a) 그래프 업데이트\n  b) 일정표 첨부",
        day(1),
        1,
    );
    a.data.notes[meet].time = chrono::NaiveTime::from_hms_opt(10, 0, 0).unwrap();
    a.data.notes[meet].color = PALETTE[3];
    let report = note(
        &mut a,
        "분기 보고서 제출",
        "팀장님께 메일로 제출",
        day(5),
        1,
    );
    a.data.notes[report].deadline = true;
    let trip = note(&mut a, "부산 출장", "KTX 08:00 · 숙소 예약 완료", day(8), 1);
    a.data.notes[trip].duration = 3;
    note(&mut a, "독서 모임", "이번 달 책: 데미안", day(12), 0);
    note(&mut a, "치과 예약", "오후 3시", day(-3), 0);
    let done1 = note(&mut a, "견적서 보내기", "", day(-1), 1);
    a.data.notes[done1].done = true;
    a.data.notes[done1].completed = Some(Local::now().naive_local() - chrono::Duration::days(1));
    let done2 = note(&mut a, "회의록 정리", "", Some(today), 1);
    a.data.notes[done2].done = true;
    a.data.notes[done2].completed = Some(Local::now().naive_local());
    let ideas = note(
        &mut a,
        "아이디어 메모",
        "- 주말에 캠핑 가기\n- 새 노트북 알아보기",
        None,
        0,
    );
    a.data.notes[ideas].color = PALETTE[5];
    let old = note(&mut a, "지난 메모", "휴지통 예시", None, 0);
    a.trash_note(old);
    // A wiki tab with a folder.
    let tab = a.extra.wiki_tabs.len();
    a.extra.wiki_tabs.push("업무 노트".into());
    a.extra.folders.push(crate::extras::Folder {
        title: "회의록".into(),
        description: String::new(),
        parent: None,
        tab,
    });
    let folder = a.extra.folders.len() - 1;
    a.extra.folder_open.insert(folder);
    for (title, body) in [
        ("11월 회의록", "· 다음 분기 목표 확정\n· 담당자 배정"),
        ("10월 회의록", "· 예산 검토"),
    ] {
        let i = note(&mut a, title, body, None, 1);
        a.data.notes[i].wiki = true;
        a.data.notes[i].wiki_tab = Some(tab);
        a.data.notes[i].folder = Some(folder);
    }
    let i = note(
        &mut a,
        "업무 규칙",
        "· 회의는 30분 안에\n· 자료는 전날 공유",
        None,
        1,
    );
    a.data.notes[i].wiki = true;
    a.data.notes[i].wiki_tab = Some(tab);
    a.extra.wiki_tab = tab;
    (a, shop, meet)
}

#[test]
#[ignore]
fn guide_stage() {
    let Some(dir) = std::env::var_os("OHMEMO_STAGE").map(std::path::PathBuf::from) else {
        return;
    };
    let (mut a, shop, meet) = staged(Local::now().date_naive());
    // An alarm due shortly, to see the Windows notification.
    if let Ok(secs) = std::env::var("OHMEMO_STAGE_ALARM") {
        let secs: i64 = secs.parse().unwrap_or(40);
        a.data.notes[shop].reminder =
            Some(Local::now().naive_local() + chrono::Duration::seconds(secs));
    }
    let table = note(&mut a, "견적 비교", "", None, 1);
    let n = &mut a.data.notes[table];
    n.document.tabs[0].body = "자세히 https://example.com/report?q=1 참고\n".into();
    let end = n.document.tabs[0].body.chars().count();
    let prices =
        "업체\t단가\t수량\n가나상사\t12,000\t30\n다라산업\t11,500\t30\n마바무역\t13,200\t25";
    let prices = crate::composer::Table::from_tsv(prices);
    n.document.tabs[0].insert_table(end..end, prices);
    n.body = n.document.tabs[0].body.clone();
    let mode = std::env::var("OHMEMO_STAGE_MODE");
    let session = match mode.as_deref() {
        Ok("resize") => vec![sticker(note(&mut a, "", "", None, 1), 260., 120., 3)],
        // Stickers on the desktop.
        Ok("stickers") => vec![sticker(shop, 260., 120., 3), sticker(meet, 640., 120., 3)],
        Ok("table") => vec![sticker(table, 260., 120., 3), sticker(meet, 640., 120., 3)],
        _ => vec![],
    };
    let mut saved = a.snapshot(&dir);
    saved.session = session;
    crate::storage::write_all(&dir, &saved).unwrap();
}

/// The guide's own pictures, as `target/pictures/guide_*.png`: made half as
/// large they go to `assets/guide`.
#[test]
#[ignore]
fn guide_pictures() {
    use crate::picture::Camera;
    let today = Local::now().date_naive();
    let (mut a, _, _) = staged(today);
    // A Thursday and the Friday after it, in a week without much else.
    let week = today - chrono::Duration::days(today.weekday().num_days_from_sunday().into());
    let day = |n: i64| week + chrono::Duration::days(n);
    a.extra.vacations.list = vec![crate::vacation::Vacation {
        first: day(-10),
        last: day(-9),
        name: "제주도".into(),
    }];
    a.own_days_changed();
    // The calendar's own window, the pointer over a day.
    {
        let title = "OhMemoJang · 캘린더";
        a.cal.read_place(&crate::storage::SettingsRec {
            cal_state: 1,
            cal_px: Some([0., 0., 860., 720.]),
            ..Default::default()
        });
        let mut cam = Camera::new(Vec2::splat(100.));
        for _ in 0..5 {
            cam.send(
                title,
                vec![egui::Event::PointerMoved(egui::pos2(306., 330.))],
            );
            cam.frame(vec![], |ctx| {
                a.theme(ctx);
                a.calendar_dock(ctx);
            });
        }
        cam.save(title, "guide_calwindow");
        a.cal.read_place(&Default::default());
    }
    let mut cam = Camera::new(Vec2::new(1439., 851.));
    let shoot = |a: &mut App, cam: &mut Camera, name: &str| {
        for _ in 0..4 {
            cam.frame(vec![], |ctx| {
                a.theme(ctx);
                a.main_ui(ctx);
            });
        }
        cam.save("", &format!("guide_{name}"));
    };
    shoot(&mut a, &mut cam, "home");
    a.page = 5;
    shoot(&mut a, &mut cam, "calendar");
    a.page = 4;
    let trip = (a.data.notes.iter()).position(|n| n.title == "부산 출장");
    a.catalog.selected = trip;
    for (project, color) in [(0, PALETTE[0]), (1, PALETTE[2]), (2, PALETTE[1])] {
        a.color_project(project, Some([color.r(), color.g(), color.b()]));
        a.catalog.open_project(project);
    }
    (a.toast, a.undo) = (String::new(), None);
    shoot(&mut a, &mut cam, "allmemo");
    a.page = 1;
    let rules = (a.data.notes.iter()).position(|n| n.title == "업무 규칙");
    let minutes = (a.data.notes.iter()).position(|n| n.title == "11월 회의록");
    a.extra.wiki_panes = [rules, minutes];
    if let Some(i) = rules {
        a.data.notes[i].color = PALETTE[4];
    }
    shoot(&mut a, &mut cam, "wiki");
    a.page = 7;
    a.clipboard = clipboard_history::ClipboardHistory::showing(&[
        (
            1,
            "text",
            "서울시 강남구 테헤란로 123, 7층",
            "21자",
            "본사 주소",
        ),
        (2, "image", "이미지 640×360", "640×360", ""),
        (3, "table", "품목 | 수량 | 단가", "3×3", ""),
        (4, "link", "https://example.com/report/2026", "", ""),
        (5, "text", "다음 주 일정 확인하고 자료 보내기", "18자", ""),
        (6, "text", "회의실 예약: 3층 대회의실, 오후 2시", "20자", ""),
    ]);
    // The pointer on a row shows its buttons.
    let on_row = vec![egui::Event::PointerMoved(egui::pos2(700., 262.))];
    cam.frame(on_row, |ctx| {
        a.theme(ctx);
        a.main_ui(ctx);
    });
    shoot(&mut a, &mut cam, "clipboard");
    a.settings = true;
    a.settings_from = 7;
    shoot(&mut a, &mut cam, "settings");
}

/// Every page of the main window at its smallest, in two looks.
#[test]
#[ignore]
fn small_window_pictures() {
    use crate::picture::Camera;
    for dark in [false, true] {
        let (mut a, _, _) = staged(Local::now().date_naive());
        a.dark = dark;
        let mut cam = Camera::new(Vec2::new(980., 640.));
        let mut shoot = |a: &mut App, name: &str| {
            for _ in 0..4 {
                cam.frame(vec![], |ctx| {
                    a.theme(ctx);
                    a.main_ui(ctx);
                });
            }
            let look = if dark { "_dark" } else { "" };
            cam.save("", &format!("small_{name}{look}"));
        };
        for (page, name, _) in PAGES {
            a.page = page;
            if page == 4 {
                a.catalog.selected = Some(a.data.notes.len() - 1);
            }
            shoot(&mut a, &format!("{page}_{name}"));
        }
        a.settings = true;
        for tab in 0..10 {
            a.settings_from = a.page;
            a.desktop.settings_tab = tab;
            shoot(&mut a, &format!("set{tab}"));
        }
    }
}
