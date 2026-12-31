//! The usage guide: a "사용법" wiki tab with one memo per topic, most with a
//! screenshot. It is added to a new workspace and opens on the very first run;
//! a newer guide replaces the old pages at the next start (`refresh_guide`).
use crate::composer::{placeholder, Block, Picture};
use crate::*;

pub const TAB: &str = "사용법";

struct Page {
    title: &'static str,
    image: Option<&'static [u8]>,
    intro: &'static str,
    body: &'static str,
}

/// Raised whenever the guide text changes; guide memos written for an older
/// version are replaced the next time the program starts.
pub const GUIDE_VERSION: u32 = 28;

const PAGES: &[Page] = &[
    Page {
        title: "① 처음 시작하기",
        image: Some(include_bytes!("../assets/guide/home.jpg")),
        intro: "메모, 할 일, 캘린더를 한곳에서 써요. 저장 버튼은 없어요. 쓰는 대로 저장돼요.",
        body: "· 왼쪽에서 화면을 골라요: 내 작업실, 할 일, 캘린더, 전체 메모, 위키, 모아보기, 클립보드.
· ‘빠른 메모’를 누르면 새 스티커가 열려요. 다른 프로그램을 쓰는 중에는 Ctrl+Alt+N을 눌러요.
· 왼쪽 메뉴는 옆의 접기 단추를 누르거나 가장자리를 끌면 아이콘만 보이게 줄어요.
· 메인 창을 닫아도 스티커와 알람은 그대로 있어요. 화면 오른쪽 아래 트레이의 아이콘을 누르면 다시 열리고, 우클릭 › ‘종료’로 끝내요.
· 찾기는 Ctrl+F예요. 메모에서 누르면 그 메모 안에서, 메인 창에서 누르면 모든 메모에서 찾아요.
· 실수해도 괜찮아요. 지우거나 옮긴 뒤에 뜨는 ‘되돌리기’를 누르면 돼요.
· 직접 따라 해 보려면 설정 › 정보 › ‘튜토리얼 다시 하기’를 누르세요.",
    },
    Page {
        title: "② 스티커 메모",
        image: Some(include_bytes!("../assets/guide/sticker.jpg")),
        intro: "메모 하나가 바탕화면 위의 종이 한 장이에요.",
        body: "· 제목은 비워 둬도 돼요. 본문 첫 줄이 제목이 돼요.
· 마우스를 올리면 위쪽에 단추가 나타나요: 새 메모, ⋯ 메뉴, 일정, 항상 위에, 완료, 접기, 닫기.
· 나머지는 모두 ⋯ 메뉴에 있어요: 색, 투명도, 알람, 글꼴, 크게 보기, 복제, 위키, 잠금, 삭제, 프로젝트, 정리. 위쪽 빈 곳을 우클릭해도 열려요.
· 글자를 고르면 굵게·색·형광펜 단추가 바로 떠요.
· 아래쪽 +로 본문을 여러 장 만들고, 탭을 우클릭해 이름을 바꿔요.
· 아래쪽 오른편의 프로젝트 단추에서 프로젝트를 골라요. 맨 위 ‘프로젝트 관리’에서는 새로 만들고, 이름과 색을 바꿔요.
· 위쪽을 끌면 옮겨지고, 가장자리를 끌면 크기가 바뀌고, 위쪽 빈 곳을 두 번 누르면 화면에 꽉 차요.
· 닫아도 메모는 남아요. 실수로 닫기 싫은 메모는 ⋯ 메뉴 아래의 자물쇠를 눌러 두세요.",
    },
    Page {
        title: "③ 빠르게 쓰기",
        image: Some(include_bytes!("../assets/guide/lists.jpg")),
        intro: "키보드만으로 목록, 체크박스, 취소선을 만들어요.",
        body: "· 목록: 줄 앞에 ‘- ’, ‘1. ’, ‘a) ’, ‘i) ’를 써요. Enter를 누르면 다음 번호가 저절로 붙어요.
· 단계: Tab은 한 단계 아래로, Shift+Tab이나 빈 항목에서 Enter는 한 단계 위로 가요.
· 체크박스: ‘[]’를 쓰고 스페이스를 누르면 ☐가 생겨요. 누르면 ☑가 되고, 목록과 캘린더에 ‘2/5’처럼 보여요.
· 취소선: 단어 뒤에 ‘~~’와 스페이스, 한 줄 전체는 ‘~~~’와 스페이스.
· 프로젝트: 메모 맨 앞에 ‘#이름’과 스페이스를 쓰면 그 프로젝트로 들어가요.
· 날짜: Ctrl+; 은 오늘 날짜, Ctrl+Shift+; 은 날짜와 시간을 넣어요.
· 굵게 Ctrl+B, 기울임 Ctrl+I, 밑줄 Ctrl+U, 되돌리기 Ctrl+Z.
· 엑셀이나 웹의 표, 화면 캡처는 Ctrl+V로 그대로 붙어요.
· 표의 칸을 고르면 표 위에 도구가 떠요: 줄 넣기, 칸 색, 글자 모양, 복사, 삭제. 복사는 모양까지, 또는 글자만 할 수 있어요.
· 가로로 긴 표는 표 아래의 막대를 끌거나 Shift를 누른 채 휠을 굴려 옆으로 넘겨요.
· 그림을 누르면 크기, 복사, 삭제 단추가 떠요. 지운 그림은 Ctrl+Z로 되돌려요.
· 글 안의 인터넷 주소는 Ctrl을 누른 채 누르면 열려요.
· 바꾸기: Ctrl+H를 누르면 메모 안에 찾아 바꾸는 줄이 열려요.",
    },
    Page {
        title: "④ 일정과 알람",
        image: None,
        intro: "메모에 날짜를 달면 할 일과 캘린더에 나타나요.",
        body: "· 스티커의 달력 단추를 눌러 날짜를 골라요. 시간을 정하려면 ‘하루 종일’을 꺼요. 시작을 바꾸면 끝이 한 시간 뒤로, 끝을 시작보다 앞으로 고르면 시작이 한 시간 앞으로 따라와요.
· ‘이날까지 업무’를 켜면 종료일이 마감이 되고, 깃발과 D-day가 붙어요.
· 반복은 매일·매주·격주·매월·매년 중에 골라요. 반복 일정은 날마다 따로 완료해요.
· 알람은 ⋯ 메뉴 › ‘알람’에서 맞춰요. ‘미리 알림’으로 조금 먼저 알려 주고, ‘＋ 이 시각에도 알림’으로 여러 개를 둘 수 있어요.
· 알림이 뜨면 ‘열기 · 5분 뒤 · 확인’ 중에 골라요.
· 프로그램이 꺼져 있던 동안 지난 알람은 다음에 켤 때 알려 줘요.",
    },
    Page {
        title: "⑤ 접고 정리하기",
        image: None,
        intro: "스티커가 많아지면 접거나 한 번에 모아요.",
        body: "· 접기 단추를 누를 때마다 제목 한 줄, 색상 상자로 작아져요. 누르면 다시 펼쳐져요.
· ⋯ 메뉴 아래의 작은 그림이 모든 스티커를 정리하는 단추예요: 왼쪽으로, 오른쪽으로, 계단식으로, 모두 펼치기, 제목만, 상자로.
· 접은 메모끼리는 가까이 놓으면 자석처럼 붙어요.
· 모두 닫기 Ctrl+Shift+H, 항상 위에 Ctrl+Shift+T.
· 매일 아침 오늘 메모를 띄우려면 설정 › 메모 › ‘매일 오늘 메모 띄우기’를 켜요.
· 화면 끝에 숨겨 두기: 설정 › 화면 끝 숨기기에서 켜고, 모니터 그림의 변을 눌러 숨길 자리를 골라요. 스티커를 그 변으로 끌어 놓으면 탭이 되고, 마우스를 대면 펼쳐져요.
· 탭의 메모는 꺼내서 옮기고 써도, 다 쓰면 제 탭으로 돌아가요. 아주 빼려면 ⋯ 메뉴 › ‘탭에서 꺼내기’를 눌러요.
· 같은 설정에서 ‘접은 메모도 숨기기’를 켜면 접은 메모가 저절로 화면 끝에 숨어요.
· 캘린더와 프로젝트 수첩도 왼쪽이나 오른쪽 끝에 숨길 수 있어요. 그 변에는 스티커가 숨지 않아요.",
    },
    Page {
        title: "⑥ 캘린더",
        image: Some(include_bytes!("../assets/guide/calendar.jpg")),
        intro: "메모를 달력에 펼쳐 보고, 끌어서 옮겨요.",
        body: "· 날짜의 +를 누르거나 빈 칸을 며칠에 걸쳐 끌면 새 일정이 생겨요.
· 스티커를 날짜에 끌어다 놓으면 그날 일정이 돼요. Shift를 누른 채 놓으면 ‘이날까지 업무’가 돼요.
· 일정 막대를 끌면 날짜가 옮겨지고, 양 끝을 끌면 기간이 늘거나 줄어요.
· 막대를 우클릭하면 열기, 일정에서 빼기, 삭제를 골라요.
· 휴가: 날짜에 마우스를 올리고 [휴]를 누르면 초록 상자가 생겨요. 양 끝을 끌면 길어지고, 상자를 끌면 다른 날로 가고, 글자를 누르면 고쳐 써요. [휴]를 한 번 더 누르면 빠져요.
· 위쪽의 ‘작성일 · 일정 · 알람’으로 무엇을 기준으로 볼지 바꿔요.
· 공휴일과 대체공휴일, 음력 초하루, 몇 주차인지(W53)가 저절로 보여요. 회사 휴일은 설정 › 캘린더 › ‘내 휴일’에 넣어요.
· 월급, 연차수당, OPI, TAI, 패데도 보여요. 설정 › 캘린더 › ‘내 기념일’에서 끄거나 더하고, 종 모양을 눌러 당일이나 며칠 전에 알림을 받아요.
· 아무것도 쓰지 않고 닫은 새 메모는 저절로 지워져요.",
    },
    Page {
        title: "⑦ 캘린더를 바탕화면에",
        image: Some(include_bytes!("../assets/guide/calwindow.jpg")),
        intro: "캘린더만 따로 띄우거나, 바탕화면에 붙여 둘 수 있어요.",
        body: "· 메인 창 오른쪽 위의 분리 단추나 Ctrl+Alt+C로 캘린더 창을 열어요.
· 창 위쪽의 고정 단추를 누르면 바탕화면에 붙어요. 다른 창은 늘 그 앞에 오고, 바탕화면을 보면 캘린더가 있어요. 같은 단추로 풀어요.
· 고정한 채로도 일정을 만들고, 열고, 옮길 수 있어요. 보기만 하려면 설정 › 캘린더 › ‘캘린더에서 바로 편집’을 꺼요.
· 캘린더가 놓인 자리의 바탕화면 아이콘은 가려져요. 아이콘이 없는 쪽에 두세요.
· 작게 접으면 색 상자가 되고, 누르면 다시 열려요.
· 위쪽의 ‘화면 끝에 숨기기’를 누르면 화면 끝에 숨고, 마우스를 대면 나와요. ‘열어 두기’를 켜면 숨지 않아요.
· 창을 우클릭하면 한 달·1주·2주 보기를 고르고 ‘캘린더 설정’을 열어요. 위쪽 동그라미로 색을 바꿔요.",
    },
    Page {
        title: "⑧ 프로젝트 수첩",
        image: Some(include_bytes!("../assets/guide/notebook.jpg")),
        intro: "고른 프로젝트만 작은 창에 펼쳐 두고 써요.",
        body: "· 왼쪽 메뉴의 ‘프로젝트’ 옆 분리 단추나 Ctrl+Alt+P로 열어요. 프로젝트를 우클릭해 ‘수첩에 띄우기’를 눌러도 돼요.
· 처음에는 볼 프로젝트에 체크하고 ‘펼치기’를 눌러요. 나중에는 위쪽 톱니에서 바꿔요.
· 메모를 누르면 아래에서 바로 고쳐요. 창을 넓히면 옆에 나란히 열려요. 두 번 누르면 스티커로 나와요.
· +를 누르면 그 프로젝트에 새 메모가 생겨요. 동그라미를 누르면 완료예요. 날짜가 가까운 메모가 위에 있어요.
· 메모를 캘린더의 날짜로 끌어 놓으면 그날 일정이 돼요.
· 고정 단추를 누르면 바탕화면에 붙어요. 고정한 채로도 글을 쓸 수 있고, 같은 단추로 풀어요.
· 캘린더처럼 위쪽의 ‘화면 끝에 숨기기’로 화면 끝에 숨겨요.
· 메모를 늘 스티커로 열려면 톱니에서 ‘메모를 항상 스티커로 열기’를 켜요.",
    },
    Page {
        title: "⑨ 할 일과 전체 메모",
        image: Some(include_bytes!("../assets/guide/allmemo.jpg")),
        intro: "할 일은 오늘 볼 것만, 전체 메모는 모든 메모를 정리해서 보여 줘요.",
        body: "· 할 일: ‘오늘’에는 오늘 일과 지난 일이, ‘다음’에는 앞으로의 일이 있어요. 메모를 누르면 오른쪽에서 바로 고쳐요.
· 동그라미를 누르면 완료예요. 완료한 일은 모아보기 › 업무일지에 날짜별로 쌓여요.
· 프로젝트별로 보려면 왼쪽 아래의 프로젝트를 눌러요. 다시 누르면 전체로 돌아와요.
· 전체 메모: 프로젝트, 폴더, 목록, 관계 보드로 나눠 봐요. 메모를 끌어서 옮기고, 자주 쓰지 않는 기능은 ⋯에 있어요.
· 스마트 그룹에는 오늘 일정, 기한 초과, 최근 수정한 메모가 저절로 모여요. 옆의 톱니를 누르면 볼 항목만 남겨요.
· 메모를 고르고 M을 누르면 옮길 곳을 찾아요. 없는 이름을 쓰면 그 자리에서 새로 만들어 옮겨요.
· 프로젝트나 폴더를 지울 때는 메모를 남길지, 함께 휴지통으로 보낼지 골라요. Ctrl+Z로 되돌려요.
· 자동분류: 도구 줄의 요술봉 ‘자동분류’를 누르면 미분류 메모가 갈 곳을 찾아 줘요. 제목이나 내용에 프로젝트·폴더 이름이 있으면 돼요. ‘회의가 있으면 회의록으로’ 같은 규칙도 만들어요.
· 프로젝트 색: 왼쪽 메뉴의 ‘프로젝트’ 옆 톱니(프로젝트 관리)에서 고르면 그 프로젝트의 메모가 모두 그 색이 돼요. 그 뒤에 따로 바꾼 색은 그대로 있어요.
· 보기 단추에서 칸반을 고르면 프로젝트를 끌어서 상태를 바꿔요.
· 목록에서는 여러 메모의 글을 한꺼번에 찾아 바꿀 수 있어요.",
    },
    Page {
        title: "⑩ 위키와 모아보기",
        image: Some(include_bytes!("../assets/guide/wiki.jpg")),
        intro: "오래 둘 메모는 위키에, 표와 그림은 모아보기에서 한눈에 봐요.",
        body: "· 메모의 ⋯ 메뉴에서 ‘위키’를 켜면 위키로 가요. 왼쪽 아래 ‘미분류’에 모이니 폴더로 끌어 정리하세요.
· 폴더와 ‘미분류’ 사이의 선을 끌면 높이가 바뀌고, 두 번 누르면 원래대로 돌아와요.
· 위키는 두 칸에 나란히 열어 비교할 수 있어요. 칸을 누르고 메모를 고르면 그 칸에 열려요.
· 위키 탭은 끌어서 순서를 바꾸고, 우클릭해 숨겨요. 숨긴 탭은 탭 줄 끝의 눈 아이콘에서 꺼내요.
· 모아보기: 업무일지(완료한 일), 표, 그림, 즐겨찾기, 휴지통.
· 업무일지의 ‘내보내기’는 고른 기간에 완료한 일을 댓글까지 마크다운 문서로 만들어요. AI에게 한 해를 정리해 달라고 할 때 좋아요.
· 표는 표, 텍스트, 이미지 중에 골라 복사하고, 그림은 누르면 복사돼요. 압정을 누르면 맨 위에 있어요.
· 휴지통의 메모는 되살릴 수 있어요. 함께 지운 폴더나 프로젝트도 같이 돌아와요. 정한 기간(설정 › 일반)이 지나면 완전히 지워져요.",
    },
    Page {
        title: "⑪ 클립보드",
        image: Some(include_bytes!("../assets/guide/clipboard.jpg")),
        intro: "복사한 글, 링크, 표, 그림이 저절로 모여요. 다시 꺼내 쓰면 돼요.",
        body: "· 글을 쓰다가 Alt+V를 누르면 ‘클립보이’가 커서 옆에 떠요. 고르면 그 자리에 바로 붙어요.
· 클립보드 화면에서는 두 번 누르거나 ‘복사’를 누르면 다시 복사돼요.
· 스티커 모양 단추를 누르면 그 글이나 표, 그림이 바로 스티커가 돼요. 클립보이에도 있어요.
· 압정을 누르면 맨 위에 두고 지우지 않아요. 코멘트를 달아 두면 검색으로 찾기 쉬워요.
· ⚠ 비밀번호를 복사하기 전에는 ‘기록 중’을 눌러 잠시 멈추세요. 기록은 이 PC에만 있고 암호화하지 않아요.
· 보관 개수와 기간, 지우기, 끄기는 오른쪽 위 톱니에 있어요.",
    },
    Page {
        title: "⑫ 잠금 · 백업 · 설정",
        image: Some(include_bytes!("../assets/guide/settings.jpg")),
        intro: "설정은 바꾸는 즉시 적용돼요. ?에 마우스를 올리면 설명이 나와요.",
        body: "· 잠금: ⋯ 메뉴 › ‘잠금’에서 비밀번호를 정해요. 정한 시간이 지나거나 Windows를 잠그면(Win+L) 다시 잠겨요. 비밀번호를 없애거나 바꾸려면 열 때 ‘비밀번호 없애기 · 바꾸기’를 켜요. 비밀번호를 잊으면 열 수 없어요.
· 백업: 하루에 한 번 저절로 백업해요. 설정 › 백업에서 바로 백업하거나 예전 백업으로 되돌려요.
· 저장 위치: 설정 › 백업에서 바꿔요. 여러 PC가 같은 폴더를 함께 쓰면 한 번에 한 PC에서만 열려요.
· 화면: 테마 다섯 가지, 글꼴, 글자 크기.
· 단축키: 칸을 누르고 원하는 키를 누르면 바뀌어요. 다른 곳에서 쓰는 키면 알려 줘요.
· 쓰지 않는 화면은 설정 › 일반 › ‘메뉴에 표시’에서 숨겨요.",
    },
    Page {
        title: "⑬ 새로워진 점",
        image: None,
        intro: "3.0부터 더 안정적이고, 더 간단해졌어요. 쓰던 기능은 모두 그대로 있어요.",
        body: "· 폴더, 프로젝트, 위키를 지울 때 메모도 휴지통으로 보낼지 골라요. 모두 Ctrl+Z로 되돌려요.
· 스마트 그룹에 볼 항목만 남기고, 스티커에서 바로 프로젝트를 관리해요.
· 프로젝트 수첩이 생겼어요. 고른 프로젝트를 작은 창이나 바탕화면에 펼쳐 둬요.
· 캘린더에 휴가, 주차, 월급날과 내 기념일이 보여요.
· 표에 색을 칠하고 글자를 꾸며요. 도구는 표 위에 떠서 따라다녀요.
· 클립보드의 글, 표, 그림을 바로 스티커로 띄워요.
· 자동분류, 프로젝트 색, 업무일지 내보내기가 생겼어요.
· 화면 끝에 숨긴 메모는 쓰고 나면 저절로 돌아가요.
· 그래픽 드라이버를 쓰지 않아요. 투명한 스티커나 모니터가 여러 대인 PC에서 깜빡이거나 화면에 자국이 남던 문제의 원인을 없앴어요.
· 모든 창이 Windows 테두리 없이 깔끔해졌어요.
· 메모 메뉴가 한 장으로 모였어요. 색, 알람, 프로젝트, 정리를 한 번에 눌러요.
· 찾기와 바꾸기가 메모 안에서 열려요.
· 지우거나 옮긴 것을 바로 되돌릴 수 있어요.
· 캘린더와 프로젝트 수첩도 화면 끝에 숨겨요. 자리는 모니터 그림에서 골라요(설정 › 화면 끝 숨기기).
· 바탕화면에 고정한 캘린더가 모든 Windows 11에서 돼요. 대신 그 자리의 바탕화면 아이콘은 가려져요.
· 오늘의 할일·다음에 할일은 ‘할 일’ 하나로, 편의기능은 ‘모아보기’로, 나만의 위키는 ‘위키’로, 클립보드 히스토리는 ‘클립보드’로 이름이 짧아졌어요.
· 반복 일정은 날마다 따로 완료해요. 받지 못한 알람은 다시 알려 줘요.",
    },
];

/// Add the guide memos to the wiki tab `tab`.
fn add_pages(a: &mut App, tab: usize) {
    for (k, page) in PAGES.iter().enumerate() {
        let mut n = Note::new(page.title, None, k);
        n.wiki = true;
        n.wiki_tab = Some(tab);
        n.color = PALETTE[k % PALETTE.len()];
        n.body = format!("{}\n", page.intro);
        if let Some(bytes) = page.image {
            if let Ok(img) = image::load_from_memory(bytes) {
                let img = img.to_rgba8();
                let size = [img.width() as usize, img.height() as usize];
                let picture = Picture::from_rgba(
                    0,
                    format!("{}.jpg", page.title),
                    img.into_raw(),
                    size,
                    1.,
                    true,
                );
                n.document.tabs[0].blocks.push(Block::Picture(picture));
                n.body.push(placeholder(0));
                n.body.push('\n');
                n.has_image = true;
            }
        }
        n.body.push_str(page.body);
        a.data.notes.push(n);
    }
}

/// Add the guide tab and its memos.
pub fn install(a: &mut App) {
    let tab = a.extra.wiki_tabs.len();
    a.extra.wiki_tabs.push(TAB.into());
    a.extra.guide_tab = Some(tab);
    add_pages(a, tab);
    a.extra.guide_version = GUIDE_VERSION;
}

/// Tells a page as it was written from one the user changed.
fn print(title: &str, body: &str) -> u64 {
    let pictures = |c: &char| !('\u{e000}'..='\u{f8ff}').contains(c);
    let text = title.chars().chain(body.chars().filter(pictures));
    text.filter(|c| !c.is_whitespace())
        .fold(0xcbf2_9ce4_8422_2325, |h, c| {
            (h ^ u64::from(u32::from(c))).wrapping_mul(0x0100_0000_01b3)
        })
}

/// Nothing was made of a guide page that its words do not tell: the picture
/// it came with is all it holds, and it is no task.
fn as_it_came(n: &Note) -> bool {
    let blocks = &n.document.tabs[0].blocks;
    let picture = blocks.iter().all(|b| matches!(b, Block::Picture(_)));
    n.document.tabs.len() == 1
        && n.document.trash.is_empty()
        && blocks.len() <= 1
        && picture
        && n.date.is_none()
        && n.reminder.is_none()
        && n.alarm_more.is_empty()
        && n.project.is_none()
        && n.parents.is_empty()
        && !n.starred
        && !n.locked
        && n.wiki_comments.is_empty()
        && n.journal_comments.is_empty()
        && n.occurrence_comments.is_empty()
}

/// A guide page title starts with a circled number (① … ⑳).
fn is_guide_title(title: &str) -> bool {
    title
        .chars()
        .next()
        .is_some_and(|c| ('\u{2460}'..='\u{2473}').contains(&c))
}

impl App {
    /// Bring the guide memos up to date when this version came with a newer
    /// guide: the old pages (titles that start with a circled number) go and
    /// the current ones are added. Pages the user changed go to the trash,
    /// where they can be had back; the user's own memos in the guide tab
    /// stay, and nothing happens if the tab was deleted.
    pub fn refresh_guide(&mut self) {
        if self.extra.guide_version >= GUIDE_VERSION {
            return;
        }
        let Some(tab) = self.extra.guide_tab else {
            return;
        };
        self.extra.guide_version = GUIDE_VERSION;
        if self.extra.deleted_wiki_tabs.contains(&tab) {
            return;
        }
        let old: Vec<usize> = (0..self.data.notes.len())
            .filter(|&i| {
                let n = &self.data.notes[i];
                n.wiki
                    && !n.purged
                    && !n.deleted
                    && n.wiki_tab == Some(tab)
                    && is_guide_title(&n.title)
            })
            .collect();
        let mut kept = 0;
        for i in old {
            let n = &self.data.notes[i];
            let known = OLD.contains(&print(&n.title, &n.body));
            if known && as_it_came(n) {
                if let Some(w) = self.studio.windows.get_mut(&i) {
                    w.open = false;
                }
                self.purge_note(i);
            } else {
                self.trash_note(i);
                kept += 1;
            }
            self.data.notes[i].wiki = false;
            self.data.notes[i].wiki_tab = None;
        }
        self.toast = if kept > 0 {
            format!("사용법이 새로워졌어요 · 예전 페이지 {kept}개는 휴지통에 있어요")
        } else {
            String::new()
        };
        add_pages(self, tab);
    }
    /// Memos of the guide tab stay in the wiki: the to-do lists skip them.
    pub fn is_guide(&self, i: usize) -> bool {
        let tab = self.data.notes[i].wiki_tab;
        tab.is_some() && tab == self.extra.guide_tab
    }
    /// Show the usage guide: My wiki, the guide tab, first page in area 1.
    /// The tab and the menu entry come back if they were put away.
    pub fn open_guide(&mut self) {
        self.page = 1;
        self.prefs.hidden_pages.remove(&1);
        if self.extra.guide_tab.is_none() {
            install(self);
        }
        let Some(tab) = self.extra.guide_tab else {
            return;
        };
        self.extra.deleted_wiki_tabs.remove(&tab);
        let first = |a: &Self| {
            a.data
                .notes
                .iter()
                .position(|n| n.wiki && !n.deleted && n.wiki_tab == Some(tab) && n.folder.is_none())
        };
        if first(self).is_none() {
            add_pages(self, tab);
            self.extra.guide_version = GUIDE_VERSION;
        }
        self.extra.wiki_tab = tab;
        self.extra.wiki_panes[0] = first(self);
        self.extra.wiki_focus = 0;
    }
}

/// [`print`]s of the pages that came with 2.7.1 and with 3.0.0.
const OLD: [u64; 33] = [
    0x4cce0abe6db5b27d,
    0xe287bf862e3d1790,
    0x5f82441ea399cc09,
    0xe81275f17aed1b00,
    0x85296c002901f529,
    0x91c528a754319ac1,
    0x27d7a42250a89ea6,
    0x78d31a7f30700915,
    0x739ea10c01767cd2,
    0x09a367abd623b8c0,
    0x0fcae3969978491e,
    0x4b81cf57481c42e4,
    0xedf21319e515f638,
    0x5cb984c767925b2b,
    0xb5908e572cf5b6d3,
    0x147903f0ecebf1b1,
    0x1dcc267b6aa1cf8a,
    0x59d8f67076a13790,
    0x7df8a0528ea2ae69,
    0xd6951477793bd32d,
    0x61c5fc6d8c4b3e1a,
    0x808347e8c713899e,
    0xe81f95ea8e194a6d,
    0x825f13ee69453891,
    0x3410ec1dd15ecf74,
    0x6846df6fb3655754,
    0x32d660ce271290d1,
    // Before 3.1.
    0xdeecfa9f461599b7,
    0x6b1a61b89a4f77f8,
    0x2605b39c9bbd5378,
    0xe50c66d21879aa11,
    0x5b66f3736fe75b13,
    0x3f7ac0de8c513cf0,
];

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_page_reads_the_same_with_its_picture_and_after_saving() {
        let mut a = App::sample(Local::now().date_naive());
        a.start_fresh();
        let tab = a.extra.guide_tab.unwrap();
        for n in a.data.notes.iter().filter(|n| n.wiki_tab == Some(tab)) {
            let page = PAGES.iter().find(|p| p.title == n.title).unwrap();
            let plain = print(page.title, &format!("{}\n{}", page.intro, page.body));
            assert_eq!(print(&n.title, &n.body), plain);
        }
    }
    #[test]
    fn a_new_workspace_holds_the_guide_and_opens_it() {
        let mut a = App::sample(Local::now().date_naive());
        a.start_fresh();
        let tab = a.extra.wiki_tabs.iter().position(|t| t == TAB).unwrap();
        let pages: Vec<_> = a
            .data
            .notes
            .iter()
            .filter(|n| n.wiki_tab == Some(tab))
            .collect();
        assert_eq!(pages.len(), PAGES.len());
        // Pages that come with a screenshot carry it.
        for (n, page) in pages.iter().zip(PAGES) {
            assert_eq!(n.has_image, page.image.is_some());
        }
        assert_eq!(a.extra.guide_version, GUIDE_VERSION);
        a.open_guide();
        assert_eq!(a.page, 1);
        assert_eq!(a.extra.wiki_tab, tab);
        assert!(a.extra.wiki_panes[0].is_some());
    }
    #[test]
    fn an_old_guide_is_replaced_and_the_users_own_pages_stay() {
        let mut a = App::sample(Local::now().date_naive());
        a.start_fresh();
        let tab = a.extra.wiki_tabs.iter().position(|t| t == TAB).unwrap();
        // The user's own memo in the guide tab, and an edited old page.
        let mut own = Note::new("내 메모", None, 0);
        own.wiki = true;
        own.wiki_tab = Some(tab);
        a.data.notes.push(own);
        a.data.notes[0].body = "예전 내용".into();
        a.extra.guide_version = 1;
        a.refresh_guide();
        assert_eq!(a.extra.guide_version, GUIDE_VERSION);
        let live: Vec<_> = a
            .data
            .notes
            .iter()
            .filter(|n| !n.purged && n.wiki_tab == Some(tab))
            .collect();
        assert_eq!(live.len(), PAGES.len() + 1);
        // What the user had written into an old page is in the trash.
        let old = &a.data.notes[0];
        assert!(old.deleted && !old.purged && old.body == "예전 내용");
        // A renamed tab is still the guide's.
        a.extra.wiki_tabs[tab] = "도움".into();
        assert!((0..a.data.notes.len()).filter(|&i| a.is_guide(i)).count() > PAGES.len());
        assert!(live.iter().any(|n| n.title == "내 메모"));
        assert!(live.iter().all(|n| n.body != "예전 내용"));
        // Up to date: nothing more happens.
        let count = a.data.notes.len();
        a.refresh_guide();
        assert_eq!(a.data.notes.len(), count);
    }
    /// Its words are the same, but the user put something into it: it can be
    /// had back from the trash.
    #[test]
    fn a_page_with_something_added_goes_to_the_trash_and_is_not_erased() {
        let mut a = App::sample(Local::now().date_naive());
        a.start_fresh();
        let pages: Vec<usize> = (0..a.data.notes.len()).filter(|&i| a.is_guide(i)).collect();
        assert!(pages.iter().all(|&i| as_it_came(&a.data.notes[i])));
        let [table, alarm, picture] = [pages[0], pages[1], pages[2]];
        let cells = Block::Table(crate::composer::Table::new(2, 2));
        a.data.notes[table].document.tabs[0].blocks.push(cells);
        a.data.notes[alarm].reminder = Some(Local::now().naive_local());
        let own = a.data.notes[table].document.tabs[0].blocks[0].clone();
        a.data.notes[picture].document.tabs[0].blocks.push(own);
        for i in [table, alarm, picture] {
            assert!(!as_it_came(&a.data.notes[i]));
        }
    }
    #[test]
    fn the_guide_has_a_page_about_what_is_new() {
        let mut a = App::sample(Local::now().date_naive());
        a.start_fresh();
        let page = a
            .data
            .notes
            .iter()
            .find(|n| n.title.contains("새로워진 점"))
            .expect("it is in the guide");
        assert!(is_guide_title(&page.title), "it is replaced on refresh");
        for word in [
            "프로젝트 수첩",
            "깜빡이거나",
            "되돌릴",
            "화면 끝 숨기기",
            "모아보기",
        ] {
            assert!(page.body.contains(word), "{word}");
        }
    }
    /// The guide names the keys that are set at first.
    #[test]
    fn the_keys_in_the_guide_are_those_of_the_program() {
        use crate::keys::{Action, ACTIONS};
        let text: String = PAGES.iter().map(|p| p.body).collect();
        for a in ACTIONS {
            if matches!(a, Action::Project) {
                continue;
            }
            let keys = a.default_combo().to_string();
            assert!(text.contains(&keys), "{keys} ({a:?})");
        }
        let app = App::sample(Local::now().date_naive());
        for keys in [&app.shortcuts[0], &app.shortcuts[1], &app.shortcuts[3]] {
            assert!(text.contains(keys.as_str()), "{keys}");
        }
    }
    #[test]
    fn a_deleted_guide_tab_is_not_brought_back() {
        let mut a = App::sample(Local::now().date_naive());
        a.start_fresh();
        let tab = a.extra.wiki_tabs.iter().position(|t| t == TAB).unwrap();
        a.extra.deleted_wiki_tabs.insert(tab);
        a.extra.guide_version = 1;
        let count = a.data.notes.len();
        a.refresh_guide();
        assert_eq!(a.data.notes.len(), count);
    }
}
