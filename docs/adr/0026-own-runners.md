# ADR-0026: Our own runners for CI, for the owner's own code, with GitHub's as a fallback

- **Status:** Accepted
- **Date:** 2026-12-09

## Context

GitHub's macOS runners were backed up for hours during M7 and M8: CI waited, and a test release got no runner for 15 minutes. The maintainer has a Mac that can run jobs, with GitHub's self-hosted runner.

The repository is public. Anyone can open a pull request, and CI runs for pull requests. The release job runs with the Developer ID certificate, the notary key and the update key. A job on a self-hosted runner can leave things behind on it, such as a changed shell profile, toolchain or a process that keeps running, which a later job on the same runner and user would pick up. A pull request from a fork that ran on the runner could so reach the keys of a release job on the same runner, put its own code into a signed release, or tamper with later CI runs.

GitHub chooses a job's runner as it is queued, and a job waits up to a day for a runner with its labels: there is no fallback to another runner.

## Options considered

1. **Only GitHub's runners.** Safe and simple, but CI and releases wait when GitHub's macOS runners are backed up.
2. **Our own runners for every job.** Fork pull requests would run where the release does. Approving each run helps, but then everything depends on reading every pull request for this.
3. **Our own runners for the owner's own code, GitHub's for the rest, chosen per run.** A short job on GitHub's Linux runners, which are rarely backed up, decides before the macOS jobs: our own runners if the run is the owner's own code and one of them is online, otherwise GitHub's.

## Decision

Option 3 ([`pick-runner.yml`](../../.github/workflows/pick-runner.yml), set up as in [Runners of our own](../runners.md)).

- The owner's own code means: `github.actor` is the repository owner, and for a pull request, its branch is in this repository. The actor alone would not do: the owner pushing to a fork's pull request becomes its actor, but its commits stay the fork's. Bots, such as Dependabot, are not the owner either.
- Only the macOS jobs of CI move. The release stays on GitHub's runners: on ours, services with nobody logged in, `codesign` fails with `errSecInternalComponent` even with the keychain unlocked and Apple's intermediate certificate in it (tried with the test tags v1.0.0-rc.2 and rc.3). Keeping the signing keys off this Mac also removes the worst of the risk above. The Benchmark job keeps GitHub's Linux runners, which its limits are measured on, and npm's trusted publishing only works on GitHub's runners.
- The runners have only labels of their own, without `self-hosted` and the other defaults, so a workflow, or a pull request that changes one, can only reach them by naming them. They run as a hidden standard user of their own, from launchd, with Rust of their own each.
- Asking GitHub which runners are online needs a token that may read the repository's administration settings, which the workflows' own token may not. It is a fine-grained token, read-only, for this repository only, in the secret `RUNNER_STATUS_TOKEN`. Fork pull requests do not get it, and do not need it.

## Consequences

- When the Mac is on, CI does not wait for GitHub's macOS runners; when it is off, or the token has expired, they run there as before. Every run takes about 15 s longer for the picker.
- The choice is made once per run. A job given to our runners waits for them, also if the Mac goes off afterwards; it can be cancelled and run again.
- macOS starts no MIDI server without a login, so our runners skip the tests with MIDI devices, and a job on GitHub's macOS runners runs them after each push to main. A pull request that breaks MIDI is so only noticed once merged, unless its tests were also run on a Mac that someone is logged in to.
- Jobs on the Mac use its CPU fully. The runners have to be stopped while timing is measured on it, such as during a soak test.
- A merged pull request from a fork runs on our runners when it reaches main. That is code the maintainer has reviewed and merged, which releases are built from anyway.
