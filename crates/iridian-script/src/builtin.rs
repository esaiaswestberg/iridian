//! Modules that come with Iridian instead of from the project.

use deno_core::ModuleSpecifier;

/// The scheme of built-in modules. Project code can only reach them by their public names.
pub const SCHEME: &str = "iridian";

pub const SDK: &str = "iridian://sdk/index.ts";
const FIXTURES_GENERIC: &str = "iridian://fixtures-generic/index.ts";

const FILES: &[(&str, &str)] = &[
    (SDK, include_str!("../../../packages/sdk/src/index.ts")),
    (
        "iridian://sdk/bridge.ts",
        include_str!("../../../packages/sdk/src/bridge.ts"),
    ),
    (
        "iridian://sdk/color.ts",
        include_str!("../../../packages/sdk/src/color.ts"),
    ),
    (
        "iridian://sdk/definition.ts",
        include_str!("../../../packages/sdk/src/definition.ts"),
    ),
    (
        "iridian://sdk/fixture.ts",
        include_str!("../../../packages/sdk/src/fixture.ts"),
    ),
    (
        "iridian://sdk/output.ts",
        include_str!("../../../packages/sdk/src/output.ts"),
    ),
    (
        "iridian://sdk/universe.ts",
        include_str!("../../../packages/sdk/src/universe.ts"),
    ),
    (
        "iridian://sdk/vector.ts",
        include_str!("../../../packages/sdk/src/vector.ts"),
    ),
    (
        FIXTURES_GENERIC,
        include_str!("../../../packages/fixtures-generic/src/index.ts"),
    ),
];

/// The built-in module that a package name stands for.
pub fn package(name: &str) -> Option<ModuleSpecifier> {
    let url = match name {
        "@iridian/sdk" => SDK,
        "@iridian/fixtures-generic" => FIXTURES_GENERIC,
        _ => return None,
    };
    Some(ModuleSpecifier::parse(url).expect("a valid URL"))
}

/// The source of a built-in module.
pub fn source(specifier: &ModuleSpecifier) -> Option<&'static str> {
    let file = FILES.iter().find(|(url, _)| *url == specifier.as_str());
    file.map(|(_, source)| *source)
}
