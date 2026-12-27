# 3.0으로 옮기기: 사내 버전과 프로젝트 분리창

사내 버전에만 있는 수정과 **프로젝트 분리창**을 3.0에 합칠 때 보는 문서다. 이 저장소에는 프로젝트 분리창이 없으므로 직접 고칠 수 없었다. 대신 같은 문제가 생기지 않는 부품을 만들어 두었다.

## 1. 문제가 생기던 까닭

| 증상 | 2.x에서의 까닭 | 3.0에서 |
|---|---|---|
| 바탕화면 잔상 (캘린더, 프로젝트 분리창) | 창을 탐색기의 창(`Progman`/`WorkerW`) 안에 넣었다. 탐색기가 배경을 다시 그리거나 멈추면 마지막 그림이 남는다. 24H2에서는 이 창들의 구조도 바뀌었다 | 탐색기 창에는 아무것도 넣지 않는다. 평범한 창을 바탕화면 바로 위 순서에 둔다 |
| 스티커 깜빡임 | ① 포커스가 바뀔 때마다 Windows가 숨은 옛 제목 줄을 그렸다 ② 투명 속성을 자꾸 지웠다 다시 걸었다 ③ 조금만 바뀌어도 창 전체를 새로 그려 그래픽 드라이버에 넘겼다 | ① 옛 제목 줄을 그리지 못하게 막았다 ② 투명한 창은 그림과 투명도를 한 번에 넘긴다 ③ 바뀐 것이 있을 때, 바뀐 부분만 그린다 |
| 23H2 + 모니터 3개 + 투명 스티커에서 블루스크린 | 창마다 OpenGL 화면을 하나씩 만들고 그 위에 투명 속성을 걸었다. 창 수 × 모니터 수만큼 그래픽 드라이버를 쓴다. 외장 그래픽만 쓰게 하면 사라졌으므로 내장 그래픽 드라이버 쪽 문제로 보인다 | OpenGL·DirectX를 부르지 않는다. CPU로 그린 그림을 `BitBlt`·`UpdateLayeredWindowIndirect`로 보여 준다 |

블루스크린은 이 저장소에서 재현하지 못했다. 원인으로 보이는 길(창마다 드라이버를 쓰는 것)을 없앤 것이지, 그 PC에서 확인한 것은 아니다.

## 2. 사내 버전에서 가져오지 말 것

아래는 3.0에서 필요가 없어졌고, 넣으면 문제가 되돌아온다.

- `SetParent(…, WorkerW)`, `0x052C` 메시지, `Progman` 자식 찾기, 바탕화면 다시 그리기(`SPI_SETDESKWALLPAPER`, `RedrawWindow`)
- 바탕화면 그림을 떠서 창 배경으로 쓰는 코드(잔상 지우기용)
- `SetLayeredWindowAttributes`, `WS_EX_LAYERED`를 직접 켜고 끄는 코드. 투명도는 `win_style::shape(ctx, opacity)`로만 정한다
- 깜빡임을 줄이려고 넣은 지연, 두 번 그리기, 일정한 간격의 `request_repaint_after`
- OpenGL 설정(`NativeOptions`의 하드웨어 가속·vsync·multisampling), 드라이버 골라 쓰기, `gl.log`
- 저수준 마우스 훅(`WH_MOUSE_LL`)으로 바탕화면 클릭 받기. 바탕화면의 창도 이제 평범하게 클릭을 받는다

## 3. 프로젝트 분리창 옮기기

캘린더 분리창(`src/calendar_dock.rs`의 `calendar_window`)이 본보기다. 뼈대는 이렇다.

```rust
let id = egui::ViewportId::from_hash_of(("project_window", project));
let builder = egui::ViewportBuilder::default()
    .with_title("OhMemoJang · 프로젝트")
    .with_icon(crate::app_icon::window())
    .with_inner_size([420., 560.])
    .with_min_inner_size([280., 240.])
    .with_decorations(false); // 테두리는 모두 없다

// 처음 열 때만: 자리는 바탕화면 전체의 물리 픽셀, 크기는 포인트.
if let Some((at, size)) = open_at.take() {
    let at = crate::native_window::seen_at(at, size * ctx.zoom_factor(), false);
    crate::native_window::put(ctx, id, at, Some(size));
}

ctx.show_viewport_immediate(id, builder, |ctx, _| {
    self.theme(ctx);
    crate::win_style::shape(ctx, 1.);                       // 둥근 모서리, 투명도
    crate::win_style::resize_edges(ctx, if standing { 0. } else { 6. });
    crate::chrome::note_host(ctx);                          // 여기서 연 창이 이 창을 따른다
    self.drag_input(ctx);                                   // 메모 끌어놓기를 받는다면
    // … 내용 …
    // 제목 자리: chrome::drag_area(ui, rect, true), 닫기: chrome::close_button(ui, center)

    if stand_pressed {
        if let Some(hwnd) = crate::win_style::hwnd(ctx) {
            crate::win_style::stand_on_desktop(hwnd);       // 바탕화면에 고정
        }
    }
});
// 고정 풀기: crate::win_style::leave_desktop(hwnd)
```

- `stand_on_desktop`은 **여러 창**을 받는다. 캘린더와 프로젝트 분리창을 함께 고정해도 서로 밀어내지 않는다.
- 자리를 기억할 때는 `win_style::window_rect(ctx)`(물리 픽셀)의 왼쪽 위와 `inner_rect`의 크기(포인트)를 적는다. 배율이 다른 모니터에서도 맞다.
- 날마다·초마다 바뀌는 내용이 있으면 `ctx.request_repaint_after(…)`를 **그 시각에 한 번** 부른다. 일정한 간격으로 부르지 않는다.
- 메뉴는 `crate::float`, 물어보는 창은 `crate::ui::dialog`로 띄운다.
- 고정한 창은 그 자리의 바탕화면 아이콘을 가린다. 아이콘 아래에 두는 방법은 탐색기 창에 넣는 길뿐이라 쓰지 않는다.

## 4. 사내 PC에서 확인할 것

이 버전은 Windows 11 빌드 26300, 모니터 한 대(200%)에서만 화면으로 확인했다. 23H2·24H2와 여러 모니터는 사내에서 확인해야 한다.

- [ ] **23H2, 모니터 3대, 투명 스티커 여러 장:** 옮기기, 크기 바꾸기, 접기·펴기를 하며 하루 쓴다. 블루스크린·깜빡임이 없는지
- [ ] **캘린더를 바탕화면에 고정:** 풀기, 프로그램 끝내기, 탐색기 다시 시작(작업 관리자), 배경 바꾸기 뒤에 잔상이 없는지
- [ ] **Win+D 두 번:** 고정한 캘린더가 보이고, 다시 누르면 다른 창 뒤로 돌아가는지
- [ ] **배율이 다른 모니터(100%·125%·150%):** 스티커·메뉴·대화상자가 연 곳 옆에 뜨는지, 옮길 때 글자가 흐려지지 않는지
- [ ] **모니터 빼기·꽂기, 절전 뒤 깨우기, 원격 데스크톱 접속:** 창이 화면 밖으로 사라지지 않는지
- [ ] **화면 끝에 숨기기:** 설정 › 실험실에서 고른 변에만 숨는지

문제가 생기면 `%LOCALAPPDATA%\OhMemoJang\logs`의 `start.log`, `crash.log`와 Windows 버전(`winver`), 모니터 수와 배율을 함께 적는다.
