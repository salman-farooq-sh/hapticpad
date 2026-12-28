# hapticpad

Change the click vibration, click force and TrackPoint buttons of the ELAN haptic touchpad in the ThinkPad Z13 Gen 1 and Z16 Gen 1. Your settings are kept after a restart and after sleep.

Only tested on the Z16, the Z13 is untested.

## Install

On Arch Linux:

```bash
git clone https://github.com/salman-farooq-sh/hapticpad
cd hapticpad/data
makepkg -si
```

## Use

Open **Haptic Touchpad** from the app launcher, or use the command line. Neither needs a password while you are logged in at the laptop.

```bash
hapticpad status
hapticpad set force=low level=3
hapticpad reset
```

Run `hapticpad help` to see all settings. Vibration levels are numbered as in ELAN's own software, so a higher number may not feel stronger.

Your settings are saved in `/etc/hapticpad.conf`. Run `hapticpad reset` before uninstalling to go back to the factory settings.

## Credit

The touchpad code is based on [elan-haptic-control](https://github.com/buffmio/elan-haptic-control) by buffmio.

## License

[GPL-3.0-only](LICENSE)
