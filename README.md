# DoleunZip

> 현재 버전: **0.4.14**

ZIP을 열고 풀며, 탐색기 우클릭 **"여기에 풀기"** 로 바로 푸는 개인용 경량 압축 프로그램.

## 시작

- **새 프로젝트**: `KICKOFF.md`를 순서대로
- **이어서 작업**: `STATUS.md` → `PLAN.md`
- **규칙**: `AGENTS.md`

## 실행

필요: Windows 10/11 x64, Rust 1.95 이상

```bash
# ZIP 열기
cargo run -- "C:\path\to\file.zip"

# 우클릭 풀기와 같은 자동 풀기
cargo run -- --extract "C:\path\to\file.zip"

# 테스트
cargo test

# ZIP64 수동 검증 (4GB, 디스크·시간 필요)
cargo test zip64_round_trip -- --ignored

# 릴리스 빌드
cargo build --release

# 설치 파일 (Inno Setup 7.1.1 필요)
iscc installer\DoleunZip.iss
```

- 결과물: `target/release/doleunzip.exe`, `dist\DoleunZip-0.4.14-setup.exe`
- Pretendard 폰트는 `assets/fonts/`에 포함되어 있다.
- 7z 풀기, 이미지 뷰어, 다크 테마, `.zip` 연결을 지원한다. RAR은 1차 제외다.
- 우클릭 압축/풀기는 작은 상태창에서 진행률을 보여주고, 끝나면 자동으로 닫힌다.
- 새 버전은 앱이 알려주고, `지금 업데이트`로 바로 설치할 수 있다.
  - 릴리스: `scripts\release.ps1` → `latest.json` 커밋 → GitHub Release

## 문서

| 문서 | 역할 |
|---|---|
| `KICKOFF.md` | 시작 준비 순서 |
| `PLAN.md` | 목적·범위·안 할 것·성공 지표·마일스톤 |
| `DESIGN.md` | 플랫폼·화면·데이터·권한 |
| `STATUS.md` | 지금 상태·다음 할 일 |
| `ISSUES.md` | 발견한 문제 |
| `DECISIONS.md` | 결정 기록 |
| `BACKLOG.md` | 아이디어·미완 기능 |
| `CHECKLIST.md` | 기능 완료표 (대형) |
| `VERSION` / `CHANGELOG.md` | 버전·이력 |
| `docs/specs/` | 큰 기능의 상세 스펙 |
| `docs/specs/design-system.md` | 색·타이포·컴포넌트 상태 |
| `design/` | 토큰·레이아웃·참고 (허브 복사본) |
| `docs/plans/` | 모듈별 구현 순서 |
| `docs/tests/` | 테스트 매트릭스 |
| `docs/deploy/` | 배포 런북 |
| `docs/logs/` | 날짜별 세션 로그 |

## 실행

```bash
# 설치/실행 명령을 여기에
```
