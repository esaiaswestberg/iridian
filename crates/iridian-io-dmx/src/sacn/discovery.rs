//! Tells receivers which universes are sent.

use std::{
    collections::{BTreeSet, HashMap},
    io,
    net::SocketAddrV4,
    sync::{
        Arc, Weak,
        atomic::Ordering::Relaxed,
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

use uuid::Uuid;

use super::{
    SacnOutput, SacnTarget, Streams, address, layer_length, open, root_layer, write_source_name,
};

/// How many universes a packet lists at most.
const PAGE: usize = 512;
const DISCOVERY_UNIVERSE: u16 = 64_214;

#[derive(Clone, Copy)]
struct Timing {
    /// How often it is checked which universes are sent.
    check: Duration,
    /// Until what has just started is announced, so that all of it has.
    first: Duration,
    interval: Duration,
}

const TIMING: Timing = Timing {
    check: Duration::from_millis(250),
    first: Duration::from_secs(1),
    interval: Duration::from_secs(10),
};

/// Announces the universes that outputs send, on a thread of its own. Stops when dropped.
///
/// All outputs with the same id should share one, as receivers only know the latest list of a source.
pub struct Announcer {
    outputs: Option<Sender<Weak<Streams>>>,
    thread: Option<JoinHandle<()>>,
}

impl Announcer {
    pub fn start() -> io::Result<Self> {
        Self::with_timing(TIMING)
    }

    fn with_timing(timing: Timing) -> io::Result<Self> {
        let (sender, outputs) = mpsc::channel();
        let thread = std::thread::Builder::new()
            .name("sACN discovery".into())
            .spawn(move || run(&outputs, timing))?;
        Ok(Self {
            outputs: Some(sender),
            thread: Some(thread),
        })
    }

    /// Announces what an output sends, where it sends it, until it is dropped.
    pub fn add(&self, output: &SacnOutput) {
        if let Some(outputs) = &self.outputs {
            let _ = outputs.send(Arc::downgrade(&output.streams));
        }
    }
}

impl Drop for Announcer {
    fn drop(&mut self) {
        self.outputs = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// An address and a port.
type Place = (SacnTarget, u16);

/// Everything that is sent to one place.
struct Announcement {
    /// One of those that do.
    streams: Arc<Streams>,
    universes: BTreeSet<u16>,
}

fn run(added: &Receiver<Weak<Streams>>, timing: Timing) {
    let mut outputs = Vec::new();
    // When each place is next due. Those that nothing is sent to are left out.
    let mut due: HashMap<Place, Instant> = HashMap::new();
    loop {
        match added.recv_timeout(timing.check) {
            Ok(output) => outputs.push(output),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        outputs.retain(|output| output.strong_count() > 0);
        let announcements = announcements(outputs.iter().filter_map(Weak::upgrade));
        due.retain(|place, _| announcements.contains_key(place));
        let now = Instant::now();
        for (place, announcement) in announcements {
            let due = due.entry(place).or_insert(now + timing.first);
            if now >= *due {
                *due = now + timing.interval;
                // If the network fails, the output says so.
                let _ = announcement.send();
            }
        }
    }
}

fn announcements(outputs: impl Iterator<Item = Arc<Streams>>) -> HashMap<Place, Announcement> {
    let mut places: HashMap<Place, Announcement> = HashMap::new();
    for streams in outputs {
        let config = &streams.config;
        let universes = config.universes.iter().zip(&streams.started);
        let universes = universes.filter(|(_, started)| started.load(Relaxed));
        // Checked to be at most 63999.
        let universes: Vec<_> = universes.map(|(id, _)| id.get() as u16).collect();
        if universes.is_empty() {
            continue;
        }
        let place = (config.target, config.port);
        let announcement = places.entry(place).or_insert_with(|| Announcement {
            streams: streams.clone(),
            universes: BTreeSet::new(),
        });
        announcement.universes.extend(universes);
    }
    places
}

impl Announcement {
    fn send(&self) -> io::Result<()> {
        let config = &self.streams.config;
        let socket = open(config.target)?;
        let to = SocketAddrV4::new(address(config.target, DISCOVERY_UNIVERSE), config.port);
        let universes: Vec<_> = self.universes.iter().copied().collect();
        // At most 124, as universes go up to 63999.
        let last = (universes.len().saturating_sub(1) / PAGE) as u8;
        for (page, universes) in (0..=last).zip(universes.chunks(PAGE)) {
            let packet = packet(&config.cid, &config.source_name, page, last, universes);
            socket.send_to(&packet, to)?;
        }
        Ok(())
    }
}

fn packet(cid: &Uuid, source_name: &str, page: u8, last: u8, universes: &[u16]) -> Vec<u8> {
    let mut packet = vec![0; 120 + 2 * universes.len()];
    root_layer(&mut packet, 8, cid);
    layer_length(&mut packet, 38);
    packet[40..44].copy_from_slice(&2u32.to_be_bytes());
    write_source_name(&mut packet, source_name);

    layer_length(&mut packet, 112);
    packet[114..118].copy_from_slice(&1u32.to_be_bytes());
    packet[118] = page;
    packet[119] = last;
    for (bytes, universe) in packet[120..]
        .as_chunks_mut::<2>()
        .0
        .iter_mut()
        .zip(universes)
    {
        *bytes = universe.to_be_bytes();
    }
    packet
}

#[cfg(test)]
mod tests {
    use std::{
        net::{Ipv4Addr, UdpSocket},
        ops::RangeInclusive,
    };

    use iridian_core::{Frame, UniverseFrame, UniverseId};

    use super::*;
    use crate::{OutputDriver, Outputs, sacn::SacnConfig};

    const CID: [u8; 16] = *b"0123456789abcdef";
    const MS: Duration = Duration::from_millis(1);
    const QUICK: Timing = Timing {
        check: Duration::from_millis(5),
        first: Duration::from_millis(50),
        interval: Duration::from_millis(100),
    };

    fn receiver() -> UdpSocket {
        let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        socket
    }

    /// Never leaves the machine.
    fn output(receiver: &UdpSocket, universes: RangeInclusive<u32>) -> SacnOutput {
        SacnOutput::new(SacnConfig {
            target: SacnTarget::Unicast(Ipv4Addr::LOCALHOST),
            port: receiver.local_addr().unwrap().port(),
            universes: universes.map(|id| UniverseId::new(id).unwrap()).collect(),
            priority: 100,
            source_name: "Test show".into(),
            cid: Uuid::from_bytes(CID),
            sync_universe: None,
        })
        .unwrap()
    }

    fn frame(universes: RangeInclusive<u32>) -> Frame {
        let slots = Arc::new([0; 512]);
        let universes = universes.map(|id| UniverseFrame {
            id: UniverseId::new(id).unwrap(),
            slots: slots.clone(),
            changed_in: 0,
        });
        Frame {
            universes: universes.collect(),
            ..Default::default()
        }
    }

    fn u16_at(packet: &[u8], at: usize) -> u16 {
        u16::from_be_bytes([packet[at], packet[at + 1]])
    }

    /// The page, the last page and the universes of the next announcement, with the layout taken from the standard.
    fn next(socket: &UdpSocket) -> (u8, u8, Vec<u16>) {
        let mut buffer = [0; 1500];
        loop {
            let length = socket.recv(&mut buffer).unwrap();
            let packet = &buffer[..length];
            if packet[18..22] != [0, 0, 0, 8] {
                continue;
            }
            assert_eq!(&packet[..16], b"\x00\x10\x00\x00ASC-E1.17\0\0\0");
            assert_eq!(packet[22..38], CID);
            for layer in [16, 38, 112] {
                let expected = 0x7000 + length - layer;
                assert_eq!(usize::from(u16_at(packet, layer)), expected);
            }
            assert_eq!(packet[40..44], [0, 0, 0, 2], "discovery");
            assert_eq!(&packet[44..54], b"Test show\0");
            assert_eq!(packet[108..112], [0; 4], "reserved");
            assert_eq!(packet[114..118], [0, 0, 0, 1], "universe list");
            let universes = packet[120..]
                .as_chunks()
                .0
                .iter()
                .copied()
                .map(u16::from_be_bytes);
            return (packet[118], packet[119], universes.collect());
        }
    }

    /// Waits for a list of one page.
    #[track_caller]
    fn wait_for(socket: &UdpSocket, universes: RangeInclusive<u16>) {
        let expected = (0, 0, universes.collect::<Vec<_>>());
        for _ in 0..20 {
            if next(socket) == expected {
                return;
            }
        }
        panic!("never announced");
    }

    #[track_caller]
    fn expect_silence(socket: &UdpSocket) {
        // Some may be on their way.
        std::thread::sleep(100 * MS);
        socket.set_nonblocking(true).unwrap();
        while socket.recv(&mut [0; 1500]).is_ok() {}
        std::thread::sleep(400 * MS);
        assert!(socket.recv(&mut [0; 1500]).is_err());
        socket.set_nonblocking(false).unwrap();
    }

    #[test]
    fn announcements_go_where_the_universes_go() {
        assert_eq!(TIMING.interval, Duration::from_secs(10));
        let multicast = SacnTarget::Multicast { interface: None };
        let group = Ipv4Addr::new(239, 255, 250, 214);
        assert_eq!(address(multicast, DISCOVERY_UNIVERSE), group);
        let unicast = SacnTarget::Unicast(Ipv4Addr::LOCALHOST);
        assert_eq!(address(unicast, DISCOVERY_UNIVERSE), Ipv4Addr::LOCALHOST);
    }

    /// What is announced if universes 1 to `count` are sent.
    fn announced(count: u32) -> Vec<(u8, u8, Vec<u16>)> {
        let receiver = receiver();
        let output = output(&receiver, 1..=count);
        for started in &output.streams.started {
            started.store(true, Relaxed);
        }
        let announcements = announcements([output.streams.clone()].into_iter());
        assert_eq!(announcements.len(), 1);
        announcements.into_values().for_each(|a| a.send().unwrap());
        let pages = (count as usize).div_ceil(PAGE);
        (0..pages).map(|_| next(&receiver)).collect()
    }

    #[test]
    fn a_page_has_up_to_512_universes() {
        assert_eq!(announced(1), [(0, 0, vec![1])]);
        assert_eq!(announced(512), [(0, 0, (1..=512).collect())]);
        assert_eq!(
            announced(513),
            [(0, 1, (1..=512).collect()), (1, 1, vec![513])]
        );
        let all = announced(63_999);
        assert_eq!(all.len(), 125);
        for (i, (page, last, _)) in all.iter().enumerate() {
            assert_eq!((usize::from(*page), *last), (i, 124));
        }
        let universes = all.into_iter().flat_map(|(_, _, universes)| universes);
        assert!(universes.eq(1..=63_999));
    }

    #[test]
    fn only_what_is_sent_is_announced() {
        let receiver = receiver();
        let announcer = Announcer::with_timing(QUICK).unwrap();
        let mut output = output(&receiver, 1..=9);
        announcer.add(&output);
        expect_silence(&receiver);

        output.send(&frame(1..=3)).unwrap();
        wait_for(&receiver, 1..=3);
        let start = Instant::now();
        for _ in 0..4 {
            assert_eq!(next(&receiver), (0, 0, vec![1, 2, 3]));
        }
        // The first could have been held up.
        assert!(start.elapsed() >= 2 * QUICK.interval);
        output.send(&frame(1..=5)).unwrap();
        wait_for(&receiver, 1..=5);

        output.stop();
        expect_silence(&receiver);
        output.send(&frame(2..=2)).unwrap();
        wait_for(&receiver, 2..=2);
        drop(output);
        expect_silence(&receiver);
    }

    #[test]
    fn outputs_to_the_same_place_are_announced_together() {
        let (here, there) = (receiver(), receiver());
        let announcer = Announcer::with_timing(QUICK).unwrap();
        let mut first = output(&here, 3..=5);
        let mut second = output(&here, 1..=4);
        let mut elsewhere = output(&there, 7..=8);
        for output in [&mut first, &mut second, &mut elsewhere] {
            announcer.add(output);
            output.send(&frame(1..=9)).unwrap();
        }
        wait_for(&here, 1..=5);
        wait_for(&there, 7..=8);
        drop(second);
        wait_for(&here, 3..=5);
        drop(announcer);
        expect_silence(&here);
    }

    #[test]
    fn disabled_outputs_are_not_announced() {
        let receiver = receiver();
        let announcer = Announcer::with_timing(QUICK).unwrap();
        let outputs = Outputs::new();
        let start = |universes| {
            let driver = output(&receiver, universes);
            announcer.add(&driver);
            outputs.start("test", true, driver).unwrap()
        };
        let (first, _second) = (start(1..=2), start(3..=4));
        let frame = Arc::new(frame(1..=4));
        outputs.publish(frame.clone());
        wait_for(&receiver, 1..=4);
        first.set_enabled(false);
        outputs.publish(frame.clone());
        wait_for(&receiver, 3..=4);
        outputs.set_enabled(false);
        outputs.publish(frame.clone());
        expect_silence(&receiver);
        outputs.set_enabled(true);
        outputs.publish(frame);
        wait_for(&receiver, 3..=4);
    }
}
