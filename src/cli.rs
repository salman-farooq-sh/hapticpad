// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 salman-farooq-sh

//! The `hapticpad` command. The GUI and the restore service use it too.

mod pad;

use pad::{Pad, Registers, FACTORY, SETTINGS};
use std::os::unix::process::CommandExt;
use std::process::{Command, ExitCode};
use std::{env, fs, io, thread, time::Duration};

const CONFIG: &str = "/etc/hapticpad.conf";
const HELP: &str = "Usage:
  hapticpad status              Show the current settings
  hapticpad set KEY=VALUE ...   Change settings and keep them after a restart
  hapticpad reset               Go back to the factory settings
  hapticpad restore             Apply the saved settings again

Settings:";

/// The chosen option of each setting in `SETTINGS`. None means not chosen.
type Choices = [Option<usize>; SETTINGS.len()];

/// Reads KEY=VALUE items, from the command line or the config file.
fn parse<'a>(items: impl Iterator<Item = &'a str>) -> Result<Choices, String> {
    let mut choices = Choices::default();
    for item in items {
        let (key, value) = item
            .split_once('=')
            .ok_or_else(|| format!("Expected KEY=VALUE, got '{item}'"))?;
        let n = SETTINGS
            .iter()
            .position(|s| s.key == key)
            .ok_or_else(|| format!("Unknown setting '{key}'"))?;
        let options = SETTINGS[n].options;
        let option = options.iter().position(|(name, _)| *name == value);
        choices[n] = Some(option.ok_or_else(|| {
            let names: Vec<_> = options.iter().map(|(name, _)| *name).collect();
            format!("'{key}' must be one of: {}", names.join(", "))
        })?);
    }
    Ok(choices)
}

fn format(choices: &Choices) -> String {
    let lines = SETTINGS.iter().zip(choices);
    lines
        .filter_map(|(s, c)| c.map(|c| format!("{}={}\n", s.key, s.options[c].0)))
        .collect()
}

fn apply(choices: &Choices, registers: &mut Registers) {
    for (setting, choice) in SETTINGS.iter().zip(choices) {
        if let Some(option) = choice {
            setting.set(registers, *option);
        }
    }
}

fn load() -> Result<Choices, String> {
    match fs::read_to_string(CONFIG) {
        Ok(text) => parse(text.lines()).map_err(|e| format!("{CONFIG}: {e}")),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Choices::default()),
        Err(e) => Err(format!("Cannot read {CONFIG}: {e}")),
    }
}

fn save(choices: &Choices) -> Result<(), String> {
    // Replace the file in one step, so a crash cannot leave half of it.
    let new = format!("{CONFIG}.new");
    fs::write(&new, format(choices))
        .and_then(|_| fs::File::open(&new)?.sync_all())
        .and_then(|_| fs::rename(&new, CONFIG))
        .map_err(|e| format!("The settings are active but could not be saved: {e}"))
}

/// The touchpad can take a moment to appear at boot and after waking up.
fn open_patiently() -> Result<Pad, String> {
    for _ in 0..12 {
        if let Ok(pad) = Pad::open() {
            return Ok(pad);
        }
        thread::sleep(Duration::from_millis(250));
    }
    Pad::open()
}

fn status(pad: &mut Pad) -> Result<String, String> {
    let registers = pad.read()?;
    let mut text = format!("model={}\n", pad.model());
    for setting in &SETTINGS {
        let option = setting.get(&registers).map(|o| setting.options[o].0);
        text += &format!("{}={}\n", setting.key, option.unwrap_or("unknown"));
    }
    Ok(text)
}

fn run() -> Result<(), String> {
    let args: Vec<String> = env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let changes = match args[..] {
        [] | ["help" | "--help" | "-h"] => {
            println!("{HELP}");
            for setting in &SETTINGS {
                let names: Vec<_> = setting.options.iter().map(|(name, _)| *name).collect();
                println!("  {:<14}{}", setting.key, names.join(", "));
            }
            return Ok(());
        }
        ["status" | "reset" | "restore"] => Choices::default(),
        ["set", _, ..] => parse(args[1..].iter().copied())?,
        _ => return Err("Not a valid command. Run 'hapticpad help'".into()),
    };

    // SAFETY: geteuid has no preconditions.
    if unsafe { libc::geteuid() } != 0 {
        // Start again as root. data/hapticpad.policy allows this without a password.
        let mut root = Command::new("/usr/bin/pkexec");
        let error = root.arg("/usr/bin/hapticpad").args(&args).exec();
        return Err(format!("Cannot start pkexec: {error}"));
    }

    // The caller's umask can carry over through pkexec. Ignore it, so that nobody
    // else can ever write to the config file.
    // SAFETY: umask has no preconditions.
    unsafe { libc::umask(0o022) };

    // The open pad is locked, so two commands cannot overwrite each other's settings.
    let mut pad = if args[0] == "restore" {
        open_patiently()?
    } else {
        Pad::open()?
    };
    match args[0] {
        "set" => {
            let mut saved = load()?;
            for (saved, change) in saved.iter_mut().zip(changes) {
                *saved = change.or(*saved);
            }
            let mut registers = pad.read()?;
            apply(&changes, &mut registers);
            pad.write(&registers)?;
            save(&saved)?;
        }
        "reset" => {
            pad.write(&FACTORY)?;
            save(&Choices::default())?;
        }
        "restore" => {
            let mut registers = pad.read()?;
            apply(&load()?, &mut registers);
            pad.write(&registers)?;
        }
        _ => {}
    }
    let text = status(&mut pad)?;
    // Unlock the pad before printing. If nobody reads the output, printing never ends.
    drop(pad);
    print!("{text}");
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_survives_a_round_trip() {
        let text = "vibration=on\nlevel=3\nforce=low\nbuttons=off\nbutton-force=high\n";
        assert_eq!(format(&parse(text.lines()).unwrap()), text);
        assert_eq!(format(&parse("".lines()).unwrap()), "");
    }

    #[test]
    fn only_chosen_settings_change() {
        let choices = parse(["force=low", "vibration=off"].into_iter()).unwrap();
        let mut registers = FACTORY;
        apply(&choices, &mut registers);
        assert_eq!(registers, [0x237, 0x4747, 122, 98, 60, 110, 66]);
    }

    #[test]
    fn bad_input_is_refused() {
        for item in ["force", "force=", "force=160", "level=5", "0x3a1=1", "=on"] {
            assert!(parse([item].into_iter()).is_err(), "{item}");
        }
    }
}
