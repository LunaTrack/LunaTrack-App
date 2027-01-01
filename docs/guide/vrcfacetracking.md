# VRCFaceTracking setup

LunaTrack sends its tracking values to VRCFaceTracking, which passes them on to your avatar in VRChat. For that, VRCFaceTracking needs the Babble module.

## Set it up

1. Install [VRCFaceTracking](https://store.steampowered.com/app/3329480/VRCFaceTracking/) from Steam and start it.
2. Open **Module Registry**, choose **VRCFT-Babble** and press **Install**.
3. In LunaTrack, turn on **Send tracking data** under **Settings > Tracking**.
4. If **Eyes in the Babble module** appears below it, press **Turn on** and restart VRCFaceTracking.

Step 4 is only needed when the module leaves out the eyes. The setting appears once an eye tracking model is chosen in LunaTrack.

## If nothing arrives

- **Host** and **Port** in LunaTrack must be the same as in the module's `BabbleConfig.json`. They start as 127.0.0.1:8888.
- Your avatar has to support face tracking, and OSC has to be on in VRChat. See the [VRCFaceTracking documentation](https://docs.vrcft.io/docs/intro/getting-started).

## If only the eyes don't move

Restart VRCFaceTracking first. If that doesn't help, turn on the eyes in the module yourself:

1. Close VRCFaceTracking.
2. Paste this address into the address bar of File Explorer and press Enter:

    ```
    %AppData%\VRCFaceTracking\CustomLibs\360b014b-b57b-450f-8f12-9904618ff370
    ```

3. Open `BabbleConfig.json` with Notepad. If it says `"IsEyeSupported": false`, change that to `"IsEyeSupported": true` and save.
4. Start VRCFaceTracking again.

The module was last tested in version 4.0.0.
