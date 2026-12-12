# Outputs & devices

Outputs are configured in `iridian.json` (or in the **Outputs & devices** panel, which writes to that file), with machine-specific details in `.iridian/local.json`.

```json
"outputs": [
  { "type": "artnet", "universes": [1, 2, 3, 4], "host": "2.0.0.10", "startUniverse": 0 },
  { "type": "sacn", "universes": "5-260", "priority": 100 },
  { "type": "enttec-pro", "universe": 1, "device": "auto" },
  { "type": "open-dmx", "universe": 2, "device": "EN123456" },
  { "type": "dmxking", "universes": [3, 4], "device": "auto" }
]
```

| Type | Notes |
|---|---|
| `artnet` | Art-Net 4. Unicast to `host` or broadcast. Supports ArtPoll discovery and ArtSync |
| `sacn` | E1.31. Multicast or unicast, configurable priority and source name, with universe sync |
| `enttec-pro` | Enttec DMX USB Pro / Pro Mk2 (first port only) |
| `open-dmx` | Enttec Open DMX and other plain FTDI adapters. They cannot be told from other serial adapters, so they need a `device` |
| `dmxking` | DMXking ultraDMX family, with one or two universes |
| `udmx` | Anyma uDMX and clones |
| `eurolite` | Eurolite USB-DMX512 PRO. The MK2 cannot be told from other serial adapters, so it needs a `device` |

All outputs also accept a `name`, and `"enabled": false` to leave one out. Network outputs accept a `port`, if it is not the standard one, and the `interface` to broadcast or multicast on: a name such as `en0`, or its IP address. If left out, macOS chooses.

Changes to `iridian.json` take effect when it is saved, without restarting the show. Changes to `.iridian/local.json` take effect when the project is opened again. Outputs that stay the same are not interrupted.

`universes` is a list such as `[1, 2, 5]` or a string such as `"1-4, 7"`.

### Art-Net

| Key | Description |
|---|---|
| `host` | The node's IP address, for unicast. A broadcast address such as `2.255.255.255` also works. If left out, packets are broadcast |
| `universe` + `artnetUniverse` | Sends one universe to the given Art-Net universe |
| `universes` + `startUniverse` | Sends the listed universes, in order, to consecutive Art-Net universes |
| `sync` | `true` sends ArtSync after each frame, so that nodes show all its universes at the same moment. Default `false` |

Art-Net universes count from 0, and combine net, sub-net and universe into one number: `net × 256 + subnet × 16 + universe`. If neither `artnetUniverse` nor `startUniverse` is given, Iridian universe 1 goes to Art-Net universe 0, 2 to 1, and so on.

Iridian looks for nodes at the addresses its Art-Net outputs send to, every three seconds.

### sACN

| Key | Description |
|---|---|
| `universe` or `universes` | The universes to send, from 1 to 63999. They keep their numbers |
| `host` | A receiver's IP address, for unicast. If left out, packets are multicast |
| `priority` | 0–200, default `100`. Receivers follow the source with the highest |
| `sourceName` | The name shown by receivers. Defaults to the show's name |
| `syncUniverse` | If set, receivers show all universes of a frame at the same moment, using this universe number for synchronisation |

When an output is disabled or the project closes, Iridian ends its sACN streams, so receivers switch to another source at once. Receivers recognise a source by an id that is stored in `.iridian/sacn-cid`.

Every 10 seconds, Iridian announces which universes it is sending (universe discovery), to the same place that it sends them to: by multicast, or only to the `host`.

### USB interfaces

USB interfaces need no drivers. Set `device` to the serial number of the interface, which is usually printed on it, or to the path of its serial port, such as `/dev/cu.usbserial-EN123456` (a uDMX only by its serial number). If it is `"auto"` or left out, Iridian uses the only interface of that type, and asks for a serial number if there are several.

An interface can be unplugged and plugged in again at any time. Many interfaces keep sending the last values they got by themselves, even after the output is disabled.

Open DMX interfaces do nothing by themselves, so the computer times every frame. They get about 36 frames per second, and may get fewer if the computer is busy, which may be seen as flicker. They stop sending when the output is disabled, and most fixtures then go dark or hold. For shows that matter, use an interface that does its own timing.

> Of the USB interfaces, only Open DMX has been tested on hardware, with a DSD TECH SH-RS09B cable, and not with fixtures yet ([#156](https://github.com/esaiaswestberg/iridian/issues/156)). The second port of the Pro Mk2 does not work yet, as [Enttec provides its API only on request](https://support.enttec.com/legacy-product/dmx-usb-pro-mk2-70314/dmx-usb-pro-mk2-api).

## Universes

One universe can be sent to several outputs, and an output can carry many universes. Iridian internally supports any number of universes. The practical limit depends on the network and the hardware.

Universes are only sent if the show uses them, by patching a fixture or writing to a channel. From then on they are sent in every frame until the project closes, even if nothing changes, so that a lost packet or a restarted node is corrected at once.

## Output control

- **Output enable:** a global toggle (⇧⌘E), plus one per output in the **Outputs & devices** panel. When an output is disabled it stops sending, which is not the same as sending zeros. It stays disabled, whatever else changes in `iridian.json`, until its own `enabled` does. The global toggle stays off if you open another project.
- **Release all:** stops all effects, releases all cue stacks and clears the programmer, at once (⇧⌘R). What your code sets otherwise stays. From code, use `releaseAll()`, or `releaseAll(2)` to fade over two seconds.
- **Blackout:** sends zeros on all channels (⌘B). From code, use `output.blackout()` and `output.blackout(false)`.
- **DMX monitor:** a live grid of channel values per universe, showing which fixture owns each channel.

## RDM

On outputs that support it (Enttec Pro, Art-Net, and the first port of DMXking interfaces), Iridian can:

- discover devices on a universe (manufacturer, model, DMX footprint, current address and mode),
- set the DMX address, personality (mode) and device label,
- identify a device (flash it),
- read sensors and status where reported.

The **RDM panel** lists discovered devices next to the patch, per universe:

- **Look for devices** finds them, on all outputs that are on.
- Click a device to set its address, mode or label, and to see its sensors. **Identify** has it show where it is, until you click again.
- It flags **mismatches**: devices with another address or mode than the fixture they seem to be, several with the same address, and fixtures that no device was found for. If it is clear what to change on the device, there is a button for it.
- **Generate code** writes the `fixture()` calls for devices that are not patched. If the show already has a fixture of the same kind, going by the names of manufacturer and model, its definition is imported. Otherwise there is a `TODO` where you import one.

A device that will not do what it is told, or says so but does not, has that next to it.

Devices are only looked for when you click, and only changed when you click. Looking changes nothing on them, and the lights go on meanwhile. Over USB, it takes some seconds, and fewer frames may be sent during that time, as RDM needs the same cable.

> RDM has been tested with simulated devices only, and not on any real interface or fixture ([#284](https://github.com/esaiaswestberg/iridian/issues/284)).
