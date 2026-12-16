//! Current pad status as JSON in %APPDATA%\DualSenseEmu\status.json, for status bars (YASB) to read.

use crate::service::{EmuState, PadModel, Transport};
use dualsense_core::state::{AudioState, ChargeState, DualSenseState};
use serde::Serialize;
use std::path::{Path, PathBuf};

pub fn default_path() -> PathBuf {
    let appdata = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_default();
    appdata.join("DualSenseEmu").join("status.json")
}

#[derive(Serialize)]
struct Status {
    state: &'static str,
    transport: &'static str,
    battery: Option<i32>,
    charge: Option<&'static str>,
}

pub fn to_json(state: EmuState, transport: Transport, ds: Option<&DualSenseState>) -> String {
    let status = Status {
        state: match state {
            EmuState::Stopped => "stopped",
            EmuState::Waiting => "waiting",
            EmuState::Running => "running",
            EmuState::Error => "error",
            EmuState::DriverMissing => "drivermissing",
        },
        transport: match transport {
            Transport::None => "none",
            Transport::Usb => "usb",
            Transport::Bluetooth => "bluetooth",
        },
        battery: ds.map(|d| d.battery_percent).filter(|&b| b >= 0),
        charge: ds.map(|d| match d.charge {
            ChargeState::Unknown => "unknown",
            ChargeState::Discharging => "discharging",
            ChargeState::Charging => "charging",
            ChargeState::Full => "full",
        }),
    };
    serde_json::to_string(&status).expect("plain struct serializes")
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StatusExtra {
    pub model: Option<PadModel>,
    pub hidhide_installed: bool,
    pub hidhide_on: bool,
    pub poll_hz: Option<u32>,
    pub connected_since: Option<u64>,
    pub audio: Option<AudioState>,
    pub rumble: bool,
    pub message: Option<String>,
}

#[derive(Serialize)]
struct ExtendedStatus<'a> {
    state: &'static str,
    transport: &'static str,
    battery: Option<i32>,
    charge: Option<&'static str>,
    model: Option<&'static str>,
    hidhide: &'static str,
    poll_hz: Option<u32>,
    connected_since: Option<u64>,
    headphones: Option<bool>,
    mic: Option<bool>,
    mic_muted: Option<bool>,
    rumble: bool,
    message: Option<&'a str>,
}

pub fn to_json_extended(
    state: EmuState,
    transport: Transport,
    ds: Option<&DualSenseState>,
    extra: &StatusExtra,
) -> String {
    let status = ExtendedStatus {
        state: match state {
            EmuState::Stopped => "stopped",
            EmuState::Waiting => "waiting",
            EmuState::Running => "running",
            EmuState::Error => "error",
            EmuState::DriverMissing => "drivermissing",
        },
        transport: match transport {
            Transport::None => "none",
            Transport::Usb => "usb",
            Transport::Bluetooth => "bluetooth",
        },
        battery: ds.map(|d| d.battery_percent).filter(|&b| b >= 0),
        charge: ds.map(|d| match d.charge {
            ChargeState::Unknown => "unknown",
            ChargeState::Discharging => "discharging",
            ChargeState::Charging => "charging",
            ChargeState::Full => "full",
        }),
        model: extra.model.map(|m| match m {
            PadModel::DualSense => "dualsense",
            PadModel::DualSenseEdge => "dualsense_edge",
        }),
        hidhide: match (extra.hidhide_installed, extra.hidhide_on) {
            (false, _) => "missing",
            (true, false) => "off",
            (true, true) => "on",
        },
        poll_hz: extra.poll_hz,
        connected_since: extra.connected_since,
        headphones: extra.audio.map(|a| a.headphones),
        mic: extra.audio.map(|a| a.mic),
        mic_muted: extra.audio.map(|a| a.mic_muted),
        rumble: extra.rumble,
        message: extra
            .message
            .as_deref()
            .map(str::trim)
            .filter(|m| !m.is_empty()),
    };
    serde_json::to_string(&status).expect("plain struct serializes")
}

/// Write via temp file + rename so a reader never sees half a file.
pub fn write(json: &str, path: Option<&Path>) {
    let path = path.map(Path::to_path_buf).unwrap_or_else(default_path);
    let tmp = path.with_extension("json.tmp");
    let result = path
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| std::fs::write(&tmp, json))
        .and_then(|()| std::fs::rename(&tmp, &path));
    // a reader has it open: the next change rewrites it
    drop(result);
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    #[test]
    fn extended_json_populates_telemetry_and_hidhide() {
        let ds = DualSenseState {
            battery_percent: 85,
            charge: ChargeState::Charging,
            ..DualSenseState::new(128, 128, 128, 128, 0, 0, 0)
        };
        let extra = StatusExtra {
            model: Some(PadModel::DualSenseEdge),
            hidhide_installed: true,
            hidhide_on: true,
            poll_hz: Some(250),
            connected_since: Some(1_700_000_000),
            audio: Some(AudioState {
                headphones: true,
                mic: true,
                mic_muted: false,
            }),
            rumble: true,
            message: Some("  Emulating: games see an Xbox 360 pad (Bluetooth) ".into()),
        };
        let v: Value = serde_json::from_str(&to_json_extended(
            EmuState::Running,
            Transport::Bluetooth,
            Some(&ds),
            &extra,
        ))
        .unwrap();
        assert_eq!(v["state"], "running");
        assert_eq!(v["transport"], "bluetooth");
        assert_eq!(v["battery"], 85);
        assert_eq!(v["charge"], "charging");
        assert_eq!(v["model"], "dualsense_edge");
        assert_eq!(v["hidhide"], "on");
        assert_eq!(v["poll_hz"], 250);
        assert_eq!(v["connected_since"], 1_700_000_000);
        assert_eq!(v["headphones"], true);
        assert_eq!(v["mic"], true);
        assert_eq!(v["mic_muted"], false);
        assert_eq!(v["rumble"], true);
        assert_eq!(
            v["message"],
            "Emulating: games see an Xbox 360 pad (Bluetooth)"
        );
    }

    #[test]
    fn extended_json_handles_disconnected_and_missing_hidhide() {
        let extra = StatusExtra {
            hidhide_installed: false,
            hidhide_on: false,
            message: Some("   ".into()),
            ..Default::default()
        };
        let v: Value = serde_json::from_str(&to_json_extended(
            EmuState::Waiting,
            Transport::None,
            None,
            &extra,
        ))
        .unwrap();
        assert_eq!(v["state"], "waiting");
        assert_eq!(v["hidhide"], "missing");
        assert!(v["model"].is_null());
        assert!(v["poll_hz"].is_null());
        assert!(v["connected_since"].is_null());
        assert!(v["headphones"].is_null());
        assert!(v["message"].is_null());
        assert_eq!(v["rumble"], false);
    }
}
