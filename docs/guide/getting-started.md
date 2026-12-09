# Getting started

You need a Mac with macOS 14 or later. Lights are optional. Iridian works offline and needs no account.

## 1. Install Iridian

Download `Iridian_1.0.0_universal.dmg` from the [releases](https://github.com/esaiaswestberg/iridian/releases/latest), open it, and drag **Iridian** to **Applications**. To build it yourself instead, see [Building](../../CONTRIBUTING.md#building).

## 2. Create a project

In Iridian, choose **File → New Project…**, name it `my-show` and click **Save**. Iridian makes the project and opens it.

Or, in Terminal, if you have [Node.js](https://nodejs.org):

```sh
npx @iridian-dmx/create my-show
```

and then choose **File → Open Project…** in Iridian and select `my-show`.

A project is a folder. The important files are `iridian.json`, which says where the light goes:

```json
{
  "$schema": "https://raw.githubusercontent.com/esaiaswestberg/iridian/main/packages/sdk/iridian.schema.json",
  "name": "My Show",
  "outputs": [
    { "type": "artnet", "universe": 1, "host": "127.0.0.1" },
    { "type": "sacn", "universe": 1, "host": "127.0.0.1" }
  ]
}
```

and `src/main.ts`, the show:

```ts
import { Dimmer } from '@iridian-dmx/fixtures-generic'
import { fixture } from '@iridian-dmx/sdk'

const front = fixture(Dimmer, { id: 'front', universe: 1, address: 1 })

front.dimmer.set(0.5)
```

This patches a dimmer at channel 1 of universe 1 and sets it to 50%. Both outputs send to `127.0.0.1`, which is your own Mac, so nothing reaches your lights yet.

## 3. Look at it

Open the **DMX monitor** and **Outputs & devices** panels. Channel 1 is at 128, and both outputs are sending:

![The DMX monitor shows 128 in channel 1, and the outputs panel shows Art-Net and sACN sending at 44 fps](images/first-light.jpg)

Point at a channel to see which fixture uses it.

## 4. Change it

Open `src/main.ts` in your own editor, change `0.5` to `1`, and save. Channel 1 goes to 255 at once.

Now make a mistake, such as `front.dimer.set(1)`, and save. The **Log** panel shows what is wrong and where, and the lights stay as they were:

![The log shows a TypeError at src/main.ts:6 and that the last version that worked is still running](images/error.jpg)

Click the place to see it in Iridian's **Editor** panel, which can also open the file in your own editor. Fix it and save, and the show carries on from there.

Editors such as Visual Studio Code complete and check the code as you type, with the typings that Iridian puts in the project's `.iridian` folder when it opens it, or that `npx` installed.

## 5. Light a light

In **Outputs & devices**, click **Edit** next to Art-Net or sACN and change the IP address to that of your node. Leave it empty to broadcast (Art-Net) or multicast (sACN). macOS may ask whether Iridian can find devices on your network. Allow it.

If nothing happens, check that the node outputs the same universe. Art-Net counts from 0, so universe 1 goes to Art-Net universe 0 unless you say otherwise. See [Outputs & devices](outputs.md).

## If something goes wrong

- **Blackout** (⌘B) sends zeros on every channel.
- **Release all** (⇧⌘R) stops effects, releases cue stacks and clears the programmer.
- **Output** (⇧⌘E) stops sending.

If Iridian's window is stuck, ⌃⌥⌘B, ⌃⌥⌘R and ⌃⌥⌘E do the same from any app. They can be changed in **Iridian → Settings**.

## Next

- [Fixtures](fixtures.md), [Groups](groups.md), [Control surfaces](controls.md)
- [Effects](effects.md) to make things move
- [Time & timeline](timeline.md) for timecoded shows
