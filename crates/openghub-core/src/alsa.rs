//! Minimal Linux ALSA control-device access (no libasound). Used for the
//! PRO X Wireless's USB Audio Class feature units — its output volume and
//! microphone gain are exposed as mixer controls rather than HID++ features.
//! Mirrors the raw-ioctl style of `v4l2/mod.rs` (64-bit kernel ABI).

use std::fs;
use std::io;
use std::os::fd::{AsRawFd, OwnedFd};
use std::path::Path;

use crate::error::Error;
use crate::sys::open_owned;

const SNDRV_CTL_ELEM_IFACE_MIXER: i32 = 2;
const SNDRV_CTL_ELEM_TYPE_INTEGER: i32 = 2;
const SNDRV_CTL_ELEM_ACCESS_READ: u32 = 1 << 0;
const SNDRV_CTL_ELEM_ACCESS_WRITE: u32 = 1 << 1;

const ID_NAME_OFFSET: usize = 16;
const ID_NAME_MAXLEN: usize = 44;
const ID_SIZE: usize = 64;
const INFO_SIZE: usize = 272;
const VALUE_SIZE: usize = 1224;
const LIST_SIZE: usize = 80;
const MAX_ELEMENTS: usize = 4096;

// ioctl request-code construction, mirroring _IOC: dir 30-31, size 16-29,
// type 8-15, nr 0-7.
const IOC_READ: u32 = 2;
const IOC_WRITE: u32 = 1;
const IOC_TYPE_U: u32 = b'U' as u32;

const fn ctl(dir: u32, nr: u32, size: u32) -> u64 {
    ((dir as u64) << 30) | ((size as u64) << 16) | ((IOC_TYPE_U as u64) << 8) | (nr as u64)
}

const SNDRV_CTL_IOCTL_ELEM_LIST: u64 = ctl(IOC_READ | IOC_WRITE, 0x10, LIST_SIZE as u32);
const SNDRV_CTL_IOCTL_ELEM_INFO: u64 = ctl(IOC_READ | IOC_WRITE, 0x11, INFO_SIZE as u32);
const SNDRV_CTL_IOCTL_ELEM_READ: u64 = ctl(IOC_READ | IOC_WRITE, 0x12, VALUE_SIZE as u32);
const SNDRV_CTL_IOCTL_ELEM_WRITE: u64 = ctl(IOC_READ | IOC_WRITE, 0x13, VALUE_SIZE as u32);

fn get_u32(buf: &[u8], off: usize) -> u32 {
    u32::from_le_bytes(buf[off..off + 4].try_into().unwrap())
}

fn get_i32(buf: &[u8], off: usize) -> i32 {
    i32::from_le_bytes(buf[off..off + 4].try_into().unwrap())
}

fn get_i64(buf: &[u8], off: usize) -> i64 {
    i64::from_le_bytes(buf[off..off + 8].try_into().unwrap())
}

fn put_u32(buf: &mut [u8], off: usize, v: u32) {
    buf[off..off + 4].copy_from_slice(&v.to_le_bytes());
}

fn put_u64(buf: &mut [u8], off: usize, v: u64) {
    buf[off..off + 8].copy_from_slice(&v.to_le_bytes());
}

fn id_name(id: &[u8]) -> String {
    let name = &id[ID_NAME_OFFSET..ID_NAME_OFFSET + ID_NAME_MAXLEN];
    let end = name.iter().position(|&b| b == 0).unwrap_or(name.len());
    String::from_utf8_lossy(&name[..end]).into_owned()
}

/// An ALSA control device (`/dev/snd/controlC*`).
pub(crate) struct ControlDevice {
    fd: OwnedFd,
    path: String,
}

/// A writable integer mixer control with its raw range.
#[derive(Clone, Copy)]
pub(crate) struct IntegerControl {
    id: [u8; ID_SIZE],
    min: i32,
    max: i32,
    step: i32,
}

impl IntegerControl {
    /// Maps a raw control value to a 0-100 percentage.
    pub(crate) fn percent(&self, raw: i32) -> i32 {
        let span = (self.max - self.min) as i64;
        if span <= 0 {
            return 0;
        }
        let offset = (raw.clamp(self.min, self.max) - self.min) as i64;
        ((offset * 100 + span / 2) / span) as i32
    }

    /// Maps a 0-100 percentage to a raw control value, snapped to the
    /// control's step and clamped to its range.
    pub(crate) fn raw_for_percent(&self, percent: i32) -> i32 {
        let percent = percent.clamp(0, 100) as i64;
        let span = (self.max - self.min) as i64;
        let mut offset = (span * percent + 50) / 100;
        let step = self.step.max(1) as i64;
        if step > 1 {
            offset = ((offset + step / 2) / step) * step;
        }
        self.min + offset.clamp(0, span) as i32
    }
}

impl ControlDevice {
    /// Opens the control device for the USB sound card matching `vendor_id` /
    /// `product_id`, if the card exists and is accessible.
    pub(crate) fn open_for_usb(vendor_id: u16, product_id: u16) -> Option<Self> {
        let card = find_usb_card(vendor_id, product_id)?;
        let path = format!("/dev/snd/controlC{card}");
        let fd = open_owned(&path).ok()?;
        Some(Self { fd, path })
    }

    fn ioctl(&self, request: u64, data: &mut [u8]) -> Result<(), Error> {
        let ret = unsafe {
            libc::ioctl(
                self.fd.as_raw_fd(),
                request as libc::c_ulong,
                data.as_mut_ptr(),
            )
        };
        if ret != 0 {
            let e = io::Error::last_os_error();
            return Err(Error::Io(io::Error::new(
                e.kind(),
                format!("alsa: ioctl on {}: {e}", self.path),
            )));
        }
        Ok(())
    }

    fn list_ids(&self) -> Result<Vec<[u8; ID_SIZE]>, Error> {
        let mut list = vec![0u8; LIST_SIZE];
        self.ioctl(SNDRV_CTL_IOCTL_ELEM_LIST, &mut list)?;
        let count = get_u32(&list, 12) as usize;
        if count == 0 {
            return Ok(Vec::new());
        }
        let mut ids = vec![[0u8; ID_SIZE]; count.min(MAX_ELEMENTS)];

        let mut list = vec![0u8; LIST_SIZE];
        put_u32(&mut list, 4, ids.len() as u32); // space
        put_u64(&mut list, 16, ids.as_mut_ptr() as usize as u64); // pids
        self.ioctl(SNDRV_CTL_IOCTL_ELEM_LIST, &mut list)?;
        let used = (get_u32(&list, 8) as usize).min(ids.len());
        ids.truncate(used);
        Ok(ids)
    }

    fn describe(&self, id: [u8; ID_SIZE]) -> Result<Option<IntegerControl>, Error> {
        let mut info = vec![0u8; INFO_SIZE];
        info[..ID_SIZE].copy_from_slice(&id);
        self.ioctl(SNDRV_CTL_IOCTL_ELEM_INFO, &mut info)?;

        let typ = get_i32(&info, 64);
        let access = get_u32(&info, 68);
        let count = get_u32(&info, 72);
        let writable = access & (SNDRV_CTL_ELEM_ACCESS_READ | SNDRV_CTL_ELEM_ACCESS_WRITE)
            == (SNDRV_CTL_ELEM_ACCESS_READ | SNDRV_CTL_ELEM_ACCESS_WRITE);
        if typ != SNDRV_CTL_ELEM_TYPE_INTEGER || count == 0 || !writable {
            return Ok(None);
        }

        let min = get_i64(&info, 80);
        let max = get_i64(&info, 88);
        let step = get_i64(&info, 96);
        let (Ok(min), Ok(max)) = (i32::try_from(min), i32::try_from(max)) else {
            return Ok(None);
        };
        if max <= min {
            return Ok(None);
        }
        let step = i32::try_from(step).unwrap_or(1).max(1);
        Ok(Some(IntegerControl { id, min, max, step }))
    }

    /// Finds the first readable/writable integer mixer control matching
    /// `names` in priority order.
    pub(crate) fn find_integer_control(
        &self,
        names: &[&str],
    ) -> Result<Option<IntegerControl>, Error> {
        let ids = self.list_ids()?;
        for name in names {
            for &id in &ids {
                if get_i32(&id, 4) != SNDRV_CTL_ELEM_IFACE_MIXER || id_name(&id) != *name {
                    continue;
                }
                if let Some(control) = self.describe(id)? {
                    return Ok(Some(control));
                }
            }
        }
        Ok(None)
    }

    pub(crate) fn read(&self, control: &IntegerControl) -> Result<i32, Error> {
        let mut value = vec![0u8; VALUE_SIZE];
        value[..ID_SIZE].copy_from_slice(&control.id);
        self.ioctl(SNDRV_CTL_IOCTL_ELEM_READ, &mut value)?;
        Ok(get_i64(&value, 72) as i32)
    }

    pub(crate) fn write(&self, control: &IntegerControl, value: i32) -> Result<(), Error> {
        let mut buf = vec![0u8; VALUE_SIZE];
        buf[..ID_SIZE].copy_from_slice(&control.id);
        put_u64(&mut buf, 72, value as i64 as u64);
        self.ioctl(SNDRV_CTL_IOCTL_ELEM_WRITE, &mut buf)
    }
}

fn find_usb_card(vendor_id: u16, product_id: u16) -> Option<u32> {
    let mut cards = Vec::new();
    for entry in fs::read_dir("/sys/class/sound").ok()?.flatten() {
        let file_name = entry.file_name();
        let Some(name) = file_name.to_str() else {
            continue;
        };
        let Some(number) = name
            .strip_prefix("card")
            .and_then(|n| n.parse::<u32>().ok())
        else {
            continue;
        };
        let Ok(real) = fs::canonicalize(entry.path().join("device")) else {
            continue;
        };
        let Some(usb_dir) = real.parent() else {
            continue;
        };
        let Some(vid) = read_hex(usb_dir.join("idVendor")) else {
            continue;
        };
        let Some(pid) = read_hex(usb_dir.join("idProduct")) else {
            continue;
        };
        if vid == vendor_id && pid == product_id {
            cards.push(number);
        }
    }
    cards.into_iter().min()
}

fn read_hex(path: impl AsRef<Path>) -> Option<u16> {
    let text = fs::read_to_string(path).ok()?;
    u16::from_str_radix(text.trim(), 16).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ioctl_codes_match_linux_abi() {
        assert_eq!(SNDRV_CTL_IOCTL_ELEM_LIST, 0xc0505510);
        assert_eq!(SNDRV_CTL_IOCTL_ELEM_INFO, 0xc1105511);
        assert_eq!(SNDRV_CTL_IOCTL_ELEM_READ, 0xc4c85512);
        assert_eq!(SNDRV_CTL_IOCTL_ELEM_WRITE, 0xc4c85513);
    }

    #[test]
    fn percent_round_trips_within_control_range() {
        let ctl = IntegerControl {
            id: [0; ID_SIZE],
            min: 0,
            max: 64,
            step: 1,
        };
        assert_eq!(ctl.percent(64), 100);
        assert_eq!(ctl.percent(32), 50);
        assert_eq!(ctl.percent(0), 0);
        assert_eq!(ctl.raw_for_percent(100), 64);
        assert_eq!(ctl.raw_for_percent(50), 32);
        assert_eq!(ctl.raw_for_percent(0), 0);
        assert_eq!(ctl.raw_for_percent(150), 64);

        let mic = IntegerControl {
            id: [0; ID_SIZE],
            min: -64,
            max: 3,
            step: 1,
        };
        assert_eq!(mic.percent(-64), 0);
        assert_eq!(mic.percent(3), 100);
        assert_eq!(mic.raw_for_percent(100), 3);
        assert_eq!(mic.raw_for_percent(0), -64);
    }

    #[test]
    fn raw_value_snaps_to_step() {
        let ctl = IntegerControl {
            id: [0; ID_SIZE],
            min: 0,
            max: 100,
            step: 10,
        };
        assert_eq!(ctl.raw_for_percent(47), 50);
        assert_eq!(ctl.raw_for_percent(100), 100);
    }

    #[test]
    fn reads_nul_terminated_control_name() {
        let mut id = [0u8; ID_SIZE];
        let name = b"PCM Playback Volume";
        id[ID_NAME_OFFSET..ID_NAME_OFFSET + name.len()].copy_from_slice(name);
        assert_eq!(id_name(&id), "PCM Playback Volume");
    }
}
