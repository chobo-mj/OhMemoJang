# OhMemoJang — 프로젝트·폴더 보기 개편 ARCHITECTURE

2026-12-20 | 구현 전 설계 | baseline v2.5.0 (bba05ca6f38d1986401cedc4de0f785b1476fd04)
[PLAN.md](PLAN.md) · [SPEC.md](SPEC.md)

## 1. 왜 전체 재작성하지 않는가

현재 eframe 0.31.1/egui 기반, serde JSON 레코드를 SQLite(data.db)에 기록하는 구조이다. 기존 vendor/eframe 및 vendor/winit에 패치가 있고 스티커·캘린더도 같은 앱에서 관리한다. 화면 개편 때문에 창 시스템/편집기/DB 전체를 바꿀 이유가 없다. 새 기능은 카탈로그의 표현 및 UI 명령 계층으로 국한한다. 다음 그림의 모듈명은 **신규 제안**이며 현재 파일이 아니다.

```mermaid
flowchart TD
    A[App / Workspace / Notes] --> P[Catalog source snapshot]
    B[Catalog assignments, project folders, Extra project visibility] --> P
    S[Saved catalog_view_v1 + SettingsRec] --> P
    P --> I[CatalogIndex / classification / topology / counts]
    I --> V[ViewProjection / filter / sort / flattened visible rows]
    V --> F[Folder view]
    V --> J[Project view]
    V --> D[Detached project host]
    CP[ProjectColorProvider] --> R[Shared row renderer / StyleResolver]
    F --> R
    J --> R
    D --> R
    R --> CMD[CatalogCommand / existing batch edits]
    CMD --> A
    CMD --> B
    CMD --> S
    CMD --> N[Invalidate relevant revisions + saving.request]
    N --> I
```

UI는 뷰를 렌더하고 명령을 제출한다. 인덱스는 UI나 디스크에 접근하지 않는다. 기존 편집기/앱 내부 단일 소유 모델 유지; 별도 스레드로 App을 복사하거나 락을 추가하지 않는다.

## 2. 실제 모델의 3가지 네임스페이스

| 개념 | 기준 코드 | ID와 소속의 권위 |
|---|---|---|
| 프로젝트 | Workspace.projects: Vec<String>, Note.project: Option<usize> | 프로젝트 ID=vec index, Extra.hidden_projects/deleted_projects |
| 프로젝트 내부 폴더 | catalog.project_folders / ProjectFolder(project,parent,title), project_assignments | 프로젝트 폴더 ID=별도 vec index, 메모의 project와 일치할 때만 유효 |
| 일반 폴더 | catalog.folders / Folder(title,parent,open,deleted), catalog.assignments | 일반 폴더 ID=별도 vec index, note ID -> folder ID |
| 위키 | Note.wiki, Note.folder, Note.wiki_tab, extra.folders | 위키 폴더 ID=다른 영역; 카탈로그 폴더와 독립 |

폴더명이나 프로젝트명은 ID가 아니다. 서로 다른 ID가 같은 숫자일 수 있으므로 신규 키의 타입을 구분하고 저장은 변형 가능한 이름 대신 타입+인덱스를 사용한다. Vec 중간 제거/reindex/동명이름으로 설정 찾기 금지. 기존 ID 유지. 앱 restore/데이터 디렉터리 변경 때 캐시·선택·undo 리셋.

### 분류 규칙 (순수 projection)

```rust
// 개념 API. 실제 crate 가시성/타입명은 구현 시 맞춘다.
enum Bucket { Active, Completed, Wiki }
enum Area { Folder, Project }
enum Membership {
    Unfiled,
    Folder(usize), 
    ProjectRoot(usize),
    ProjectFolder { project: usize, folder: usize },
}
fn bucket(n: &Note) -> Option<Bucket> {
    if n.purged || n.deleted { None }
    else if n.wiki { Some(Bucket::Wiki) }
    else if n.done { Some(Bucket::Completed) }
    else { Some(Bucket::Active) }
}
```

- 먼저 기존 App::visible(id) 의미(삭제/숨긴·삭제 프로젝트) 보존. purged 추가 제외. 기존 전체 메모/보드/위키/캘린더/search의 visible()를 수정하여 숨김 폴더를 전역 차단하지 말 것.
- 완료는 메모 단위 Note.done. 기간 일정의 첫날만 완료한 경우 done_on(date)는 true여도 Note.done=false일 수 있다(src/model.rs:266–299). 기존 per-occurrence 체크 UI의 행동은 바꾸지 않고, 미분류/통계와 텍스트 상태 설명은 메모 단위. 반복 일정의 별도 완료 의미도 기존 모델을 따른다.
- 위키이면서 완료인 경우 Wiki에만 속해 카운트 중복 금지. 완료 그룹에서 위키 제외. 상태를 바꾸거나 태그를 자동 제거하는 작업이 아니다.
- Folder membership은 catalog.assignments만. 유효한 일반 폴더가 숨겨져도 membership=Folder(id), 표시에서 제외할 뿐 미분류로 전환하지 않는다. 잘못된 ID/삭제된 일반 폴더 참조는 화면에서만 미분류(Active인 경우), 데이터 검증 경고. 휴지통에 연결된 삭제 폴더 복원 정보를 파괴하지 말 것.
- Project membership은 Note.project만 먼저 확인, project_note_location의 일치하는 내부 폴더만 채택. 잘못된 내부 폴더는 ProjectRoot, 존재하지 않는 미삭제 프로젝트 ID는 미분류 표시 및 검증 기록; existing deleted_projects에 대한 visible 동작을 유지.
- 프로젝트의 완료율 = Active+Completed 중 Completed 비율, Wiki/삭제/숨긴 프로젝트 제외. 0개는 '—'. 일반 폴더 직접/하위 통계를 구분. 숨김 폴더의 메모는 일반 폴더 표시 통계에서 제외(전역 프로젝트 통계에는 기존 visibility에 따라 포함).
- 실제 버킷 소속과 화면의 가상 스마트 그룹은 따로 취급; 동일 note ID의 여러 스마트 진입점은 동일 원본. 같은 리스트에서 중복 행 제거.

## 3. 숨김 폴더 설계 (일반 폴더 전용)

### 영속 상태 및 유효 숨김

```rust
struct FolderViewPrefs {
    hidden_folders: BTreeSet<usize>, // explicit mark (삭제된 ID는 표시 대상 아님)
    // favorites, style overrides 등은 아래 별도 메타 참조
}
fn is_hidden(id: FolderId, topology: &Topology, explicit: &BTreeSet<usize>) -> bool;
```

- is_hidden = 자신의 명시적 숨김 또는 유효한 상위 경로 중 명시적 숨김이 존재. 유효한 비삭제 폴더만 검사. 순환·잘못된 parent는 visited/길이 제한으로 차단(가상 루트 fallback), 무한재귀 금지.
- hide_selected(ids): 유효한 선택 폴더들의 **현재 서브트리 전체** ID를 explicit에 삽입(멱등). 기본 사용자 의도는 폴더와 모든 하위 그룹을 숨기는 것. 원본 open/parent/assignments/notes를 수정하지 않는다.
- reveal_selected(ids, include_descendants=false): 선택된 노드 및 숨겨진 상위 경로 중 필요한 ID만 explicit에서 제거. 선택된 노드의 현재 숨겨진 하위/옆 분기는 유지. 모달은 서로 다른 모든 숨김 후보를 행으로 표시(상위 숨김 때문에 숨겨진 노드도 선택 가능).
- 중요한 조치: 상위 숨김이 풀려 의도치 않은 하위/형제가 나타나지 않도록 reveal 직전 현재 effective-hidden 집합을 materialize하여 명시적 표시에 합친 뒤, 선택 경로/선택 subtree(include_descendants=true일 때)만 빼는 원자적 연산. 관리자가 숨긴 부모로 인해 암묵적으로 숨겨진 신규 자식도 보호. 평상시 외부 기능에서 새 자식이 생기더라도 상위 숨김 상속.
- 예: A/{B/{B1},C} 숨김 -> {A,B,B1,C}. B만 복원 -> {B1,C}. A & B와 그 직접 메모 표시, C 및 B1은 계속 숨김. 상위 경로에 직접 메모가 있어 같이 보인다는 점을 적용 전 안내. B와 B1을 선택하거나 하위 포함을 체크하면 B1도 복원.
- 전체 복원은 한 번 확인 후 유효한 폴더만 표시 상태로 설정. 삭제된 ID는 숨김 목록에서 제외; 숨긴 폴더를 삭제하여 그룹 휴지통에 들어갔다가 기존 복원으로 되살아난 경우 숨김 상태도 복원 가능하도록 tombstone mark 보존. 복원할 수 없는 모델 삭제는 해당 mark만 정리.
- 숨김 폴더를 표시하는 모달은 보기 전용 메타(이름, 경로, 개수). 업무 본문은 표시하지 않음. 선택 체크/검색은 임시 상태, 적용 때만 실제 저장. 취소/Esc는 데이터 변경 없음.
- 숨김 필터는 일반 폴더 UI에만 적용. 전역 검색, 위키, 전체 메모, 프로젝트 보기, 작업일지, 일정/알림, 열린 스티커 및 삭제 흐름은 기존 동작 유지.
- 숨김 폴더의 직접 메모는 일반 폴더 보기 신규 기본 목적지/드롭/전체 선택/즐겨찾기/최근 항목/스마트 그룹에서 제거. 숨김 해제 후 자동 복귀. 숨김은 보안 잠금 기능 아님.

### 명령·undo와 안전성

```rust
enum CatalogCommand {
    HideFolders(Vec<FolderId>),
    RevealFolders{ ids: Vec<FolderId>, include_descendants: bool },
    RevealAll,
    SetFolderStyle(FolderId, StyleOverride),
    SetProjectStatus(ProjectId, ProjectStatus),
    SelectLocation(ViewId, NodeKey),
    // 기존 batch 명령은 별도 래핑/재사용
}
```

기존 catalog_batch::Edit에 FolderVisibility { changes: Vec<(id,old_mark,new_mark)>, topology_rev } 추가 제안. 전체 set을 매번 복제할 필요 없이 실제 변경분만 보존. 되돌리기에 폴더 존재/현재 상태/토폴로지 revision 검증; 바뀌었으면 실패 toast 및 원본 불변. 적용/undo/redo 때 saving.request(), visibility_revision 증가, view cache invalidation. 30개 이력 제한 유지. 삭제, 이동 등 기존 구조 변경은 숨김 이력 검증키를 무효화하며 이력을 억지로 재생하지 않는다.

명령 처리 시 source/target 다시 검증. 숨겨졌거나 삭제·이동·변경된 대상에 묵시적 드롭 금지. 일반 폴더 유효성(catalog_valid_folder: 실제 ID/비삭제)과 현재 UI 목적지 허용(is_interactive_folder_target: 유효 + visible) 구분. 기존 폴더 이동 undo는 유효 ID 대상으로 원래 상태를 복원할 수 있어야 하며, 숨김 목적지에 복원하게 되면 안내한다. 현재 사용자가 볼 수 없는 항목의 신규 드래그 금지. 다중 선택은 논리적 렌더 표시 순서 기반의 기존 Selection::retain_visible로 정리; 화면 밖 스크롤 행까지 논리적 선택 가능, 접힌/숨겨진/필터 제외 행 제외. 선택된 메모가 사라지면 preview를 닫고 필요한 경우 후속/이전 활성 행 선택; 폴더 숨김 시 가장 가까운 표시 상위 또는 미분류로 이동. 메뉴 열기/뷰 전환/숨김 적용 시 drag_sources/targets/batch_targets/hover_folder/dragging 초기화. 공유 UI에서 포인터 이벤트 처리 중 두 번 명령 실행 금지.

## 4. 신규 모듈 배치 및 의존성

| 파일 | 책임 |
|---|---|
| src/catalog_index.rs (신규) | Source projection, Bucket/Membership, children map, path, status/aggregate stats, note IDs |
| src/catalog_visibility.rs (신규) | 순수 FolderVisibility, hide/reveal diff, effective visibility, 안전한 경로 |
| src/catalog_style.rs (신규) | DisplayStyle, preset 및 해석, color provider, validated style, 테마 대비 |
| src/catalog_view.rs (신규) | view ID, 모드/선택/필터/정렬, node/row descriptors, tree flatten, smart scopes |
| src/catalog_render.rs (신규) | 공통 아이콘 toolbar, 고정 높이 row, 경로/카운트/진행률, 분할 레이아웃, 숨김 모달 |
| src/catalog.rs (수정) | 기존 catalog module에 연결, Folder/assignments 유지, 일반 폴더 호출을 새 projection으로 |
| src/catalog_projects.rs (수정) | ProjectLocation/유효성/작성 로직 유지; 공유 프로젝트 renderer로 교체 |
| src/catalog_batch.rs, selection.rs (최소 수정) | existing Edit/Action/history/selection, 숨김 명령, 기존 일괄 이동 확장 |
| src/storage.rs (수정) | Saved optional catalog_view_v1, default/restore/meta, round trip |
| src/desktop.rs, src/studio.rs, src/extras.rs (최소 수정) | 설정 페이지, 색상 공급자 연결, 프로젝트 이름 병합/삭제 메타 처리 |
| src/icons.rs (최소 수정), src/ui.rs | 새 glyph와 focus/tooltip, 필요 시 호환 함수 추가; 기존 전역 tree_row 변경 최소화 |
| src/main.rs, src/prefs.rs (최소 수정) | module 연결, 데이터 전환 reset, 분할 크기 등 PC별 prefs와의 충돌 방지 |
| src/perf_bench.rs 및 각 #[cfg(test)] | 단위/통합/egui synthetic 이벤트/20k benchmark |

실제 구조에서는 catalog.rs의 #[path] 하위 모듈 선언(현재 batch/projects) 방식을 따르는 것도 가능. 모듈 구조명은 확정 구현 파일 목록이 아니라 경계 기준이다. 기존 함수 가시성에 맞게 적용하되 App 및 Workspace 중복 소유 금지.

## 5. 영속화와 설정

현재 Saved.version=2이고 meta()는 settings 및 모든 메타를 만들며, fingerprint로 SQLite 트랜잭션 저장. `Saved`에 `#[serde(default)] pub catalog_view_v1: CatalogViewSaved` 또는 선택 필드 하나 추가. 새 메타만 저장, NoteRec/SQLite 스키마 변경 불필요. 실제 필드명은 기존 호스트와 충돌 검사 후 확정. 예시:

```rust
#[derive(Default, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
struct CatalogViewSaved {
    schema: u32, // 실제 write=1; 없는 기존 DB는 기본값
    hidden_folders: Vec<usize>,         // 정렬·중복 제거
    folder_styles: Vec<(usize, StyleOverride)>,
    project_styles: Vec<(usize, StyleOverride)>,
    project_default_colors: Vec<(usize, [u8; 3])>, // public provider only
    project_statuses: Vec<(usize, ProjectStatus)>,
    project_presentation: ViewPrefs,    // 탭별 필터·밀도·표시 방식
    folder_presentation: ViewPrefs,
    folder_favorites: Vec<usize>,
    project_favorites: Vec<usize>,
    // typed group keys serialized as enum or pairs, not mixed ID map keys
    // project_expanded, last scope, recent locations, descriptions, pinned notes,
    // view presets 등은 필요한 구현 단계에 추가
}
```

- BTreeMap/BTreeSet를 내부에서 사용하고 결정적 순서로 serialize. Vec<(id, value)> 권장: enum key를 JSON object key로 직렬화하는 문제 방지. 구버전의 숨김 empty, 색상 None, 글꼴 theme default, 모든 프로젝트 상태 진행 중. Folder.open 기존 값 그대로, project_expanded 신규 복원.
- 업무별 메타는 데이터 DB Saved로 보관(백업/데이터 경로와 함께 이동). PC별 UI 위치/분할 폭은 기존 prefs.main_widths 또는 동등 필드 관례에 맞게 처리. 기존 project_preview_width와 충돌 없는 한 곳을 source of truth로 정한다. 폴더 폭 추가; 복원 값 finite/range clamp. 분리창 geometry는 호스트별 기존 설정 유지.
- default 값을 저장하는 것만으로 기존 note 레코드 전부 갱신하지 않는다. 숨김/색상 설정은 metadata 변경. 기존 autosave() 지연(보통 2초 체크, force on exit) 및 실패 안내 유지.
- 로드 때 out-of-range/deleted ID/잘못된 parent, 색상 alpha/HEX/글꼴, row height, enum 이상 값 방어. 레코드 호환성 유지: 새 필드 absent=안전 기본; unknown enum은 해당 옵션만 안전 fallback(전체 data.db 로드 실패 안 됨); unsupported schema는 읽기 전용 fallback 또는 명시적 이식 필요 안내, 임의 덮어쓰기 금지.
- reset_workspace_interactions/clear_catalog_transients/restore/start_fresh/switch_data_dir 시 cache와 UI transient(모달/undo/selection/rename/hover/preset 임시 변경) 초기화. Save/Restore/Backup/구버전 JSON 이전 테스트.
- 프로젝트 병합은 기존 target ID 및 이미 설정한 target 색상/상태/style 우선. target이 default라면 source 스타일/색상/즐겨찾기 이전 정책(한 번 확인), project folders/notes 기존 이동 유지. 삭제된 source 메타 제거 또는 tombstone. 일반 폴더 이름만 바꿔도 스타일/숨김 유지. 영구 삭제된 키는 정리, 복원 가능 tombstone 유지.
- 구버전 프로그램으로 신규 DB를 저장하면 신규 메타 필드 소실 가능. 다운그레이드는 별도 사전 DB 백업으로. DB 스키마 명시 변경이 필요해지면 별도 migration 계획 승인 전 금지.

## 6. 프로젝트 색상 및 분리창 호환 계약

공개 기준에는 개별 Note.color/PALETTE는 있지만 프로젝트별 색상 필드나 프로젝트 분리창은 확인되지 않는다. 호스트 확장판은 기존 독립 기능을 보존해야 한다.

```rust
// 예시 계약, 기존 App 구조에 맞춰 구현. 렌더러는 read-only 색상 접근.
trait ProjectColorProvider {
    fn project_color(&self, id: ProjectId) -> Option<[u8; 3]>;
}
trait ProjectColorCommands {
    fn set_project_color(&mut self, id: ProjectId, rgb: Option<[u8; 3]>);
}
// ProjectViewProps: host_id, mode, available width, view state
// render_project_list(ui, projection: &ProjectProjection, style: &StyleResolver,
//                     view: &mut LocalViewState) -> Vec<CatalogCommand>
```

- public provider: 신규 optional project_default_colors, 이전 sticker 색상 일괄 덮어쓰기 금지. 프로젝트 자체 컬러가 없으면 테마 중립, 개별 메모는 Note.color 유지. 색상 설정 시 프로젝트 제목/표시가 즉시 갱신.
- 공개판의 프로젝트별 새 스티커 생성 시 지정 색 적용 옵션(default 켬 for configured project). 생성 후 프로젝트 지정 경로(add_note + place_project_note, project_items, #본문 consume_body_project, 기타 생성 명령)를 확인해 **신규 메모**가 초기 프로젝트에 지정될 때 project_color 사용. 기존 개별 색상 변경/기존 메모의 프로젝트 재분류는 원래 색을 유지하며 선택한 메모에 "프로젝트 색 적용" 명령을 제공. 이미 기존 호스트에서 자동 착색하는 경우 해당 호스트 규칙을 그대로 호출. 패치가 중복해서 Note.color를 변경하면 안 된다.
- 확장 호스트: **기존 색상 저장소가 권위**. public map은 쓰지 않거나 읽지 말고 provider를 기존 프로젝트 색상 getter/setter에 연결. 프로젝트 색상 변경 후 색상 revision을 증가시켜 메인 보기/분리창에 즉시 반영; 스티커 색상 업데이트 정책은 호스트를 따른다. 색상 미설정 시 fallback theme.
- 프로젝트 분리창: 같은 App/Workspace, 공통 프로젝트 projection(필터·통계·색상·완료 그룹·아이콘 공유), host_id별 독립 LocalViewState(펼침, 선택, 스크롤, 검색, 미리보기, 드래그 타깃). 메인에서 클릭해도 분리창 선택이 강제 변경되지 않지만 데이터 변경은 즉시 동기화.
- 기존 분리창 창 위치/always-on-top/스탠딩 방식/리사이즈/Win32 핸들/세션 저장 건드리지 않는다. 캘린더의 calendar_dock.rs는 viewport 수명 참고만. 공개판에서 별도 창을 새로 개발하지 않으며, 호스트를 흉내낸 동일 Context의 2개 host_id 렌더 테스트로 계약 검증.
- window별 egui Id salt = ("project_view", host_id, semantic_node_key, action_key). 동일 ID 충돌/공유 드래그/동시 클릭 이슈 방지. 팝업/키 입력은 해당 호스트에 한정. 한 명령만 App에 반영한 뒤 두 뷰에 invalidate 및 해당 뷰포트 repaint 요청. 실제 멀티 viewport 테스트는 이식 이후 수행.

## 7. 인덱스, 캐시 및 성능

현재 catalog_folder_index()는 클립 여부와 별개로 HashMap을 get_stable로 캐시한다. 반면 catalog_projects::project_tree_rows()는 매 호출마다 메모·폴더 순회하고, 일반 폴더 내부 lazy_row와 children 조회는 접힌 구조 및 모든 표시 행 수만큼 작업할 수 있다. 이를 다음 층으로 정리한다.

| 층 | 주요 결과 | 갱신 트리거 |
|---|---|---|
| Model projection | ID, 상태, project/folder, title/meta, date, locked 등 최소 필드 | notes.revision, project meta/visibility, folder assignment revision |
| Topology index | parent/children, root, 경로, 유효성, hidden effective set | folder_structure_revision, project_structure_revision, folder_visibility_revision |
| Aggregate index | group → active/completed/wiki ID vectors, direct/subtree 카운트, overdue | model/topology revision, 기준일 변경 |
| Display projection | flat RowDescriptor + logical ordered note IDs | index epoch, scope, filter, sort, expanded, favorites, visibility, order |
| Style resolver | 유효 색상/폰트/레이아웃 | style revision, theme, DPI/font registry generation |
| Preview | 선택 ID, 기존 editor | selected/locked/deleted 및 기존 문서 수정 |

- Lists::Cache::get_stable 활용하되 slot은 뷰/호스트별 분리(공통 index 1개, view projection은 typed state/cache, 동적 slot leak 금지). Rc로 공유, cache hit 시 전체 ids clone/HashSet 재생성 금지. Cache 키의 hidden/deleted 집합은 안정 정렬 또는 명시 revision; 순서 비결정적 해시 금지.
- M0에서 notes.revision 변경 시점을 조사한다. Notes::get_mut/IndexMut로 값을 실제 변경하지 않아도 rev 증가 가능. 필요 시 카탈로그용 projection key에 실제 상태 변화 분리(기존 저장 touched를 가로채거나 take_touched() 호출 금지). 처음에는 변경 시 O(N+F+P) full rebuild로 안전하게, 측정 후 필요할 때만 증분화(전체 변경·restore에는 rebuild fallback). note record/body/image 복제 금지.
- folder_revision 현재 assign/remove에 갱신되지만 create/move/rename/drag open/trash restore 일부는 별도의 structure key가 필요. project folder create/rename/merge/delete, note direct project set, #directive, wiki classification, completion occurrence, deleted_at, hidden_projects를 invalidation matrix에 포함. 이름·상태·정렬·멤버십과 관계 없는 스타일 변경은 인덱스 재구축 금지.
- 토폴로지 O(F) 구축 후 iterative DFS와 역순 누적(하위 폴더의 총 메모 연결 탐색) 사용. 깊은 폴더에서 F*N 순회 금지. 정렬 O(N log N)은 sort/filter 변화 때만. Folder manual_order는 기존 OrderScope::Folder, 숨겨진/상태필터 제외 행의 상대순서 유지. 프로젝트 수동 정렬을 새로 넣는다면 별도 scope, 프로젝트 Location별 key 사용.
- show_rows 기반 고정 높이 리스트: 현재 화면 픽셀/행 높이로 보이는 row range만 paint, UI는 hit target도 이 범위 클립. 행 높이는 뷰 전체에서 통일(개별 폰트/굵기/아이콘은 행 가용 공간 안에 clamp). 더 넓은 개별 행을 반드시 지원하면 prefix sums + binary visible-range + 안정 scroll offset 구현, 신규 복잡성은 M5로 미룸.
- 계층 전체 재계산은 이벤트/키 변경에만. 펼침/접힘이 메모 상태 재수집을 요구하지 않게 분리. 3분할 트리에는 그룹 노드만, 메모 리스트는 현재 scope IDs만; 미리보기는 기존 catalog_preview/inline_note 재사용. 본문/표/이미지는 미선택 시 로딩하지 않음. 잠금 데이터는 title/허용 meta만; 검색 본문 제외. 데이터 보존 및 기존 locked 처리 유지.
- 기존 perf_bench.rs 40회 측정에 expanded, hidden, projection rebuild, selection, pane-resize 시나리오를 추가. 메모 2만 개 기준 p50/p95, tessellate, vertices, RSS, cache rebuild 횟수. 타이머 기반 매 프레임 repaint 금지, 날짜가 바뀔 때 캐시 무효화. 검색 입력 debounce 120–200ms 후보(IME 종료 후), 취소/즉시 실행 지원.
- 초기 목표와 통과 기준은 PLAN의 M6. 성능/보안 우선, 새로운 crate 및 폰트/이미지 번들 없음.

## 8. 회귀 위험과 대응

| 위험 | 대응 |
|---|---|
| 일반 폴더·위키·프로젝트 하위 폴더 ID 혼선 | typed MemberKey 및 별도 map, 테스트 C06 |
| 폴더 숨기기가 전역 검색/열린 스티커를 닫음 | App::visible 수정 금지, view scope 전용 |
| 완료/위키 겹침 카운트 | Wiki 우선 및 메모 단위 done |
| 렌더 중 목록 소실로 ID out-of-bounds | stable IDs, 다음 명령 처리 전 검증과 다음 frame projection refresh |
| 새 폴더/이름 변경/복원에서 캐시 stale | structure revision 및 restore epoch clear |
| 긴 글꼴/행 높이로 show_rows 어긋남 | 공통 단일 step, 간격 포함, 실제 렌더 테스트 |
| undo가 숨긴 그룹을 잘못 보여줌 | 정확한 old/new diff 및 topology validation |
| 기존 sticker color 덮어쓰기/이식 충돌 | provider 단일 소스, existing adapter, 명시 재적용 |
| 분리창의 선택/ID/drag 혼선 | host_id별 상태와 viewport별 타깃, 데이터만 공유 |
| 삭제 및 DB 구버전 저장 | 백업, serde 기본값, tombstone, no schema rewrite |
| BSOD/창 좌표·리사이즈 회귀 | Win32/native/vendor 코드 변경하지 않고 기존 창 수명 유지, 23H2/24H2 수동 QA |

