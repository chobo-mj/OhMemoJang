# OhMemoJang 코드 아키텍처

OhMemoJang(이전 이름 MEMONOKING)은 Windows용 개인 메모·일정 작업 공간이다. 이 문서는 지금 코드가 어떻게 짜여 있는지와, 최종판을 완성하려면 무엇을 더 붙여야 하는지를 정리한다. 기능 요구사항은 [SPEC.md](SPEC.md)에 있다.

## 1. 기술 스택

| 항목 | 선택 | 이유 |
|---|---|---|
| 언어 | Rust 2021 | 단일 실행 파일, 런타임 설치 불필요 |
| UI | eframe / egui 0.31.1 (`vendor/`에 고친 사본) | 즉시 모드 UI. 메모 창마다 OS 창(viewport)을 쓴다 |
| 그리기 | 자체 CPU 래스터라이저 (`vendor/eframe/src/soft`) | 그래픽 드라이버를 쓰지 않는다. OpenGL은 Windows가 아닌 빌드에만 남아 있다 |
| 창 시스템 | winit 0.30 (`vendor/`에 고친 사본) | 여러 OS 창 관리 |
| Windows API | windows-sys 0.59 | 창 모양·투명도, 바탕화면 고정, 모니터 정보 |
| 날짜 | chrono | 일정·반복·완료 시각 |
| 저장 | rusqlite(bundled SQLite), serde_json | 메모별 행 저장, 바뀐 메모만 쓰기 |
| Windows | tray-icon, windows-sys | 트레이 아이콘, 단일 실행, 자동 실행, 창 스타일 |
| 기타 | global-hotkey, arboard, rfd, image, ab_glyph, scraper | 전역 단축키, 클립보드, 파일 대화상자, 이미지, 표 이미지화, 링크 미리보기 |

빌드는 `cargo build --release`이며 결과물은 `ohmemojang.exe` 하나다. 배포 구성은 `packaging/OhMemoJang.iss`(Inno Setup)와 `.github/workflows/release.yml`이다.

## 2. 창 구조

```
루트 호스트 (1×1 투명, 보이지 않음)
├─ 메인 창            main_window()        메뉴창 + 각 페이지
├─ 스티커 메모 창 N개  studio::stickers()   메모 하나당 OS 창 하나 (스티커/편집/제목/색상상자)
│   └─ 메뉴 창         studio::menu_window  더보기·우클릭·프로젝트·연결 메모 팝업 (+ 하위 메뉴 창)
├─ 캘린더 분리창       calendar_dock        또는 캘린더 상자 / 스탠딩 캘린더
├─ 프로젝트 수첩       project_dock         고른 프로젝트의 메모. 바탕화면에 고정한 채로도 쓴다
├─ 대화상자 창들       ui::dialog           설정, 알람, 일정, 잠금, 찾아바꾸기, 완료 범위 …
└─ 모니터 선택 창      studio::monitor_picker    스티커를 정렬할 모니터 고르기
```

- **루트 호스트:** 모든 창은 egui의 *immediate viewport*이고, 보이지 않는 루트가 이들을 거느린다. 그래서 메인 창을 최소화해도 스티커는 바탕화면에 그대로 남는다.
- **그리기(드라이버 없음):** egui가 만든 도형을 CPU에서 그려 메모리의 그림으로 만들고, 불투명한 창은 `BitBlt`, 투명한 창은 `UpdateLayeredWindowIndirect`로 보여 준다. 바뀐 부분만 다시 그린다. GPU 컨텍스트·스왑체인이 없으므로 드라이버 오류(블루스크린, 흰 창, 검은 창)와 모니터 구성에 영향을 받지 않는다. `vendor/eframe/src/soft`(그리기), `native/soft_present.rs`(보여 주기), `native/soft_integration.rs`(이벤트)로 나뉜다.
- **프로그램 → 창 신호:** egui 임시 데이터에 `eframe_…` 키로 적는다. `eframe_rest`(이번에는 앞 그림 유지), `eframe_opacity`(창 전체 투명도), `eframe_place`(그리기 전에 옮길 곳, 물리 픽셀), `eframe_paint_once`, `eframe_stable_hover_rects`. `eframe_win32_hwnd`(창 핸들)와 `eframe_stale`(지금 그림이 다른 크기의 것)은 거꾸로 창이 알려 준다.
- **창 모양:** 모든 창은 Windows 테두리 없이 만든다. 제목 줄 역할은 `chrome.rs`(옮기기, 최소화·최대화·닫기)가, 둥근 모서리와 그림자는 DWM이 맡는다. winit 사본은 숨은 옛 제목 줄을 `DefWindowProc`이 그리지 못하게 막는다(포커스가 바뀔 때마다 깜빡이던 원인).
- **창 자리**는 바탕화면 전체의 물리 픽셀로, 크기는 포인트로 다룬다. `native_window::put`은 창을 그리기 전에 한 번에 옮긴다.
- **펼친 스티커의 테두리**는 `OhMemoJang.StickerEdges`로 표시한다. winit이 `WM_NCHITTEST`에서 헤더와 테두리를 구분한다. 테두리를 누르면 마우스를 캡처하고, 처음 누른 물리 좌표와 창 사각형으로 매번 새 크기를 계산한다. 어느 변을 고정할지는 처음 잡은 변으로 결정한다. 모니터 경계에서 Windows의 세로 맞춤이 끼어들지 않도록 직접 `announce`를 호출한다. 배율 전환이 필요한 모니터 이동이나 그리기가 지연된 경우에는 Windows에 위치와 크기를 함께 요청한다. 접거나 잠그거나 편집 창으로 바뀌면 이 처리를 끈다.
- **크기 조절 중의 그림:** 테두리를 잡고 있는 동안 크기가 바뀔 때마다 그 자리에서 한 프레임을 그린다. immediate viewport는 자기 프레임이 없으므로 거느리는 창의 프레임을 그린다(`soft_integration.rs`의 `drawn_in`). 투명한 창은 `WM_SIZING`에서 곧 될 자리와 크기를 미리 알리고(vendor/winit `frame.rs`의 `announce`), 자리·크기·그림을 한 번에 넘긴다. 따로 넘기면 잡지 않은 변이 떨린다. 그동안 다른 창은 앞 그림을 유지한다(`studio.rs`의 `Held`). 프로그램이 프레임 안에서 스스로 정한 크기로는 바로 그리지 않는다(`event_is_late`). 그러지 않으면 한 프레임에 크기를 두 번 정하는 창이 프레임을 끝없이 불러 프로그램이 멈춘다.
- **메뉴·팝업:** `float.rs`와 `studio/menu.rs`가 저마다 테두리 없는 작은 창으로 띄운다. 작은 스티커 밖으로도 나올 수 있다.
- **처음 보이는 그림:** 새 창은 첫 그림이 들어갈 때까지 가려 둔다(`DWMWA_CLOAK`). 메뉴는 두 프레임의 높이가 같아질 때까지, 새 표가 있는 대화상자는 다음 프레임까지 보이지 않는다(`ui::keep_picture`). 그래서 빈 창이나 크기가 틀린 창이 보이지 않는다.
- **다시 그리기:** 할 일이 있을 때만 깨어난다. 입력, 다른 스레드의 알림(`wake::now`), 다음 알람·잠금·저장 시각까지의 예약(`next_wake`, 길어야 30초)이 전부다. 가려졌다 드러나는 것처럼 Windows만 다시 그려 달라고 할 때는 새로 만들지 않고 가진 그림을 다시 붙인다(`show_again`). Windows의 메뉴(트레이 메뉴 등)는 떠 있는 동안 그리기 요청을 꺼내서 버리고, egui는 이미 요청한 것을 다시 요청하지 않는다. 그래서 요청한 창이 그리지 않으면 50ms 뒤부터 간격을 늘리며 다시 요청한다(vendor/eframe `run.rs`의 `Asked`, 시험은 `tray.rs`의 `frames_go_on_after_a_menu_was_open`).

## 3. 모듈 구성 (src/)

| 모듈 | 책임 |
|---|---|
| `main.rs` | `App` 상태, 시작(글꼴·설정 불러오기·단축키), 프레임 순서, 메인 창과 페이지 전환, 전역 대화상자 |
| `sidebar.rs` | 왼쪽 메뉴. 폭과 상관없이 배치 하나를 쓴다: 아이콘은 제자리에 있고 이름은 폭을 따라 드러난다. 가장자리를 놓으면 아이콘 폭과 이름 폭 가운데 가까운 쪽으로 미끄러진다 |
| `model.rs` | `Note`, `Notes`(수정용으로 꺼내 준 메모 번호를 기억하는 목록), `Workspace`. 일정·기간·반복 발생(`occurs`), 날짜별 완료, 연결(parents) DAG |
| `repeat.rs` | 반복 규칙(매주·격주·매월 n째 주 …)과 설명 문자열 |
| `storage.rs`, `storage/` | 데이터 저장·불러오기(SQLite `data.db`, 메모별 행), 그림 파일·지연 읽기·썸네일, 입력 기반 자동 저장, 열린 메모 창 복원, 백업, 비밀번호 해시, 시작(`load_or_start`). `writer.rs`는 쓰는 스레드, `place.rs`는 폴더 잠금과 저널 방식, `start.rs`는 열 수 없을 때의 화면·폴더 옮기기·구조본 |
| `tray.rs` | 트레이 아이콘·메뉴(열기/새 스티커 메모/종료), 단일 실행(두 번째 실행은 메인 창만 다시 띄움) |
| `lists.rs` | 긴 목록: 화면에 보이는 행만 그리기(`lazy_row`), 거르고 정렬한 목록 캐시(`Cache`), 그림 텍스처 캐시와 해제(`texture`, `release_textures`) |
| `guide.rs` | 사용법 위키 탭(메모 13개와 화면 이미지, `assets/guide/*.jpg`를 실행 파일에 포함). 글을 고치면 `GUIDE_VERSION`을 올린다 |
| `settings.rs` | 설정 화면(왼쪽 목록 + 묶음 상자). 메모 위에 한 쪽만 띄울 수도 있다(`settings_here`) |
| `message.rs` | 아래쪽 짧은 알림과 ‘되돌리기’, 목록 밖의 Ctrl+Z(`undo_key`) |
| `files.rs` | 파일 창과 오래 걸리는 일을 다른 스레드에서 하고 결과를 다음 프레임에 받기 |
| `session.rs` | Windows 잠금(Win+L) 알림 받기 → 비밀번호 메모 잠그기 |
| `chrome.rs`, `float.rs` | 테두리 없는 창의 옮기는 자리·단추 / 창 밖으로 나오는 메뉴 |
| `clipboard_history/` | 클립보드 기록: 듣는 스레드(`win.rs`), 저장 스레드(`worker.rs`, `store.rs`), 화면(`view.rs`), 클립보이(`clipboy.rs`) |
| `clipboard_sticker.rs` | 기록 하나를 새 스티커로 만들기. 저장 스레드가 원본 형식을 읽어 주면(`Cmd::Take`) 표는 표로, 그림은 그림으로 넣는다 |
| `alarm.rs` | 메모 알람과 내 기념일 알림의 확인, 오른쪽 아래 알림 창 |
| `system.rs` | Windows 자동 실행(Run 키, `--tray`로 트레이에서 시작), 알림 소리 |
| `prefs.rs` | 재시작 후에도 남는 설정(첫 화면, 숨긴 메뉴, 캘린더 옵션)의 저장·불러오기 |
| `ui.rs` | 색·톤(`Tone`), 공용 위젯(pill, segmented, toggle_row, 검색창, 시간 입력·달력), 대화상자 창, 배너 |
| `icons.rs` | 벡터 아이콘 그리기와 아이콘 버튼 |
| `studio.rs`, `studio/` | 스티커 창: 모드(스티커/편집/제목/색상상자), 머리·바닥 도구, 정렬(arrange), 매일 메모. `menu.rs` 메모 메뉴, `find.rs` 메모 안 찾기·바꾸기, `edge*` 화면 끝에 숨기기 |
| `studio/edge.rs`, `studio/edge/auto.rs` | 화면 끝의 탭 / 탭에서 나온 메모와 접은 메모가 저절로 숨기 ([edge-auto-hide.md](edge-auto-hide.md)) |
| `studio/edge/panel.rs`, `studio/edge/settings.rs` | 화면 끝에 숨는 캘린더와 수첩 / 설정 › 화면 끝 숨기기와 모니터 그림 |
| `composer.rs`, `composer/` | 메모 본문 편집기: 탭, 서식, 표, 그림, 도구막대. `flow.rs` 본문을 줄로 나누기(바뀐 문단과 줄만 다시 계산해서 긴 글도 창 폭을 따라온다. 결과는 egui의 배치와 같아야 한다: `flow_tests.rs`), `links.rs` 글 안의 주소 열기, `table_bar.rs` 표 위에 뜨는 도구, `cell_look.rs` 칸의 색과 글자 모양 |
| `table_edit.rs`, `table_picture.rs` | 표의 줄·칸·합치기, 붙여넣기(HTML, 탭으로 나눈 글)와 복사 / 클립보드에 함께 넣는 표 그림 |
| `schedule.rs` | 일정 대화상자(시작·끝·반복) |
| `views.rs` | 내 작업실·오늘/다음 할 일 목록, 할 일 행, 캘린더(월/1주/2주, 연속 일정 색띠), 메모 편집 보조 |
| `date_line.rs` | 캘린더 칸의 맨 윗줄: 주차, 날짜, 휴일과 기념일 이름, 휴가 상자, [휴]·+ 단추 |
| `holidays.rs` | 공휴일을 규칙으로 계산(음력은 해와 달의 위치에서), 대체공휴일·선거일, 쉬는 날이면 앞 평일(`working_day`), 패데 금요일 |
| `anniversary.rs` | 내 기념일: 준비된 날(월급·연차수당·OPI·TAI·패데)의 규칙과 사용자가 넣은 날, 미리 알림 |
| `vacation.rs` | 휴가: 만들고 빼기, 끝을 끌어 늘리기, 옮기기, 이름 고치기 |
| `calendar_dock.rs` | 캘린더 분리창, 캘린더 상자, 스탠딩 캘린더, 캘린더 테마 |
| `project_dock/` | 프로젝트 수첩. `mod.rs` 저장하는 값(`Preferences`)과 고르기·열기, `window.rs` 창·자리·바탕화면 고정, `notebook.rs` 목록과 그 안의 편집기 |
| `catalog.rs`, `catalog_*.rs` | 전체 메모: 프로젝트·폴더·목록·카드, 휴지통, 찾아 바꾸기. `catalog_rules.rs`와 `catalog_names.rs`는 자동분류(규칙 / 프로젝트·폴더 이름), `catalog_colors.rs`는 프로젝트 색(바꾸는 길은 `color_project` 하나) |
| `catalog_delete.rs` | 메모가 든 것(폴더, 프로젝트와 그 폴더, 위키 폴더, 위키 탭)을 지우기: 질문 하나(`delete_question`), 되돌리기. 새로 지울 것이 생기면 `Holder`에 더하고 `ask_delete`로 묻는다 |
| `trash_groups.rs` | 휴지통의 묶음(지운 폴더, 위키 탭, 프로젝트). 따로 저장하지 않고 지운 표시와 그에 속한 메모에서 만든다. 메모를 되살리면 있던 곳도 되살린다(`revive_containers`) |
| `refinements.rs` | 기간 일정 완료 범위, 위키(트리·미분류·두 영역), 프로젝트 필터 도우미 |
| `wiki_tabs.rs` | 위키 탭 줄: 순서, 숨기기. 탭 번호는 바뀌지 않고 순서와 숨김만 따로 둔다 |
| `journal_export.rs` | 업무일지를 마크다운 문서로 내보내기 |
| `extras.rs` | 부가 상태(`Extra`), 댓글, 일지, 날짜 선택기, 프로젝트 관리, 모아보기 |
| `desktop.rs` | 앱 안 미리보기 편집(`inline_note`), 잠금·알람 대화상자, 휴지통 이동 |
| `dragging.rs` | 창을 넘나드는 메모 끌어놓기(날짜·연결·위키 분류) |
| `media.rs`, `content_collections.rs` | 이미지·표·링크 모음, 내보내기 |
| `native_window.rs` | 창 이동·크기 관찰, 작업 영역·모니터 목록 |
| `win_style.rs` | 창 모양, 바탕화면에 두기(`stand_on_desktop`), 창 순서, 창 자리 기억(`Placement`) |

## 4. 데이터 모델

```
App
├─ data: Workspace
│   ├─ notes: Vec<Note>      (인덱스가 곧 메모 ID. 지울 때는 deleted 표시만 한다)
│   ├─ projects: Vec<String>
│   └─ links: Vec<(usize, usize)>
├─ desktop: Desktop          설정 값 (data.db의 workspace 행 settings로 저장)
├─ prefs: Prefs              시작 전에 필요한 설정 (settings.txt)
├─ saving: Saving            자동 저장 상태 (마지막으로 쓴 메모별 레코드, DB 연결)
├─ tray / main_open          트레이 아이콘, 메인 창 표시 여부
├─ lists: lists::Cache       거르고 정렬한 목록 캐시
├─ alarms: Alarms            지금 떠 있는 알람
├─ extra: Extra              위키 폴더·탭·영역, 필터, 댓글 초안 …
├─ catalog: Catalog          전체 메모 폴더·선택·찾아바꾸기 상태
├─ studio: Studio            열린 스티커 창들(Window: 모드·크기·메뉴)
├─ cal: Dock                 캘린더 분리창·상자·스탠딩·테마
└─ project_dock: Dock        프로젝트 수첩(고른 프로젝트, 펼친 가지, 자리, 고정). 메모는 원본 그대로를 쓴다
```

`Note`의 주요 필드:

| 필드 | 뜻 |
|---|---|
| `title`, `body`, `document` | 제목, 본문, 서식 문서(탭·표·그림) |
| `date`, `duration`, `time`, `end_time`, `repeat` | 일정 |
| `done` / `completed` | 하루짜리 일정의 완료 |
| `occurrence_completed` | 기간 일정의 날짜별 완료 |
| `reminder` | 알람 |
| `project` | 프로젝트 |
| `parents` | 연결 메모 |
| `starred`, `locked`, `color` | 중요, 잠금, 색 |
| `wiki`, `wiki_tab`, `folder`, `wiki_comments` | 위키 속성·분류·댓글 |
| `deleted`, `purged` | 휴지통 |

## 5. 프레임 흐름

`eframe::App::update`가 매 프레임 아래 순서로 실행된다.

1. **설정 처리:** 테마를 적용하고 전역 단축키를 처리한다. `keep_prefs()`로 바뀐 설정을 저장하고, 숨긴 메뉴가 현재 페이지면 내 작업실로 돌아간다.
2. **창 그리기:** 메인 창(`main_window`)을 그린 다음 캘린더 분리창·상자(`calendar_dock`)와 프로젝트 수첩(`project_dock_window`)을 그린다.
3. **자동 동작:** `daily_today`(05:00 기준 오늘 메모 띄우기), `monitor_picker`, `apply_arrangement`(스티커 자동 정렬)를 차례로 실행한다.
4. **나머지 창:** 스티커와 기타 창, 전역·설정 대화상자를 그린다.
5. **마무리:** `check_alarms`(알람), `auto_relock`(잠금 메모 다시 잠그기), `apply_autostart`(자동 실행 설정 반영), `autosave`(입력 뒤 2초, 없으면 1분마다 바뀐 메모만 저장)를 실행하고, 다음에 깨어날 때를 정한다.

창 사이 끌어놓기는 각 창이 그릴 때 `sources`와 `targets`를 등록하고, `drag_input`이 포인터 사건으로 놓을 곳을 결정하는 방식이다.

## 6. 저장 계층과 남은 부분

**저장 (`storage.rs`)**

- **형식:** SQLite `data.db`(WAL). `notes(id, rec)`에 메모 하나가 한 행(JSON), `meta('workspace')`에 프로젝트·연결·위키 탭/폴더·전체 메모 폴더·휴지통 시각·비밀번호 해시·사용자 설정·열린 메모 창(스티커 위치·크기·접힘 상태)을 둔다. 0.3의 `data.json`은 처음 시작할 때 DB로 옮기고 `data.before-db.json`으로 남긴다. 옮긴 뒤에 이전 버전이 `data.json`을 다시 쓰면(DB보다 새 파일) DB를 백업하고 그 새 내용을 가져온다.
- **그림:** `images\<내용 해시>.png`로 한 번만 쓰고 지우지 않는다. 저장된 그림은 메모리에 픽셀을 두지 않고(`Picture::file`), 화면에 보일 때만 파일을 읽어 텍스처로 만든다. 목록·갤러리는 `images\thumbs\`의 320px 썸네일을 쓴다. 그래서 그림이 수십 GB여도 시작 시간과 메모리는 메모 글 양에만 비례한다.
- **그림:** 메모 안 그림은 픽셀 내용의 해시를 이름으로 `images\<hash>.png`에 한 번만 쓴다. JSON에는 파일 이름만 남는다.
- **자동 저장:** 모든 창의 입력을 `storage::watch_input`이 표시한다. 표시가 있으면 2초 뒤, 없으면 1분마다 메모별 레코드를 마지막으로 쓴 것과 비교해 바뀐 행만 한 트랜잭션으로 쓴다. **쓰기는 따로 도는 스레드**(`storage/writer.rs`)가 하므로 느린 디스크나 네트워크 폴더에서도 화면이 멈추지 않는다. 한 번에 하나만 쓰고, 실패하면 5·15·60초 뒤에 다시 한다. 트레이로 내릴 때·종료할 때·Windows가 꺼질 때(`WM_ENDSESSION`)는 다 쓸 때까지 기다린다.
- **쓸 수 없을 때:** 끝까지 쓰지 못하면 `%LOCALAPPDATA%\OhMemoJang\rescue`에 구조본을 남기고 다음 시작 때 되살릴지 묻는다.
- **한 폴더는 한 곳에서만:** 실행하는 내내 폴더에 잠금 파일(`in-use.txt`)을 열어 둔다. 절전이나 네트워크 끊김으로 잃으면 다음 쓰기 전에 다시 잡는다. 다른 PC가 쓰는 폴더면 시작 화면에서 알린다.
- **다른 PC의 글 위에 쓰지 않기:** 쓸 때마다 `meta('rev')`가 바뀐다. 쓰기 직전에 같은 트랜잭션에서 이 값이 마지막으로 읽거나 쓴 값과 같은지 본다. 다르면 쓰지 않고(`Failure::Replaced`) 메인 창에서 ‘다시 열기’를 권한다.
- **저널:** 고정 디스크가 아니거나 동기화 폴더(OneDrive 등)면 WAL 대신 TRUNCATE 저널을 쓴다.
- **바뀐 메모만 보기:** `model::Notes`는 `notes[i]`를 수정용으로 빌려 줄 때 그 번호를 기억한다(전체를 수정용으로 빌리면 ‘전부’). 자동 저장은 그 메모들만 레코드로 만들어 지문(64비트 해시)을 지난번 것과 비교하고, 다른 것만 쓴다. 메모 사본은 따로 두지 않는다. 종료·쓰기 실패 뒤·폴더 변경 때는 전부 본다. 시작할 때 읽은 내용은 저장된 것으로 표시해 다시 쓰지 않는다. 저장에 실패하면 화면 아래 알림으로 한 번 알리고 설정에 계속 표시한다.
- **WAL:** 열 때 체크포인트(TRUNCATE)를 하고 `journal_size_limit`를 4MB로 둔다.
- **시작:** `load_or_start`가 `data.db`(없으면 `data.json`)를 읽고, 열려 있던 메모 창을 같은 자리·모드로 다시 연다. 없으면 빈 작업 공간에 사용법을 넣는다. 읽을 수 없으면 원본을 그대로 두고 메인 창에 까닭과 고를 것(다시 시도·백업 열기·다른 폴더·새로 시작)을 보여 준다. 그동안 아무것도 쓰지 않는다.
- **백업/복원:** `VACUUM INTO`로 `backups\<날짜시각>\data.db`를 만든다. 그림은 바뀌거나 지워지지 않으므로 복사하지 않고 모든 백업이 `images\`를 함께 쓴다. 복원은 `data.db`와 이전 버전의 `data.json`(+그 폴더의 그림)을 모두 받는다. 복원 전에 현재 데이터를 한 번 더 백업한다.
- **데이터 폴더 변경:** 새 폴더에 전부 다시 쓰고, 이전 폴더의 그림은 다른 스레드에서 복사한다. 확인이 끝난 뒤에만 새 폴더로 옮겨 간다.

**트레이와 단일 실행 (`tray.rs`)**

- 메인 창 X는 종료가 아니라 트레이로 내린다(`main_open = false`). 아이콘이 정말 떠 있는지 확인하고(`Tray::shown`), 없으면 다시 만들거나 창을 최소화만 한다. 트레이 아이콘 클릭·‘열기’로 다시 띄우고, ‘종료’로만 끝난다. 트레이 아이콘을 만들 수 없으면 예전처럼 X가 종료한다.
- 자동 실행 값은 `"…\OhMemoJang.exe" --tray`이다. `--tray`로 시작하면 메인 창 없이 트레이와 스티커만 뜬다. 켜 둔 자동 실행은 시작할 때 다시 써서 0.3에서 올라온 값도 바뀐다.
- 이름 있는 뮤텍스로 한 번만 실행한다. 두 번째 실행은 이름 있는 이벤트로 첫 실행에 메인 창을 띄우라고 알리고 끝난다(같은 DB를 두 프로세스가 쓰지 않도록).

**긴 목록 (`lists.rs`)**

- 내 작업실·오늘/다음에 할일·상세 목록·전체 메모 표는 `lazy_row`로 화면에 보이는 행만 그린다. 안 보이는 행은 마지막으로 그린 높이만 차지한다. 선택된 행은 항상 그린다(키보드 이동 때 스스로 화면에 들어오도록).
- 거르고 정렬한 행 목록은 `lists::Cache`에 두고, 입력이 있었거나(입력이 있던 프레임 끝에 한 번 더) 날짜·메모 수가 바뀔 때만 다시 계산한다.
- **경계:** UI 모듈은 `App` 상태만 바꾸고 디스크를 직접 만지지 않는다. 디스크는 `storage`와 `prefs`만 다룬다.
- 전체 메모 폴더 보기(폴더별·미분류), 위키 트리·미분류, 업무일지, 관계 트리도 같은 방식이다. 관계 보드는 화면 밖 카드를 그리지 않는다.
- 그림 텍스처는 마지막으로 그린 뒤 60초가 지나면 해제하고(10초마다 확인), 다시 보일 때 파일에서 읽는다.
- 글꼴 파일은 읽어 들이지 않고 메모리 맵으로 연다(`memmap2`). 한 파일에서 나오는 여러 글꼴이 같은 맵을 쓴다.
- 휴지통 보관 기간 정리는 시작할 때가 아니라 실행 중 1시간마다 한다(트레이에 며칠씩 떠 있으므로).

**알람 (`alarm.rs`)과 시스템 연동 (`system.rs`)**

- 다음 알람 시각에 맞춰 깨어나 Windows 알림(토스트)으로 알린다. 막혀 있으면 오른쪽 아래 자체 알림 창을 쓴다. 알림마다 번호(메모·종류·시각)가 있어 늦게 누른 옛 알림이 새 알람을 지우지 않는다.
- 자동 실행은 `HKCU\…\Run`의 `OhMemoJang` 값으로 켜고 끈다(관리자 권한 불필요).

**남은 부분**

| 영역 | 현재 | 다음 단계 |
|---|---|---|
| 잠금 메모 본문 | 비밀번호는 해시 저장, 본문은 평문 | 비밀번호에서 키를 만들어(argon2) 본문을 암호화해 저장한다 |
| 메모 ID | 배열 인덱스 | 지운 메모는 내용만 비운 채 자리를 지킨다(`purged`). 메모가 아주 많아지면 고정 ID로 바꾼다 |
| 큰 모듈 정리 | `composer.rs`가 9,500줄, `catalog.rs`가 5,100줄 | 기능 단위로 쪼갠다. 예: composer → 표·그림·서식 하위 모듈 |

## 7. 플랫폼 연동 지점 (Windows)

- **바탕화면에 고정한 창(캘린더, 프로젝트 수첩):** 평범한 최상위 창이다. **탐색기 창(Progman, WorkerW)에는 아무것도 넣지 않는다.** 넣었던 창은 탐색기가 다시 그려지거나 멈출 때 바탕화면에 잔상을 남겼고, 24H2부터는 구조가 바뀌어 동작하지도 않았다. 지금은 `win_style::stand_on_desktop`이 창을 Progman 바로 위에 두고, 앞 창이 바뀔 때(이벤트 훅)와 Win+D 뒤에 그 자리를 지킨다. 대신 그 자리의 바탕화면 아이콘은 가려진다. 캘린더는 키보드를 받지 않고(`WS_EX_NOACTIVATE`), 수첩은 글을 써야 하므로 받는다(`stand_on_desktop(hwnd, keys)`). 받아도 앞으로 나오지 않도록 창에 `OhMemoJang.Level` 속성을 달고, winit 사본의 `WM_WINDOWPOSCHANGING`이 순서 바꾸기를 막는다. 지난번에 고정한 창은 시작할 때 첫 그림부터 그 자리에 있고 포커스를 가져가지 않는다.
- **모니터 목록:** `EnumDisplayMonitors`로 얻는다.
- **한글 입력:** Windows는 음절을 끝낸 키를 음절과 함께 넘기고, 바쁜 PC에서는 여러 키가 한 프레임에 몰려온다. 편집기는 키를 온 순서대로 한 프레임에 하나씩 받고 나머지는 다음 프레임으로 미룬다(`keys_in_order`). 입력기는 글을 받는 칸이 있을 때만 켜지므로, 제목에서 본문으로(`leave_title`), 칸에서 칸으로 넘어가는 프레임에도 켜 두어야 첫 글자가 영문이 되지 않는다.
- **풍선 도움말:** 처음 뜨는 프레임에 큰 자리를 잡고 크기를 재므로, 마우스와 그 아래 단추 사이에 끼지 않게 했다(vendor/egui `Order::allow_interaction`).
- **두 번 누르기:** 같은 자리에서 같은 단추로 눌러야 두 번으로 센다. egui는 시간만 보아서, 두 줄을 빠르게 차례로 누르면 이름 바꾸기가 시작됐다(vendor/egui `PointerState`). 빠르기는 Windows의 마우스 설정을 따른다(`system::double_click_time`).
- **egui에서 고친 모양:** 고르지 않은 라디오 단추와 체크 상자는 빈 테두리, 고른 것은 강조색이다. 메뉴는 누르고 떼는 것이 한 프레임에 와도(터치패드) 바깥을 누르면 닫힌다(`vendor/egui/src/menu.rs`).
- **좌표 단위:** 창의 자리는 바탕화면 전체의 물리 픽셀, 창 안은 포인트다.

## 8. 테스트와 검증

- **화면 그림(`picture.rs`):** 창을 띄우지 않고 프로그램의 화면을 실제 글꼴과 그리기로 `target/pictures`에 PNG로 남긴다. `cargo test main_screens -- --ignored`. 화면을 고친 테스트마다 이런 그림 테스트(`#[ignore]`)를 둔다.
- **단위 테스트(`cargo test`, 1,000여 개):** 일정·반복·완료, 끌어놓기, 찾아 바꾸기, 저장·복원·잠금, 알람, 클립보드 저장소, 목록, 창 순서, 화면 배치를 다룬다. `cargo test --no-default-features`는 예전 목록 화면을 검사한다.
- **프로그램 전체 시험(`program_tests.rs`):** 창 없이 프로그램을 통째로 돌린다. 시계는 누군가 요청한 다음 프레임으로 건너뛰므로, 가만히 있을 때 몇 번 깨어나는지 셀 수 있다. 손으로 돌리는 `random_use_of_the_whole_program`(`SEED`, `RUNS`, `STEPS`)은 아무 조작이나 하면서 멈춤·잃은 데이터·쉬지 않는 화면을 찾는다.
- **그리기·창 사본의 시험:** `cargo test -p eframe --lib`.
- **정적 검사:** `cargo clippy --all-targets -- -D warnings`와 `cargo fmt --all --check`. 릴리즈 작업도 같은 검사를 한다.
- **수동 검증:** 실제 Windows PC에서 확인하고 결과를 `docs/WORKLOG-*.md`에 남긴다. `OHMEMOJANG_SANDBOX=1`과 별도 `APPDATA`·`LOCALAPPDATA`로 시작하면 사용자의 데이터·레지스트리·시작 메뉴·전역 단축키를 건드리지 않는 시험용 복사본이 뜬다.
- **테스트 시계:** `OMNIMEMOJANG_TEST_NOW="YYYY-MM-DD HH:MM:SS"`로 매일 메모의 시계를 지정할 수 있다.
