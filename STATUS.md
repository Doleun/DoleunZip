# DoleunZip STATUS

> 최종 갱신: 2026-12-12
> **허브 기준 버전: v0.10.18**
> **AI는 세션 시작 시 `PLAN.md` 다음으로 이 파일을 읽는다.**

---

## 한 줄 요약

M1~M5를 끝내고 **M6(다크 테마·`.zip` 연결·설치 파일·성능/문서)** 를 구현했다.
현재는 **M6 확인 대기** 상태다. 확인 후 1차 마일스톤이 끝난다.

---

## 지금 멈춘 지점

- 테마: 라이트/다크, 설정에서 즉시 전환, `settings.json`에 저장.
- `.zip` 연결: HKCU `DoleunZip.zip` ProgID + `.zip` 기본값/`OpenWithProgids`,
  `Applications\doleunzip.exe` 등록, 설정에서 켜고 끔.
- 아이콘: `assets/icons/app-icon.svg` 원본 + 1024~16 PNG + `.ico`. 허브 배지 템플릿 그대로.
  16px 확인: 타일·ZIP 형상 식별 가능, 배지는 점으로 보임.
- 설치 파일: `installer/DoleunZip.iss` (Inno Setup 7.1.1, 현재 사용자, 관리자 권한 없음).
  - `dist\DoleunZip-0.1.0-setup.exe` 빌드 확인 (6.07MB, `dist/`는 git 제외).
  - 실제 설치 → 실행 → `.zip` 연결 확인 → 제거 → HKCU 키 정리까지 확인.
- 성능: 시작 **263ms**(콜드) / 30~32ms(웜), 유휴 메모리 **66~75MB**,
  100MB ZIP 풀기 **345ms**.
- 자동 테스트 **20개 통과** + ZIP64 1개 수동 통과.
- 스크린샷: `docs/screenshots/2026-12-12-m6-main.png`, `-dark-settings.png`

---

## 현재 상태

- **지금 되는 것**
  - ZIP/7z 열기·목록·선택/전체 풀기, 진행률·취소
  - 우클릭 "여기에 풀기" — `.zip`, `.7z` (HKCU)
  - ZIP 만들기: 이름·위치·압축률, AES-256 암호, 분할
  - 암호 걸린 ZIP/7z 풀기·이미지 보기
  - ZIP 내부 파일 삭제·이름변경
  - 우클릭 "DoleunZip으로 압축"
  - 분할 ZIP(`.zip.001`) 목록·풀기
  - CP949·UTF-8 한글 이름, 경로 탈출 차단, 기존 폴더 `(2)`
  - 미지원 형식(RAR·TAR 등) 안내
  - 이미지 뷰어 (ZIP/7z, 별도 창, 프리페치·축소 캐시)
  - 라이트/다크 테마, `.zip` 연결, 현재 사용자 설치/제거
- **지금 안 되는 것**
  - RAR 풀기 (1차 제외)
  - 이미지 자연 정렬, 창 크기 기억, ARM64 (BACKLOG)
- **열린 이슈**: 없음

---

## 다음 할 일

1. **M6 확인** — 다크 테마, `.zip` 연결, 설치/제거
2. 1차 마일스톤 완료 → `BACKLOG.md`에서 다음 작업 선택

---

## 다른 PC에서 이어하기

- 저장소: `https://github.com/Doleun/DoleunZip` (**private**)
- `git clone` → `cd DoleunZip` → `cargo test` → **20 passed**
- ZIP64 수동: `cargo test zip64_round_trip -- --ignored`
- 실행: `cargo run -- "C:\path\to\file.zip"` (7z도 같은 명령)
- 압축: `cargo run -- --compress "C:\path\to\file"`
- 이미지 뷰어: 목록에서 이미지 파일 더블클릭
- 설치 파일: `cargo build --release` → `iscc installer\DoleunZip.iss` → `dist\`
- 시작 파일: `STATUS.md` → `PLAN.md` §7 → `BACKLOG.md` "지금"
- 허브: `D:\Development\MainHub` v0.10.18

---

## 최근 세션 로그

- 2026-12-11 — 초기화 후 재기획, M1(7z 순수 Rust) 완료
- 2026-12-11 — 허브 v0.10.18 개인 UI 정체성 적용
- 2026-12-11 — M2 메인 창·우클릭 풀기, 테스트 8개
- 2026-12-11 — M3 ZIP 만들기·암호·분할·내부 편집·우클릭 압축·ZIP64, 테스트 10개
- 2026-12-11 — M4 7z 목록·풀기·암호·미지원 안내·7z 우클릭, 테스트 14개
- 2026-12-12 — M5 이미지 뷰어(별도 창·프리페치·축소 캐시), 테스트 18개
- 2026-12-12 — M6 다크 테마·`.zip` 연결·아이콘·설치 파일·성능 측정, 테스트 20개
