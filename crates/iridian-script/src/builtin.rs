//! Modules that come with Iridian instead of from the project.

use deno_core::ModuleSpecifier;

/// The scheme of built-in modules. Project code can only reach them by their public names.
pub const SCHEME: &str = "iridian";

pub const SDK: &str = "iridian://sdk/index.ts";
const STAGE: &str = "iridian://sdk/stage.ts";
const FIXTURES_GENERIC: &str = "iridian://fixtures-generic/index.ts";

/// The files of packages, by URL.
macro_rules! files {
    ($($package:literal: $($file:literal)*;)*) => {
        &[$($((
            concat!("iridian://", $package, "/", $file),
            include_str!(concat!("../../../packages/", $package, "/src/", $file)),
        ),)*)*]
    };
}

const FILES: &[(&str, &str)] = files! {
    "sdk":
        "index.ts" "attribute.ts" "audio.ts" "binding.ts" "bridge.ts" "callback.ts" "color.ts" "control.ts" "cue.ts" "definition.ts" "effect.ts" "fixture.ts"
        "frame.ts" "generator.ts" "group.ts" "input.ts" "layer.ts" "midi.ts" "osc.ts" "output.ts" "owner.ts" "parameter.ts" "playback.ts" "recording.ts" "rig.ts" "select.ts" "signal.ts" "stage.ts" "surface.ts" "tempo.ts" "song.ts" "timeline.ts" "timer.ts" "track.ts" "transport.ts" "universe.ts"
        "vector.ts";
    "fixtures-generic": "index.ts";
};

/// The built-in module that a package name stands for. Projects written before the packages were renamed
/// (see ADR-0025) import them as `@iridian/...`, which still works.
pub fn package(name: &str) -> Option<ModuleSpecifier> {
    let url = match name {
        "@iridian-dmx/sdk" | "@iridian/sdk" => SDK,
        "@iridian-dmx/sdk/stage" | "@iridian/sdk/stage" => STAGE,
        "@iridian-dmx/fixtures-generic" | "@iridian/fixtures-generic" => FIXTURES_GENERIC,
        _ => return None,
    };
    Some(ModuleSpecifier::parse(url).expect("a valid URL"))
}

/// The source of a built-in module.
pub fn source(specifier: &ModuleSpecifier) -> Option<&'static str> {
    let file = FILES.iter().find(|(url, _)| *url == specifier.as_str());
    file.map(|(_, source)| *source)
}
