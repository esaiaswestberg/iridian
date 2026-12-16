# ADR-0028: Large optional features are first-party modules, installed from the settings

- **Status:** Accepted
- **Date:** 2026-12-16

## Context

Phase 3 of the AI integration ([#339](https://github.com/esaiaswestberg/iridian/issues/339)) analyses songs: beats, bars, sections, levels and hits. The analysis that has worked best so far was made for a show outside Iridian, with Python tools: Demucs (`htdemucs_ft`) splits a song into stems (vocals, drums, bass, the rest), Beat This! finds beats and downbeats, and librosa finds hits and levels in the stems. The aim is the same quality or better, without Python.

A spike ran all of it in Rust, on a Mac with Apple silicon, for two songs of about four minutes:

- **Beat This!** exported to ONNX and run with ONNX Runtime ([`ort`](https://crates.io/crates/ort)) on the CPU: the same beats as Python, give or take one 20 ms frame for about 1 beat in 40. 3 s a song.
- **Demucs,** with the STFT and its inverse in Rust and the network in ONNX: the same stems as Python with the same settings (72–83 dB apart, which is rounding). 197 s for a song of 238 s. Python on the GPU took 75 s. CoreML took 100–120 s, but 2 minutes to compile the models and a cache of 2.5 GB.
- **Hits, levels and bars**, ported from the Python: exactly the same results, to the millisecond and the step. 1.5–3 s a song.

Constraints:

- **Size:** the networks are 744 MB of weights, and ONNX Runtime is about 30 MB more. Most users of a lighting console do not need them, and the app is 1 download for everyone ([ADR-0024](0024-packaging.md)).
- **Memory and failures:** a network uses gigabytes while it runs. Output never stops ([ADR-0016](0016-per-frame-functions.md)), so a crash or a shortage of memory in one must not reach the engine.
- **Licences:** Iridian is GPL-3.0 ([ADR-0007](0007-gpl-3.md)). Beat This! is MIT, code and weights. Demucs's code is MIT, but [the licence of its weights is not clear](https://github.com/adefossez/demucs#license): its author writes that some of the training data was for research only, and that CC BY-NC likely applies to the rest. Iridian's users play paid gigs, and Iridian should not hand out files that may not allow that.
- **Trust:** what is installed runs as the user, next to their shows. For now, only we make modules. Others may later, which would need more than this ADR (see Consequences).

## Options considered

1. **Everything in the app.** One download that is 800 MB bigger for everyone, the networks in the app's process, and Iridian handing out Demucs's weights.
2. **A Python tool that the user installs,** as the show outside Iridian used. Nothing in the app, but a Python environment to set up and keep working, which is what this phase is meant to end.
3. **First-party modules:** separate programs, built, signed and published by us, that the user installs from the settings when they want them.
4. **A plugin system for anyone.** More than is needed, and it needs sandboxing and review that nobody has designed yet.

## Decision

Option 3.

### What a module is

- **A program of its own,** with its data files, that the app starts when it is needed and that ends when it is done. Nothing of it is loaded into the app. A module that crashes or runs out of memory fails its task, and the app says so; the show carries on.
- **It does one kind of task, through a contract of that kind.** The first kind is the **analysis provider** of #339: the app starts it with the path of an audio file, it prints the analysis as JSON in Iridian's schema on stdout, and progress as lines of JSON on stderr. It is the same contract as an analysis command that a project names in `iridian.json`, so the app has one way to run a provider, whoever made it.
- **Mac only,** as the app is ([ADR-0009](0009-macos-first.md)): universal binaries, signed and notarised with the app's Developer ID ([ADR-0024](0024-packaging.md)).
- Modules use the app's crates, such as `iridian-audio`, where they share code, and are GPL-3.0 like the app.

### Where modules come from

- **A repository of their own,** `esaiaswestberg/iridian-modules`, with a release for each version of a module, built by the same scripts and runners as the app ([ADR-0026](0026-own-runners.md)).
- **A catalogue,** `modules.json`, in the latest release of that repository. For each module it gives its id, name, description, kinds, version, the oldest version of the app it works with, and its archive's URL, size and SHA-256. The catalogue is **signed with the key that signs the app's updates,** and the app refuses one whose signature is wrong, and an archive whose checksum is wrong.
- **Files from elsewhere:** a module may need files that we do not hand out, such as Demucs's weights. The catalogue then gives each file's own URL, at the source that publishes it, with its size, its SHA-256 and a note on its licence. The app shows the note and downloads them only if the user says yes. The module makes what it needs from them on the Mac.

### Installing

- **Settings → Modules** lists the catalogue: what each module does, its size, the files from elsewhere and their notes, and whether it is installed. Installing, updating and removing each happen when the user clicks, in Programming mode. Nothing is downloaded without a click.
- The catalogue is fetched when the page is opened, and with the app's own check for updates, which already asks GitHub every 6 hours.
- Modules go in the app's data folder, `modules/<id>/<version>/`, not in the project. A project stays small and can move to another Mac. When a project needs a module that is not installed, such as the analysis provider it names, the app says which one, with a button that opens Settings → Modules.
- An update is installed next to the version it replaces, which is removed once nothing runs it.

### The analysis module

The first module, `analysis`:

- Beat This! for beats and downbeats, with its weights in the module.
- Demucs `htdemucs_ft` for stems. The module has the networks' graphs without their weights. The weights are the four files from Meta's own server, `dl.fbaipublicfiles.com/demucs/hybrid_transformer/` (320 MB in all), downloaded only after the user has seen the note on their licence. The module reads them in Rust and fills in the graphs. The spike checked that this works: exported without constant folding, every one of the 533 tensors in a graph is a tensor of Meta's file, by name. Iridian never hands the weights out.
- Hits, levels, bars and sections from the stems, with the same code as the built-in analyser in `iridian-audio`.
- Without the weights, it still finds beats with Beat This!, and finds hits and levels in the mix, as the built-in analyser does.
- ONNX Runtime on the CPU. Not CoreML, which was slower for Beat This!, and needed 2 minutes and 2.5 GB of cache for Demucs.

The built-in analyser, in the app, needs no module. It is the provider until the analysis module is installed, and then the module is, unless the project names a provider of its own.

## Consequences

- The app stays the size it is, and its process never holds a network.
- A second repository, with its own releases, to build, sign, notarise and publish. Publishing a module is a release like the app's, with the owner's yes.
- The catalogue is as safe as the key that signs updates. Whoever has that key can make the app install a module, as they could an update.
- Analysing a song with stems takes about 3.5 minutes on the CPU, almost all of it Demucs. Each song is analysed once and kept in its analysis file, and the app shows progress. A faster Demucs (on the GPU, with WebGPU or Burn) is an update of the module, not of the app.
- Users who want stems download Meta's files under a licence that is not clear, after being told so. Those who do not want that get beats from Beat This!, and hits and levels from the mix.
- A contract is defined per kind of module. A kind that needs more than a program that is started with arguments and prints a result needs an ADR of its own.
- Modules by others would need a review, sandboxing and a way for the user to judge whom they trust. This ADR does not provide them; until another ADR does, only we publish modules.
- Follow-up: the phases of #339 that build the catalogue, Settings → Modules, the analysis module, and its repository.
