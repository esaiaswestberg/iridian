# ADR-0005: Control surfaces are declared in code only

- **Status:** Accepted
- **Date:** 2026-12-06

## Context

Controls could be placed in the UI and bound in code, declared in code, or both with two-way sync.

## Decision

Surfaces and controls are **declared in code only**. The UI renders and operates them. Layout changes are code changes, and hot reload shows them immediately.

## Consequences

- A single source of truth that is diffable and versionable.
- No UI-to-code write-back in v1.
- A drag-and-drop layout editor that writes code is a possible post-v1 feature.
