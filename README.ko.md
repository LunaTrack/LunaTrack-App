<img src="static/logo/LunaColoredBg.svg" alt="" width="96">

# LunaTrack

[English](README.md)

LunaTrack은 직접 만들어 헤드셋에 다는 VRChat용 공개 눈·얼굴 트래커입니다. 작은 카메라 세 개가 두 눈과 얼굴 아래쪽을 비추고, 아바타가 그 움직임을 따라 합니다.

이 저장소는 PC 앱입니다. 트래커가 Wi-Fi로 보낸 이미지를 받아 트래킹 모델을 실행하고, 그 결과를 VRCFaceTracking으로 보냅니다. VRCFaceTracking이 이 값을 아바타에 전달합니다. 보드, 펌웨어, 케이스는 별도 저장소에 있으며 아직 공개하지 않았습니다.

> [!IMPORTANT]
> LunaTrack은 설계이지 완성된 제품이 아닙니다. 적외선 LED로 눈을 비추며, 직접 만든 트래커는 누구의 시험이나 인증도 받지 않은 상태입니다. 착용하기 전에 [안전 안내](SAFETY.ko.md)를 읽어 주세요.

## 앱이 하는 일

- 네트워크에서 트래커를 찾아 설정하고 펌웨어를 업데이트합니다.
- 카메라 세 개의 이미지를 보여 주고 크롭, 밝기, 노출을 조절합니다.
- 눈과 얼굴 모델을 CPU나 GPU에서 실행합니다.
- 헤드셋에 보이는 점을 따라가거나 직접 조절해서 시선과 눈꺼풀을 캘리브레이션합니다.
- 결과를 아바타로 미리 보여 주고 OSC로 VRCFaceTracking에 보냅니다.

처음 실행하면 트래커의 Wi-Fi 설정부터 VRCFaceTracking에 값이 도착할 때까지 차례로 안내합니다. 한국어와 영어를 지원합니다.

## 필요한 것

- 트래커와 같은 네트워크에 있는 64비트 Windows PC
- LunaTrack 트래커
- SteamVR: 헤드셋을 쓴 채 카메라를 맞추고 캘리브레이션할 때 필요합니다
- Babble 모듈을 설치한 [VRCFaceTracking](https://docs.vrcft.io/docs/intro/getting-started): [설정 방법](docs/guide/vrcfacetracking.ko.md)
- 트래킹 모델: 앱에 들어 있지 않습니다. [추천 모델과 받는 곳](docs/guide/models.ko.md)

## 빌드하기

아직 다운로드할 수 있는 릴리스가 없어서 직접 빌드해야 합니다. Git 외에 다음이 필요합니다.

- [Tauri가 Windows에서 요구하는 것](https://tauri.app/start/prerequisites/): Microsoft C++ Build Tools와 최근 버전의 Rust (지금까지는 nightly로만 빌드했습니다)
- Node.js 22.12 이상과 [pnpm](https://pnpm.io/installation)
- [Git LFS](https://git-lfs.com/): 미리보기 아바타를 받는 데 씁니다. 없으면 미리보기만 비어 있습니다

```sh
pnpm install
pnpm tauri build
```

설치 파일은 `target/release/bundle/`에 생깁니다. 처음 빌드할 때 ONNX Runtime, DirectML, OpenVR을 약 215MB 다운로드합니다.

## 개발하기

| 명령                                                 | 하는 일                                                                                                      |
| ---------------------------------------------------- | ------------------------------------------------------------------------------------------------------------ |
| `pnpm tauri dev`                                     | 앱을 실행하고, 코드를 바꾸면 다시 빌드합니다.                                                                |
| `pnpm tauri:dev:sim`                                 | 트래커 시뮬레이터와 함께 실행합니다. **설정 > 개발자**에서 개발자 모드를 켜고 시뮬레이터를 시작하세요.       |
| `pnpm dev`                                           | 화면만 `http://localhost:1420`에서 가짜 데이터로 실행합니다. `?mock=first`를 붙이면 첫 실행 화면이 나옵니다. |
| `pnpm check`, `pnpm test`                            | 화면 코드의 타입을 검사하고 테스트합니다.                                                                    |
| `cargo clippy --workspace`, `cargo test --workspace` | Rust 코드를 검사하고 테스트합니다.                                                                           |

| 폴더                               | 내용                                  |
| ---------------------------------- | ------------------------------------- |
| `src/`                             | 화면 (Svelte, TypeScript)             |
| `src-tauri/`                       | 앱 본체 (Rust)                        |
| `crates/protocol`, `crates/client` | 트래커와의 연결                       |
| `crates/codec`                     | 카메라 이미지 디코더                  |
| `crates/tracking`                  | 모델 실행                             |
| `crates/calib`                     | 필터와 캘리브레이션                   |
| `crates/vr`                        | 헤드셋에 보이는 점                    |
| `crates/sim`                       | 트래커 시뮬레이터                     |
| `spec/`                            | 네트워크로 주고받는 데이터의 형식     |
| `docs/`                            | 각 부분이 동작하는 방식과 이유 (영어) |

`docs/`에서는 [frontend.md](docs/frontend.md), [design.md](docs/design.md), [app-backend.md](docs/app-backend.md), [tracking.md](docs/tracking.md), [calibration.md](docs/calibration.md)부터 보면 좋습니다. 코드와 브랜치 규칙은 [AGENTS.md](AGENTS.md)에 있습니다.

## 라이선스

LunaTrack PC 앱은 [Apache License 2.0](LICENSE)을 따릅니다. 앱에 포함된 다른 프로젝트는 **설정 > 정보**에서 볼 수 있고, 모든 라이브러리의 고지는 앱을 설치한 폴더의 `licenses` 폴더에 있습니다.

트래킹 모델은 LunaTrack에 포함되지 않으며, 비상업적 용도만 허용하는 별도의 라이선스를 따릅니다.
