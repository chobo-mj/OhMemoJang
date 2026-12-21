# OhMemoJang 프로젝트·폴더 보기 개편 — 소스 이식 안내 (README_IMPORT)

이 KIT는 사외에서 검증한 `feature/catalog-revamp` 소스를 사내 저장소로 옮기기 위한 **소스 이식 패키지**다. 일반 배포용 실행 파일과 다르다. 패키지는 `packaging/make_catalog_kit.ps1`로 만든다(아래 6절).

## 1. 기준

| 항목 | 값 |
|---|---|
| 기준(base) | `main` / v2.5.0 / `bba05ca6f38d1986401cedc4de0f785b1476fd04` |
| 끝(end) | `manifest.json`의 `end` (KIT를 만든 커밋) |
| 브랜치 | `feature/catalog-revamp` |
| 도구 | Rust 1.99.1 (cargo 1.99.1), eframe/egui 0.31.1 |
| 의존성 | 새 crate 없음. `Cargo.lock`·`vendor/` 변경 없음. `Cargo.toml`에 기능 플래그 `catalog-revamp` 한 줄만 추가 |
| 빌드 | 오프라인 `--locked` (기존 빌드 캐시·lockfile) |

## 2. 구성

| 경로 | 내용 |
|---|---|
| `patches/` | base..end의 커밋별 `git format-patch` (병합 커밋 제외, 순서 번호) |
| `manifest.json` | base/end SHA, 커밋 목록, 바뀐 파일(신규/수정, 충돌 가능 표시)과 SHA-256, 패치 SHA-256 |
| `modules/` | 신규 소스 원본(`src/catalog_*.rs` 등). 패치에도 들어 있으므로 **둘 중 하나만** 반영한다 |
| `docs/` | PLAN·ARCHITECTURE·SPEC과 단계별 진행 기록(M0–M6) |
| `adapters/` | `PROJECT_COLOR.md`(프로젝트 색 저장소), `PROJECT_DETACHED_VIEW.md`(분리 프로젝트 목록 창) |
| `tests/` | `CHECKLIST.md`(자동 검사·수동 QA 목록) |
| `baseline/` | 합성 데이터 성능 측정 요약(절대 경로·개인정보 없음) |
| `qa/` | 합성 데이터 실제 창 캡처(있을 때) |

## 3. 이식 순서

0. **백업**: 사내 저장소, 실제 DB(`data.db`)·이미지·설정 폴더를 따로 복사한다. 검증은 복사본에서만 한다.
1. **기준 확인**: 사내 저장소가 v2.5.0(`bba05ca`)에서 얼마나 달라졌는지 기록한다. 바뀐 파일이 `manifest.json`의 `conflict_prone` 목록과 겹치면 그 파일은 수동 병합을 준비한다.
2. **적용**: v2.5.0(또는 사내 기준)에서 새 브랜치를 만들고 순서대로 적용한다.
   ```
   git switch -c catalog-revamp-import <기준>
   git am --3way patches/*.patch
   ```
   충돌이 나면 `git am --show-current-patch`로 확인하고, 사내 변경을 살리면서 패치 의도(각 커밋 메시지와 `docs/`의 해당 진행 기록)를 맞춘 뒤 `git am --continue`.
3. **기본 빌드**(기능 플래그 없음, 배포 화면): `cargo fmt --all -- --check`, `cargo clippy --locked --all-targets`, `cargo test --locked`.
4. **개발 빌드**(개편 보기): `cargo clippy --locked --all-targets --features catalog-revamp`, `cargo test --locked --features catalog-revamp`.
5. **성능**: `cargo test --locked --release --features catalog-revamp perf_bench -- --ignored --nocapture --test-threads=1`를 3회 이상 실행해 `baseline/`과 같은 시나리오끼리 비교한다. 같은 PC에서 v2.5.0을 함께 재면 비교가 가장 정확하다.
6. **어댑터**: `adapters/`의 두 문서대로 사내 프로젝트 색 저장소와 분리 프로젝트 목록 창을 연결한다. 기존 호스트 코드를 소스째 덮어쓰지 않는다.
7. **수동 QA**: `tests/CHECKLIST.md`를 사내 Windows(23H2/24H2, 주·보조 모니터, 배율)에서 채운다.

공개판의 기대 결과(이 KIT를 만든 시점, 합성 데이터): 기본 빌드 443 통과 / 18 무시, 개발 빌드 617 통과 / 27 무시, clippy 경고 0. 사내 소스가 다르면 숫자는 달라질 수 있다.

## 4. 기능 플래그 없이도 바뀌는 것 (기본 빌드)

개편 보기는 `--features catalog-revamp`에서만 켜진다. 다만 아래는 기본 빌드에도 들어 있다.

| 변경 | 기록 |
|---|---|
| 보기 기록 `Saved.catalog_view_v1`(숨김 폴더·스타일·탐색·M5 구역)을 두 빌드 모두 읽고 그대로 다시 저장(기본 빌드는 적용하지 않음) | M2, M3, M4, M5 |
| 메모 레코드의 활동 시각 3개(`content_modified_at`, `last_accessed_at`, `membership_changed_at`) 보존, 읽을 수 없는 값은 "미기록" | M5-4, M5.5 R4 |
| 메인 사이드바 시작 너비 186pt(`settings.txt`의 `sidebar_v2`) | M4.6 |
| 데이터 위치 변경·백업 복원: 백업이 안 되면 덮어쓰거나 복원하지 않음 | M5.6 R11 |
| 데이터 위치 입력칸은 Enter나 "적용"으로만 바뀜 | M6 전 수정 |
| 사이드바의 긴 프로젝트 이름을 한 줄로 자르고 툴팁 | M6 전 수정 |
| 짧은 창(높이 약 690pt 미만)에서 사이드바 프로젝트 목록이 "설정" 아래로 겹치지 않음 | M6-3 |

## 5. 저장 형식과 되돌리기

- 새 저장값은 모두 선택적이다(없으면 기본값). 기존 메모 레코드의 필드 의미는 바뀌지 않는다. 메모·폴더 ID를 다시 매기지 않는다.
- 상위 스키마의 보기 기록은 읽기 전용으로 보존한다(M2·M3).
- **구버전(v2.5.0 이하)으로 열고 저장하면 새 보기 기록과 활동 시각이 사라질 수 있다.** 이식 전후에는 반드시 백업한다.
- **되돌리기**: 이식 브랜치를 버리거나 `git revert`로 패치를 되돌린다. 실행 환경은 이전 실행 파일과 0번에서 백업한 DB로 돌린다.

## 6. KIT 만들기

저장소 루트에서(작업 트리가 깨끗해야 함):

```
powershell -ExecutionPolicy Bypass -File packaging\make_catalog_kit.ps1 [-Base bba05ca] [-Screenshots <합성 캡처 폴더>]
```

`target\kit\ohmemojang_catalog_revamp_kit.zip`이 만들어지고, 크기·패치 수·파일 수를 한 줄로 알린다. Windows PowerShell 5.1(`powershell`)에서 돈다(M6-4). 스크립트는 다음을 거부한다.
- 커밋하지 않은 변경이 있는 경우.
- 성능 요약에 사용자 경로(`C:\Users\…`)가 들어 있는 경우.

또 패치를 base에 다시 적용해 끝 커밋과 같은 트리가 나오는지 검사한다.
