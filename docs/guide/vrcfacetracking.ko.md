# VRCFaceTracking 설정 방법

LunaTrack은 트래킹 데이터를 VRCFaceTracking으로 보내고, VRCFaceTracking이 VRChat의 아바타에 전달합니다. 그러려면 VRCFaceTracking에 Babble 모듈이 필요합니다.

## 설정하기

1. Steam에서 [VRCFaceTracking](https://store.steampowered.com/app/3329480/VRCFaceTracking/)을 설치하고 실행하세요.
2. **Module Registry**에서 **VRCFT-Babble**을 고르고 **Install**을 누르세요.
3. LunaTrack의 **설정 > 트래킹**에서 **OSC로 트래킹 데이터 전송**을 켜세요.
4. 그 아래에 **Babble 모듈의 눈 트래킹**이 나타나면 **켜기**를 누르고 VRCFaceTracking을 다시 실행하세요.

4단계는 모듈에서 눈이 꺼져 있을 때만 필요합니다. 이 항목은 LunaTrack에서 눈 트래킹 모델을 선택한 뒤에 나타납니다.

## 데이터가 오지 않을 때

- LunaTrack의 **주소**와 **포트**가 모듈의 `BabbleConfig.json`과 같아야 합니다. 초기값은 127.0.0.1:8888입니다.
- 아바타가 얼굴 트래킹을 지원해야 하고, VRChat에서 OSC가 켜져 있어야 합니다. [VRCFaceTracking 문서](https://docs.vrcft.io/docs/intro/getting-started)를 참고하세요.

## 눈만 움직이지 않을 때

먼저 VRCFaceTracking을 다시 실행하세요. 그래도 움직이지 않으면 모듈에서 눈을 직접 켜세요.

1. VRCFaceTracking을 닫으세요.
2. 파일 탐색기의 주소창에 이 주소를 붙여 넣고 Enter를 누르세요.

    ```
    %AppData%\VRCFaceTracking\CustomLibs\360b014b-b57b-450f-8f12-9904618ff370
    ```

3. `BabbleConfig.json`을 메모장으로 여세요. `"IsEyeSupported": false`로 되어 있으면 `"IsEyeSupported": true`로 바꾸고 저장하세요.
4. VRCFaceTracking을 다시 실행하세요.

마지막으로 테스트된 모듈 버전은 4.0.0입니다.
