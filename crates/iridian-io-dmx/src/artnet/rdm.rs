//! RDM through Art-Net nodes, which look for devices themselves.

use std::{
    collections::{BTreeMap, BTreeSet},
    net::{Ipv4Addr, SocketAddrV4},
    sync::{
        Arc,
        mpsc::{Receiver, RecvTimeoutError},
    },
    time::{Duration, Instant},
};

use iridian_core::UniverseId;

use super::{ArtNet, ArtNetConfig, PortAddress, packet};
use crate::rdm::{
    Permit, RdmError, RdmTransport, Uid,
    message::{Message, Request},
};

/// How long nodes may take to say which devices they have, each time that they are asked.
const ROUND: Duration = Duration::from_secs(1);
/// How often they are asked. Those that have just been told to look take some time.
const ROUNDS: usize = 8;
/// How often they have to say the same.
const SAME_ROUNDS: usize = 3;
/// How long a device may take to answer, through a node.
const ANSWER_TIMEOUT: Duration = Duration::from_millis(800);
/// How long until it is noticed that nobody wants to know any more.
const STEP: Duration = Duration::from_millis(50);
/// Between packets to different universes, so that nodes can keep up.
const PAUSE: Duration = Duration::from_millis(2);

/// What nodes send about RDM.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum FromNode {
    Devices {
        address: PortAddress,
        uids: Vec<Uid>,
    },
    Answer(Vec<u8>),
}

/// A connection to the devices of an output.
pub struct ArtNetRdm {
    network: Arc<ArtNet>,
    target: SocketAddrV4,
    universes: Vec<(UniverseId, PortAddress)>,
    received: Receiver<(Ipv4Addr, FromNode)>,
    /// Which node has which device.
    nodes: BTreeMap<(UniverseId, Uid), Ipv4Addr>,
}

impl ArtNetRdm {
    pub fn new(network: &Arc<ArtNet>, config: &ArtNetConfig) -> Self {
        Self {
            network: network.clone(),
            target: config.target,
            universes: config.universes.clone(),
            received: network.listen_to_rdm(),
            nodes: BTreeMap::new(),
        }
    }

    fn send(&self, packet: &[u8], to: SocketAddrV4) -> Result<(), RdmError> {
        let sent = self.network.socket().send_to(packet, to);
        sent.map_err(|e| RdmError::Unavailable(format!("{}: {e}", to.ip())))?;
        Ok(())
    }

    /// Sends a packet for each universe.
    fn send_all(
        &self,
        packet: fn(PortAddress) -> Vec<u8>,
        permit: &Permit,
    ) -> Result<(), RdmError> {
        for (_, address) in &self.universes {
            permit.check()?;
            self.send(&packet(*address), self.target)?;
            std::thread::sleep(PAUSE);
        }
        Ok(())
    }

    /// Whether the output sends to a node.
    fn reaches(&self, node: Ipv4Addr) -> bool {
        let target = *self.target.ip();
        // How long the prefix is would have to be known to be certain that it is a broadcast address.
        node == target || target.octets()[3] == 255
    }

    /// The next packet from a node.
    fn receive(
        &self,
        until: Instant,
        permit: &Permit,
    ) -> Result<Option<(Ipv4Addr, FromNode)>, RdmError> {
        loop {
            permit.check()?;
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Ok(None);
            }
            match self.received.recv_timeout(left.min(STEP)) {
                Ok(received) => return Ok(Some(received)),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Err(RdmError::Cancelled),
            }
        }
    }
}

impl RdmTransport for ArtNetRdm {
    fn search(
        &mut self,
        permit: &Permit,
        found: &mut dyn FnMut(usize),
    ) -> Result<Vec<(UniverseId, Uid)>, RdmError> {
        self.received.try_iter().for_each(drop);
        // They would otherwise tell what they have found some time ago.
        self.send_all(packet::tod_flush, permit)?;
        let mut previous = BTreeMap::new();
        let mut same = 0;
        for _ in 0..ROUNDS {
            let mut nodes = BTreeMap::new();
            self.send_all(packet::tod_request, permit)?;
            let end = Instant::now() + ROUND;
            while let Some((node, received)) = self.receive(end, permit)? {
                if let FromNode::Devices { address, uids } = received
                    && self.reaches(node)
                {
                    let mine = self.universes.iter().filter(|(_, a)| *a == address);
                    for (universe, _) in mine {
                        nodes.extend(uids.iter().map(|uid| ((*universe, *uid), node)));
                    }
                    found(nodes.len());
                }
            }
            same = if nodes == previous { same + 1 } else { 1 };
            previous = nodes;
            if same >= SAME_ROUNDS {
                break;
            }
        }
        self.nodes = previous;
        let found: BTreeSet<_> = self.nodes.keys().copied().collect();
        Ok(found.into_iter().collect())
    }

    fn ask(
        &mut self,
        universe: UniverseId,
        request: &Request,
        permit: &Permit,
    ) -> Result<Message, RdmError> {
        let address = self.universes.iter().find(|(id, _)| *id == universe);
        let node = self.nodes.get(&(universe, request.to));
        let (Some((_, address)), Some(node)) = (address, node) else {
            return Err(RdmError::NoAnswer);
        };
        // Late answers to something else.
        self.received.try_iter().for_each(drop);
        let packet = packet::rdm(*address, &request.bytes());
        self.send(&packet, SocketAddrV4::new(*node, self.target.port()))?;
        let end = Instant::now() + ANSWER_TIMEOUT;
        while let Some((_, received)) = self.receive(end, permit)? {
            if let FromNode::Answer(bytes) = received
                && let Some(message) = request.answer(&bytes)
            {
                return Ok(message);
            }
        }
        Err(RdmError::NoAnswer)
    }
}
