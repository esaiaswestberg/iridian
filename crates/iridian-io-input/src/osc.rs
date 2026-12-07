//! Open Sound Control, over UDP.

use std::{
    collections::HashMap,
    io,
    net::{IpAddr, Ipv4Addr, SocketAddr, ToSocketAddrs, UdpSocket},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::SeqCst},
        mpsc::{self, Receiver, Sender},
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

use rosc::{OscMessage, OscPacket, OscType};

/// How often to check whether to stop.
const STOP_INTERVAL: Duration = Duration::from_millis(100);

/// How long the address of a name is known for.
const NAME_LIFETIME: Duration = Duration::from_secs(60);

/// A message that was received.
#[derive(Clone, Debug, PartialEq)]
pub struct Message {
    pub address: String,
    pub args: Vec<Arg>,
    pub from: SocketAddr,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Arg {
    Int(i32),
    Float(f64),
    Text(String),
    Bool(bool),
    /// Nothing, or something that is not supported.
    Nil,
}

/// Receives messages. Ends when dropped.
pub struct Listener {
    address: SocketAddr,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Listener {
    /// `on_message` is called from another thread, and should not wait.
    pub fn start(
        address: SocketAddr,
        on_message: impl Fn(Message) + Send + 'static,
    ) -> io::Result<Self> {
        let socket = UdpSocket::bind(address)?;
        socket.set_read_timeout(Some(STOP_INTERVAL))?;
        let address = socket.local_addr()?;
        let stop = Arc::new(AtomicBool::new(false));
        let thread = std::thread::Builder::new().name("osc".into()).spawn({
            let stop = stop.clone();
            move || {
                let mut buffer = vec![0; 1 << 16];
                while !stop.load(SeqCst) {
                    match socket.recv_from(&mut buffer) {
                        Ok((length, from)) => {
                            // Anyone can send anything.
                            if let Ok((_, packet)) = rosc::decoder::decode_udp(&buffer[..length]) {
                                deliver(packet, from, &on_message);
                            }
                        }
                        Err(e) if is_timeout(&e) => {}
                        // Such as after waking up.
                        Err(_) => std::thread::sleep(STOP_INTERVAL),
                    }
                }
            }
        })?;
        Ok(Self {
            address,
            stop,
            thread: Some(thread),
        })
    }

    pub fn address(&self) -> SocketAddr {
        self.address
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.stop.store(true, SeqCst);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn is_timeout(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
    )
}

/// Bundles are taken apart. When they say that they are for is ignored.
fn deliver(packet: OscPacket, from: SocketAddr, on_message: &impl Fn(Message)) {
    match packet {
        OscPacket::Message(OscMessage { addr, args }) => on_message(Message {
            address: addr,
            args: args.into_iter().map(Arg::from).collect(),
            from,
        }),
        OscPacket::Bundle(bundle) => {
            for packet in bundle.content {
                deliver(packet, from, on_message);
            }
        }
    }
}

impl From<OscType> for Arg {
    fn from(arg: OscType) -> Self {
        match arg {
            OscType::Int(value) => Self::Int(value),
            OscType::Long(value) => Self::Float(value as f64),
            // 0.1 stays 0.1, instead of becoming 0.10000000149.
            OscType::Float(value) => Self::Float(value.to_string().parse().unwrap_or(0.0)),
            OscType::Double(value) => Self::Float(value),
            OscType::String(text) => Self::Text(text),
            OscType::Char(char) => Self::Text(char.into()),
            OscType::Bool(value) => Self::Bool(value),
            _ => Self::Nil,
        }
    }
}

impl From<Arg> for OscType {
    fn from(arg: Arg) -> Self {
        match arg {
            Arg::Int(value) => Self::Int(value),
            Arg::Float(value) => Self::Float(value as f32),
            Arg::Text(text) => Self::String(text),
            Arg::Bool(value) => Self::Bool(value),
            Arg::Nil => Self::Nil,
        }
    }
}

/// Sends messages. Ends when dropped.
pub struct Outbox(Sender<(String, OscMessage)>);

impl Outbox {
    /// `on_problem` is called from another thread, at most once in a while for each receiver.
    pub fn start(on_problem: impl Fn(String) + Send + 'static) -> io::Result<Self> {
        let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?;
        let (tx, rx) = mpsc::channel();
        // Looking up names can take a while.
        std::thread::Builder::new()
            .name("osc outbox".into())
            .spawn(move || run(&socket, &rx, &on_problem))?;
        Ok(Self(tx))
    }

    /// `to` is such as `192.168.1.20:53000` or `mac.local:53000`.
    pub fn send(&self, to: &str, address: &str, args: Vec<Arg>) {
        let message = OscMessage {
            addr: address.into(),
            args: args.into_iter().map(OscType::from).collect(),
        };
        let _ = self.0.send((to.into(), message));
    }
}

fn run(
    socket: &UdpSocket,
    messages: &Receiver<(String, OscMessage)>,
    on_problem: &impl Fn(String),
) {
    let mut known: HashMap<String, (Instant, Option<SocketAddr>)> = HashMap::new();
    let mut reported: HashMap<String, Instant> = HashMap::new();
    for (to, message) in messages {
        let old = known
            .get(&to)
            .is_none_or(|(since, _)| since.elapsed() > NAME_LIFETIME);
        if old {
            known.insert(to.clone(), (Instant::now(), resolve(&to)));
        }
        let result = match known.get(&to).and_then(|(_, address)| *address) {
            None => Err("there is no such address".into()),
            Some(address) => send(socket, address, message),
        };
        let Err(error) = result else {
            reported.remove(&to);
            continue;
        };
        let quiet = reported
            .get(&to)
            .is_some_and(|at| at.elapsed() < NAME_LIFETIME);
        if !quiet {
            reported.insert(to.clone(), Instant::now());
            on_problem(format!("OSC cannot be sent to {to}: {error}"));
        }
    }
}

fn resolve(to: &str) -> Option<SocketAddr> {
    let mut addresses = to.to_socket_addrs().ok()?;
    addresses.find(SocketAddr::is_ipv4)
}

fn send(socket: &UdpSocket, to: SocketAddr, message: OscMessage) -> Result<(), String> {
    let packet = rosc::encoder::encode(&OscPacket::Message(message)).map_err(|e| e.to_string())?;
    socket.send_to(&packet, to).map_err(|e| e.to_string())?;
    Ok(())
}

/// Where to listen if nothing else is said.
pub fn any_address(port: u16) -> SocketAddr {
    SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), port)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rosc::{OscBundle, OscTime};

    const LOOPBACK: SocketAddr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0);

    fn listen() -> (Listener, Receiver<Message>) {
        let (tx, rx) = mpsc::channel();
        let listener = Listener::start(LOOPBACK, move |message| drop(tx.send(message)));
        (listener.unwrap(), rx)
    }

    #[test]
    fn messages_arrive() {
        let (listener, messages) = listen();
        let outbox = Outbox::start(|problem| panic!("{problem}")).unwrap();
        let args = vec![
            Arg::Int(3),
            Arg::Float(0.1),
            Arg::Text("Hällo".into()),
            Arg::Bool(true),
            Arg::Nil,
        ];
        let to = listener.address().to_string();
        outbox.send(&to, "/a/b", args.clone());
        let message = messages.recv_timeout(Duration::from_secs(10)).unwrap();
        assert_eq!((message.address, message.args), ("/a/b".into(), args));
        assert!(message.from.ip().is_loopback());
    }

    #[test]
    fn nonsense_is_ignored_and_bundles_are_taken_apart() {
        let (listener, messages) = listen();
        let socket = UdpSocket::bind(LOOPBACK).unwrap();
        for nonsense in [&b""[..], b"x", b"/a", b"#bundle\0", &[0xFF; 2000]] {
            socket.send_to(nonsense, listener.address()).unwrap();
        }
        let message = |addr: &str| {
            OscPacket::Message(OscMessage {
                addr: addr.into(),
                args: vec![],
            })
        };
        let bundle = |content| {
            OscPacket::Bundle(OscBundle {
                timetag: OscTime {
                    seconds: 0,
                    fractional: 1,
                },
                content,
            })
        };
        let packet = bundle(vec![message("/a"), bundle(vec![message("/b")])]);
        let packet = rosc::encoder::encode(&packet).unwrap();
        socket.send_to(&packet, listener.address()).unwrap();
        for expected in ["/a", "/b"] {
            let message = messages.recv_timeout(Duration::from_secs(10)).unwrap();
            assert_eq!(message.address, expected);
        }
    }

    #[test]
    fn a_port_is_free_again_at_once() {
        let (listener, _) = listen();
        let address = listener.address();
        assert!(Listener::start(address, |_| {}).is_err());
        drop(listener);
        Listener::start(address, |_| {}).unwrap();
    }

    #[test]
    fn receivers_that_do_not_exist_are_reported_once() {
        let (tx, problems) = mpsc::channel();
        let outbox = Outbox::start(move |problem| drop(tx.send(problem))).unwrap();
        for to in ["nonsense", "nonsense", "more nonsense"] {
            outbox.send(to, "/a", vec![]);
        }
        drop(outbox);
        let problems: Vec<_> = problems.iter().collect();
        assert_eq!(problems.len(), 2, "{problems:?}");
    }
}
