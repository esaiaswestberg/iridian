# Spike: USB-DMX on macOS

The test tool behind [ADR-0015](../../docs/adr/0015-usb-dmx-drivers.md) ([#5](https://github.com/esaiaswestberg/iridian/issues/5)). **It has not been run on real interfaces yet.** That is tracked in [#156](https://github.com/esaiaswestberg/iridian/issues/156).

Disconnect anything hazardous first, such as lasers, hazers and moving fixtures. The tool fades one channel (1 unless given) for 10 s and reports the timing.

```sh
cd spikes/usb-dmx
cargo run --release -- list
cargo run --release -- pro /dev/cu.usbserial-XXXX 1
cargo run --release -- open /dev/cu.usbserial-XXXX 1
cargo run --release -- udmx usb 1
```

The timing is measured in software: how steadily frames are handed over, not what is on the wire. Watch the fixture for flicker, or use a logic analyser for the break itself.
