# Model guide

LunaTrack itself does not include any tracking models. You need one for the eyes and one for the face. LunaTrack downloads LunaTrack-LEAP for you; download the others yourself and import them.

## Eyes

| Model                            | Tracks                               | Download                      |
| -------------------------------- | ------------------------------------ | ----------------------------- |
| **LunaTrack-LEAP** (recommended) | Gaze, eyelids                        | In LunaTrack, see below       |
| ETVR LEAP                        | Gaze, eyelids                        | [pfld-sim.onnx][leap]         |
| ETVR NEXT                        | Gaze, eyelids, eyebrows, eye squeeze | [NEXT_ETVR_122626.onnx][next] |

LunaTrack-LEAP is ETVR LEAP, trained further on pictures from LunaTrack's cameras.

ETVR NEXT is not recommended. The app can import it, but it does not track the pupils accurately in the pictures of LunaTrack's cameras. When you import a NEXT model, choose **NEXT** as the type.

## Face

| Model                                | Tracks                     | Download                              |
| ------------------------------------ | -------------------------- | ------------------------------------- |
| **Babble face 240 px** (recommended) | Mouth, jaw, tongue, cheeks | [faceModel.onnx (240 px)][babble-240] |
| Babble face 224 px (optional)        | Mouth, jaw, tongue, cheeks | [faceModel.onnx (224 px)][babble-224] |

The 240 px model does not detect a puff of only one cheek well, but overall it shows expressions better than the 224 px model. If you need that puff, import the 224 px model as well and choose it under **Cheek puff model**. This takes slightly more of the PC's resources. Both files have the same name, so rename one of them first to tell them apart.

Babble's newest face model, released on 27 December 2026, is not recommended. It still does not detect a puff of only one cheek, and it tracks less accurately in the pictures of LunaTrack's cameras.

## Download LunaTrack-LEAP

Open **Settings > Tracking** and press **Download** under **Eye tracking**. LunaTrack then uses the model right away. This needs an internet connection, which the tracker's own Wi-Fi does not have.

When a newer version comes out, LunaTrack offers it in the same place. You can also get the file from the [release page][lunatrack-leap] and import it.

## Import a model

1. Open the link and press the download button at the top right of the file (**Download raw file**).
2. In LunaTrack, open **Settings > Tracking** and press **Import model…** under **Eye tracking** or **Face tracking**.
3. For an eye model, choose **LEAP** as the type. Then choose the file.

The links open the versions that were last checked with LunaTrack. Newer files from the same projects may work worse, or not at all.

## Licence

LunaTrack-LEAP and the models of EyeTrackVR and Project Babble are under the [Babble Software Distribution License][licence]. In short:

- You may use them for non-commercial purposes only.
- You may not sell them, or use them with hardware or services that cost money.

This is only a summary. What counts is the licence itself.

[lunatrack-leap]: https://github.com/LunaTrack/LunaTrack-LEAP/releases/latest
[leap]: https://github.com/EyeTrackVR/EyeTrackVR/blob/5f30f86a2bee466b18c81ba87415d8a4ec6a33f1/eyetrackapp/assets/models/pfld-sim.onnx
[next]: https://github.com/EyeTrackVR/EyeTrackVR/blob/6e4ee983c34940592a9546dfd9250fdb379c9967/eyetrackapp/assets/models/NEXT_ETVR_122626.onnx
[babble-240]: https://github.com/Project-Babble/Baballonia/blob/afc560c7076974f6ba90b7cd730233f9a1ab4e03/src/Baballonia/faceModel.onnx
[babble-224]: https://github.com/Project-Babble/Baballonia/blob/c51b22b845bb760d47cc5dda2fe27c9b07a19cc7/src/Baballonia/faceModel.onnx
[licence]: https://github.com/Project-Babble/Baballonia/blob/main/LICENSE
