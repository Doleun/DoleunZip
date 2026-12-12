# DoleunZip — 프로젝트 지침

> 최종 갱신: 2026-12-12
> **현재 버전: 0.4.17**

허브의 `RULES.md`가 기본 적용된다. 이 문서에는 **이 프로젝트에만 해당하는 것**을 적는다.

## 공통 규칙 요약

> 허브 저장소(`github.com/Doleun/development-hub`)를 함께 두면 전문 규칙을 참고할 수 있다.
> 이 저장소만 있어도 아래는 지킨다.

- 시작 전 **`git pull`**
- 모르면 추측하지 말고 **한 번에 하나씩** 질문한다.
- 답하지 않은 질문은 **`미정`으로 두고**, AI가 임의로 확정하지 않는다.
- 범위 밖 기능은 만들지 않고 **제안만** 한다.
- 큰 변경 전에는 **계획을 먼저** 보여주고 승인받는다.
- "완료" 전에 **무엇을 어떻게 확인했는지** 밝힌다.
- **입력 제어(마우스·키보드)는 사전 확인** 후에만 한다.
- 검증은 나눈다: **코드·데이터·릴리스는 AI**(증거 제시), **UI 최종 판단은 사람**.
  작은 UI 수정은 **모아서 한 번에** 빌드·릴리스한다.
- UI 레이아웃은 **측정 → 한 변수 → 확인**. 위젯 기본값을 추정하지 말고 문서·`rect` 로그로 확인한다.
- **전체 E2E·시뮬레이션은 사용자가 요청할 때만.** 평소엔 바뀐 기능의 테스트만 돌린다.
  (시뮬레이션 = 여러 사용자를 만들어 흐름을 도는 테스트. 보통 전체 E2E가 그 역할)
- **배포 ≠ 릴리스.** 릴리스는 사용자에게 실제로 넘기는 순간. 전체 E2E는 배포·릴리스·마일스톤에도 자동 실행하지 않고, 사용자가 요청할 때만 돌린다.
- 결정은 `DECISIONS.md`에 **추가만**, 아이디어는 `BACKLOG.md`에만.
- 문제를 발견하면 **고치지 말고** `ISSUES.md`에 등록한다.
- 허브 몫 문제는 `ISSUES.md` **"허브에 제안"**에 적고, 세션 끝에 **복사용 블록을 채팅에 출력**한다.
- 허브 규칙이 뒤처졌는지 확인하려면 **`/hub-sync`** 명령을 쓴다. (허브 저장소가 형제 폴더에 있어야 한다)
- **다른 프로젝트는 건드리지 않는다.**
- 작업 끝에 `STATUS.md`와 `docs/logs/`를 갱신한다.

## 한 줄 설명

ZIP을 열고 풀며, 탐색기 우클릭 **"여기에 풀기"** 로 바로 푸는 개인용 경량 압축 프로그램.

## 스택

- Rust 1.100 + `eframe`/`egui` 0.38
- 아이콘: `assets/icons/app-icon.svg`, 1024~16 PNG + `.ico` (허브 아이콘 가이드)
- ZIP: `zip` 9.9 (AES-256·ZIP64·분할·내부 편집)
- 7z: `sevenz-rust2` 0.27 (목록·풀기·암호)
- 이미지: `image` 0.25 (jpg/png/gif/bmp/webp/tiff, 화면 크기 축소)
- 업데이트: `ureq` 3 + `sha2` 0.10 (`latest.json`, SHA-256 검증)
- 인코딩: `encoding_rs` (CP949 ZIP 이름)
- 레지스트리: `winreg` 0.56 (HKCU, 관리자 권한 없음)
- 폰트: Pretendard (`assets/fonts/`, SIL OFL 1.1)
- 설치: Inno Setup 7.1.1 (`installer/DoleunZip.iss`, 현재 사용자)
- RAR은 1차 제외 (`BACKLOG.md`)

## 실행 방법

- 설치: Rust 1.95 이상. 별도 7-Zip 설치 불필요.
- 개발 실행: `cargo run -- "C:\path\to\file.zip"`
- 자동 풀기: `cargo run -- --extract "C:\path\to\file.zip"`
- 빌드: `cargo build --release` → `target/release/doleunzip.exe`
- 테스트: `cargo test` → 27개 통과 (+ ZIP64 수동 1개)

## 새 PC에서 준비 (다른 컴퓨터에서 이어하기)

1. GitHub `https://github.com/Doleun/DoleunZip` (**private**) 권한 계정으로 로그인한다.
2. `git clone https://github.com/Doleun/DoleunZip.git`
3. `cd DoleunZip`
4. Rust 1.95 이상을 설치한다. (테스트 환경: `rustc 1.100.1`, `x86_64-pc-windows-gnu`)
   - MSVC 툴체인을 쓰면 Visual Studio Build Tools가 필요하다.
   - 링크 오류가 나면 GNU 툴체인으로 맞춘다.
   - GNU 툴체인이면 **`windres`**가 PATH에 있어야 한다. (`build.rs`가 exe에 아이콘 리소스를 넣는다)
5. `.env` 확인 (현재 비밀값 없음)
6. `cargo test` → **27 passed** 확인 (+ ZIP64 수동 1개)
7. `cargo run`으로 창이 뜨는지 확인한다.
8. OpenCode로 폴더를 열고 `STATUS.md` → `PLAN.md` §7 → `BACKLOG.md` "지금" 순서로 읽는다.
9. 허브 저장소는 `D:\Development\MainHub`(프로젝트의 형제)에 두고 `/hub-sync`를 실행한다. 경로가 다르면 먼저 확인한다.

## 이 프로젝트에서 지킬 것

- 절대경로 하드코딩 금지
- 비밀값은 `.env`에 (비공개 저장소 전제로 함께 커밋)
- 문제를 발견하면 **고치지 말고** `ISSUES.md`에 등록
- 테스트·검증은 실제 `%APPDATA%\DoleunZip` 설정을 건드리지 않는다. 필요하면 `DOLEUNZIP_SETTINGS_DIR`를 임시 폴더로 지정한다.

## 하지 말 것

- (예: 이 프로젝트에서는 DB 스키마를 임의로 바꾸지 않는다)

## 문서 지도

| 문서 | 역할 |
|---|---|
| `PLAN.md` | 목적·범위·**안 할 것**·완료 조건 |
| `KICKOFF.md` | 시작 준비 순서 (준비 끝나면 삭제 가능) |
| `DESIGN.md` | 화면·데이터·구조 |
| `STATUS.md` | 지금 상태·다음 할 일·이어받기 |
| `ISSUES.md` | 발견한 문제 (등록 전용) |
| `DECISIONS.md` | 결정 기록 (추가 전용) |
| `BACKLOG.md` | 아이디어·미완 기능 |
| `CHECKLIST.md` | 기능 완료표 (대형 프로젝트) |
| `VERSION` / `CHANGELOG.md` | 프로젝트 버전·이력 |
| `docs/logs/` | 날짜별 세션 로그 |
| `docs/specs/` | 큰 기능의 상세 스펙 (선택) |
| `docs/specs/design-system.md` | 색·타이포·컴포넌트 상태 |
| `design/` | 토큰·레이아웃·참고 (허브 복사본) |
| `docs/plans/` | 모듈별 구현 순서 (대형) |
| `docs/tests/` | 테스트 매트릭스 (대형) |
| `docs/deploy/` | 배포 런북 (배포 시) |

## 주요 파일 지도

- `src/`:
