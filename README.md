# 선물 (present) — 데스크탑 위젯 (Tauri v2)

산타 복장을 입은 **치이카와, 하치와레, 우사기, 시사, 모몽가**가 바탕화면 위에서 자유롭게 걸어다니고 점프하며 말풍선으로 대사하는 크로스플랫폼(Windows / macOS) 데스크탑 위젯입니다.

## 주요 기능

- **투명·프레임리스·항상 위 위젯**: Windows와 macOS(`macOSPrivateApi`) 모두에서 투명 배경으로 캐릭터만 깔끔하게 표시됩니다.
- **5종 산타 캐릭터 자율 행동 & 말풍선 대사**: 각 캐릭터가 상징적인 대사 3종을 말풍선으로 번갈아 말하며 걷기·멈추기·점프합니다.
- **마우스 인터랙션**:
  - 캐릭터 좌클릭: 기뻐하며 점프 + 반짝이 이펙트 + 말풍선 대사
  - 캐릭터 드래그: 캐릭터를 집어 옮겼다가 내려놓기
  - **캐릭터/위젯 우클릭**: 상단 컨트롤 메뉴바 열기/닫기 (캐릭터별 켜기/끄기, 눈 내리기 ❄️, 너비 전환 ↔️, 드래그 이동, 항상 위 고정 📌, 숨기기)
  - 빈 공간 더블클릭: 모든 캐릭터 다 같이 점프
- **시스템 트레이 / macOS 메뉴 바**: 트레이 아이콘 우클릭으로 보이기/숨기기, 항상 위 고정, **클릭 통과 모드(잠금)**, 위치 초기화, 종료가 가능합니다.

## 실행 및 빌드 방법

### 사전 요구사항

- Node.js 18+
- Rust (`rustup`)
- **Windows**: WebView2 (Windows 10/11 기본 내장), MSVC Build Tools
- **macOS**: Xcode Command Line Tools (`xcode-select --install`)

### 개발 모드 실행 (Windows / macOS 공통)

```bash
npm install
npm run tauri:dev
```

### 설치 파일 빌드

- **Windows** (`.msi` / `.exe` 생성):
  ```bash
  npm run tauri:build
  ```
- **macOS** (`.app` / `.dmg` 생성 — MacBook에서 실행):
  ```bash
  npm run tauri:build
  ```
  Apple Silicon + Intel 통합(Universal) 빌드가 필요하면:
  ```bash
  rustup target add aarch64-apple-darwin x86_64-apple-darwin
  npx tauri build --target universal-apple-darwin
  ```
