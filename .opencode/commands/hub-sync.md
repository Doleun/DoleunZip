---
description: 허브 규칙 동기화 — 점검과 적용을 한 번에 (프로젝트에서 실행)
---

!`powershell -NoProfile -ExecutionPolicy Bypass -File "..\..\Dev-Hub\scripts\hub-sync.ps1" -Apply`

허브가 `..\..\Dev-Hub`에 없으면 `..\..\MainHub`로 한 번 시도한다. 둘 다 없으면 위치를 **한 번만** 묻는다.

## 스크립트가 자동 적용한다
- `docs/hub/RULES.md` 생성 (수정 금지 헤더)
- `AGENTS.md`의 옛 "공통 규칙 요약" → 포인터로 치환
- `design/` 사본, `.opencode/commands`·`skills` 복사
- `opencode.json` instructions, `STATUS.md` 기준 버전
- `docs/logs/` 한 줄, 커밋 + push

## 네가 할 일 (적용 후)
1. `[적용]` 목록을 확인해 보고한다.
2. 적용한 제안은 `ISSUES.md`에서 `→ 반영됨 (vX.Y.Z)`로 닫는다. 원문은 지우지 않는다.
3. **이 세션부터 적용** — 적용한 규칙을 지금부터 따른다.
   보고 마지막에 `이 세션부터 적용: <규칙 1줄>`을 적는다.

## 질문은 3가지만
1. 허브 사본과 내용이 실제로 다른데 덮어쓰면 프로젝트 수정이 사라질 때
2. tag를 붙일 커밋이 애매할 때
3. 프로젝트 고유 값(기술·화면·DB·범위·일정)을 바꿀 때

## 금지
- 허브 파일 수정
- 적용하지 않은 항목을 "적용했다"고 보고
- "다음 세션부터 적용됩니다"라고 넘기기
