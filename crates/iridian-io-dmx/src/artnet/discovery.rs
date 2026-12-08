//! The Art-Net socket, and the nodes that can be reached through it.

use std::{
    collections::BTreeMap,
    io,
    net::{Ipv4Addr, SocketAddr, SocketAddrV4, UdpSocket},
    sync::{
        Arc, Mutex, Weak,
        atomic::{AtomicU64, Ordering::Relaxed},
        mpsc::{self, Receiver, SyncSender, TrySendError},
    },
    time::{Duration, Instant},
};

use super::{ArtTimecode, PortAddress, packet, rdm::FromNode};
use crate::udp;

/// Between polls, as the specification recommends.
const POLL_INTERVAL: Duration = Duration::from_secs(3);
/// A node that stays silent for this long is gone.
const NODE_TIMEOUT: Duration = Duration::from_secs(10);

/// How many packets about RDM wait for somebody to look at them. If nobody does, more are lost.
const MAX_WAITING: usize = 1024;

/// A device that answered an ArtPoll.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node {
    pub ip: Ipv4Addr,
    pub short_name: String,
    pub long_name: String,
    /// The universes the node outputs.
    pub outputs: Vec<PortAddress>,
}

#[derive(Default)]
struct State {
    /// With the number of outputs that use each.
    targets: BTreeMap<SocketAddrV4, usize>,
    poll_now: bool,
    /// By address, and bind index for nodes with many ports.
    nodes: BTreeMap<(Ipv4Addr, u8), (Node, Instant)>,
}

/// The app's connection to Art-Net, shared by all Art-Net outputs.
///
/// There is only one because nodes send their replies to a fixed port, and the system delivers each
/// reply to just one of the sockets listening on it.
pub struct ArtNet {
    socket: UdpSocket,
    state: Mutex<State>,
    /// Those who want to know about timecode.
    listeners: Mutex<Vec<(u64, OnTimecode)>>,
    /// Those who want to know about RDM.
    rdm_listeners: Mutex<Vec<SyncSender<(Ipv4Addr, FromNode)>>>,
}

/// Receives who has sent timecode, when it came, and what it is.
type OnTimecode = Box<dyn FnMut(Ipv4Addr, Instant, ArtTimecode) + Send>;

/// Receives timecode, until dropped.
pub struct TimecodeListener {
    network: Arc<ArtNet>,
    number: u64,
}

impl Drop for TimecodeListener {
    fn drop(&mut self) {
        let mut listeners = self.network.listeners.lock().unwrap();
        listeners.retain(|(number, _)| *number != self.number);
    }
}

impl ArtNet {
    /// Opens the given port, normally [`packet::PORT`], and starts looking for nodes at the targets
    /// of the outputs.
    pub fn open(port: u16) -> io::Result<Arc<Self>> {
        // If another program insists on having the port for itself, only discovery is lost.
        let socket = udp::open(port).or_else(|_| udp::open(0))?;
        Self::start(socket)
    }

    /// Opens an address only to receive from it.
    pub fn open_at(address: SocketAddrV4) -> io::Result<Arc<Self>> {
        Self::start(udp::open_at(address)?)
    }

    fn start(socket: UdpSocket) -> io::Result<Arc<Self>> {
        socket.set_read_timeout(Some(Duration::from_millis(200)))?;
        let this = Arc::new(Self {
            socket,
            state: Mutex::default(),
            listeners: Mutex::default(),
            rdm_listeners: Mutex::default(),
        });
        let weak = Arc::downgrade(&this);
        std::thread::Builder::new()
            .name("artnet discovery".into())
            .spawn(move || discover(&weak))?;
        Ok(this)
    }

    /// Calls a function with all timecode, on another thread. It must not wait.
    pub fn listen(
        self: &Arc<Self>,
        on_timecode: impl FnMut(Ipv4Addr, Instant, ArtTimecode) + Send + 'static,
    ) -> TimecodeListener {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let number = NEXT.fetch_add(1, Relaxed);
        let listener: (_, OnTimecode) = (number, Box::new(on_timecode));
        self.listeners.lock().unwrap().push(listener);
        TimecodeListener {
            network: self.clone(),
            number,
        }
    }

    /// Gets what nodes say about RDM.
    pub(super) fn listen_to_rdm(&self) -> Receiver<(Ipv4Addr, FromNode)> {
        let (sender, receiver) = mpsc::sync_channel(MAX_WAITING);
        self.rdm_listeners.lock().unwrap().push(sender);
        receiver
    }

    pub(super) fn socket(&self) -> &UdpSocket {
        &self.socket
    }

    pub(super) fn add_target(&self, target: SocketAddrV4) {
        let mut state = self.state.lock().unwrap();
        *state.targets.entry(target).or_default() += 1;
        state.poll_now = true;
    }

    pub(super) fn remove_target(&self, target: SocketAddrV4) {
        let mut state = self.state.lock().unwrap();
        if let Some(uses) = state.targets.get_mut(&target) {
            *uses -= 1;
            if *uses == 0 {
                state.targets.remove(&target);
            }
        }
    }

    /// The nodes that have answered recently.
    pub fn nodes(&self) -> Vec<Node> {
        let state = self.state.lock().unwrap();
        let recent = state
            .nodes
            .values()
            .filter(|(_, seen)| seen.elapsed() < NODE_TIMEOUT);
        recent.map(|(node, _)| node.clone()).collect()
    }

    fn poll(&self) {
        let targets: Vec<_> = {
            let mut state = self.state.lock().unwrap();
            state.poll_now = false;
            state
                .nodes
                .retain(|_, (_, seen)| seen.elapsed() < NODE_TIMEOUT);
            state.targets.keys().copied().collect()
        };
        for target in targets {
            // If this fails then so does sending DMX, which is reported.
            let _ = self.socket.send_to(&packet::POLL, target);
        }
    }

    fn receive(&self) {
        let mut buffer = [0; 1500];
        let (length, sender) = match self.socket.recv_from(&mut buffer) {
            Ok((length, SocketAddr::V4(sender))) => (length, sender),
            Ok(_) => return,
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                ) =>
            {
                return;
            }
            // Such as "connection refused" from a host that is not listening.
            Err(_) => return std::thread::sleep(Duration::from_millis(20)),
        };
        if let Some(timecode) = packet::parse_timecode(&buffer[..length]) {
            let now = Instant::now();
            for (_, on_timecode) in self.listeners.lock().unwrap().iter_mut() {
                on_timecode(*sender.ip(), now, timecode);
            }
            return;
        }
        if let Some(rdm) = packet::parse_rdm(&buffer[..length]) {
            let mut listeners = self.rdm_listeners.lock().unwrap();
            listeners.retain(|listener| {
                let sent = listener.try_send((*sender.ip(), rdm.clone()));
                !matches!(sent, Err(TrySendError::Disconnected(_)))
            });
            return;
        }
        let Some(reply) = packet::parse_poll_reply(&buffer[..length]) else {
            return;
        };
        let node = Node {
            ip: *sender.ip(),
            short_name: reply.short_name,
            long_name: reply.long_name,
            outputs: reply.outputs,
        };
        let key = (node.ip, reply.bind_index);
        let mut state = self.state.lock().unwrap();
        state.nodes.insert(key, (node, Instant::now()));
    }
}

fn discover(network: &Weak<ArtNet>) {
    let mut last_poll = None::<Instant>;
    while let Some(network) = network.upgrade() {
        let due = last_poll.is_none_or(|t| t.elapsed() >= POLL_INTERVAL);
        if due || network.state.lock().unwrap().poll_now {
            network.poll();
            last_poll = Some(Instant::now());
        }
        network.receive();
    }
}

#[cfg(test)]
mod tests {
    use super::{
        super::{ArtNetConfig, ArtNetOutput},
        *,
    };

    /// The reply of a node at net 1, sub-net 2, with an output on universe 3, an input, and an
    /// output on universe 5.
    fn reply() -> [u8; 239] {
        let mut reply = [0; 239];
        reply[..10].copy_from_slice(b"Art-Net\0\x00\x21");
        reply[10..14].copy_from_slice(&[127, 0, 0, 1]);
        (reply[18], reply[19]) = (1, 2);
        reply[26..30].copy_from_slice(b"Node");
        reply[44..55].copy_from_slice(b"Node in FOH");
        reply[173] = 3;
        reply[174..177].copy_from_slice(&[0x80, 0x40, 0x80]);
        reply[190..193].copy_from_slice(&[3, 0, 5]);
        reply
    }

    #[test]
    fn nodes_that_answer_are_listed() {
        let node = UdpSocket::bind("127.0.0.1:0").unwrap();
        node.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let network = ArtNet::open(0).unwrap();
        assert!(network.nodes().is_empty());

        let target = SocketAddrV4::new(Ipv4Addr::LOCALHOST, node.local_addr().unwrap().port());
        let config = ArtNetConfig {
            target,
            universes: vec![],
            sync: false,
        };
        let _output = ArtNetOutput::new(&network, config);
        let mut buffer = [0; 100];
        let (length, controller) = node.recv_from(&mut buffer).unwrap();
        assert_eq!(&buffer[..10], b"Art-Net\0\x00\x20", "OpPoll");
        assert_eq!(buffer[10..12], [0, 14]);
        assert!(length >= 14);

        node.send_to(b"not Art-Net", controller).unwrap();
        node.send_to(&reply()[..50], controller).unwrap();
        node.send_to(&reply(), controller).unwrap();
        let start = Instant::now();
        while network.nodes().is_empty() && start.elapsed().as_secs() < 5 {
            std::thread::sleep(Duration::from_millis(10));
        }
        let expected = Node {
            ip: Ipv4Addr::LOCALHOST,
            short_name: "Node".into(),
            long_name: "Node in FOH".into(),
            outputs: [0x123, 0x125].map(PortAddress).into(),
        };
        assert_eq!(network.nodes(), [expected]);
    }

    #[test]
    fn targets_are_polled_for_as_long_as_an_output_uses_them() {
        let network = ArtNet::open(0).unwrap();
        // Discard port: nothing answers.
        let target = SocketAddrV4::new(Ipv4Addr::LOCALHOST, 9);
        network.add_target(target);
        network.add_target(target);
        network.remove_target(target);
        assert_eq!(network.state.lock().unwrap().targets.len(), 1);
        network.remove_target(target);
        assert!(network.state.lock().unwrap().targets.is_empty());
    }
}
