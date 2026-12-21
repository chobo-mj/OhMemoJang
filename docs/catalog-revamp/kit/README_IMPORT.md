# OhMemoJang 사내 이식 Kit · M9

**한 ZIP에 두 경로가 들어 있습니다. 한 저장소에는 한 경로만 사용합니다.** 목표는 9556504의 Rust 소스입니다. 배포 태그 v2.6.0 이후에 추가된 M7~M9까지 포함합니다. 사내 버전과 잠금 파일은 유지합니다.

| 사내 상태 | 경로 | 실행 도구 | 파일 ID |
|---|---|---|---|
| 처음 이식하거나 M6가 일부만 적용됨 | Full | Import.ps1 | 01~36 전체 |
| M6 이식 완료를 확인함 | Upgrade | Upgrade.ps1 | 01 02 05 08 12 13 14 15 17 18 19 20 23 24 29 36 |

Full은 v2.5.0, Upgrade는 v2.6.0을 병합 기준으로 사용합니다. 기존 01~35 번호를 유지했습니다. 새 파일은 36 `src/catalog_travel.rs`입니다. 사내 저장소에 공개판 Git 이력이 없어도 됩니다. 버전 문자열만 보고 경로를 선택하지 마세요.

## 1. 담당자가 ZIP 확인

Windows PowerShell 5.1에서 저장소 밖의 짧은 경로를 사용합니다. 아래는 C:\port 예시입니다. ZIP과 .sha256을 같은 곳에 두고, 전송자가 알려 준 해시와도 대조합니다. 기존 Kit나 진행 중인 인계장을 덮어쓰지 않습니다.

```powershell
Set-Location C:\port
$ErrorActionPreference = 'Stop'
$zip = (Resolve-Path .\ohmemojang_catalog_revamp_kit.zip).Path
$actual = (Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash
if ($actual -ne ((Get-Content "$zip.sha256" -Raw) -split ' ')[0]) { throw 'ZIP hash' }
$actual
if ((Test-Path .\kit) -or (Test-Path .\STATE.md)) { throw 'Use a fresh folder' }
Expand-Archive -LiteralPath $zip -DestinationPath .\kit
& .\kit\Import.ps1 Verify
& .\kit\Upgrade.ps1 Verify
```

두 줄 모두 OK, Full 36, Upgrade 16, 원본 9556504로 시작하는지 확인합니다. 스크립트 실행이 제한되면 사내 승인 환경을 사용합니다. 검증된 kit 폴더는 수정하지 않습니다.

## 2. 경로 선택과 인계장 생성

기존 이식 기록, catalog-revamp 기능 등록, catalog_host.rs·catalog_rules.rs·catalog_cards.rs와 사내 어댑터 유무를 대조합니다. M6까지 확인한 경우에만 첫 줄을 $route = 'Upgrade'로 바꿉니다. 최초 한 번만 실행합니다.

```powershell
$route = 'Full'
if ($route -notin 'Full','Upgrade') { throw 'Choose Full or Upgrade' }
if (Test-Path .\STATE.md) { throw 'Resume the existing handoff' }
(Get-Content .\kit\STATE.md -Raw -Encoding UTF8).Replace('Route CHOOSE',"Route $route") |
    Set-Content .\STATE.md -Encoding UTF8
Copy-Item .\kit\tests\CHECKLIST.md .\CHECKLIST.md
& .\kit\Prompt.ps1 00
```

이후 모든 작업은 **사내 저장소 루트**에서 합니다. 경로별 브랜치는 00에서 생성합니다. 매번 출력 맨 위의 $k 할당문을 먼저 실행합니다. 00부터 마지막까지 같은 Route와 ZIP을 유지합니다.

## 3. 구형 사내 LLM에 전달

매 대화 시작 시 아래 **한 줄만** 실행하면 인계장에 적힌 단계와 파일을 자동으로 선택합니다. 출력만 사내 LLM에 전달합니다. 파일 적용·확인 후 다음 ID도 출력 끝에 표시됩니다. FORK는 같은 ID로 05부터 처리합니다.

    & C:\port\kit\Prompt.ps1

단계와 파일 번호를 명시해 인계장과 대조하는 방법도 있습니다. LLM이 파일에 접근하지 못하면 담당자가 지시받은 명령을 검토해 실행하고 인계장을 직접 수정합니다. 사내 파일과 결과는 외부로 보내지 않습니다.

```powershell
& C:\port\kit\Prompt.ps1 00
& C:\port\kit\Prompt.ps1 04 01
& C:\port\kit\Prompt.ps1 05 19
& C:\port\kit\Prompt.ps1 10a
& C:\port\kit\Prompt.ps1 11f
```

- 위 명령들은 서로 다른 시점의 예입니다. STATE.md 첫 줄은 Route Full 또는 Route Upgrade로 유지합니다. 둘째 줄이 Step 04 ID 01이면 04 01만 실행합니다. 04·05 외에는 Step 10a ID - 처럼 ID를 - 로 둡니다. 완료하면 Step DONE ID - 로 적습니다.
- 각 단계가 끝날 때마다 마지막 결과와 다음 단계·파일 ID·시작 줄을 인계장에 기록합니다. 전체 750자 이내입니다. 자세한 이력은 별도 기록합니다. 코드가 필요하면 & $k Slice 19 -Side host -Start 100처럼 40줄 이내로 읽고 다음 대화에 이어갑니다. 초안은 -Side draft입니다.
- 중단 후에는 인계장과 git status --short, git log -1 --oneline, 같은 경로의 & $k Verify 결과를 먼저 대조합니다. 이미 적용된 파일은 재적용하지 않습니다. 스테이징된 한 파일은 검토 후 커밋합니다. 기존 병합 초안은 05에서 이어갑니다.
- Prompt는 단계·ID·경로가 맞지 않으면 중단합니다. 새 ZIP을 받아도 이전 인계장을 복사해 건너뛰지 않습니다. 00에서 새 복구점을 잡고 02에서 SAME을 확인합니다.

## 4. 작업 순서

| 순서 | 완료 조건 |
|---|---|
| 00 → 01 → 02 → 03 | 격리 복원, 기존 테스트, Scan 목록, 기능 플래그 |
| 04 ↔ 05 | Scan의 한 행씩 비교·적용·커밋. 수동 병합은 한 충돌씩 |
| 06 → 07 → 08 → 09 | 컴파일, 사내 색 공급자와 분리 창, 저장 왕복 |
| 10 → 10a → 10b → 10c | 기존·개편 빌드와 M7, M8, M9 개별 테스트 |
| 11 → 11a → 11b → 11c → 11d → 11e → 11f | 격리 실행, 카드, 이동, 검색, 스마트 생성, 규칙, 칸반 |
| 12 → 13 → 14 | 성능, 사내 기본 설정, 인수와 복구 연습 |

[두 경로 검증 결과](tests/PORT_M9.md) · [첫 작업](steps/00.md) · [검증표](tests/CHECKLIST.md) · [프로젝트 색](adapters/PROJECT_COLOR.md) · [분리 창](adapters/PROJECT_DETACHED_VIEW.md)

## 5. 자료 및 한계

- Full은 루트, Upgrade는 upgrade 폴더의 manifest.json과 patches, base, incoming, modules를 사용합니다. 도구는 현재 파일만 스테이징합니다. 공개 Cargo.toml, Cargo.lock, vendor, 빌드·배포 설정이나 DB를 자동으로 바꾸지 않습니다. 실행 파일이나 의존성 캐시는 별도입니다.
- 기존 규칙은 수동입니다. 자동 적용을 켜면 새로 작성하거나 내용을 수정한 미완료 메모가 저장 대상으로 감지된 뒤 프로젝트 또는 폴더 보기에서 빈 소속을 채웁니다. 대기열과 최근 50건 이력은 세션 동안 유지됩니다. 실제 데이터에 적용하기 전에 11e를 통과해야 합니다.
- docs/M7-M9.md는 기능 요약입니다. docs의 과거 이식 지침·버전·파일 개수, baseline, 벤치마크 JSON, 선택적 qa 캡처(M6 화면)는 이전 개발 이력입니다. M9의 사내 인수 근거로 대체하지 않습니다.
- 생성자는 이 가이드가 있는 커밋에서 powershell -NoProfile -File packaging\make_catalog_kit.ps1을 실행합니다. 기본 출력은 target\kit\m9입니다. 과거 합성 화면 자료가 필요하면 -Screenshots 옵션에 승인된 M6 PNG 폴더를 지정합니다. 두 경로의 패치를 각각 임시 인덱스에 적용한 뒤 목표 src 트리와 비교하고 ZIP 재해제 후 내부 해시를 확인합니다.
