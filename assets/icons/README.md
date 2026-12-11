# 앱 아이콘

허브 `design/아이콘-가이드.md` 규칙을 따른다.

- 원본: `app-icon.svg` (1024)
- 앱 형상: ZIP 사각형 + 지퍼 손잡이
- accent: Teal `#2A9D8F`
- 돌은 배지: 허브 템플릿 그대로 (중심 790,790 · r150 · 테두리 14)

## 다시 만들기

1. `render.html`을 Edge headless로 1024 PNG로 렌더링한다.

```powershell
msedge --headless=new --disable-gpu --hide-scrollbars `
  --default-background-color=00000000 --window-size=1024,1024 `
  --screenshot="app-icon-1024.png" `
  "file:///D:/Development/Project/DoleunZip/assets/icons/render.html"
```

2. 1024 PNG를 512·256·128·64·48·32·16으로 줄인다.
3. 16px에서 형상이 보이고 배지가 점으로 보이는지 확인한다.
4. 16~256을 묶어 `app-icon.ico`를 만든다.
5. `cargo build` — `build.rs`가 `.ico`를 exe 리소스에 넣는다.
