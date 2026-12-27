# 어댑터 — 분리 프로젝트 목록 창 (PROJECT_DETACHED_VIEW)

공개판에는 분리 프로젝트 목록 창이 없다. 대신 그 창이 쓸 수 있는 **호스트 경계**(`src/catalog_host.rs`)를 두고 mock으로 검증했다(M5-6, 테스트 D01–D04). 연결 방법의 원문은 M5-6 2절이며, 여기에는 이식에 필요한 것만 추린다.

M9의 CardInputs.branch는 host.selected_project에서 가져온다. 메인 창의 검색·프로젝트 선택을 공유하지 않는다. 칸반은 메인 프로젝트 보기 기능이다. 분리 창은 기존 목록·카드 모드와 읽기 전용 정책을 유지한다.

## 1. 연결 지점

- 기존 분리 창이 egui 내용을 그리는 곳(그 창의 `show_viewport_*` 콜백 안)에서, 목록 모드가 `ListMode::Cards`일 때만 기존 목록 대신 다음을 부른다.
  ```rust
  if let Some(command) = app.revamp_card_host_ui(ui, &mut window.card_host, colors) {
      if let Err(reason) = app.revamp_host_command(&mut window.card_host, command) {
          app.toast = format!("프로젝트 작업을 적용하지 못했습니다 ({reason:?})");
      }
      ctx.request_repaint();
      ctx.request_repaint_of(egui::ViewportId::ROOT);
  }
  ```
- `colors`: 사내 프로젝트 색 저장소의 `ProjectColors` 구현(`PROJECT_COLOR.md`), 없으면 `None`(작업공간 저장소). 메인 창과 같은 것을 넘긴다.

- 다른 분리 창의 viewport ID를 알고 있으면 해당 창에도 request_repaint_of를 호출합니다. window 상태와 colors를 app에서 동시에 빌릴 수 없는 구조라면 기존 호스트 소유 상태를 분리하고 렌더링이 끝나면 명령을 처리합니다. 읽기 전용 정책을 렌더링과 실행 경로 모두에서 확인합니다.

## 2. 호스트 상태

- 창마다 `CardHost::new(HostId(n), access)`를 하나 둔다. n은 창마다 다르게 하고, 0은 메인 창이다.
- `access`: 그 창의 기존 정책. 감시 전용 창이면 `Access::ReadOnly`.
- 목록/카드 선택과 카드 폭(`set_min_width`)은 그 창의 기존 호스트 설정과 함께 저장한다. 작업공간 데이터(`m5`)에 넣지 않는다.
- 선택·펼침·검색은 호스트마다 따로다. 데이터(메모·프로젝트·색)만 공유한다.

## 3. 바꾸지 않는 것

- 창의 위치·크기·투명도·스탠딩·핀·트레이·세션 복원 코드.
- 창 핸들이나 viewport 생성. 카드 렌더러는 받은 `ui` 안에서만 그린다.
- 창 사이 메모 끌어 놓기는 범위 밖이다. 호스트 안 끌기만: 끌기 시작을 `card_host.dragging = Some(ids)`로 알리면 카드 위에 놓을 때 `CardCommand::Move`가 온다.

## 4. 이식 후 실기 확인 (D05, 공개판에서 미실시)

- Win11 23H2/24H2에서 열기·닫기·트레이·크기 조절·여러 배율·스탠딩 상태.
- 기존 창 배치·핀·세션·캘린더 회귀 없음.
- 기간 메모의 완료 날짜 질문 창(`done_at` → `completion_scope`)은 지금 메인 창에 뜬다(M5.5 N3). 분리 창에서 완료할 때 그 질문 창의 소유 viewport를 그 호스트로 바꾸는 것도 확인한다.
- M5.6의 이동 창·카드 한 줄 입력·알림 되돌리기는 메인 창 기능이다. 분리 창에서 쓰려면 별도 연결이 필요하다(이번 범위 밖).
