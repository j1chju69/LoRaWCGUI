# LoRaWCGUI (Comfy UI LoRA Wildcard Studio)

ComfyUI용 LoRA(`.safetensors`) 폴더를 병렬 스캔하여 모델별 Dynamic Prompts 와일드카드(`.txt`)를 자동 생성하는 **초경량 완전 포터블** Rust Windows GUI 애플리케이션입니다 (`eframe` / `egui` 0.29).

## 소개 및 사용 안내

- ComfyUI용 LoRA(`.safetensors`) 폴더를 병렬 스캔하여 모델별 Dynamic Prompts 와일드카드(`.txt`)를 자동 생성하는 초경량 완전 포터블 Rust Windows GUI 애플리케이션입니다.
- 사용방법이 직관적이기 때문에 별도로 설명은 하지 않겠습니다.
- 개인적 목적으로 만들었기 때문에 모든 모델을 지원하는 것이 아니고 제가 주로 사용하는 모델들만 지원하게 만들었습니다.
- 모델별로 LoRA 파일들을 구분해서 저장해 놓으셨다면 자동으로 wildcard용 text file을 생성할 수 있으므로 편하게 사용하실 수 있을 것입니다. 그러나 다양한 모델들이 한 폴더에 섞여 있을 때에도 **‘출력파일명’** 옆의 **‘모델별 파일 분리’**를 check하시면 각각의 모델별로 따로 text를 출력하는 기능이 있기 때문에 어렵지 않게 쓰실 수 있습니다.

## 다운로드 (Download)

최신 Windows x64 실행 파일(`LoRaWCGUI.exe`, 약 **2.40 MB**)은 [GitHub Releases](https://github.com/j1chju69/LoRaWCGUI/releases/latest)에서 내려받아 별도 설치 없이 바로 실행할 수 있습니다.

## 미리보기 (Screenshots)

### 다크 모드 (Dark Mode)
![LoRaWCGUI Dark Mode](docs/preview_dark.png)

### 라이트 모드 (Light Mode)
![LoRaWCGUI Light Mode](docs/preview_light.png)

## v1.0.0 핵심 원칙

- **100% 완전 포터블 단일 파일**: 실행 파일(`LoRaWCGUI.exe`)과 같은 폴더의 **`LoRaWCGUI.json` 단 하나**에만 모든 설정(창 크기, 파일명 필터, 출력 템플릿, 커스텀 모델 규칙, 무시 태그, 프리셋)을 저장합니다. `%APPDATA%`나 별도 캐시/규칙 파일을 생성하지 않습니다.
- **최소 바이너리 크기 최적화**:
  - `eframe` 최소 피처(`default-features = false, features = ["glow"]`) 적용 (`accesskit`, `default_fonts`, `wayland`, `x11` 제거)
  - `regex` 크레이트 완전 제거 (순수 Rust UTF-8 안전 파서로 교체)
  - Windows 시스템 폰트(`malgun.ttf`, `consola.ttf`, `seguisym.ttf`) 직접 로드
  - 절차적 벡터 아이콘(`egui::Painter`) 적용으로 폰트 용량 0 KB & 이모지 깨짐(`□`) 완전 제거
  - Release 프로필: `opt-level = "z"`, `lto = true`, `codegen-units = 1`, `panic = "abort"`, `strip = true`
- **v0.6 `LoRaWCGUI.json` 및 Windows UTF-8 BOM 호환**: 기존 설정 파일을 그대로 읽고 확장 필드는 기본값으로 자동 채웁니다.

## 주요 기능 (Features)

- **파일명 필터 (`90sInspiredCollegeGirl` 등)**: 대소문자 무시 및 쉼표(`,`)로 다중 키워드를 지정해 특정 시리즈/키워드를 포함한 LoRA만 고속 스캔 및 내보내기
- **초고속 메타데이터 파싱**: `safetensors` 앞 8바이트 헤더의 `__metadata__`만 병렬(`rayon`) 추출 + 사이드카(`.metadata.json`, `.json`, `.civitai.info`, `.txt`) 및 `modelspec.trigger_phrase` 지원
- **긴 트리거 / 캡션 정제 & 스마트 와일드카드 그룹핑**:
  - 문장절(`there is a ...`, `kneeling on a ...`) 및 일반 색상 단독 오탐 차단
  - 복합 헤어 표현(`<A> hair with <bangs>`, `<A> hair in [a] <style>`, `<A> hair/eyes and <B>`) 자동 분해
  - `bangs`, `side locks`(`sidelocks`), `ponytail` 등 헤어 형태와 색상(`blonde hair`) 통합 그룹핑
  - 체모/눈 상태/선행 `and`/후행 `.` 정제 및 `@`/`#` 트리거 자동 그룹화(`{@aidoll|@alicia|...}`)
- **정확한 베이스 모델 분류 및 필터링**:
  - Civitai 설명글(description) 오분류 차단
  - 모델 필터 칩 정확 일치(`Flux` ↔ `Flux-Klein`, `Minimax H3` ↔ `Minimax H3 Image` 분리) 및 `Unknown 포함` 옵션
  - 커스텀 모델 분류 규칙 및 추가 무시 태그 GUI 편집 모달
- **2-Pane 인터랙티브 워크스페이스**:
  - **스캔 → 검토·개별 체크·카테고리 교정·한 줄 편집 → 와일드카드 저장** 2단계 워크플로우 (`스캔 후 즉시 저장` 지원)
  - 가상 스크롤(`show_rows`)로 대량 LoRA도 쾌적하게 탐색
  - 우측 인스펙터에서 선택 항목의 `.preview.png`/`.webp`/`.jpg` 썸네일 lazy-load 표시
- **Windows UX & 출력 옵션**:
  - 폴더 드래그 앤 드롭, 비동기 폴더 선택 다이얼로그, 스캔 취소(`Esc`) 및 진행률 표시
  - 출력 템플릿 프리셋(`<lora:{name}:{weight}>`, CLIP 가중치 분리, 이름만, 태그만, 직접 편집)
  - 경로 구분자 선택(`\` / `/`), 덮어쓰기 모드(덮어쓰기 / `.bak` 백업 후 저장 / 이어쓰기)
  - 단축키: `F5` / `Ctrl+Enter` 스캔, `Ctrl+S` 저장, `Ctrl+O` 폴더 선택, `Esc` 취소/닫기

## 빌드 방법 (Build)

```powershell
cargo test
cargo build --release
```

빌드된 실행 파일은 `target\release\LoRaWCGUI.exe`에 생성됩니다.

## 프로젝트 구조

- `src/main.rs`: 앱 진입점, 윈도우 타이틀·아이콘·드래그 앤 드롭 초기화
- `src/config.rs`: 완전 포터블 단일 `LoRaWCGUI.json` 설정, 프리셋, 커스텀 모델 규칙
- `src/metadata.rs`: `safetensors` 헤더, 사이드카(`.json`/`.civitai.info`/`.txt`), 프리뷰 이미지 탐색
- `src/classifier.rs`: 베이스 모델 자동 분류 및 필터 매칭 로직
- `src/tags.rs`: 무정규식(zero-regex) UTF-8 안전 태그 정제, 캡션 필터, 와일드카드 그룹핑 및 템플릿 포맷터
- `src/scanner.rs`: 파일명 필터, 취소 가능한 병렬 스캔 워커, 내보내기(덮어쓰기/백업/이어쓰기)
- `src/ui/app.rs`: 2-Pane GUI 스튜디오, 인스펙터, 규칙/프리셋 모달, 단축키
- `src/ui/theme.rs`: 다크/라이트 컬러 팔레트 및 Windows 시스템 폰트 설정
- `src/ui/icons.rs`: 절차적 벡터 아이콘 렌더러 (`egui::Painter`)
- `assets/`: 앱 아이콘 (`icon.ico`, `icon.png`)
- `docs/`: README 미리보기 스크린샷 (`preview_dark.png`, `preview_light.png`)
- `build.rs`: Windows 실행 파일 아이콘 및 버전 메타데이터 임베딩

## Credit

**Produced by Chun Jong-Un** (v1.0.0)
