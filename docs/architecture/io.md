# I/O

## Output drivers

All drivers implement:

```rust
trait OutputDriver: Send {
    fn universes(&self) -> &[UniverseId];
    fn send(&mut self, frame: &Frame) -> Result<(), OutputError>;
    fn after_frame(&mut self) {}                // time for RDM
    fn stop(&mut self) {}                       // disabled or removed
}
```

Each driver runs on its own thread with a bounded queue of size 1, so a stale frame is replaced by a newer one. A slow device therefore never backs up the engine. Like the engine's, the thread has macOS time-constraint scheduling, because otherwise a busy computer sends frames late that were computed on time: with 20 busy threads, up to 30 ms apart instead of 26. The thread also keeps the output's status (connected or not, frames per second, error count), so drivers do not have to. An error or a panic in a driver is reported, and sending is tried again with the next frame.

| Driver | Transport | Notes |
|---|---|---|
| Art-Net | UDP 6454 | ArtDmx, ArtSync, ArtPoll/ArtPollReply discovery, ArtRdm, ArtTimeCode (input) |
| sACN | UDP 5568 | Multicast `239.255.<hi>.<lo>`, priority, sync universe, source termination, universe discovery |
| Enttec DMX USB Pro | USB serial (FTDI VCP) | Label-framed messages. Not the second port of the Mk2, which needs an API key from Enttec |
| Open DMX | USB serial (FTDI VCP) | Break/MAB timed in software, best-effort |
| DMXking | USB serial | Pro-compatible protocol |
| uDMX | USB control transfers (`nusb`) | |
| Eurolite USB-DMX512 PRO | USB serial | Pro-compatible variant |

Universe discovery for all sACN outputs is sent by one more thread, with sockets of its own, so it never holds up frames. Outputs that send to the same place are announced together, as they are one source to receivers, which keep only its latest list.

### RDM

Outputs that can do RDM (Art-Net, Enttec Pro and DMXking) also have an `RdmTransport`, which finds devices and sends them requests. A `Controller` uses it on a thread of its own, and keeps what is known about the devices. What is changed on a device is read back, so it shows what the device did rather than what it was told. Over USB, RDM shares the line with the channels, so the output's thread sends one message every few frames ([ADR-0023](../adr/0023-rdm.md)). Art-Net nodes look for devices themselves (ArtTodControl, ArtTodRequest, ArtTodData), and pass on messages (ArtRdm).

There are simulated devices for tests ([`simulator.rs`](../../crates/iridian-io-dmx/src/rdm/simulator.rs)), and for trying it out:

```sh
cargo run -p iridian-io-dmx --features simulator --example rdm_simulator
```

macOS specifics: FTDI devices, including Open DMX, use the serial driver built into macOS, so there is nothing to install. See [ADR-0015](../adr/0015-usb-dmx-drivers.md), which is provisional until more than Open DMX has been tested on hardware.

## Input drivers

| Input | Library / approach |
|---|---|
| MIDI | CoreMIDI via the `coremidi` crate, which unlike `midir` says when devices come and go. Started when the code first uses a device |
| OSC | `rosc` over UDP, configurable port. Only listens if the code wants to receive something |
| Ableton Link | `rusty_link` (Link SDK bindings), built with `crates/iridian-io-input/link`, so that it does not end the app when the network fails |
| MTC | Quarter-frame and full-frame parsing from MIDI |
| LTC | Decode from an audio input with a native Rust decoder ([ADR-0014](../adr/0014-native-ltc-decoder.md)) |
| Art-Net Timecode | `ArtTimeCode` packets |
| MIDI clock | 24 PPQN, start/stop/continue, with tempo smoothing |
| Audio playback | `symphonia` decodes the files, CoreAudio via `cpal` plays them. A thread reads a second ahead, so the audio callback never waits |
| Audio | CoreAudio via `cpal`. FFT bands, onset detection, BPM estimation |

All inputs publish into the engine's input bus as timestamped events. Signals derived from them (latest CC value, smoothed BPM) are updated on the engine thread.

## Clocks

- The **engine clock** is monotonic system time.
- The **transport clock** maps the engine clock to show time: internal (free-running), audio (the samples that are heard; when it starts to play, it waits for the first, for up to a second), or external timecode (filtered).
- The **tempo clock** maps the engine clock to beats: manual or tap, MIDI clock, Link, audio, or the timeline tempo map.
