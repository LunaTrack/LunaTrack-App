# Onboarding: tutorial, first run, model guide, notices

## Why

The app assumes someone who already knows the order of things: put the tracker on the Wi-Fi, pair it, set up the
cameras, import models, calibrate, and send the values to VRCFaceTracking. A new user has nothing to follow, and the
"guide" the model settings mention doesn't exist. The safety notice, the model guide and the third-party notices that
[`real-tracking/PLAN.md`](../real-tracking/PLAN.md) put off belong to the same first hour, so they are done here.

At the end a new user reads the safety notice, follows the tutorial and sees values arrive in VRCFaceTracking, and the
licences of what ships come with the app.

## Decisions

- **Setting up the device** (power, Wi-Fi from a phone) is a full-window guide to read, since it happens away from the app.
- **Everything after it** happens on the real pages: large words on the darkened page say what to do, with an arrow to it and
  a pointer that shows the movement. A row of icons at the bottom of the window shows the steps, and each step opens with a
  screen that names it and says in one line what it is for.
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
- The highlight blocks the rest of the page, but can be turned off at any time. A finished step shows its check and then
  opens the next one by itself, but the page changes only when the user presses a button.

## Milestones

Branch `feature/onboarding`. Each milestone stops for a look at the UI.

**O1: steps and window.** `tutorial`, `tutorialStep` and `tutorialMarks` in the UI settings, so the tutorial goes on after
a restart; the steps with what finishes them (`src/lib/tutorial/steps.ts`), the store (`state/tutorial.svelte.ts`), the
question before stopping, and the row in Settings > General. It listed the steps in a small window in a corner, which O3
replaced.

**O2: device setup.** The full-window guide: power, the status LED, joining the tracker's own Wi-Fi from a phone, the
setup page, and a last page that watches for the device on the network. The tutorial starts with it, Back on the first
step returns to it, and the Devices page offers it while no device is found. `?mock=first` starts without a device and
finds one on the first search.

**O3: highlight.** The page is darkened around what to do next, with a dashed line around it, and large words on the dark
say it in a short title. The dark part takes no presses, so what an instruction needs besides its target stays lit too, such
as the pictures while the LED is adjusted. **Highlight off** (or Escape, outside a dialog) gives the whole page back until
the next step, and the row of icons turns it on again.

- Each step lists its instructions (`steps.ts`), and `bubbles.ts` picks the first whose target is on screen and still has
  to be used. Elements register with `{@attach tourTarget('...')}` (`targets.ts`).
- `TourHighlight.svelte` draws the veil, the line, the words and the arrow. The geometry is in `spotlight.ts`: the words go
  near their target but, while there is room, not over anything lit, and the arrow gets as long as that takes. In a low window
  an instruction may light less instead (`litLess`): the LED and the box keep the example and the live picture beside it, and
  Save keeps the stage; the camera settings keep the left eye's picture. Only where that does not help either do the words lie
  on something lit, with a dark ground.
- The veil stays from one instruction to the next and under the screens in between, so the page never flashes up. Behind the
  words the page is blurred instead of shaded, which fits light palettes as well as dark ones. The blur grows in layers towards
  the words, so it has no visible edge, and stays off what is lit.
- `PointerDemo.svelte` shows the press, the slide or the drag on the target. It has none where the user only has to look,
  and none with reduced motion.
- `StepRow.svelte` is the row of icons. The current one unfolds with its name and how far it is; pressing another one shows
  what that step is about, and offers to go there. Pages, dialogs and toasts end above the row (`--tour-room`).
- `StepScreen.svelte` is the screen that opens a step. It also asks before the tutorial is stopped, names the skipped steps at
  the end, and checks SteamVR: until that is connected, the step can only be passed over.
- The crop popup also has the LED brightness. On its last instruction the user may use the whole popup (**Edit more**), and
  from the second camera on at any time (**Skip the details**).
- The crop popup is learned in three instructions: the LED, the box, Save. The box is judged by an example beside the live
  picture. The flips are not among them, since a tracker put together as designed needs none.
- After the last camera the settings panel turns to the left eye, only to say that the settings are at their defaults and can be
  fine-tuned there. Next goes on without a change. The default values themselves are still to be chosen.
- The app cannot see whether the cameras were adjusted before, so that step also offers **Already set up**, which marks it done.

Finishing the setup guide goes on with the steps, also when it was opened from the Devices page, unless the tutorial has
been finished before.

In the browser, `?mock=first` starts like a new PC (no device, LEDs off, SteamVR not running) and `?mock=first-novr` has no
SteamVR at all.

| Step | Page | Leads to | Finished when |
|---|---|---|---|
| Connect | Devices | the device, Pair, the key | connected |
| Capture | Tracking | Start | capture runs and pictures arrive |
| Cameras | Tracking | SteamVR, Crop, then in the popup the LED, the flips, the crop and Save; then the settings panel at the left eye | the crop of all three is saved, and the user goes on from the settings |
| Models | Settings > Tracking | Import | the eye model runs, and the face model too or the user goes on |
| Calibrate | Calibration | SteamVR, Auto calibrate for the gaze, then the eyelids | both worked |
| Output | Settings > Tracking | the output switch; the module and its eye setting | the switch is on, since nothing goes out without a model |
| Finish | | the skipped steps, and where to start again | |

**O4: first run.** `FirstRun.svelte` covers the app until the user has confirmed the safety notice. `firstRun.svelte.ts` knows
which screen shows.

- A new PC (no paired tracker, tutorial never started) is welcomed first, in the language of the PC if the app has it. The
  language can be changed right there. Confirming the notice goes on to the setup guide.
- Any other PC sees the notice alone, and confirming it opens the app.
- The notice is three pictures with a line or two each: the infrared LED near the eye, when to stop, and what not to change.
  **Read the full notice** opens `SAFETY.md` (`SAFETY.ko.md` in Korean) from the root of the repository in a dialog.
- The confirmed version is stored in `safetyNotice`. Raising `SAFETY_NOTICE_VERSION` in `guides.ts` shows the notice again.

In the browser, `?mock=first` starts with the welcome and `?mock=notice` is a PC in use that has not confirmed the notice.

**O5: guides.** Two short documents in `docs/guide/`, in English and Korean, which the app shows as they are (`guides.ts`,
`GuideDialog.svelte`).

- `models.md`: the models that work, what each tracks, where to get it, how to import it, and its licence in short. The links
  name a commit, so they open the versions the app was tested with. Both projects replace their files often, and a newer one
  may not work.
- `vrcfacetracking.md`: installing the module and turning on the eyes in it.
- `GuideButton.svelte` opens them from Settings > Tracking, the import dialog and the tutorial's screens. While the tutorial
  points at an import button, the one beside it stays usable.
- Links open in the user's browser (`links.ts`, `tauri-plugin-opener`). The capability lists the few addresses that are
  allowed, and a test checks every link in the guides against it.

**O6: notices and About.** The licences of what others made, and the project's own.

- The app only lists what is in it as a file or as a library of its own: the bundled DLLs, the WebView2 loader, the Rust
  standard library, the fonts, the palettes and the preview avatar (`included-files.json`, `NoticesDialog.svelte`). Their
  licence texts are in `static/licenses/` and beside the fonts. A test compares those of the DLLs with what the build fetched.
- The crates and JavaScript packages are part of what is installed, so their licences have to come with it. `pnpm notices`
  (`scripts/gen_notices.mjs`) writes them to `src-tauri/runtime/licenses/THIRD-PARTY-NOTICES.txt`, and the installer puts that
  folder beside the app. `pnpm tauri build` runs it first, so the file is not committed and needs no update by hand.
- Of a choice such as "MIT OR Apache-2.0" the file uses Apache-2.0, whose text is the same for everyone. For MIT it has the
  terms once and each package's line of copyright. That brings it from 705 KB to 122 KB.
- The script stops on a licence that is not on its list and on a package without a licence text, so that a person looks at
  both. Texts that a package leaves out are in `scripts/notices/`.
- Settings > About (`AboutSection.svelte`) shows the version, the three guides, the project's licence and the list above.
- `LICENSE` is Apache-2.0 for "LunaTrack contributors", also in `package.json` and every crate.

**O7: docs.** `frontend.md` (section 6), `design.md` (section 8), `app-backend.md` (sections 11.4, 11.5 and 11.8) and the
plans that mention this work. `README.md` and `README.ko.md` say what LunaTrack is, what it needs, how to build it and where to
read on; they replace the one of the Tauri template.

## Later

- How to modify the eye LED circuit, published with the board. `SAFETY.md` warns not to wear a board built exactly from the
  schematic, and its calculation only applies to modified ones.
- The default values of the camera settings.
- The model guide written out once the fine-tuned eye model is public: which to choose, tested versions with their
  hashes, and pictures of good crops.
- Links to the safety notice from the other parts of the project once they are public.
