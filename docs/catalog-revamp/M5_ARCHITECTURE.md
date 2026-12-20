# OhMemoJang — M5 ARCHITECTURE

2026-12-21 · 구현 전 설계
[M5_PLAN.md](M5_PLAN.md) / [M5_SPEC.md](M5_SPEC.md) / [기존 ARCHITECTURE.md](ARCHITECTURE.md)
기준: 이전 카탈로그 설계 브랜치 2e0117d0ee15938335a8ebe09ba9c3e299c319ba. 실제 M4 완료 브랜치에서 명칭/가시성/구조 재검증 필수. 이하 신규 타입·파일은 제안명이며 이미 구현되었다는 뜻이 아님.

## 1. 설계 원칙

- 단일 App/Workspace/Notes 및 기존 메모 ID, 프로젝트 ID, 폴더 ID 유지. 별도 프로젝트 DB나 메모 사본 금지.
- catalog.assignments(일반 폴더), Note.project 및 catalog.project_assignments(프로젝트 내부), Note.folder/wiki_tab(위키) 독립. 모든 신규 쿼리·정렬·목적지는 타입으로 구분.
- M4의 인덱스/가시성/분류/통계/폴더 숨김/선택·undo/preview/색상 provider 공유. M5는 그 위의 저장된 쿼리, sorting policy, 추천 명령, 활동 시각, card projection만.
- Note.done 기준 전체 완료/부분 회차 완료 구분; Wiki 우선 Bucket; deleted/purged 제외; 기존 hidden project 가시성 유지. 일반 폴더 숨김은 폴더 뷰에 한정(숨긴 폴더의 메모가 미분류로 바뀌지 않음). 다른 화면의 메모 가시성 정책 변경 금지.
- 기존 잠긴 메모의 본문/체크리스트/첨부 metadata 등 권한 경계 보존. 원본이 잠겨 있을 때 조건 평가가 보호된 메타를 요구하면 Unknown 처리, not 조건으로 우회 금지.
- Rust std, 기존 chrono/serde/egui/rusqlite/벡터 아이콘만. Win32 창 관리, vendor, 기존 본문 편집기 재작성 및 새 crate 금지. 오프라인, 외부 AI/통신·임시 업무 파일 생성 없음.

```mermaid
flowchart TD
  A[Workspace / Notes / M4 Catalog] --> I[M4 CatalogIndex + visibility]
  A --> T[Activity stamps]
  T --> I
  I --> P[Shared query context]
  S[Smart definitions / Rule definitions] --> C[Validate + compile]
  C --> P
  P --> SP[Smart result cache]
  P --> R[Recommendation preview]
  SP --> L[Existing list projection]
  O[Scope sort policy] --> L
  R --> V[Confirm + revalidate]
  V --> B[Existing batch command, composite undo]
  B --> A
  I --> CP[Project card/summary projection]
  CO[Existing project color provider] --> CP
  CP --> MA[Main project host]
  CP --> DE[Existing detached host adapter]
  L --> MA
  MA --> A
  DE --> A
```

## 2. 모듈/데이터 소유권

| 제안 파일 | 역할 / 실제 연결 |
|---|---|
| src/catalog_query.rs | Typed Predicate, QueryDef, 검증, compiled query, match 평가, smart+rule 공통 |
| src/catalog_smart.rs | user SmartId/meta 관리, query 결과 캐시, 대화상자/트리 연결 |
| src/catalog_sort.rs | SortScope, 상속/정렬 policy, 자동 comparator 및 수동 순서 |
| src/catalog_rules.rs | RuleId/meta, 미분류 후보, 충돌 및 추천 preview, 선택 검증 |
| src/catalog_activity.rs | 활동 시각 데이터/이벤트, 관찰·변경 시점, recent scopes |
| src/catalog_cards.rs | 카드/요약 projection, visible row grid, existing renderer 연결 |
| 기존 M4 catalog index/view/style/render | typed NodeKey, 배지, toolbar, 기존 renderer 공통화 |
| src/catalog_batch.rs 또는 M4 command 계층 | CompositeMembership edit, undo/redo 통합 |
| src/model.rs / src/storage.rs / src/studio.rs 등 | 기존 데이터/저장 및 실제 편집 진입점에 최소 변경 |
| src/icons.rs | 필요한 신규 glyph/툴팁만, 기존 벡터와 동일 스타일 |
| src/perf_bench.rs 및 단위 테스트 | 합성 데이터, 성능 계측/회귀 |

기존 M4에 같은 역할 모듈이 있으면 중복 모듈 생성하지 않고 확장한다. 순수 로직은 egui, 저장, App 전체에 의존하지 않게 하고 렌더러는 ID/compact projection만 읽는다. 모든 UI mutation은 App 권위 경로에 command로 제출. 다른 호스트는 App/Notes를 복제하지 않는다.

### 2.1 신규 영속 메타 (개념)

```rust
#[derive(Clone, Serialize, Deserialize, Default)]
#[serde(default)]
struct CatalogM5Saved {
    schema: u32, // write=1
    next_smart_id: u64, next_rule_id: u64,
    smart_folders: Vec<SmartDef>,
    sort_policies: Vec<(SortScope, SortPolicy)>,
    smart_manual_order: Vec<(SmartId, Vec<NoteId>)>,
    rules: Vec<RuleDef>,
    card_settings: CardSettings,
    // per-host layout prefs are stored alongside existing M4 host settings
}
struct SmartDef {
    id: SmartId, name: String,
    visible_in: ViewMask, icon: SmartIcon, color: Option<Rgb>,
    favorite: bool, query: QueryDef
}
struct RuleDef {
    id: RuleId, name: String, enabled: bool,
    query: QueryDef, target: ClassificationTarget
}
```

- 새 필드 absent=안전 기본, 고유 ID 단조 증가·삭제 후 재사용 금지, 이름 중복은 같은 종류 내 경고(명확한 구분). 저장 순서를 통한 rule/ui 순서 사용; Vec 순서는 로직 우선순위로 사용하지 않음.
- 이전 문서의 CatalogViewSaved(또는 구현된 동등 schema)에 선택적 M5Saved 하위 메타나 별도 Saved.catalog_m5_v1을 하나 추가. 두 저장 위치 동시 운영 금지. SQL schema 변경 없이 현재 JSON meta serialization 활용.
- 활동 time stamp는 메모에 귀속: 기존 Note/NoteRec에 동일 필드가 없다면 `Option<NaiveDateTime>` 3개를 추가(기존 local naive 날짜 관례 유지). 기존 Note.created 및 Note.completed 사용. 활동 메타 별도 per-note map을 선택할 경우 메모 복원/삭제와 함께 atomic 저장 및 단일 source; Note와 map 양쪽에 저장하지 않음.
- 모든 필드 `#[serde(default)]`, fallback. 조건/enum/색 크기·개수 limit 검증. 한 잘못된 smart/rule 때문에 전체 DB 로드 실패 금지(해당 항목 disabled+복구 안내, 원본 표현 유지 가능한 경우 유지). unsupported schema 읽기 보호, 무단 덮어쓰기 금지.
- 존재하지 않는 프로젝트/폴더 참조는 Missing으로 보존. Query 전체 invalid 상태로 설정(OR/NOT에서 잘못된 전체 일치 방지). 삭제된 노드가 기존 휴지통에서 복원되면 재검증. 프로젝트 병합 때 old→target 참조는 기존 병합 명령을 통해 ID remap(동일 조건 중복 정규화), 폴더/프로젝트 삭제의 영속 ID 재할당 금지. 삭제 smart_id의.sort policy/manual order/즐겨찾기 정리.
- View 설정(스마트/카드 표시 옵션, 카드 density)은 workspace 데이터. 기기별 geometry와 분리창 위치는 기존 prefs/host settings에 유지. 이름/색상/정렬 설정 변경은 note record를 rewrite하지 않음. autosave 실패와 복구는 기존 로직, save 실패 알림. restore/start_fresh/switch_data_dir에서 M5 캐시·draft/selection/preview/undo 모두 초기화.
- 구버전 실행 파일이 신규 메타/시각을 저장하면 신규 값 유실 가능. M5 적용 전 복사본/백업, 롤백은 기존 exe + 백업 DB. 아무 메모도 새로 만들지 않는 마이그레이션.

## 3. 공통 query engine

```rust
enum Combine { All, Any }
struct QueryDef { combine: Combine, conditions: Vec<Condition> }
enum Condition {
    Project(ProjectMatch),
    CatalogFolder(FolderMatch),
    Bucket(BucketMatch),  // Active, Completed, Wiki, AnyNonWiki
    Created(DateRange),
    Modified(DateRange), Accessed(DateRange), Classified(DateRange),
    Schedule(ScheduleMatch),
    Starred(bool), StickerOpen(bool),
    TitleContains(String), HasAttachment(AttachmentKind),
    // M5-4 이후 활성, 미기록 시 별도 MissingTime predicate
}
enum Verdict { Yes, No, Unknown }
struct QueryContext<'a> {
    base: &'a CatalogIndex,
    view: ViewKind,
    as_of: NaiveDate,
    open_stickers_rev: u64,
}
```

- 1~8 조건, flat All/Any; 중첩, 정규식, arbitrary SQL, javascript, 조건 일반 NOT, 본문 전문 검색, AI 분류 금지. 명시된 negative 값(중요 아님, 위키 제외 등)만 지원. 모든 문자열 trim 길이 1~80 Unicode chars, 한글 그대로/영문 lowercase, 중복 단어/조건 정규화 가능. Regex 표준 입력 X.
- 평가 집합은 기존 M4 visibility gate를 통과해야 한다. AND 결과 모든 Yes, OR 하나 이상 Yes; Unknown은 권한/미기록 등에서 Yes가 될 수 없음. Invalid reference/invalid predicate는 query 전체 disabled, 미리보기 0+안내. Note가 보호된 속성 Unknown이어도 OR의 별개 공개 조건이 Yes일 때만 포함 가능, 보호 조건 일치 여부는 노출하지 않음.
- 스마트 편집기 draft query와 saved query 별도. 변경 시 dirty/draft, 확인 직전 validation+compile. 미리보기 현재 화면과 실제 결과의 base scope 동일, 현재 전역 active view filter가 스마트 자체를 조용히 변경하지 않음(추가 필터는 결과 목록에 별도 명시, 배지는 정의 자체 결과).
- 쿼리 날짜는 로컬 날짜: today, 최근 N일(오늘 포함 N일), 이번 주 월~일, 사용자 범위 양 끝 inclusive. 자정/시간대 변경 후 rebuild. 현재 기준 월~일, 일정/기한 초과 및 반복/기간 규칙은 M4 wrapper를 SSOT로 공유. 생성일/수정/접근/소속 변경 시각 비교. None은 날짜 조건 불일치(Unknown), 미기록 predicate에서만 일치.
- 후보 set index: 프로젝트/일반 폴더/버킷/중요/첨부 등 ID vectors 재사용, 정렬된 postings 교집합/합집합 최적화는 benchmark 필요 시. 제목에 대해서만 cached normalized title 사용(문자열 복제 최소). 초기 구현 sparse candidate 단일 scan 충분, 20k×50 query를 매 프레임 scan 금지.
- 보안: 잠긴 메모의 제목은 기존 UI 허용 범위만, 보호된 첨부 존재 여부까지 노출해서는 안 됨. 스마트 결과 counts 및 추천 설명에 protected content 포함 금지. 기존 notes.body/doc를 읽지 않고 index 메타 사용.

### 3.1 Smart result cache

```rust
struct QueryDeps { /* bucket/project/folder/created/activity/schedule/
                      title/star/attachment/open_sticker/date/visibility */ }
struct QueryCacheKey {
    smart_id: SmartId,
    query_revision: u64,
    workspace_epoch: u64,
    view_kind: ViewKind,
    dep_versions: /* minimal relevant revisions */,
    date_key: /* for relative date rules */,
}
struct QueryResult { ids: Rc<Vec<NoteId>>, count: usize }
```

- 저장된 정의와 별도 runtime index. 실제 M4 revision 설계에 연동, 첫 구현 conservative invalidation, 후속 필요한 종류만 split. Notes::take_touched()를 M5가 소비하지 않음(저장소 소유). 잠금/숨김/프로젝트 visibility 변경은 항상 안전 invalidation.
- active/visible smart group만 필요할 때 evaluate, 최대 16개 결과 LRU 또는 전체 cache 총 100k ID 중 먼저 도달하는 한도 적용. 활성 결과는 eviction 방지, 다른 host가 참조 중이면 Rc 해제 후 회수. 미표시 스마트 그룹의 배지 숫자를 매 frame 평가 금지. 캐시 stale 시 이전 count를 확정 값으로 표시하지 말고 '갱신 중/—' 상태. idle에 무한 repaint 금지.
- UI count preview에는 120~200ms debounce 또는 사용자가 즉시 평가 icon 사용. 결과 수 계산은 정확히, preview sample만 최대 5. IME 조합 중 실행하지 않음. query edit의 generation key로 오래된 결과 취소. 요청이 큰 경우 main thread에서 제한당 3~5ms chunk 진행, 중간 UI responsive하고 새 입력에 취소. 후보 목록/소스 snapshot 권한 유지, 별도 worker/Arc<App> 필요 없음.
- 그룹에 따른 결과 순서와 count cache 분리. 정렬 정책 변경은 membership query 재평가 불필요. 결과 리스트의 scroll anchor/id 유지.

## 4. 정렬 정책과 실제 수동 정렬

```rust
enum SortScope {
    ProjectRoot(ProjectId), ProjectFolder(ProjectFolderId),
    CatalogFolder(FolderId), Smart(SmartId),
    // M4 내 기본 scopes/virtual groups 재사용
}
enum SortPolicy { Inherit, Auto(Vec<SortKey>), Manual }
struct SortKey { field: SortField, direction: SortDirection }
```

- scope overrides > 명시 상속한 가까운 상위 > 현재 view default > 기존 M4 default. Smart는 물리적 parent 없음. 1~4 distinct SortKeys, duplicate 제거 또는 validation. null 날짜 등 missing은 방향과 무관 마지막, stable tie NoteId ASC; 날짜/일정은 기존 M4 schedule sort key 의미 공유. 한글 문자열 locale 정렬은 기존 M4 comparator 재사용; 새로운 collation crate 없이 대소문자 정규화 및 stable tie.
- 각 Active/Completed/Wiki 그룹 내 정렬. bucket divider/special groups 및 프로젝트 상태 그룹 순서 유지; '상태 우선'은 필터 전체를 단일 리스트로 표시할 때 유효, 상태 그룹 구조 자체를 섞지 않음.
- 수동과 자동 mode 상호 배타. 새로 Manual이면 현재 자동 결과를 기준 order seed하거나 기존 기억한 order 복원. 수동 기록은 actual 범위 ID, filtered visible slice를 reorder 할 때 보이지 않는 행 상대위치 보존(기존 M4 reorder 함수). 이동/분류는 별도 명령. smart group 정렬은 M5 SmartId별 독립 순서, 규칙이나 note 속성 변경 없음. 기존 수동 순서 기록의 scope 변경 금지.
- 새로 일치하는 스마트 메모는 기존 순서의 끝(기존 group sort 규칙 또는 생성/ID 순)으로 결정적으로 추가; 일시 미일치 메모 위치 기억하되 purged 및 scope delete 제거, 보관 메모리 제한·고아 정리. ID 저장 크기: smart manual_order 20,000/그룹 한도 + 총 100,000 ID, 초과 시 추가 manual 선택 비활성 및 안내(자동 정렬은 제한 없음). 저장 변경 UI 승인 후, undo/redo scope.
- sorting result cache key = membership epoch, sort policy revision, relevant fields rev + order rev, view. 비교마다 제목/시간 파싱 금지. sort only on changes. 순서 변경은 note record timestamp를 갱신하지 않음.

## 5. 분류 추천 규칙/원자적 적용

```rust
struct ClassificationTarget {
    folder: Option<FolderId>,  // None = 이 축을 건드리지 않음
    project: Option<ProjectLocation>, // root or internal folder
}
struct Suggestion {
    note_id: NoteId,
    expected_membership: MembershipPair,
    proposed: ClassificationTarget,
    matched_rule_ids: Vec<RuleId>,
    conflict: bool,
    eligible: bool,
}
struct RecommendationPreview {
    source_epoch: u64,
    rules_revision: u64,
    scope_view: ViewKind,
    rows: Vec<Suggestion>,
    selected: BTreeSet<NoteId>,
}
```

- 실행은 사용자가 미분류에서 번개/추천 버튼 클릭하는 순간만. 모든 후보는 current view unfiled Active. 제안 target이 채울 axis가 None/미지정일 때만 추천; 이미 지정된 과제/폴더를 rule writer로 overwrite하지 않는다. 프로젝트 내부 folder는 유효 project와 일치해야 함. 일반 폴더 숨김 대상·숨김 프로젝트·삭제/잘못된 ID 모두 추천 대상 및 신규 목적지 제외. 폴더 숨김은 추천 UI에서 보이지 않는 대상이므로 어느 뷰든 자동 목적지로 사용 금지.
- rule 조건은 smart와 같은 predicate engine 사용하되 초기 rule 허용 subset(제목, 소속, 중요, 공개 첨부, 생성 등). 날짜 경계 snapshot, 잠금 메모는 기존 쓰기 권한 준수; 기본 추천 후보에서 locked 제외. 기존 명령이 더 엄격하면 그 정책 준수.
- 다수 일치: 동일 axis와 target은 합쳐 추천 근거 rule IDs 추가; folder-only + project-only라면 두 축이 모두 허용될 때 merge. 같은 축 서로 다른 target이면 conflict, default unchecked. 유일한 nonconflict 기본 선택; 사용자가 선택한 명시 target 또는 건너뜀. 다른 축 추천을 임의로 덮어쓰지 않음. 중복 RuleId 제거.
- preview 후 적용 전에 후보 note 존재/active/unfiled(해당 보기 기준)/잠금/visibility/기존 두 membership 및 rule revision, 모든 target 및 선택 충돌 해결 상태를 재검증. 쿼리 조건에 영향을 주는 메모가 변경되었다면 재평가, 날짜 boundary도 확인. stale이면 적용 중단 및 새 preview. 전체 선택 원자성: 1개라도 invalid이면 모달 갱신 요구(부분 성공으로 숨기지 않음).
- CompositeMembershipEdit 기록: 여러 note의 old/new folder assignment + old/new ProjectLocation + 변경된 activity stamp 정책. 기존 batch command/helper를 직접 호출하는 트랜잭션 wrapper: 모든 validate 먼저, 원자적인 in-memory apply 및 단일 undo push(기존 저장 transaction 요청). 중간 오류가 생기면 변경분 roll back 및 undo 미등록. 기존 두 축 명령을 연달아 호출해 undo 기록이 두 개 생기는 방식 금지. 프로젝트 색상 변경 정책은 M4 유지. 기존 메모 재분류시 자동 색상 변경 금지(기존 host의 명시 정책은 adapter에서 처리하고 undo 반영).
- undo/redo는 기존 30개 cap, 상태/목적지 재검증. 활동 분류 변경 시각은 undo/redo도 사용자가 실제 위치 변경한 시각으로 기록(역사 로그를 복구하는 의미 아님). 기간 완료/위키/메모 원문/첨부/관계/스티커 위치 변경 금지. 성공 후 toast count·undo, preview 결과 새로 계산.
- 50개 규칙·20k candidate 상한의 stress는 potentially 1M predicate eval: 실제 사용자가 실행할 때만, 3~5ms chunk 지원, 규칙 컴파일 공유, cancel 시 데이터 변경 없음.

## 6. 활동 timestamp 설계

| 필드 | 갱신 이벤트 | 제외 |
|---|---|---|
| created (기존) | 최초 메모 생성 | 모든 후속 작업 |
| content_modified_at | title/body/doc/tabs/표/이미지 추가·삭제·내용/사용자 텍스트 서식 실제 변경 확정 | repaint, texture release, 자동 변환/구버전 migration, 메모 단순 이동/색상/DPI/setting |
| last_accessed_at | 사용자가 새 메모 선택 / 독립창 열기 / 명시 활성화(동일 ID 반복은 debounce/30초 coalesce) | 자동 세션 복구, 백그라운드 그리기, hover, 단순 창 redraw, 목록에 노출 |
| membership_changed_at | 실제 folder/project/project-folder 위치 변경 성공, undo/redo | 스타일/폴더 이름 변경, 숨김, sort, no-op |
| completed (기존) | 기존 완료 API 정책 | 임의 새 completion stamp |

- 사용자 편집 commit을 잡는 실제 코드 위치를 M5-0/4에서 rg로 조사. 단순 IndexMut/Notes.revision의 접근이면 시각을 바꾸지 않는다. editor가 매 프레임 mut borrow하는 경우 actual changed signal 또는 변경 전후 최소 비교. expensive full body hash를 매 frame 금지; 편집 시점에 국한.
- 제목 변경 및 Tab/Block commit path에서 `mark_content_modified(id, now)`. IME/타이핑은 문서 수정 트리거만, debounce 250ms 또는 save 시점 coalesce로 저장 부담 줄이며 종료 마지막 수정 누락 방지. undo 텍스트 수정도 실제 변경이므로 갱신. 표시 날짜는 마지막 변경 로컬 timestamp. 접근은 30초 coalesce 시 최근 접근 시각 정보는 근사값임을 tooltip에 표시. 테스트 injected clock.
- timestamp persisted once; 기존 autosave/touched mechanism 재사용. timestamp만 갱신할 때 분류 index/rebuild 불필요한 경우 separate activity revision; note 변경 추적의 단일 source를 건드리지 않도록 실제 구조에 맞춰 연결. 기존 touched revision 이동 또는 두 번째 저장 루프 신설 금지. 빠르게 변경되는 접근·수정으로 전체 20k projection이 반복 재build하면 cache분리로 해결.
- 오래 방치 = Active + content_modified_at Some + today와 31일 이상 차이(설정 7/30/90일; SPEC 임계값은 'N일 초과'로 명시). 미기록은 별도 group/condition, created fallback으로 수정일을 표시하지 않음. 마지막 완료(기존 completed) recent group은 Bucket::Completed 우선; 위키 제외.

## 7. 카드·요약 projection 및 이식용 host

```rust
struct ProjectCard {
    id: ProjectId,
    // count/ratio copied from shared M4 aggregate
    counts: ProjectCounts,
    top_note_ids: Vec<NoteId>, // 0/3/5-10
    status: ProjectStatus, favorite: bool
}
struct CardSettings { density: CardDensity, min_width: f32, /* options */ }
struct CardViewLocal { host_id: HostId, scroll: f32, selected: ..., filter: ... }
```

- 통계 source 공유(메모 단위 Active/Completed, Wiki 제외 분모, 0 → —). active 상위 note 사용자가 지정한 프로젝트 정렬 순서(Manual 포함) 또는 기본 중요→기한초과→가까운 날짜→생성 최신→ID; 화면에서 기준 표시 tooltip. project status에 따른 grouping, existing hiddenProjects 제외. note card body/attachments load 금지. 3개보다 많을 때 '+N'은 남은 Active 전체 개수(필터 중이면 필터된 active), count와 표시 범위를 일치시킴.
- egui show_rows / clipping으로 grid rows virtualization. 고정 카드 height density·옵션에 따라 산정, 그룹 section headers separate flattened row list with fixed stride(또는 prefix-sums for headers). Visible card rows만 실제 UI/hit target/texture 접근. viewport width → ncols = floor((w+gap)/(min_width+gap)), clamp 1..8; 1열 매우 좁은 창에서는 내부 정보 줄 생략 또는 Compact 강제, overflow 메뉴. variable card height decorative content 금지. 긴 title/description truncate 및 tooltip, progress bar/metadata clipped. 헤더 및 카드 count/cache 재계산은 data/date/layout revision에만.
- main 및 detached host는 shared ProjectCardProjection / style resolver / ProjectColorProvider. HostID별 local state, egui::Id salt, drag source+target viewport 및 geometry. Compact card 사용 옵션 이식; 실제 Win32 window lifetime/position/register/pin/sticker behavior 수정 금지. 느슨한 host 계약: read projection → render ui → submit valid command → shared revisions/repaint. 독립 host가 두 번 명령 제출하지 않음.
- 메모 drag to project card는 project root destination 명확; 일반 폴더 소속이 변경되지 않는다. 프로젝트 내부 폴더 분류는 상세 보기 메뉴. 기존 drag/undo 사용. card 클릭/완료/icon/drag hit rect 충돌 금지. 선택/미리보기 current note id 보존; 사라진 note/hidden 처리 기존 M4.
- 요약 4칸은 기존 aggregate cache 재사용. 진행 프로젝트='진행 중' 표시 project 수, 미완료/기한초과=해당 뷰 visibility + Active, 미분류=해당 뷰 기준. 클릭 시 해당 scope (진행 프로젝트는 project-group list) projection와 정확히 동일 조건. 현재 개별 필터와 혼동 없도록 '현재 보기 전체' 요약이라는 범위 표시. 자동 통계 수집 로그, history chart 없음.

## 8. 아이콘/접근성

기존 icon_button/toggle_icon/paint_icon와 M3 규격 사용. 스마트 폴더(필터+폴더), 규칙 추천(번개/체크), 복합 정렬(sort), 활동(시계), 카드(Grid), 상속(reset), 복제(copy), 위치 표시, 실행/취소 등의 추가 glyph는 기존 enum에 필요한 것만 추가. 도구 버튼 icon-only, 조건명/필드/메모/그룹/메뉴 라벨 유지. 각 툴팁/WidgetInfo/keyboard focus ring/토글 상태, 클릭 영역 28pt 기본. 별도 image 또는 로컬 폰트 추가 없이 벡터로 구현. M4 기존 전체 아이콘 동작 유지.

## 9. 의존성/캐시 무효화 매트릭스

| 변경 | 무효화 |
|---|---|
| note 생성·삭제/복원·분류 bucket·위키·잠금·프로젝트 hidden | M4 index, smart query relevant + visible, rules preview stale, card aggregate, summary |
| 일반 folder move/숨김·복원·삭제 | folder topology/visibility, folder scope results, rule targets, smart counts, sort affected scope |
| 프로젝트/프로젝트 folder merge/delete/name/status/color | project topology/visibility/aggregate, references, card/group projection; 색/글꼴만 style |
| 메모 title/첨부/중요/일정 | 해당 predicate/정렬/card top-note display, summary overdue |
| 수정/접근/분류 timestamp | activity queries 및 관련 정렬, SSOT save; 무관 스마트/카드 rebuild 불필요 |
| sticker open/close | sticker predicate/recent access (직접 열었을 때), 기존 session/launch 무관 |
| rule/smart 저장 | 해당 rule/definition version 및 preview invalidation; source note 불변 |
| sort 정책/수동 순서 | 그 scope ordering/cache/top ID만; 전체 index 보존 |
| 자정/주 경계 | relative dates, overdue/age, card/summary if relevant |
| restore/데이터 폴더 전환 | workspace_epoch 증가 및 모든 runtime cache/local transient 리셋 |

추가 메모리는 ID/경량 metadata 위주, query 결과 LRU/한도. 모든 프레임에 20k 순회/규칙 evaluators 전수/노트 body 복제/전체 index hash 금지. 실제 측정은 [M5_PLAN.md](M5_PLAN.md) 게이트. baseline 및 회귀 조건이 안 맞으면 모듈을 분리하고 병목 제거하기 전 기능을 늘리지 않는다.

## 10. 검증 및 롤백

- 단위 테스트: pure predicate/invalid IDs/정렬 comparator/추천 preview 합성/시각 이벤트/카드 열·행 계산. 통합: 기존 note mutation/batch undo, SQLite meta roundtrip, 구 DB absent field, deletion/merge, saved order. UI: synthetic egui pointer/keyboard/rendered actual rectangles, hidden targets, two host mock. Windows 수동: DPI/IME/분리창/보조 모니터/스티커/캘린더/리사이즈.
- M5 storage extension을 사용하지 않도록 설정할 수 있으나 이를 전체 삭제로 해석 금지. 필요 시 M5 feature view 비활성으로 M4 화면 돌아가기. 이미 존재하는 M5 데이터 필드 제거는 별도 backup/마이그레이션 승인 후.
- patch 단위 import: M5-1~M5-7 각각 별도. 기존 사내 프로젝트 색상/분리창 atomically 교체 금지. manifest source SHA 및 실제 코드 변화 점검. 업무/사용자 데이터를 패키지에 포함하지 않음.

