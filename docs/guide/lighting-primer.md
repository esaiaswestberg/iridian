# Lighting primer (for developers)

This is everything you need to know about stage lighting to use Iridian. If you have programmed a lighting console before, skip it.

## Lights are dumb receivers

A light (a **fixture**) has no idea what show it is in. It listens to a stream of numbers on a cable and does what those numbers say. That stream is **DMX512**.

- A DMX stream carries **512 slots** (channels), and each holds a number from **0 to 255**.
- The stream repeats about **44 times per second**.
- One set of 512 slots is a **universe**. Big rigs use many universes.

## Each fixture uses a few slots

When you install a fixture you set its **address** on the fixture itself (e.g. 17). It then reads its slots starting from there. A simple RGB par in "3-channel mode" reads:

| Slot | Meaning |
|---|---|
| 17 | Red 0–255 |
| 18 | Green 0–255 |
| 19 | Blue 0–255 |

A moving head might use 20 slots, covering pan, tilt, fine pan and fine tilt, dimmer, shutter or strobe, colour wheel, gobo wheel, zoom, focus, and so on. Many fixtures have several **modes** with different slot layouts. Telling the software which fixture is at which address, in which mode, is called **patching**.

## Not every slot is a smooth dial

- Some slots are continuous (dimmer 0 = off, 255 = full).
- Some are **ranges**: on a colour wheel, 0–9 might be white, 10–19 red, 20–29 blue, and 128–255 "spin the wheel".
- Some features use two slots for precision, e.g. **pan** and **pan fine** (16-bit).

This is why Iridian uses **attributes**. You write `fixture.color.set('red')` and the fixture definition knows whether that means mixing RGB, setting CMY flags, or picking the nearest slot on a colour wheel.

## How DMX gets to the lights

- **USB-DMX interface:** a USB dongle with a DMX socket, usually carrying one or two universes (e.g. Enttec DMX USB Pro).
- **Network:** **Art-Net** or **sACN** over Ethernet to a **node**, which converts it to DMX cables. These are used for many universes.
- Fixtures are **daisy-chained** on a DMX cable, and all of them on a cable see the same universe.

## Things consoles do that you'll meet in Iridian

- **Groups:** "all the washes" or "the left side", so you control many fixtures at once.
- **Effects:** movement or colour that changes over time, often spread across a group ("fanned") so each fixture is slightly offset.
- **Cues:** saved looks that you step through with GO, fading between them.
- **HTP and LTP:** when two things want the same slot, *Highest Takes Precedence* (common for intensity) or *Latest Takes Precedence* (common for everything else). Iridian generalises this into **layers**. See [Effects](effects.md).
- **Timecode:** a clock signal from the band's playback or DAW, so cues fire at exactly the same point in the song every night.
- **The programmer:** a scratchpad where you manually set lights, e.g. to point moving heads at the singer's mark during setup ("focusing").

## Safety notes

- Strobes and fast flashing can trigger photosensitive epilepsy, so be careful with effects in public spaces.
- Hazers and smoke machines need ventilation and venue permission, and some trigger fire alarms.
- Moving heads move suddenly when DMX values jump. Keep people clear while programming.
