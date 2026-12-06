# ADR-0008: Stage coordinate system

- **Status:** Accepted
- **Date:** 2026-12-06

## Context

Fixture positions, stage geometry and imported models need one convention.

## Decision

Metres and degrees. Right-handed and **Y-up**. The origin is at downstage centre, floor level. +X is toward the audience's right (stage left), +Z is toward the audience. Rotation `[x, y, z]` is applied in Y→X→Z order, and a zero rotation hangs a fixture pointing down.

## Consequences

- Matches glTF and three.js, so venue models import without conversion.
- CAD (Z-up) imports need an axis conversion option.
