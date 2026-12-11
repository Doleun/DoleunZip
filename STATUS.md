# DoleunZip STATUS

> 최종 갱신: 2026-12-11
> **허브 기준 버전: v0.10.18**
> **AI는 세션 시작 시 `PLAN.md` 다음으로 이 파일을 읽는다.**

---

## 한 줄 요약

초기화 후 재기획을 끝내고 **M1(7z 순수 Rust 위험 검증)을 완료**했다.
사용자가 M1 결과 확인 후 **여기서 중단**을 선택했다. 다음 세션은 **M2(메인 창 + 우클릭 풀기 + ZIP)** 부터다.

---

## 지금 멈춘 지점

- 2026-12-11: main을 최초 골격 커밋 `137ddf9`로 되돌리고 force push, tag `v0.1.0` 삭제.
- 재기획 완료: Must 16 / 안 함 10 / RAR 제외 / 순수 Rust.
- **M1 완료**: `sevenz-rust2` 0.27로 한글 7z 52개, AES·한글 암호, 1GB(peak 72.6MB), 손상 오류 검증.
- 코드: `src/bin/m1_spike.rs`만 있음. UI 없음.
- **사용자가 M1 결과 확인 후 여기서 중단**. M2는 다음 세션에서 시작.

---

## 현재 상태

- **지금 되는 것**
  - `m1_spike`로 7z 목록·풀기 (한글 이름, AES, 한글 암호)
  - 1GB 7z 풀기
  - 손상 7z에서 panic 없이 오류
- **지금 안 되는 것**
  - 앱 창, ZIP 열기/풀기, 우클릭, 압축, 이미지 뷰어
- **열린 이슈**: 없음

---

## 다음 할 일 (M2)

1. Rust 앱 골격: `eframe`/`egui` 0.38, `zip` 9.9, `image`, `rfd`, `winreg` 추가.
2. 메인 창: 열기, 목록, 선택 풀기, 진행률·취소.
3. HKCU 우클릭 등록: ZIP "여기에 풀기" (`MultiSelectModel=Player`, `%*`), 관리자 권한 없음.
4. ZIP 한글 이름·경로 탈출 차단·미지원 형식 안내.
5. 첫 화면 스크린샷 승인.

---

## 다른 PC에서 이어하기

- 저장소: `https://github.com/Doleun/DoleunZip` (**private**)
- `git clone` → `cd DoleunZip` → `cargo build --bin m1_spike`
- 시작 파일: `STATUS.md` → `PLAN.md` §7 → `BACKLOG.md` "지금"
- 테스트: 아직 자동 테스트 없음. M1은 `docs/logs/2026-12-11.md`에 기록.

---

## 최근 세션 로그

- 2026-12-11 — 초기화 후 재기획, M1(7z 순수 Rust) 완료, 사용자가 여기서 중단
- 2026-12-11 — 허브 v0.10.18 개인 UI 정체성 적용: `design/IDENTITY.md` 복사, 디자인 시스템 0-1 고정 항목·Pretendard·타이틀바 앱 이름·About 반영
