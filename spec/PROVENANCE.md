# Vendored protocol specification

The files under `v2/` are verbatim copies of the shared protocol contract
maintained in the HDL repository (`protocol/v2/`), which remains
the authority. Do not edit them here; change the HDL repository first and
re-vendor.

| File | Source |
| --- | --- |
| `v2/DATA_RECORD.md` | `protocol/v2/DATA_RECORD.md` |
| `v2/golden_vectors.json` | `protocol/v2/golden_vectors.json` |
| `v2/CONTROL_UDP.md` | `protocol/v2/CONTROL_UDP.md` |
| `v2/control_golden_vectors.json` | `protocol/v2/control_golden_vectors.json` |
| `v2/CONFIG_PARAMS.md` | `protocol/v2/CONFIG_PARAMS.md` |

Source commit: `4c75f95` (HDL `feature/connection-lifecycle`): the control v2
amendment of 2026-10-25, the second amendment of 2026-10-27 (`LOG` parts,
stored logs with `LOG_READ` and `LOG_DATA`, the log actions and `TEST_FAULT`)
and the third amendment of 2026-10-31 (connection lifecycle: `DISCONNECT`,
`TAKEOVER`, `IN_USE`, `CONNECTION_ENDING`).
`v2/CONTROL_UDP.md` also carries the clarification of 2026-10-30 about cameras
left out of capture (the `STATUS` camera bytes and `CAMERA_FAULT`), made in the
HDL repository (`8c2eff5`), and the one about `REBOOT_AG32` (`bb6225e`): answered
at once, with `AG32_REBOOTED` once the AG32 is up.

Relative links inside the copied documents that point outside `protocol/v2/`
refer to the HDL repository.

`v2/CONTROL_UDP.md` also carries the fourth amendment of 2026-11-02 (`SAVE` names
what it persists) and the fifth of 2026-11-04 (stored sessions keep a PC name, and
`LIST_SESSIONS` answers in pages; HDL `feature/session-names`).

`v2/CONFIG_PARAMS.md` and `v2/CONTROL_UDP.md` also carry the sixth amendment of
2026-11-07 (turbo mode: `TURBO_ENABLE`, `FPS_TARGET`, `FPS_UNLOCK`, the read-only
`FRAME_RATE`, `FRAME_RATE_MAX` and `READOUT_MODE`, the `VBLANK_ROWS` and
`HBLANK_PIXELS` minimums, the `XCLK_KHZ` default 24,615 and `EVENT`
`CAMERA_TIMING_MARGIN`; HDL `feature/turbo-mode`).

`v2/CONTROL_UDP.md` also carries the seventh amendment of 2026-12-22 (a silent
camera is reconnected within the epoch: `EVENT` `CAMERA_RECONNECT`, and the
reconnecting bit and fault code in the `STATUS` camera bytes; HDL
`feature/camera-reconnect`).

`v2/CONTROL_UDP.md` was copied again on 2026-12-29 from HDL `main` at `71a540f`. It
now also describes the requests refused during a log erase, a `SAVE` that cannot
write the flash, and when the C5 drops or retries data records.
