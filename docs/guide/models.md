# Model guide

LunaTrack comes without tracking models. You download them yourself and import them: one for the eyes and one for the face.

## Eyes

| Model                            | Tracks        | Download              |
| -------------------------------- | ------------- | --------------------- |
| **LunaTrack-LEAP** (recommended) | Gaze, eyelids | Not released yet      |
| ETVR LEAP                        | Gaze, eyelids | [pfld-sim.onnx][leap] |

LunaTrack-LEAP is ETVR LEAP, trained further on pictures from LunaTrack's cameras. Until it is released, use ETVR LEAP.

ETVR NEXT is not recommended. The app can import it, but in our test it did not follow the pupils in the pictures of LunaTrack's cameras.

## Face

| Model                                | Tracks                     | Download                              |
| ------------------------------------ | -------------------------- | ------------------------------------- |
| **Babble face 240 px** (recommended) | Mouth, jaw, tongue, cheeks | [faceModel.onnx (240 px)][babble-240] |
| Babble face 224 px (optional)        | Adds a puff of one cheek   | [faceModel.onnx (224 px)][babble-224] |

The 240 px model can't see a puff of only one cheek. If you want that too, import the 224 px model as well and choose it under **Cheek puff model**. Both files have the same name, so rename one of them first.

Babble's newest face model, from 27 December 2026, is not recommended. In our test its values were less steady and more often wrong, it was slower, and it can't see a puff of only one cheek either.

## Import a model

1. Open the link and press the download button at the top right of the file (**Download raw file**).
2. In LunaTrack, open **Settings > Tracking** and press **Import model…** under **Eye tracking** or **Face tracking**.
3. For an eye model, choose **LEAP** as the type. Then choose the file.

The links open the exact versions that LunaTrack was tested with. Newer files from the same projects may work worse, or not at all.

## Licence

The models of EyeTrackVR and Project Babble are under the [Babble Software Distribution License][licence]. In short:

- You may use them for non-commercial purposes only.
- You may not sell them, or use them with hardware or services that cost money.

This is only a summary. What counts is the licence itself.

[leap]: https://github.com/EyeTrackVR/EyeTrackVR/blob/5f30f86a2bee466b18c81ba87415d8a4ec6a33f1/eyetrackapp/assets/models/pfld-sim.onnx
[babble-240]: https://github.com/Project-Babble/Baballonia/blob/afc560c7076974f6ba90b7cd730233f9a1ab4e03/src/Baballonia/faceModel.onnx
[babble-224]: https://github.com/Project-Babble/Baballonia/blob/c51b22b845bb760d47cc5dda2fe27c9b07a19cc7/src/Baballonia/faceModel.onnx
[licence]: https://github.com/Project-Babble/Baballonia/blob/main/LICENSE
