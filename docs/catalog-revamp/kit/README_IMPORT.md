# OhMemoJang 2.6.0 사내 소스 이식

**사람은 이 페이지부터, 사내 LLM은 [첫 작업](steps/00.md) 한 장부터 시작합니다.** 공개판 v2.5.0 → v2.6.0에서 바뀐 Rust 파일 35개를 이식합니다. 기준과 결과 SHA는 manifest.json에 있습니다. 공개판은 새 보기가 기본입니다. 사내에서는 기존 기능 목록을 보존하고 검증 후 기본값에 추가합니다.

## 담당자 준비

1. ZIP과 같은 이름의 .sha256을 승인된 경로로 들여옵니다. 짧은 경로를 쓰세요. 소스와 사내 DB를 외부로 보내지 마세요. 아래 예시에서 C:\port는 저장소 **밖**의 작업 폴더입니다. PowerShell 5.1에서 실행합니다.
2. ZIP의 기대값은 송신자가 확인한 값과도 대조하세요. 새 폴더에 풀고 내부 파일을 확인합니다. 조직 정책상 실행이 제한되면 승인된 실행 환경을 사용합니다.

```powershell
Set-Location C:\port
$zip = (Resolve-Path .\ohmemojang_catalog_revamp_kit.zip).Path
if ((Get-FileHash $zip).Hash -ne ((Get-Content "$zip.sha256" -Raw) -split ' ')[0]) { throw 'ZIP hash' }
if (Test-Path .\kit) { throw 'Use a fresh folder' }
Expand-Archive -LiteralPath $zip -DestinationPath .\kit
$k = 'C:\port\kit\Import.ps1'
& $k Verify
Copy-Item .\kit\STATE.md .\STATE.md
```

3. 사내 저장소 루트에서 작업합니다. 세션을 다시 열 때마다 `$k = 'C:\port\kit\Import.ps1'`을 복구합니다. 파일은 UTF-8로 읽습니다. 같은 작업 폴더를 공유하는 프로그램을 끄고 [00](steps/00.md)부터 진행합니다.
4. 매번 아래 **시작 문장**과 STATE.md, 현재 번호 문서만 전달하세요. 로그는 실패 부분만 20줄, 코드는 `& $k Slice 33 -Side host -Start 100`처럼 최대 40줄만 읽습니다. 응답이 길어지면 STATE.md에 마지막 줄과 다음 줄을 적고 새 대화를 엽니다.

> 사내 저장소 루트에서 오프라인 작업한다. C:\port\STATE.md와 C:\port\kit\steps\현재번호.md만 UTF-8로 읽어라. 현재 번호는 STATE.md를 따른다. 한 번에 한 파일 또는 한 충돌만 처리한다. 명령 실행 직후 종료 코드와 결과를 확인한다. 실패하면 다음 단계로 넘어가지 않는다. 원본 데이터, vendor, lockfile, 버전, 사내 고유 기능, 배포 자동화는 변경하지 않는다. git reset, clean, 강제 덮어쓰기, 외부 전송, push를 하지 않는다. 매번 STATE.md를 갱신하고 변경 파일, 증거, 다음 작업을 6줄 이내로 답한다.

## 파일을 직접 읽지 못하는 LLM에 전달하기

PowerShell에서 아래 중 지금 필요한 **한 줄만** 실행하고 출력만 사내 LLM에 붙여 넣습니다. 공통 규칙과 인계장, 현재 작업 한 장을 모읍니다. 04·05에서는 파일 카드 한 장도 포함됩니다. LLM이 파일을 수정할 수 없으면 담당자가 응답의 명령을 검토해 실행하고 STATE.md를 갱신합니다. 대화 내용을 외부 서비스에 붙여 넣지 마세요.

```powershell
& C:\port\kit\Prompt.ps1 00
& C:\port\kit\Prompt.ps1 04 02
& C:\port\kit\Prompt.ps1 05 33
```

기본 폴더를 바꿨다면 인계장 위치를 -State 옵션으로 지정하고 출력문의 경로도 맞춥니다. 인계장은 750자 이내로 유지합니다. 출력조차 길면 규칙과 현재 단계의 한 항목만 전달합니다.

## 작업 순서

| 번호 | 작업 |
|---|---|
| [00](steps/00.md) · [01](steps/01.md) · [02](steps/02.md) | 복구점과 백업 → 기준 테스트 → 파일 비교 |
| [03](steps/03.md) · [04](steps/04.md) | 기능 등록 → 파일 한 개씩 적용. 다른 파일은 [05](steps/05.md)에서 병합 |
| [06](steps/06.md) · [07](steps/07.md) · [08](steps/08.md) | 컴파일 → 색 공급자 → 분리 창 |
| [09](steps/09.md) · [10](steps/10.md) · [11](steps/11.md) | 데이터 왕복 → 두 구성 테스트 → 합성 화면 |
| [12](steps/12.md) · [13](steps/13.md) · [14](steps/14.md) | 성능 → 기본값 확정 → 인수 및 복구 연습 |

## 자료 구분

- `Import.ps1`은 검증, 비교, 한 파일 패치, 3방향 병합 초안과 반영을 지원합니다. 브랜치 생성, 커밋, 네트워크 작업은 없습니다. 사내 저장소의 Git 이력에 공개판 커밋이 없어도 됩니다.
- `patches`는 파일별 Git diff입니다. `git am`을 쓰지 않습니다. `modules`는 신규 원본, `base`와 `incoming`은 기존 파일의 변경 전후 사본입니다. 같은 파일에 복사와 패치를 중복하지 않습니다. 사내 Cargo.toml은 03에서 별도로 편집합니다.
- `files/NN.md`는 파일별 확인 사항입니다. `tests/CHECKLIST.md`는 실기 기록표입니다. `baseline`은 과거 합성 측정입니다. `qa`는 제공한 경우에만 포함되는 M6 당시 캡처입니다. **docs/M*.md는 과거 기록**이므로 당시 플래그, 경로, 패치 수, 명령보다 이 안내를 우선합니다.
- 생성은 공개 저장소의 최신 main에서 `powershell -NoProfile -File packaging\make_catalog_kit.ps1`로 합니다. 소스는 v2.6.0 태그로 고정하고 가이드 커밋은 별도로 기록합니다. 새 출력을 만들 때마다 임시 Git 인덱스에서 35개 패치의 src 트리 일치와 ZIP 재해제 후 해시를 검사합니다.
