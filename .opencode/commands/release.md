---
description: 프로젝트 릴리스 — 버전 4곳 + tag + push (배포와 다름)
---

1. `VERSION`과 `CHANGELOG.md`를 읽고 다음 버전을 제안한다. (patch/minor/major + 이유 1줄)
2. 사용자 승인 후 실행한다.
   - 허브가 `..\..\Dev-Hub`에 있으면: `..\..\Dev-Hub\scripts\release.ps1 -Version X.Y.Z -Note "변경 요약"`
   - 없으면 `..\..\MainHub`를 한 번 확인하고, 그것도 없으면 위치를 한 번만 묻는다.
3. VERSION·CHANGELOG·README·AGENTS·tag·push를 확인해 보고한다.

- **배포 ≠ 릴리스.** Vercel 등 자동배포만으로 릴리스하지 않는다.
- 버전을 손으로 4곳 고치지 않는다.
