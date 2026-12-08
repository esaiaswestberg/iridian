//! Receives sACN on 127.0.0.1 and reports what arrived and how evenly, to tell whether Iridian sends as it
//! should. It says when packets arrived according to the system, as this program may itself be late.
//!
//! ```sh
//! cargo run --release -p iridian-io-dmx --example sacn_receiver -- 60
//! ```
//!
//! Stops after that many seconds. With a second number, it also reports each time that many have passed.

use std::{
    collections::BTreeMap,
    io,
    mem::{size_of, zeroed},
    net::{Ipv4Addr, SocketAddrV4, UdpSocket},
    os::fd::AsRawFd,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use iridian_io_dmx::sacn::PORT;
use socket2::{Domain, SockRef, Socket, Type};

/// The vector of the packets with universe discovery.
const EXTENDED: [u8; 4] = [0, 0, 0, 8];

#[derive(Default)]
struct Universe {
    last: Option<(Duration, u8)>,
}

/// What has happened since the last report.
#[derive(Default)]
struct Report {
    packets: u64,
    lost: u64,
    terminated: u64,
    other: u64,
    /// The time between the packets of each universe.
    gaps: Vec<Duration>,
    /// From the first to the last packet of a frame.
    spans: Vec<Duration>,
    /// How long packets waited for this program.
    worst_wait: Duration,
    /// The longest gaps, with when they ended and their universe.
    long: Vec<(Duration, Duration, u16)>,
}

impl Report {
    fn print(mut self, title: &str, universes: usize, seconds: f64) {
        let percentiles = |times: &mut Vec<Duration>| {
            times.sort();
            let at = |part: f64| match times.len() {
                0 => 0.0,
                n => times[((n - 1) as f64 * part) as usize].as_secs_f64() * 1e3,
            };
            format!(
                "median {:.2}, 99% {:.2}, longest {:.2} ms",
                at(0.5),
                at(0.99),
                at(1.0)
            )
        };
        println!(
            "{title}: {} packets in {seconds:.1} s, {} lost, {} ends of streams, {} others. {universes} universes",
            self.packets, self.lost, self.terminated, self.other
        );
        println!("  between frames: {}", percentiles(&mut self.gaps));
        println!("  within a frame: {}", percentiles(&mut self.spans));
        println!(
            "  this program was up to {:.2} ms late to read them",
            self.worst_wait.as_secs_f64() * 1e3
        );
        self.long.sort_by(|a, b| b.cmp(a));
        for (gap, at, universe) in self.long.iter().take(5) {
            println!(
                "  {:.2} ms until {:.3}, universe {universe}",
                gap.as_secs_f64() * 1e3,
                at.as_secs_f64()
            );
        }
    }
}

fn main() -> io::Result<()> {
    let mut arguments = std::env::args().skip(1);
    let mut seconds = || arguments.next().map(|s| s.parse().expect("seconds"));
    let length = Duration::from_secs_f64(seconds().unwrap_or(10.0));
    let interval = seconds().map(Duration::from_secs_f64);

    let socket = Socket::new(Domain::IPV4, Type::DGRAM, None)?;
    socket.set_recv_buffer_size(4 << 20)?;
    socket.bind(&SocketAddrV4::new(Ipv4Addr::LOCALHOST, PORT).into())?;
    let socket = UdpSocket::from(socket);
    SockRef::from(&socket).set_read_timeout(Some(Duration::from_millis(100)))?;
    let on: libc::c_int = 1;
    // SAFETY: passes a pointer to a local with its size.
    let result = unsafe {
        libc::setsockopt(
            socket.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_TIMESTAMP,
            (&raw const on).cast(),
            size_of::<libc::c_int>() as u32,
        )
    };
    if result != 0 {
        return Err(io::Error::last_os_error());
    }

    let mut universes: BTreeMap<u16, Universe> = BTreeMap::new();
    let mut report = Report::default();
    let mut frame: Option<(Duration, Duration)> = None;
    let start = Instant::now();
    let mut reported = start;
    while start.elapsed() < length {
        if let Some(interval) = interval
            && reported.elapsed() >= interval
        {
            let seconds = reported.elapsed().as_secs_f64();
            let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
            let title = format!("{:.0}", now.as_secs_f64());
            std::mem::take(&mut report).print(&title, universes.len(), seconds);
            reported = Instant::now();
        }
        let mut packet = [0; 1500];
        let Some((length, at)) = receive(&socket, &mut packet)? else {
            continue;
        };
        let packet = &packet[..length];
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
        report.worst_wait = report.worst_wait.max(now.saturating_sub(at));
        if length != 638 || packet[18..22] == EXTENDED {
            report.other += 1;
            continue;
        }
        report.packets += 1;
        let id = u16::from_be_bytes([packet[113], packet[114]]);
        let (sequence, options) = (packet[111], packet[112]);
        let universe = universes.entry(id).or_default();
        if options & 0x40 != 0 {
            report.terminated += 1;
            universe.last = None;
            continue;
        }
        if let Some((before, last)) = universe.last {
            let gap = at.saturating_sub(before);
            report.lost += u64::from(sequence.wrapping_sub(last).wrapping_sub(1));
            report.gaps.push(gap);
            if gap > Duration::from_millis(28) {
                report.long.push((gap, at, id));
            }
        }
        universe.last = Some((at, sequence));
        // Those of one frame come right after each other.
        frame = match frame {
            Some((first, last)) if at.saturating_sub(last) < Duration::from_millis(5) => {
                Some((first, at))
            }
            previous => {
                report
                    .spans
                    .extend(previous.map(|(first, last)| last.saturating_sub(first)));
                Some((at, at))
            }
        };
    }
    let title = if interval.is_some() {
        "The rest"
    } else {
        "All"
    };
    report.print(title, universes.len(), reported.elapsed().as_secs_f64());
    Ok(())
}

/// The length of the next packet, and when it arrived, since 1970.
fn receive(socket: &UdpSocket, buffer: &mut [u8]) -> io::Result<Option<(usize, Duration)>> {
    let mut control = [0u64; 16];
    // SAFETY: all pointers are to locals that outlive the call, with their sizes. The control message is
    // read as what its type says it is.
    unsafe {
        let mut part = libc::iovec {
            iov_base: buffer.as_mut_ptr().cast(),
            iov_len: buffer.len(),
        };
        let mut message: libc::msghdr = zeroed();
        message.msg_iov = &raw mut part;
        message.msg_iovlen = 1;
        message.msg_control = control.as_mut_ptr().cast();
        message.msg_controllen = size_of_val(&control) as _;
        let length = libc::recvmsg(socket.as_raw_fd(), &raw mut message, 0);
        if length < 0 {
            let error = io::Error::last_os_error();
            return match error.kind() {
                io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted => Ok(None),
                _ => Err(error),
            };
        }
        let mut header = libc::CMSG_FIRSTHDR(&raw const message);
        while !header.is_null() {
            if (*header).cmsg_level == libc::SOL_SOCKET
                && (*header).cmsg_type == libc::SCM_TIMESTAMP
            {
                let time = libc::CMSG_DATA(header)
                    .cast::<libc::timeval>()
                    .read_unaligned();
                let at = Duration::new(time.tv_sec as u64, time.tv_usec as u32 * 1000);
                return Ok(Some((length as usize, at)));
            }
            header = libc::CMSG_NXTHDR(&raw const message, header);
        }
    }
    Err(io::Error::other(
        "the system did not say when a packet arrived",
    ))
}
