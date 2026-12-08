//! Pretends to be RDM devices, to try out RDM without any:
//!
//! ```sh
//! cargo run -p iridian-io-dmx --features simulator --example rdm_simulator
//! ```
//!
//! There is an Art-Net node on this computer, and an Enttec Pro on a pseudo-terminal. It says what to write in
//! `iridian.json`. Whatever is changed on a device is printed.

use std::{
    collections::BTreeMap,
    io,
    net::{Ipv4Addr, SocketAddrV4},
    time::{Duration, Instant},
};

use iridian_io_dmx::rdm::{
    Uid,
    simulator::{SimulatedLine, SimulatedNode, SimulatedPro},
};

/// Not the standard one, which Iridian itself uses.
const PORT: u16 = 6464;

fn main() -> io::Result<()> {
    let node_line = SimulatedLine::default();
    let wash = [("11ch", 11), ("16ch", 16)];
    let pars = [("4ch", 4), ("5ch", 5)];
    let node_devices = [
        (Uid::new(0x7ff1, 1), "Moving Wash", 1, &wash[..]),
        (Uid::new(0x7ff1, 2), "Moving Wash", 21, &wash[..]),
        (Uid::new(0x7ff1, 3), "RGBW Par", 101, &pars[..]),
        (Uid::new(0x7ff2, 0x10), "Hazer", 200, &[("2ch", 2)][..]),
    ];
    for (uid, model, address, personalities) in node_devices {
        node_line.add(uid, model, address, personalities);
        node_line.change(uid, |device| device.manufacturer = "Generic".into());
    }
    let pro_line = SimulatedLine::default();
    let pro_devices = [
        (Uid::new(0x7ff1, 0x100), "RGBW Par", 1, &pars[..]),
        (Uid::new(0x7ff1, 0x101), "RGBW Par", 1, &pars[..]),
        (Uid::new(0x7ff3, 7), "Strobe", 50, &[("Simple", 2)][..]),
    ];
    for (uid, model, address, personalities) in pro_devices {
        pro_line.add(uid, model, address, personalities);
        pro_line.change(uid, |device| {
            device.manufacturer = "Generic".into();
            device.temperature = Some(418);
        });
    }

    // Something to look at.
    node_line.change(Uid::new(0x7ff1, 2), |device| device.temperature = Some(870));
    node_line.change(Uid::new(0x7ff1, 2), |device| {
        device.messages = vec![(3, 0x21)]
    });
    node_line.change(Uid::new(0x7ff2, 0x10), |device| {
        device.messages = vec![(4, 0x52)]
    });

    let address = SocketAddrV4::new(Ipv4Addr::LOCALHOST, PORT);
    let lines = BTreeMap::from([(0, node_line.clone())]);
    let _node = SimulatedNode::start(address, lines)?;
    let pro = SimulatedPro::start(pro_line.clone())?;
    let path = pro.path();
    println!(
        r#"In iridian.json:

"outputs": [
  {{ "type": "artnet", "universe": 1, "artnetUniverse": 0, "host": "127.0.0.1", "port": {PORT} }},
  {{ "type": "enttec-pro", "universe": 2, "device": "{path}" }}
]
"#
    );

    let lines = [("Art-Net", node_line), ("Enttec Pro", pro_line)];
    let mut reported = Instant::now();
    loop {
        std::thread::sleep(Duration::from_millis(200));
        for (name, line) in &lines {
            for (uid, pid, data) in line.take_changes() {
                println!("{name}: {uid} is told to set {pid:#06x} to {data:?}");
            }
        }
        if reported.elapsed() >= Duration::from_secs(5) {
            for (name, line) in &lines {
                let frames = line.take_frames();
                if frames.len() > 1 {
                    let gaps = frames.windows(2).map(|pair| pair[1].0 - pair[0].0);
                    let longest = gaps.max().unwrap_or_default().as_millis();
                    let rate = frames.len() as f32 / reported.elapsed().as_secs_f32();
                    println!("{name}: {rate:.1} frames per second, {longest} ms apart at most");
                }
            }
            reported = Instant::now();
        }
    }
}
