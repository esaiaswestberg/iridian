# ADR-0015: USB-DMX on macOS: `serialport` and `nusb`

- **Status:** Provisional, until tested on hardware ([#156](https://github.com/esaiaswestberg/iridian/issues/156))
- **Date:** 2026-12-06

## Context

USB-DMX interfaces must work without users installing drivers or kernel extensions. Most are FTDI serial converters; uDMX is a plain USB device.

No interfaces were available for the M0 spike ([#5](https://github.com/esaiaswestberg/iridian/issues/5)), so this rests on documentation, source code and the drivers present on macOS 27.

## Options considered for FTDI interfaces

1. **The serial driver in macOS.** Nothing to install. Open DMX has no timing of its own, so the computer has to produce the break between frames.
2. **libftdi over libusb,** as first planned. The macOS driver already holds the device. Taking it over needs root or an entitlement that [Apple says is for virtualisation apps](https://developer.apple.com/forums/thread/857175).
3. **FTDI's D2XX library.** Proprietary, and competes with the macOS driver in the same way.

## Findings

- macOS includes a driver, `AppleUSBFTDI`, that matches the usual FTDI id (`0403:6001`) and provides a serial port. [Enttec says it is enough for Open DMX](https://support.enttec.com/dmx/usbdmx-open-dmx-usb-70303/open-dmx-usb-macos-software-not-recognizing-device).
- The `serialport` crate supports what Open DMX needs: 250 kbaud with two stop bits, and starting and ending a break.
- uDMX takes [a single USB control transfer](https://sources.debian.org/src/ola/0.10.9.nojsmin-2/plugins/usbdmx/AnymauDMX.cpp). The `nusb` crate does this in pure Rust. No macOS driver should claim the device.

The test tool in [`spikes/usb-dmx`](../../spikes/usb-dmx/) builds, and its Enttec Pro messages pass correctly through a virtual serial port. **Not tested:** any real interface, Open DMX refresh and jitter, and access from a signed build.

## Decision

- **`serialport`** for Enttec Pro, DMXking, Eurolite and Open DMX.
- **`nusb`** for uDMX.
- No libftdi, D2XX, libusb or kernel extensions.

## Consequences

- No drivers to install, and no C libraries.
- No permission prompt or USB entitlement is expected, as the app is not sandboxed.
- Open DMX depends on the computer's timing and stays best-effort. If it flickers, the options are a lower refresh rate or not supporting it on macOS.
- uDMX shares its USB id with other devices, so the product name must be checked too.
- FTDI devices are found by serial number through their serial port.
- A third-party FTDI driver may take the device from Apple's, which can change the port's name.
