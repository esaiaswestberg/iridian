# Spike: LTC decoding

The prototype behind [ADR-0014](../../docs/adr/0014-native-ltc-decoder.md) ([#6](https://github.com/esaiaswestberg/iridian/issues/6)). It compares a native Rust decoder with libltc on generated timecode.

```sh
brew install libltc
cd spikes/ltc
cargo run --release
```

`right` is the share of frames decoded correctly, `wrong` the number of incorrect frames reported, `chk` how many of those remain after requiring frames to be consecutive, and `delay` and `relock` are in milliseconds.
