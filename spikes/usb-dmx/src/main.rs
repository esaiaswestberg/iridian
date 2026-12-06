//! Spike #5: checks USB-DMX interfaces on macOS, using only drivers that ship with the system.

use std::{
    error::Error,
    io::Write,
    time::{Duration, Instant},
};

use nusb::{
    MaybeFuture,
    transfer::{ControlOut, ControlType, Recipient},
};
use serialport::{SerialPort, StopBits};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

const FRAME: Duration = Duration::from_nanos(1_000_000_000 / 44);

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let channel = args.get(2).map_or(Ok(1), |c| c.parse::<usize>())?;
    if !(1..=512).contains(&channel) {
        return Err("the channel must be 1 to 512".into());
    }
    match (args.first().map(String::as_str), args.get(1)) {
        (Some("list"), _) => list(),
        (Some("pro"), Some(path)) => {
            let mut port = serialport::new(path, 57_600)
                .timeout(Duration::from_secs(1))
                .open()?;
            send(channel, |dmx| Ok(port.write_all(&pro_message(dmx))?))
        }
        (Some("open"), Some(path)) => {
            let mut port = serialport::new(path, 250_000)
                .stop_bits(StopBits::Two)
                .timeout(Duration::from_secs(1))
                .open()?;
            send(channel, |dmx| open_dmx(&mut *port, dmx))
        }
        (Some("udmx"), Some(_)) => {
            let device = nusb::list_devices()
                .wait()?
                .find(is_udmx)
                .ok_or("no uDMX found")?
                .open()
                .wait()?;
            send(channel, |dmx| {
                let request = ControlOut {
                    control_type: ControlType::Vendor,
                    recipient: Recipient::Device,
                    // Set a range of channels: `value` is how many, `index` the first.
                    request: 2,
                    value: 512,
                    index: 0,
                    data: dmx,
                };
                Ok(device
                    .control_out(request, Duration::from_millis(500))
                    .wait()?)
            })
        }
        _ => {
            eprintln!(
                "usage: list | pro <port> [channel] | open <port> [channel] | udmx usb [channel]"
            );
            Ok(())
        }
    }
}

/// The USB id is shared by many hobby devices, so the product name has to match as well.
fn is_udmx(d: &nusb::DeviceInfo) -> bool {
    (d.vendor_id(), d.product_id()) == (0x16c0, 0x05dc)
        && d.product_string()
            .is_some_and(|p| p.to_lowercase().contains("udmx"))
}

fn list() -> Result<()> {
    println!("serial ports:");
    for p in serialport::available_ports()? {
        println!("  {} {:?}", p.port_name, p.port_type);
    }
    println!("USB devices:");
    for d in nusb::list_devices().wait()? {
        println!(
            "  {:04x}:{:04x} {} {} {}",
            d.vendor_id(),
            d.product_id(),
            d.manufacturer_string().unwrap_or("?"),
            d.product_string().unwrap_or("?"),
            if is_udmx(&d) { "<- uDMX" } else { "" },
        );
    }
    Ok(())
}

/// Enttec's "send DMX" message: label 6, with a length and a zero start code.
fn pro_message(dmx: &[u8; 512]) -> Vec<u8> {
    let length = (dmx.len() as u16 + 1).to_le_bytes();
    let mut m = vec![0x7e, 6, length[0], length[1], 0];
    m.extend_from_slice(dmx);
    m.push(0xe7);
    m
}

/// The interface is a bare serial converter, so the computer has to time the break itself. DMX sets
/// minimum lengths for the break and the mark after it, and tolerates much longer ones.
fn open_dmx(port: &mut dyn SerialPort, dmx: &[u8; 512]) -> Result<()> {
    port.set_break()?;
    std::thread::sleep(Duration::from_micros(120));
    port.clear_break()?;
    std::thread::sleep(Duration::from_micros(20));
    let mut m = vec![0];
    m.extend_from_slice(dmx);
    port.write_all(&m)?;
    port.flush()?;
    Ok(())
}

/// Fades one channel up and down for 10 s, leaving the rest at zero, and reports the timing.
fn send(channel: usize, mut frame: impl FnMut(&[u8; 512]) -> Result<()>) -> Result<()> {
    println!("fading channel {channel} for 10 s, all others at zero");
    let mut dmx = [0; 512];
    let (mut gaps, mut costs) = (vec![], vec![]);
    let start = Instant::now();
    let mut last: Option<Instant> = None;
    for n in 0.. {
        let deadline = start + FRAME * n;
        std::thread::sleep(deadline.saturating_duration_since(Instant::now()));
        let now = Instant::now();
        if let Some(last) = last.replace(now) {
            gaps.push(now - last);
        }
        let t = start.elapsed().as_secs_f64();
        if t > 10.0 {
            break;
        }
        dmx[channel - 1] = ((0.5 - 0.5 * (t * std::f64::consts::TAU / 2.0).cos()) * 255.0) as u8;
        frame(&dmx)?;
        costs.push(now.elapsed());
    }
    dmx.fill(0);
    frame(&dmx)?;
    println!(
        "{:.1} frames per second",
        gaps.len() as f64 / start.elapsed().as_secs_f64()
    );
    for (name, v) in [("between frames", &mut gaps), ("to send one", &mut costs)] {
        v.sort();
        println!(
            "{name}: median {:?}, 99% {:?}, max {:?}",
            v[v.len() / 2],
            v[v.len() * 99 / 100],
            v[v.len() - 1]
        );
    }
    println!("did the light fade smoothly, with no flicker?");
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use super::*;

    #[test]
    fn pro_message_reaches_the_other_end_of_a_serial_port() {
        let (mut ours, mut theirs) = serialport::TTYPort::pair().unwrap();
        theirs.set_timeout(Duration::from_secs(1)).unwrap();
        let mut dmx = [0; 512];
        (dmx[0], dmx[511]) = (10, 20);
        let mut got = vec![0; 518];
        std::thread::scope(|s| {
            s.spawn(|| ours.write_all(&pro_message(&dmx)).unwrap());
            theirs.read_exact(&mut got).unwrap();
        });
        assert_eq!(got[..5], [0x7e, 6, 0x01, 0x02, 0]);
        assert_eq!((got[5], got[516], got[517]), (10, 20, 0xe7));
    }
}
