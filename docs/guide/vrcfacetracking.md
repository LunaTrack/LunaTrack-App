# VRCFaceTracking setup

LunaTrack sends its tracking values to VRCFaceTracking, which passes them on to your avatar in VRChat. For that, VRCFaceTracking needs the Babble module.

## Set it up

1. Install [VRCFaceTracking](https://store.steampowered.com/app/3329480/VRCFaceTracking/) from Steam and start it.
2. Open **Module Registry**, choose **VRCFT-Babble** and press **Install**.
3. Turn on the eyes in the module, as described below.
4. In LunaTrack, turn on **Send tracking data** under **Settings > Tracking**.

## Turn on the eyes

The module takes only the face at first.

1. Close VRCFaceTracking.
2. Paste this address into the address bar of File Explorer and press Enter:

    ```
    %AppData%\VRCFaceTracking\CustomLibs\360b014b-b57b-450f-8f12-9904618ff370
    ```

3. Open `BabbleConfig.json` with Notepad, change `"IsEyeSupported": false` to `"IsEyeSupported": true`, and save.
4. Start VRCFaceTracking again.

## If nothing arrives

- **Host** and **Port** in LunaTrack must be the same as in `BabbleConfig.json`. Both start with 127.0.0.1 and 8888.
- Your avatar has to support face tracking, and OSC has to be on in VRChat. See the [VRCFaceTracking documentation](https://docs.vrcft.io/docs/intro/getting-started).

Tested with version 4.0.0 of the module.
