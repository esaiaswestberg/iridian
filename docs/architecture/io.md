# I/O

## Output drivers

All drivers implement:

```rust
trait OutputDriver: Send {
    fn universes(&self) -> &[UniverseId];
    fn send(&mut self, frame: &Frame) -> Result<(), OutputError>;
    fn status(&self) -> OutputStatus;           // connected, fps, errors
    fn rdm(&mut self) -> Option<&mut dyn RdmTransport> { None }
}
```

Each driver runs on its own thread with a bounded queue of size 1, so a stale frame is replaced by a newer one. A slow device therefore never backs up the engine.

| Driver | Transport | Notes |
|---|---|---|
| Art-Net | UDP 6454 | ArtDmx, ArtSync, ArtPoll/ArtPollReply discovery, ArtRdm, ArtTimeCode (input) |
| sACN | UDP 5568 | Multicast `239.255.<hi>.<lo>`, priority, sync universe, source termination |
| Enttec DMX USB Pro | USB serial (FTDI VCP) | Label-framed messages, Mk2 second port, RDM |
| Open DMX | FTDI D2XX bit-bang | Break/MAB timing via `libftdi`, best-effort |
| DMXking | USB serial | Pro-compatible protocol |
| uDMX | libusb control transfers | |
| Eurolite USB-DMX512 PRO | USB serial | Pro-compatible variant |

macOS specifics: FTDI devices use the Apple VCP driver for serial. Open DMX needs direct USB access through libusb/libftdi (see the M0 USB-DMX spike).

## Input drivers

| Input | Library / approach |
|---|---|
| MIDI | CoreMIDI via `midir`, hot-plug notifications |
| OSC | `rosc` over UDP, configurable port |
| Ableton Link | `rusty_link` (Link SDK bindings) |
| MTC | Quarter-frame and full-frame parsing from MIDI |
| LTC | Decode from an audio input with a native Rust decoder ([ADR-0014](../adr/0014-native-ltc-decoder.md)) |
| Art-Net Timecode | `ArtTimeCode` packets |
| MIDI clock | 24 PPQN, start/stop/continue, with tempo smoothing |
| Audio | CoreAudio via `cpal`. FFT bands, onset detection, BPM estimation |

All inputs publish into the engine's input bus as timestamped events. Signals derived from them (latest CC value, smoothed BPM) are updated on the engine thread.

## Clocks

- The **engine clock** is monotonic system time.
- The **transport clock** maps the engine clock to show time: internal (free-running), audio (playback sample position), or external timecode (filtered).
- The **tempo clock** maps the engine clock to beats: manual or tap, MIDI clock, Link, audio, or the timeline tempo map.
