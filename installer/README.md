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
