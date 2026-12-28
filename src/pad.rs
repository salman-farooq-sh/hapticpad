// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 buffmio
// Copyright (C) 2026 salman-farooq-sh
//
// Based on src/hardware.rs from https://github.com/buffmio/elan-haptic-control,
// modified in December 2026: Z16 support, table of settings, simpler checks.

//! Talks to the touchpad through 5-byte HID feature reports.
//! Addresses and values are little-endian.

use std::fs::{self, File, OpenOptions};
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::time::Duration;

/// The values of all settings, in the order of `ADDRESSES`.
pub type Registers = [u16; 7];

const ADDRESSES: [u16; 7] = [0x3a1, 0x3ab, 0x3a2, 0x3a3, 0x3a4, 0x3a9, 0x3aa];
/// Registers that belong together and are always written together.
const GROUPS: [std::ops::Range<usize>; 4] = [0..1, 1..2, 2..5, 5..7];
/// What the pad uses after power-off.
pub const FACTORY: Registers = [0x337, 0x4747, 160, 128, 60, 110, 66];

pub struct Setting {
    pub key: &'static str,
    /// Position of the first register in `Registers`.
    first: usize,
    /// The bits that belong to this setting.
    mask: u16,
    pub options: &'static [(&'static str, &'static [u16])],
}

/// The only values that can ever be written to the pad.
pub const SETTINGS: [Setting; 5] = [
    Setting {
        key: "vibration",
        first: 0,
        mask: 0x100,
        options: &[("on", &[0x100]), ("off", &[0])],
    },
    Setting {
        key: "level",
        first: 1,
        mask: 0xffff,
        options: &[
            ("default", &[0x4747]),
            ("0", &[0]),
            ("1", &[0x5050]),
            ("2", &[0x4040]),
            ("3", &[0x3030]),
            ("4", &[0x2020]),
        ],
    },
    Setting {
        key: "force",
        first: 2,
        mask: 0xffff,
        // Press, release and release while dragging.
        options: &[
            ("low", &[122, 98, 60]),
            ("medium", &[160, 128, 60]),
            ("high", &[192, 154, 60]),
        ],
    },
    Setting {
        key: "buttons",
        first: 0,
        mask: 0x2,
        options: &[("on", &[0x2]), ("off", &[0])],
    },
    Setting {
        key: "button-force",
        first: 5,
        mask: 0xffff,
        // Press and release.
        options: &[
            ("low", &[80, 60]),
            ("medium", &[110, 66]),
            ("high", &[140, 84]),
        ],
    },
];

impl Setting {
    /// The option the pad currently uses, or None for an unknown value.
    pub fn get(&self, registers: &Registers) -> Option<usize> {
        self.options.iter().position(|(_, values)| {
            let current = &registers[self.first..];
            values.iter().zip(current).all(|(v, r)| r & self.mask == *v)
        })
    }

    pub fn set(&self, registers: &mut Registers, option: usize) {
        let values = self.options[option].1;
        for (r, v) in registers[self.first..].iter_mut().zip(values) {
            *r = *r & !self.mask | v;
        }
    }
}

struct Model {
    name: &'static str,
    /// Where the kernel lists the built-in touchpad. The device name is not enough,
    /// because a USB device or a program can use any name.
    path: &'static str,
    product: u16,
}

const MODELS: [Model; 2] = [
    Model {
        name: "ThinkPad Z13 Gen 1",
        path: "/i2c-ELAN06A0:00/0018:04F3:3231.",
        product: 0x3231,
    },
    Model {
        name: "ThinkPad Z16 Gen 1",
        path: "/i2c-ELAN06A1:00/0018:04F3:3232.",
        product: 0x3232,
    },
];

fn find_model(path: &str) -> Option<&'static Model> {
    MODELS.iter().find(|m| path.contains(m.path))
}

pub struct Pad {
    file: File,
    model: &'static Model,
}

impl Pad {
    pub fn open() -> Result<Self, String> {
        let entries =
            fs::read_dir("/sys/class/hidraw").map_err(|e| format!("Cannot list devices: {e}"))?;
        for entry in entries.flatten() {
            let real_path = fs::canonicalize(entry.path()).unwrap_or_default();
            let Some(model) = find_model(&real_path.to_string_lossy()) else {
                continue;
            };
            let path = Path::new("/dev").join(entry.file_name());
            let file = OpenOptions::new()
                .read(true)
                .write(true)
                .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
                .open(&path)
                .map_err(|e| format!("Cannot open {}: {e}", path.display()))?;
            let mut pad = Self { file, model };
            pad.lock_and_check()?;
            return Ok(pad);
        }
        Err("No supported touchpad found".into())
    }

    pub fn model(&self) -> &'static str {
        self.model.name
    }

    pub fn read(&mut self) -> Result<Registers, String> {
        read_all(self)
    }

    pub fn write(&mut self, target: &Registers) -> Result<(), String> {
        write_all(self, target)
    }

    fn lock_and_check(&mut self) -> Result<(), String> {
        let fd = self.file.as_raw_fd();
        // Wait until any other hapticpad process is done. Closing the file unlocks it.
        // SAFETY: the file stays open for the whole call.
        if unsafe { libc::flock(fd, libc::LOCK_EX) } < 0 {
            return Err(format!("Cannot lock the touchpad: {}", last_error()));
        }
        // Check the opened device again in case the hidraw numbers changed meanwhile.
        const HIDIOCGRAWINFO: libc::c_ulong = 0x80084803;
        let mut info = [0u8; 8];
        // SAFETY: HIDIOCGRAWINFO always writes an 8-byte structure.
        if unsafe { libc::ioctl(fd, HIDIOCGRAWINFO, info.as_mut_ptr()) } < 0 {
            return Err(format!("Cannot identify the touchpad: {}", last_error()));
        }
        let [lo, hi] = self.model.product.to_le_bytes();
        if info != [0x18, 0, 0, 0, 0xf3, 4, lo, hi] {
            return Err("The touchpad changed while it was being opened. Try again".into());
        }
        let (id, revision) = (read(self, 0x101)?, read(self, 0x103)?);
        if !matches!(id, 13 | 14) || revision >> 8 != 0x13 {
            return Err(format!(
                "Unknown touchpad version (0x{id:04X}, 0x{revision:04X})"
            ));
        }
        Ok(())
    }
}

fn last_error() -> io::Error {
    io::Error::last_os_error()
}

const SET_FEATURE: libc::c_ulong = 0xc0054806;
const GET_FEATURE: libc::c_ulong = 0xc0054807;

trait Transport {
    fn report(&mut self, op: libc::c_ulong, data: &mut [u8; 5]) -> Result<(), String>;
}

impl Transport for Pad {
    fn report(&mut self, op: libc::c_ulong, data: &mut [u8; 5]) -> Result<(), String> {
        // SAFETY: only used with the two 5-byte ioctls above, and the buffer
        // is valid during the call.
        match unsafe { libc::ioctl(self.file.as_raw_fd(), op, data.as_mut_ptr()) } {
            5 => Ok(()),
            -1 => Err(format!("Touchpad communication failed: {}", last_error())),
            n => Err(format!("Unexpected touchpad reply of {n} bytes")),
        }
    }
}

fn read(dev: &mut impl Transport, addr: u16) -> Result<u16, String> {
    std::thread::sleep(Duration::from_micros(500));
    let [lo, hi] = addr.to_le_bytes();
    dev.report(SET_FEATURE, &mut [13, 5, 3, lo, hi])?;
    let mut reply = [13, 0, 0, 0, 0];
    dev.report(GET_FEATURE, &mut reply)?;
    if reply[..3] != [13, lo, hi] {
        return Err(format!("Wrong touchpad reply for 0x{addr:04X}"));
    }
    Ok(u16::from_le_bytes([reply[3], reply[4]]))
}

fn write(dev: &mut impl Transport, addr: u16, value: u16) -> Result<(), String> {
    let [lo, hi] = addr.to_le_bytes();
    let [a, b] = value.to_le_bytes();
    dev.report(SET_FEATURE, &mut [13, lo, hi, a, b])?;
    match read(dev, addr)? {
        actual if actual == value => Ok(()),
        actual => Err(format!(
            "The touchpad did not accept 0x{value:04X} for 0x{addr:04X}, it reports 0x{actual:04X}"
        )),
    }
}

fn read_all(dev: &mut impl Transport) -> Result<Registers, String> {
    let mut registers = [0; 7];
    for (r, addr) in registers.iter_mut().zip(ADDRESSES) {
        *r = read(dev, addr)?;
    }
    Ok(registers)
}

/// Writes the groups that differ. If anything fails, puts the old values back.
fn write_all(dev: &mut impl Transport, target: &Registers) -> Result<(), String> {
    let before = read_all(dev)?;
    let changed: Vec<usize> = GROUPS
        .into_iter()
        .filter(|g| before[g.clone()] != target[g.clone()])
        .flatten()
        .collect();
    for (n, &i) in changed.iter().enumerate() {
        if let Err(error) = write(dev, ADDRESSES[i], target[i]) {
            // The failed write may still have taken effect, so undo it too.
            for &i in changed[..=n].iter().rev() {
                let _ = write(dev, ADDRESSES[i], before[i]);
            }
            return Err(match read_all(dev) {
                Ok(now) if now == before => format!("{error}. Nothing was changed"),
                _ => format!("{error}. The previous settings could not be put back"),
            });
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FakePad {
        registers: Registers,
        selected: u16,
        written: Vec<u16>,
        fail_at: usize,
    }

    fn fake(fail_at: usize) -> FakePad {
        FakePad {
            registers: FACTORY,
            selected: 0,
            written: Vec::new(),
            fail_at,
        }
    }

    impl Transport for FakePad {
        fn report(&mut self, op: libc::c_ulong, data: &mut [u8; 5]) -> Result<(), String> {
            let index = |addr| ADDRESSES.iter().position(|a| *a == addr).unwrap();
            assert_eq!(data[0], 13);
            if op == GET_FEATURE {
                data[1..3].copy_from_slice(&self.selected.to_le_bytes());
                data[3..].copy_from_slice(&self.registers[index(self.selected)].to_le_bytes());
                return Ok(());
            }
            let value = u16::from_le_bytes([data[3], data[4]]);
            if data[1..3] == [5, 3] {
                self.selected = value;
                return Ok(());
            }
            let addr = u16::from_le_bytes([data[1], data[2]]);
            self.written.push(addr);
            let broken = self.written.len() == self.fail_at;
            self.registers[index(addr)] = value ^ u16::from(broken);
            Ok(())
        }
    }

    #[test]
    fn every_option_reads_back_and_touches_only_its_own_bits() {
        for setting in &SETTINGS {
            for option in 0..setting.options.len() {
                let mut registers = FACTORY;
                setting.set(&mut registers, option);
                assert_eq!(setting.get(&registers), Some(option), "{}", setting.key);
                for other in SETTINGS.iter().filter(|s| s.key != setting.key) {
                    assert_eq!(other.get(&registers), other.get(&FACTORY));
                }
                assert_eq!(registers[0] & !0x102, FACTORY[0] & !0x102);
            }
        }
        assert_eq!(SETTINGS[2].get(&[0; 7]), None);
    }

    #[test]
    fn writes_only_changed_groups() {
        let mut pad = fake(0);
        write_all(&mut pad, &FACTORY).unwrap();
        assert!(pad.written.is_empty());
        let mut target = FACTORY;
        SETTINGS[2].set(&mut target, 0);
        write_all(&mut pad, &target).unwrap();
        assert_eq!(pad.registers, target);
        assert_eq!(pad.written, [0x3a2, 0x3a3, 0x3a4]);
    }

    #[test]
    fn failed_write_puts_old_values_back() {
        let mut pad = fake(3);
        let mut target = FACTORY;
        SETTINGS[1].set(&mut target, 4);
        SETTINGS[4].set(&mut target, 0);
        let error = write_all(&mut pad, &target).unwrap_err();
        assert!(error.ends_with("Nothing was changed"), "{error}");
        assert_eq!(pad.registers, FACTORY);
        assert_eq!(pad.written, [0x3ab, 0x3a9, 0x3aa, 0x3aa, 0x3a9, 0x3ab]);
    }

    #[test]
    fn only_the_built_in_touchpad_is_used() {
        let name = |s| find_model(s).map(|m| m.name);
        let z16 = "/sys/devices/platform/AMDI0010:02/i2c-2/i2c-ELAN06A1:00/0018:04F3:3232.0001/hidraw/hidraw0";
        assert_eq!(name(z16), Some("ThinkPad Z16 Gen 1"));
        // A copy with the same name and numbers, made by a program through /dev/uhid.
        let copy = "/sys/devices/virtual/misc/uhid/0018:04F3:3232.0003/hidraw/hidraw2";
        assert_eq!(name(copy), None);
        assert_eq!(name(""), None);
    }
}
