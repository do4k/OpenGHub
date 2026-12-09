//! DEVICE_FW_VERSION (0x0003): read-only firmware entity list. Each entity
//! reports a layer (main firmware, bootloader, hardware revision) plus its
//! name, version and build. Ported from Solaar's `Hidpp20.get_firmware`
//! (`lib/logitech_receiver/hidpp20.py`).

use crate::error::Error;
use crate::hidpp::{HidppConn, root};

pub const FEATURE_DEVICE_FW_VERSION: u16 = 0x0003;

const FUNC_GET_ENTITY_COUNT: u8 = 0x00; // -> [entityCount]
const FUNC_GET_FW_INFO: u8 = 0x10; // [entityIndex] -> entity record

/// Guards against a device reporting an implausible entity count.
const MAX_ENTITIES: usize = 8;

/// Which firmware layer an entity describes (the low nibble of its first
/// byte).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FirmwareKind {
    Firmware,
    Bootloader,
    Hardware,
    Other,
}

impl FirmwareKind {
    fn from_level(level: u8) -> Self {
        match level {
            0 => FirmwareKind::Firmware,
            1 => FirmwareKind::Bootloader,
            2 => FirmwareKind::Hardware,
            _ => FirmwareKind::Other,
        }
    }

    /// Human-readable layer name for the UI.
    pub fn label(self) -> &'static str {
        match self {
            FirmwareKind::Firmware => "Firmware",
            FirmwareKind::Bootloader => "Bootloader",
            FirmwareKind::Hardware => "Hardware",
            FirmwareKind::Other => "Other",
        }
    }
}

/// One firmware entity reported by feature 0x0003.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FirmwareInfo {
    pub kind: FirmwareKind,
    /// Three-character firmware identifier (e.g. `RQR`), empty for hardware.
    pub name: String,
    /// e.g. `03.07.B002A`, or a revision number for hardware entities.
    pub version: String,
    /// Optional trailing description (e.g. `Base`), empty for hardware.
    pub extras: Option<String>,
}

impl FirmwareInfo {
    /// A single UI line combining name, version and extras.
    pub fn summary(&self) -> String {
        match self.kind {
            FirmwareKind::Hardware => {
                if self.version.is_empty() {
                    "not reported".to_string()
                } else {
                    format!("revision {}", self.version)
                }
            }
            FirmwareKind::Other => "not reported".to_string(),
            FirmwareKind::Firmware | FirmwareKind::Bootloader => {
                let mut s = if self.name.is_empty() {
                    self.version.clone()
                } else {
                    format!("{} {}", self.name, self.version)
                };
                if let Some(extras) = &self.extras {
                    s.push_str(&format!(" ({extras})"));
                }
                s
            }
        }
    }
}

/// Reads every firmware entity exposed by `device_index`. Returns an empty
/// list when the device doesn't implement DEVICE_FW_VERSION at all; malformed
/// individual entities are skipped rather than failing the whole readout.
pub async fn read_firmware(conn: &HidppConn, device_index: u8) -> Result<Vec<FirmwareInfo>, Error> {
    let Some(feature_index) =
        root::get_feature_index(conn, device_index, FEATURE_DEVICE_FW_VERSION).await?
    else {
        return Ok(Vec::new());
    };

    let count_resp = conn
        .call(device_index, feature_index, FUNC_GET_ENTITY_COUNT, &[])
        .await?;
    let Some(&count) = count_resp.first() else {
        return Ok(Vec::new());
    };

    let mut entities = Vec::new();
    for entity in 0..(count as usize).min(MAX_ENTITIES) {
        let resp = conn
            .call(
                device_index,
                feature_index,
                FUNC_GET_FW_INFO,
                &[entity as u8],
            )
            .await?;
        if resp.is_empty() {
            continue;
        }
        if let Ok(info) = parse_fw_info(&resp)
            && info.kind != FirmwareKind::Other
        {
            entities.push(info);
        }
    }
    Ok(entities)
}

/// Decodes one getFwInfo response. Layout (as decoded by Solaar):
/// `[level, name(3), major, minor, build(2), flags, extras...]`, with the
/// hardware layer reporting a single revision byte instead.
fn parse_fw_info(resp: &[u8]) -> Result<FirmwareInfo, Error> {
    let Some(&first) = resp.first() else {
        return Err(Error::invalid_data("hidpp: empty firmware entity response"));
    };
    let kind = FirmwareKind::from_level(first & 0x0f);
    match kind {
        FirmwareKind::Firmware | FirmwareKind::Bootloader => {
            if resp.len() < 8 {
                return Err(Error::invalid_data(format!(
                    "hidpp: short firmware entity response ({} bytes)",
                    resp.len()
                )));
            }
            let name = ascii_field(&resp[1..4]);
            let major = resp[4];
            let minor = resp[5];
            let build = u16::from_be_bytes([resp[6], resp[7]]);
            let version = if build == 0 {
                format!("{major:02X}.{minor:02X}")
            } else {
                format!("{major:02X}.{minor:02X}.B{build:04X}")
            };
            // Byte 8 is a flags/transport byte; extras start at byte 9 and
            // are only kept when they are printable text (some firmware leaves
            // raw bytes there).
            let extras = if resp.len() > 9 {
                printable_field(&resp[9..])
            } else {
                None
            };
            Ok(FirmwareInfo {
                kind,
                name,
                version,
                extras,
            })
        }
        FirmwareKind::Hardware => Ok(FirmwareInfo {
            kind,
            name: String::new(),
            version: resp.get(1).map(|v| v.to_string()).unwrap_or_default(),
            extras: None,
        }),
        FirmwareKind::Other => Ok(FirmwareInfo {
            kind,
            name: String::new(),
            version: String::new(),
            extras: None,
        }),
    }
}

/// Decodes a fixed-width ASCII field, stopping at the first NUL.
fn ascii_field(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..end]).trim().to_string()
}

/// Like ascii_field, but only returns a value when the bytes are entirely
/// printable ASCII text (firmware extras are sometimes raw capability bytes).
fn printable_field(bytes: &[u8]) -> Option<String> {
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    let field = &bytes[..end];
    if field.len() < 2 || !field.iter().all(|b| (0x20..=0x7e).contains(b)) {
        return None;
    }
    let s = String::from_utf8_lossy(field).trim().to_string();
    (!s.is_empty()).then_some(s)
}

#[cfg(test)]
mod tests {
    use super::{FirmwareKind, parse_fw_info};

    #[test]
    fn decodes_main_firmware_entity() {
        // level 0, "RQR", 03.07, build 0x002a, flags 0, "Base"
        let resp = [
            0x00, b'R', b'Q', b'R', 0x03, 0x07, 0x00, 0x2a, 0x00, b'B', b'a', b's', b'e', 0x00,
        ];
        let fw = parse_fw_info(&resp).unwrap();
        assert_eq!(fw.kind, FirmwareKind::Firmware);
        assert_eq!(fw.name, "RQR");
        assert_eq!(fw.version, "03.07.B002A");
        assert_eq!(fw.extras.as_deref(), Some("Base"));
        assert_eq!(fw.summary(), "RQR 03.07.B002A (Base)");
    }

    #[test]
    fn decodes_bootloader_entity() {
        let resp = [
            0x01, b'B', b'O', b'O', 0x01, 0x02, 0x00, 0x00, 0x00, 0x00, 0x00,
        ];
        let fw = parse_fw_info(&resp).unwrap();
        assert_eq!(fw.kind, FirmwareKind::Bootloader);
        assert_eq!(fw.version, "01.02");
        assert_eq!(fw.extras, None);
        assert_eq!(fw.summary(), "BOO 01.02");
    }

    #[test]
    fn decodes_hardware_revision() {
        let fw = parse_fw_info(&[0x02, 57, 0x00]).unwrap();
        assert_eq!(fw.kind, FirmwareKind::Hardware);
        assert_eq!(fw.version, "57");
        assert_eq!(fw.summary(), "revision 57");
    }

    #[test]
    fn rejects_short_firmware_entity() {
        assert!(parse_fw_info(&[]).is_err());
        assert!(parse_fw_info(&[0x00, b'R', b'Q', b'R']).is_err());
    }

    #[test]
    fn binary_extras_are_discarded() {
        let resp = [
            0x00, b'R', b'Q', b'R', 0x03, 0x07, 0x00, 0x2a, 0x00, 0xff, 0x01, b'J', b'q',
        ];
        let fw = parse_fw_info(&resp).unwrap();
        assert_eq!(fw.extras, None);
        assert_eq!(fw.summary(), "RQR 03.07.B002A");
    }

    #[test]
    fn trims_trailing_spaces_from_name() {
        let resp = [0x00, b'U', b'1', b' ', 0x0c, 0x01, 0x00, 0x00, 0x00];
        let fw = parse_fw_info(&resp).unwrap();
        assert_eq!(fw.name, "U1");
        assert_eq!(fw.summary(), "U1 0C.01");
    }

    #[test]
    fn unknown_level_is_other() {
        let fw = parse_fw_info(&[0x0f]).unwrap();
        assert_eq!(fw.kind, FirmwareKind::Other);
        assert_eq!(fw.summary(), "not reported");
    }
}
