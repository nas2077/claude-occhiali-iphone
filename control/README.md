# RayNeo clean-room firmware

Goal: build a minimal RayNeo iO firmware from scratch, using observed hardware protocols and our own cloud AI/storage path. No stock CFW is used as a base and nothing is flashed yet.

Current verified findings from the stock 1.0.7.15 OTA:

- The OTA contains separate `nuttx_ap`, `nuttx_audio`, `nuttx_bth`, `nuttx_apc1`, and `nuttx_ota` cores, plus VAD/wakeup DSP and `.rnp` apps.
- AP init starts `rnlink`, `rayneo_app`, `rayneo_audio`, `bluetoothd`, `rayneo_rpmsg`, `neck_monitor`, and `navigation`; sysinit also starts `mediad`, `rptun` tunnels for BTH/audio/APC1, and `kvdbd`.
- BTH starts `rexecd`, `rayneo_rpmsg`, `neck_monitor`, and `navigation`; APC1 starts `smf`/logmask; OTA starts `charger_max17335_ota` and `ota_installer` and includes `key.avb`.
- `nuttx_audio.bin` contains SMF audio codecs (LC3/Opus/SBC/AAC/CVSD/MP3), PCM resample/mix, I2S source/sink, and DSP/rptun tunnels.
- BLE service `0000b81d-0000-1000-8000-00805f9b34fb`; RX `7db3e235-3608-41f3-a03c-955fcbd2ea4b`; TX `ea8b70d5-2bd3-49ab-9c31-9c38b2c3c4f9`; paired `ea8b60c5-2bd3-49ab-9c31-9d38b1c5c5f9`.
- RNLink uses AA55 framing with business/CRC checks; the Android APK contains the frame parser and GATT notification flow.

Safety: stock 1.0.8.22 remains installed. No custom flash, downgrade, or recovery claim until the exact base OTA/dump and a proven recovery path exist.

## Private glasses control

`control/src/control.rs` owns the persistent clean-room settings and firmware-control state used by Lens through the desktop relay. Captions, translation, and the 0–60° head-up angle are validated here; head-up limits share the display controller. Firmware checks accept only the recovered read-only RNLink/BLE precheck report. Install requires explicit confirmation, a fresh connected check, sufficient battery, idle/validation/space prechecks, and an audited clean-room candidate. No candidate or settings-write transport exists yet, so changes remain local and installation stays locked without flashing.

The relay invokes the binary as `--control '<json>'` with `GLASSES_CONTROL_STATE` pointing at its private state file. Run `cargo test` for the settings, persistence, failed-check, and OTA-guard coverage.

