# Onboarding: tutorial, first run, model guide, notices

## Why

The app assumes someone who already knows the order of things: put the tracker on the Wi-Fi, pair it, set up the
cameras, import models, calibrate, and send the values to VRCFaceTracking. A new user has nothing to follow, and the
"guide" the model settings mention doesn't exist. The safety notice, the model guide and the third-party notices that
[`real-tracking/PLAN.md`](../real-tracking/PLAN.md) put off belong to the same first hour, so they are done here.

At the end a new user reads the safety notice, follows the tutorial and sees values arrive in VRCFaceTracking, and every
licence of what ships can be read in the app.

## Decisions

- **Setting up the device** (power, Wi-Fi from a phone) is a full-window guide to read, since it happens away from the app.
- **Everything after it** is a small window in a corner that lists the steps, and bubbles on the real pages. The window
  can be minimized, and moves to another corner when it covers what the step needs.
- The tutorial can be stopped at any time, after one question, and started again in Settings > General.
- **The device key** is on the tracker's label; reading it from the USB console is a folded hint for people who flash
  their own.
- **Adjusting the cameras and calibrating need SteamVR.** The step offers to start it when it isn't running, and tells
  the user to install it from Steam when it is missing. Both steps can be skipped, and the app says how to come back.
- The IR LED brightness can also be set in the crop popup, since nothing shows there before the LED is on.
- Guides are Markdown files in this repository that the app shows as they are.
- The model guide stays short until the fine-tuned eye model is published, and is written out then.
- There are no terms of use. The safety notice claims no compliance with a standard.
- A PC that already has a paired device sees the safety notice, but the tutorial doesn't start by itself.
- Bubbles never block the real controls, and the tutorial changes page only when the user presses a button.

## Milestones

Branch `feature/onboarding`. Each milestone stops for a look at the UI.

**O1: steps and window.** `tutorial`, `tutorialStep` and `tutorialMarks` in the UI settings, so the tutorial goes on after
a restart; the steps with what finishes them (`src/lib/tutorial/steps.ts`), the placement (`placement.ts`), the store
(`state/tutorial.svelte.ts`), the window, the question before stopping, and the row in Settings > General.

**O2: device setup.** The full-window guide: power, the status LED, joining the tracker's own Wi-Fi from a phone, the
setup page, and a last page that watches for the device on the network. The tutorial starts with it, Back on the first
step returns to it, and the Devices page offers it while no device is found. `?mock=first` starts without a device and
finds one on the first search.

**O3: bubbles.** Targets on the real pages, the SteamVR check, the LED brightness in the crop popup, and a `?mock=first`
scenario that starts like a new PC.

| Step | Page | Leads to | Finished when |
|---|---|---|---|
| Connect | Devices | the device, Pair, the key | connected |
| Capture | Tracking | Start | capture runs and pictures arrive |
| Cameras | Tracking | SteamVR, Crop, then in the popup the LED, the flips, the crop and Save | the user says so |
| Models | Settings > Tracking | Import | the eye model runs |
| Calibrate | Calibration | SteamVR, Auto calibrate for the gaze, then the eyelids | both worked, or the user says so |
| Output | Settings > Tracking | the output switch; the module and its eye setting | values go out |
| Finish | | the skipped steps, and where to start again | |

**O4: first run.** Language, a short welcome and the safety notice with **I understand**, stored with the notice's version
so a new version shows again. `SAFETY.md` in the root, in English and Korean.

**O5: model guide.** `docs/guide/models.md` in both languages: the types that work, where to get them, their licences, how
to import them, and the VRCFaceTracking module. Opened from the model settings and the tutorial.

**O6: notices and About.** The licences of everything that ships, collected by a script that fails on a licence not yet
accepted; Settings > About with the version, the project licence, the safety notice, the guide and the notices;
`LICENSE` (Apache-2.0).

**O7: docs.** `frontend.md`, `design.md`, `app-backend.md` and the plans that mention this work.

## Later

- The model guide written out once the fine-tuned eye model is public: which to choose, tested versions with their
  hashes, and pictures of good crops.
- Links to the safety notice from the other parts of the project once they are public.
