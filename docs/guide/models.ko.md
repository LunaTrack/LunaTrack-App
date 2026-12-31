# 모델 가이드

LunaTrack 자체에는 트래킹 모델이 포함되어 있지 않습니다. 눈 모델과 얼굴 모델이 하나씩 필요합니다. LunaTrack-LEAP은 앱에서 바로 다운로드할 수 있고, 다른 모델은 직접 다운로드해 불러오세요.

## 눈

| 모델                      | 트래킹하는 것                 | 다운로드                      |
| ------------------------- | ----------------------------- | ----------------------------- |
| **LunaTrack-LEAP** (추천) | 시선, 눈꺼풀                  | LunaTrack에서 (아래 참고)     |
| ETVR LEAP                 | 시선, 눈꺼풀                  | [pfld-sim.onnx][leap]         |
| ETVR NEXT                 | 시선, 눈꺼풀, 눈썹, 눈 찡그림 | [NEXT_ETVR_122626.onnx][next] |

LunaTrack-LEAP은 ETVR LEAP을 LunaTrack 카메라의 이미지로 더 학습시킨 모델입니다.

ETVR NEXT는 추천하지 않습니다. 앱에서 불러올 수는 있지만, LunaTrack 카메라의 이미지에서는 눈동자를 정확히 추적하지 못합니다. NEXT 모델은 불러올 때 모델 유형에서 NEXT를 골라주세요.

## 얼굴

| 모델                         | 트래킹하는 것  | 다운로드                             |
| ---------------------------- | -------------- | ------------------------------------ |
| **Babble face 240px** (추천) | 입, 턱, 혀, 볼 | [faceModel.onnx (240px)][babble-240] |
| Babble face 224px (선택)     | 입, 턱, 혀, 볼 | [faceModel.onnx (224px)][babble-224] |

240px 모델은 한쪽 볼만 부풀리는 것을 잘 감지하지 못하지만, 전체적인 표정은 224px 모델보다 잘 표현합니다. 필요하면 224px 모델도 불러와 **볼 부풀리기 모델**에서 선택하세요. 약간의 리소스를 더 필요로 합니다. 두 파일의 이름이 같으니 구분할 수 있게 하나는 먼저 이름을 바꾸세요.

2026년 12월 27일에 출시된 Babble의 최신 얼굴 모델은 추천하지 않습니다. 한쪽 볼 부풀리기는 여전히 감지하지 못하며, LunaTrack 카메라의 이미지에서는 추적 정확도가 더 떨어집니다.

## LunaTrack-LEAP 다운로드

**설정 > 트래킹**에서 **눈 트래킹**의 **다운로드**를 누르세요. 다운로드가 끝나면 바로 이 모델로 눈을 트래킹합니다. 인터넷 연결이 필요하며, 트래커의 자체 Wi-Fi에서는 인터넷을 사용할 수 없습니다.

새 버전이 나오면 같은 곳에서 다운로드할 수 있습니다. [릴리스 페이지][lunatrack-leap]에서 파일을 받아 불러와도 됩니다.

## 모델 불러오기

1. 링크를 열고 파일 오른쪽 상단의 다운로드 버튼(**Download raw file**)을 누르세요.
2. LunaTrack의 **설정 > 트래킹**에서 **눈 트래킹** 또는 **얼굴 트래킹**의 **모델 불러오기**를 누르세요.
3. 눈 모델은 유형에서 **LEAP**을 고르세요. 그다음 파일을 선택하세요.

첨부된 링크는 LunaTrack에서 마지막으로 검증된 버전을 엽니다. 같은 프로젝트의 더 새로운 파일은 성능이 떨어지거나 작동하지 않을 수 있습니다.

## 라이선스

LunaTrack-LEAP과 EyeTrackVR, Project Babble의 모델은 [Babble Software Distribution License][licence]를 따릅니다. 간단히 말하면 다음과 같습니다.

- 비상업적인 용도로만 사용할 수 있습니다.
- 모델을 판매하거나, 돈을 받는 하드웨어나 서비스와 함께 사용할 수 없습니다.

이 내용은 요약일 뿐이며, 라이선스 원문이 우선합니다.

[lunatrack-leap]: https://github.com/LunaTrack/LunaTrack-LEAP/releases/latest
[leap]: https://github.com/EyeTrackVR/EyeTrackVR/blob/5f30f86a2bee466b18c81ba87415d8a4ec6a33f1/eyetrackapp/assets/models/pfld-sim.onnx
[next]: https://github.com/EyeTrackVR/EyeTrackVR/blob/6e4ee983c34940592a9546dfd9250fdb379c9967/eyetrackapp/assets/models/NEXT_ETVR_122626.onnx
[babble-240]: https://github.com/Project-Babble/Baballonia/blob/afc560c7076974f6ba90b7cd730233f9a1ab4e03/src/Baballonia/faceModel.onnx
[babble-224]: https://github.com/Project-Babble/Baballonia/blob/c51b22b845bb760d47cc5dda2fe27c9b07a19cc7/src/Baballonia/faceModel.onnx
[licence]: https://github.com/Project-Babble/Baballonia/blob/main/LICENSE
