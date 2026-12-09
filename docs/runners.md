# Runners of our own

For maintainers. GitHub's macOS runners are sometimes backed up for hours, so CI's macOS jobs and the release run on a Mac of our own when they can, with GitHub's [self-hosted runner](https://docs.github.com/en/actions/hosting-your-own-runners), and on GitHub's runners otherwise. See [ADR-0026](adr/0026-own-runners.md) for why it is done this way.

## Which runner a job gets

Before the Rust and TypeScript jobs of CI, and before the release job, a short job on GitHub's Linux runners ([`pick-runner.yml`](../.github/workflows/pick-runner.yml)) chooses where they run. It picks our own runners only if all of these hold, and `macos-latest` otherwise:

- The repository variable for the job names our runners' label: `CI_RUNNER` (`iridian`) for CI, `RELEASE_RUNNER` (`iridian-release`) for the release.
- The run is the owner's own code: pushed by the owner, and for a pull request, from a branch of this repository. Pull requests from forks always run on GitHub's runners, even when the owner pushes to them, as do bots such as Dependabot.
- The secret `RUNNER_STATUS_TOKEN` is set, and one of our runners with that label is online.

Our own runners have no MIDI server: macOS only starts it for someone logged in, and they run as services. Their services set `IRIDIAN_NO_MIDI_SERVER`, so the tests with MIDI devices (`tests/midi.rs` of `iridian-io-input` and `iridian-show`) are skipped there, with a note in the log. The **MIDI** job runs them on GitHub's macOS runners after every push to main, but not for pull requests, which so never wait for those runners.

It checks once, as the run starts. A job that our runners have been given waits for them, also when they are busy or the Mac goes off afterwards. The Benchmark job always runs on GitHub's Linux runners, which its limits are measured for, and the npm workflow too, as npm's trusted publishing only works there.

## Keeping them safe

The release job runs on these runners with the signing certificate and the update key, so nothing else that could leave something behind for it may run there:

- Only the owner's own code runs there (above). Workflows from pull requests by outside contributors also only run once approved: Settings → Actions → General, or `gh api -X PUT repos/esaiaswestberg/iridian/actions/permissions/fork-pr-contributor-approval -f approval_policy=all_external_contributors`.
- The runners have only the labels `iridian` and `iridian-release`, and none of the default ones (`self-hosted`, `macOS`, `ARM64`), so a workflow can only reach them through the picker.
- They run as a standard macOS user of their own, `runner`, hidden from the login window, which cannot use your keychain. Every local user is in the group `staff`, which can usually open your home folder and read much of it, so close it: `chmod 700 ~`.
- Stop them while measuring timing on that Mac, such as during a soak test. Jobs then go to GitHub's runners.

## Setting them up, once

### The user

It asks for your password and then for the new user's:

```bash
sudo sysadminctl -addUser runner -fullName "GitHub runner" -password -
```

Hide it from the login window and from Users & Groups:

```bash
sudo dscl . create /Users/runner IsHidden 1
```

`runner` should not appear here, or it is also shown when the Mac starts up with FileVault; if it does, `sudo fdesetup remove -user runner`:

```bash
sudo fdesetup list
```

### Each runner

There are two, `iridian` and `iridian-2`, so that CI's two jobs run side by side and a release does not wait behind CI. Each has its own folder in `~/runners` of the user `runner`, and its own Rust there. Not in Desktop, Documents or Downloads: macOS keeps a service from opening those.

Open a shell as `runner`:

```bash
sudo -iu runner
```

Then on GitHub, under Settings → Actions → Runners → **New self-hosted runner**, choose macOS and ARM64, and run its **Download** commands, but in the runner's own folder rather than in `actions-runner`: `mkdir -p ~/runners/iridian && cd ~/runners/iridian` (or `iridian-2`), then the `curl`, the `shasum` check and `tar`. From its **Configure** command, use only the token, in place of `TOKEN` (it is valid for an hour):

```bash
./config.sh --url https://github.com/esaiaswestberg/iridian --token TOKEN --name "$(scutil --get LocalHostName)-$(basename "$PWD")" --labels iridian,iridian-release --no-default-labels --unattended
```

Then `exit`, and in this repository, as yourself, let launchd run it whenever the Mac is on, without anyone logged in, and start it again if it stops:

```bash
sudo install -m 644 -o root -g wheel scripts/runners/iridian.plist /Library/LaunchDaemons/io.github.esaiaswestberg.runner.iridian.plist
```

```bash
sudo launchctl bootstrap system /Library/LaunchDaemons/io.github.esaiaswestberg.runner.iridian.plist
```

For the second, the same with `iridian-2`. Its output is in `/Users/runner/runners/iridian/runner.log`, and GitHub shows it as Idle under Settings → Actions → Runners.

### The token and the variables

The picker asks GitHub which runners are online, which the workflows' own token may not. Make a [fine-grained personal access token](https://github.com/settings/personal-access-tokens/new) with the resource owner `esaiaswestberg`, **Only select repositories** → `iridian`, and under Repository permissions only **Administration: Read-only**. Then, as it asks for the value:

```bash
gh secret set RUNNER_STATUS_TOKEN
```

When it expires, jobs run on GitHub's runners, with a warning in the picker's log, until it is replaced the same way.

```bash
gh variable set CI_RUNNER --body iridian
```

```bash
gh variable set RELEASE_RUNNER --body iridian-release
```

Deleting a variable (`gh variable delete CI_RUNNER`) sends those jobs back to GitHub's runners.

## Stopping and starting them

For a while, such as during a soak test:

```bash
sudo launchctl bootout system/io.github.esaiaswestberg.runner.iridian && sudo launchctl bootout system/io.github.esaiaswestberg.runner.iridian-2
```

And again:

```bash
sudo launchctl bootstrap system /Library/LaunchDaemons/io.github.esaiaswestberg.runner.iridian.plist && sudo launchctl bootstrap system /Library/LaunchDaemons/io.github.esaiaswestberg.runner.iridian-2.plist
```

To remove one: stop it, `sudo rm` its file in `/Library/LaunchDaemons`, and run `./config.sh remove` in its folder as `runner`, with a token from the same page. With both gone, `sudo sysadminctl -deleteUser runner`.
