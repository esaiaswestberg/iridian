# Getting started

> This is what works today. Iridian is pre-alpha: you build it yourself, and it has [fixtures](fixtures.md), [groups](groups.md), [controls](controls.md), [MIDI and OSC](inputs.md), [Show Lock](show-lock.md) and [outputs](outputs.md). The rest of the guide describes what is planned.

You need a Mac. Lights are optional.

## 1. Build Iridian

Install what is listed under [Building](../../CONTRIBUTING.md#building), then:

```sh
git clone https://github.com/esaiaswestberg/iridian.git
cd iridian
pnpm install
pnpm tauri build
open target/release/bundle/macos/Iridian.app
```

## 2. Create a project

A project is a folder with two files in it. Create a folder named `my-show`, and in it `iridian.json`:

```json
{
  "name": "My Show",
  "outputs": [
    { "type": "artnet", "universe": 1, "host": "127.0.0.1" },
    { "type": "sacn", "universe": 1, "host": "127.0.0.1" }
  ]
}
```

and `src/main.ts`:

```ts
import { fixture } from '@iridian-dmx/sdk'
import { Dimmer } from '@iridian-dmx/fixtures-generic'

const front = fixture(Dimmer, { id: 'front', universe: 1, address: 1 })

front.dimmer.set(0.5)
```

This patches a dimmer at channel 1 of universe 1 and sets it to 50%. Both outputs send to `127.0.0.1`, which is your own Mac, so nothing reaches your lights yet.

## 3. Open it

In Iridian, choose **File → Open Project…** and select `my-show`. Open the **DMX monitor** and **Outputs & devices** panels. Channel 1 is at 128, and both outputs are sending:

![The DMX monitor shows 128 in channel 1, and the outputs panel shows Art-Net and sACN sending at 44 fps](images/first-light.jpg)

Point at a channel to see which fixture uses it.

## 4. Change it

Open `src/main.ts` in your own editor, change `0.5` to `1`, and save. Channel 1 goes to 255 at once.

Now make a mistake, such as `front.dimer.set(1)`, and save. The **Log** panel shows what is wrong and where, and the lights stay as they were:

![The log shows a TypeError at src/main.ts:6 and that the last version that worked is still running](images/error.jpg)

Click the place to open it in your editor. Fix it and save, and the show carries on from there.

For autocompletion in your editor, use [`examples/first-light`](../../examples/first-light) in this repository instead. The packages are not on npm yet.

## 5. Light a light

In **Outputs & devices**, click **Edit** next to Art-Net or sACN and change the IP address to that of your node. Leave it empty to broadcast (Art-Net) or multicast (sACN). macOS may ask whether Iridian can find devices on your network. Allow it.

If nothing happens, check that the node outputs the same universe. Art-Net counts from 0, so universe 1 goes to Art-Net universe 0 unless you say otherwise. See [Outputs & devices](outputs.md).

## If something goes wrong

- **Blackout** (⌘B) sends zeros on every channel.
- **Release all** (⇧⌘R) stops effects, releases cue stacks and clears the programmer.
- **Output** (⇧⌘E) stops sending.

## Next

- [Fixtures](fixtures.md), [Groups](groups.md), [Control surfaces](controls.md)
- [Effects](effects.md) to make things move
- [Time & timeline](timeline.md) for timecoded shows
