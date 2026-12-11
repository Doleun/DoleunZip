# 설치 파일

Inno Setup 7.1.1 기준 스크립트다. 관리자 권한 없이 **현재 사용자**에 설치한다.

## 준비

1. 릴리스 빌드

```powershell
cargo build --release
```

2. Inno Setup 7.1.1 설치 (없으면)
   - `winget install JRSoftware.InnoSetup.7`
   - 또는 <https://jrsoftware.org/isinfo.php>에서 내려받는다.

## 빌드

```powershell
iscc installer\DoleunZip.iss
```

- 결과물: `dist\DoleunZip-0.1.0-setup.exe`
- 설치 위치: `%LOCALAPPDATA%\Programs\DoleunZip`
- 설정: `%APPDATA%\DoleunZip\settings.json` (제거해도 남긴다)
- 제거 시 `--unregister`로 HKCU 우클릭 메뉴와 `.zip` 연결을 지운다.

## 확인

- 설치 후 시작 메뉴와 바탕 화면 바로가기(선택) 확인
- `.zip` 연결과 우클릭 메뉴는 앱 설정에서 켠다.
- 제거 후 `HKCU\Software\Classes\DoleunZip.zip`,
  `HKCU\Software\Classes\Applications\doleunzip.exe`,
  `.zip\OpenWithProgids\DoleunZip.zip`,
  `HKCU\Software\Classes\SystemFileAssociations\.zip\shell\DoleunZip.Extract`가 없어야 한다.

## 업데이트 릴리스

앱은 `https://raw.githubusercontent.com/Doleun/DoleunZip/main/latest.json`을 확인한다.
새 버전을 낼 때는:

1. `VERSION`, `Cargo.toml`, `installer\DoleunZip.iss`의 버전을 올린다.
2. `scripts\release.ps1`을 실행한다.
   - 릴리스 빌드, 설치 파일, SHA-256, `latest.json`을 만든다.
3. `latest.json`을 커밋·push 한다.
4. GitHub Release를 만든다.

```powershell
gh release create v0.2.0 "dist\DoleunZip-0.2.0-setup.exe" "dist\latest.json" `
  --title "DoleunZip 0.2.0"
```

- 공개 저장소여야 앱이 토큰 없이 확인할 수 있다.
- 앱은 SHA-256이 맞지 않으면 설치하지 않는다.
- 백그라운드 자동 설치는 하지 않는다. 사용자가 `지금 업데이트`를 눌러야 한다.
- 업데이트 설치가 끝나면 새 버전이 자동으로 다시 실행된다.
