# Safety notice

LunaTrack is a DIY tracker. It is not a finished product and not a medical device, and nobody has formally tested or certified it. Please read this before you wear it.

## Infrared LEDs close to your eyes

- The tracker lights up your eyes and your face with **infrared LEDs** so that its cameras can see them.
- **You cannot see this light**, so you also cannot see how bright it is, and your eyes do not turn away from it by themselves.
- Set the LEDs only as bright as the cameras need for a clear picture. A picture that is washed out has too much light.

## When to stop

Take off the headset at once and switch the tracker off, or unplug it, if

- the tracker, its cable or the headset gets **too hot**,
- your eyes **hurt, burn, water or feel dry** in a way that is not normal for you,
- you see **spots or anything else that was not there before**, or
- something **smells burnt**.

Do not go on until you have found the cause. See a doctor if your eyes do not feel normal again soon.

### Good to know

- It is normal for the tracker to feel slightly warm while it runs. If it gets too hot, switch it off at once.
- During the automatic gaze calibration you look at the edges of the view, which can tire your eyes and make them water. If your eyes hurt, give them enough rest.

## What not to change

- Do not fit other LEDs or more of them, and apart from the modification below, do not change other parts in their circuit. The brightness is only right for the parts of the published design.
- Do not raise or remove the limit that the firmware sets for the LED brightness (`LED_DUTY`).
- Do not use a tracker whose board or LEDs are damaged. A fault can make the LEDs brighter than they should be.

## Do not wear an unmodified board

- **If your board was built exactly from the schematic, do not wear it before its eye LED circuit is modified.** While the LEDs run below full brightness, short pulses of far more current than intended can flow through them.
- If Q3 and Q4 (BSS138K), the switches of the eye LEDs, are still on the board, it has not been modified.
- The modification is only complete with about 1.2 kΩ (two 620 Ω resistors in series) in the LED wire of each eye camera board. The README of the hardware repository (LunaTrack-HDL) describes it.

### Please note

This document does not say that LunaTrack meets any safety standard. It also takes away none of the rights that the project's licence gives you.

<br/>

# Details

This is a calculation of whether the infrared LEDs for eye tracking stay within the **limits of the exempt group** in the international standard for photobiological safety (IEC 62471, based on the ICNIRP guidelines).

- **It only applies to boards with a modified eye LED circuit.** It is not valid for a board built exactly from the schematic.
- In normal operation the LEDs stay within the limits **even at full brightness (100% PWM) and with no time limit**.
- At the firmware's default limit (50% at most), the values are half of those below.
- The values are calculated, not measured. The calculation uses worst-case values.

| Hazard                                                | Limit                | Normal wear                                    | Eye as close as it gets to the edge of the lens |
| ----------------------------------------------------- | -------------------- | ---------------------------------------------- | ----------------------------------------------- |
| Infrared irradiance at the cornea and lens of the eye | 100 W/m² (10 mW/cm²) | at most 33.6 W/m² (realistic: about 3.8 to 17) | at most 56.7 W/m² (realistic: about 6.5 to 28)  |
| Thermal damage to the retina, nearest LED             | 51.8 W/m² (weighted) | at most 6.1 W/m²                               | at most 14.2 W/m²                               |

- "At most" is an upper bound that assumes the highest brightness that is physically possible.
- "Realistic" is a range. It goes from the minimum intensity that a distributor (DigiKey) lists for this LED to the highest typical intensity of similar LEDs.

## Limits used

IEC 62471 is the international standard for judging the risk of lamps and LEDs to the eyes and skin. Its exposure limits come from the guidelines of the ICNIRP (International Commission on Non-Ionizing Radiation Protection). Two of them apply to an 850 nm infrared LED.

**1. Infrared hazard to the cornea and lens of the eye (780 to 3000 nm)**

- This is about how much light reaches the cornea (irradiance). Long exposure is linked to cataracts, which cloud the lens of the eye.
- For exposures of more than 1000 seconds, the limit is **100 W/m²** (= 10 mW/cm²). It stays the same however long you wear the tracker in a day.
- For exposures of up to 1000 seconds, it is `18000 × t^(-0.75) W/m²`: the shorter the exposure, the higher the limit.

**2. Thermal hazard to the retina (780 to 1400 nm, weak visual stimulus)**

- This is about whether heat damages the spot on the retina where the eye focuses the LED.
- Infrared light does not dazzle, so the eye does not turn away from it. That is why the stricter limit for a "weak visual stimulus" is used.
- As radiance, the limit is 6000/α W/m²·sr. α is the angle that the light source takes up in the view, and at least 0.011 rad is used for it.
- For a source as small as an LED, this can be turned into an irradiance limit per LED.
    - `6000 × π × 0.011 / 4 = 51.8 W/m²`
    - It applies to irradiance that is weighted by wavelength (about 0.5 at 850 nm; this calculation uses 0.55).
- Each LED forms its image at a different place on the retina, so this hazard is judged for one LED at a time.

The hazards of ultraviolet and blue light do not apply. This LED gives off no light below about 770 nm.

## Values used

| Item                          | Value                                                                      | Notes                                                                                                    |
| ----------------------------- | -------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------- |
| LEDs                          | Four 850 nm infrared LEDs per eye                                          | Half as bright as straight ahead at ±60° (2θ½ = 120°)                                                    |
| LED current                   | At most 11.0 mA                                                            | Designed for 10 mA; every part tolerance is added in the unfavourable direction. Measured: about 10.0 mA |
| Brightness                    | 100% PWM, always on                                                        | As if the firmware had no limit                                                                          |
| Intensity per LED (bound)     | 5.5 mW/sr                                                                  | See below                                                                                                |
| Intensity per LED (realistic) | 0.63 to 2.8 mW/sr                                                          | See below                                                                                                |
| Position of the LEDs          | Around the lens, 25.4 mm from its centre, tilted by 45° towards the centre | From the design file of the adapter                                                                      |
| Position of the eye           | At least 10 mm from the face of the ring on the lens side                  | Assumed, not measured. EyeTrackVR assumes 15 mm                                                          |

**How the intensity was chosen.**

- **The maximum in the manufacturer's datasheet (10 mW/sr at 20 mA) is physically impossible**, so it is not used as it is.
- The upper bound comes from physics instead. One photon at 850 nm has an energy of 1.46 eV, so however efficient the LED is, the power of its light cannot exceed `1.46 V × (current)`.
- The light of this LED is strongest straight ahead and weaker to the sides, down to half at ±60° (close to a Lambertian pattern). With this pattern, the intensity straight ahead cannot exceed about 5.2 mW/sr at 11 mA.
- **The calculation uses 5.5 mW/sr, which is slightly more.** The real LED is probably weaker.

**The realistic range.**

- **Minimum: 0.63 mW/sr.** This is the intensity that a distributor (DigiKey) lists for this LED (2 mW/sr at 35 mA), scaled to 11 mA. The distributor lists it as a **minimum**, so a real LED can be brighter.
- **Maximum: 2.8 mW/sr.** This is the highest of the typical intensities of other wide-angle LEDs with the same size and wavelength (1 to 5 mW/sr at 20 mA), scaled to 11 mA.

## Irradiance at the cornea

One LED at a distance d from the cornea gives it an irradiance of `E = I / d²`, where I is the intensity of the LED. The values of all four LEDs are added up.

- Every LED is assumed to shine straight at the cornea. In reality the light arrives at an angle and is weaker.
- The cornea was moved from 5 to 30 mm away from the face of the lens ring, and from 0 to 15 mm sideways from the centre of the lens, to find the highest value.

**Example.** If the cornea is 10 mm in front of the centre of the lens, it is about 27 mm away from each of the four LEDs:

`E = 4 × 5.5 mW/sr ÷ (2.7 cm)² ≈ 3.0 mW/cm² = 30 W/m²`

| Sideways from the centre of the lens | 10 mm from the ring | 15 mm | 20 mm | 25 mm |
| ------------------------------------ | ------------------- | ----- | ----- | ----- |
| 0 mm                                 | 30.5                | 26.3  | 22.0  | 18.1  |
| 5 mm                                 | 33.6                | 28.4  | 23.3  | 18.9  |
| 10 mm                                | 41.6                | 32.6  | 25.3  | 19.8  |
| 15 mm                                | 56.7                | 39.4  | 28.1  | 20.9  |

- The values are in W/m² for the upper bound, and the limit is 100 W/m².
- With the realistic intensity, they are about 1/9 to 1/2 of that.

## Thermal hazard to the retina

The irradiance from the nearest LED is multiplied by the wavelength weight of 0.55 and compared with 51.8 W/m².

| Case                                | Distance to the nearest LED | Weighted irradiance | Share of the limit |
| ----------------------------------- | --------------------------- | ------------------- | ------------------ |
| Cornea at the centre of the lens    | 25.4 mm                     | 4.7 W/m²            | about 1/11         |
| Normal wear (up to 5 mm sideways)   | 22.3 mm                     | 6.1 W/m²            | about 1/8          |
| 15 mm sideways, 10 mm from the ring | 14.6 mm                     | 14.2 W/m²           | about 1/4          |

## What it would take to reach the limits

With the upper bound of the intensity, the cornea would have to come **closer than 10.9 mm** to an LED to reach its limit. For the retina it is 7.7 mm.

- With the eye where it is assumed to be (at least 10 mm from the ring, up to 15 mm sideways), even the nearest LED is at least 14.6 mm away from the cornea. This distance was not measured.
- With the realistic intensity, the distance for the cornea shrinks to about 3 to 7 mm.
- The calculation does not hold if you take the adapter out of the headset and bring the LEDs right in front of your eye.

## Exceptions

- **Faults.** The values above hold while the LED current is controlled as it should be. If the board or the wiring is damaged, the current can be higher than designed. **If anything under "When to stop" happens, stop at once.**
- **Changes to the design.** The calculation has to be done again for other LEDs, more LEDs, an added lens or reflector, or LEDs in another place, as with an adapter for another headset. **Do not change the hardware on your own unless you are an expert.**
- **LEDs for face tracking.** They light up the lower half of the face, and the body of the headset blocks their light on the way to the eyes. That is why they were not calculated. **Never look into the LEDs of the face tracker from close up.**
- **Sensitive users.** The limits are made to protect the general public. An eye without its lens (aphakia), and **eye conditions or medication** that make you sensitive to light, **are not considered. If this applies to you, ask a doctor before you use the tracker.**
- **ICNIRP guidelines of 2013.** This calculation uses the values of IEC 62471:2006. The guidelines revised in 2013 calculate the limit for the retina in another way. There is probably a margin with them too, but they were not checked against the original text and are not part of this calculation.

## References

- IEC 62471:2006 / CIE S 009:2002, _Photobiological safety of lamps and lamp systems_
- ICNIRP, _Guidelines on limits of exposure to incoherent visible and infrared radiation_ (Health Physics, 2013)
- Datasheet of the XINGLIGHT XL-3216HIRC-850, and the specifications listed by a distributor (DigiKey)
