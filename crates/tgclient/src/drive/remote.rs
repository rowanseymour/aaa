//! Where requests come from to wait their turn: the driving port
//! (`--drive`), which a script plays a match through as a person would, and
//! [MCP](super::mcp). The port speaks JSON lines, a request a line from the
//! client, answered in turn with a reply a line once it has run, and between
//! them, lines of what the screen says as it says it. [`super::requests`]
//! says what's asked and answered.

use std::io::{BufRead, BufReader, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bevy::prelude::*;

/// A request from a client and where its reply goes.
pub type Asked = (String, Sender<String>);

/// The requests clients have sent, waiting their turn, and the
/// clients to tell what's heard.
#[derive(Resource)]
pub struct Remote {
    lines: Mutex<Receiver<Asked>>,
    /// A request [`Remote::wait`] took early, for the next [`Remote::take`].
    early: Mutex<Option<Asked>>,
    /// Where requests are sent from.
    asking: Sender<Asked>,
    /// Where each client's lines go.
    clients: Arc<Mutex<Vec<Sender<String>>>>,
}

impl Remote {
    pub fn new() -> Remote {
        let (asking, rx) = channel();
        Remote {
            lines: Mutex::new(rx),
            early: Mutex::new(None),
            asking,
            clients: Arc::new(Mutex::new(Vec::new())),
        }
    }

    /// Where a client sends its requests from, and hears what the screen
    /// says.
    pub fn client(&self) -> (Sender<Asked>, Receiver<String>) {
        let (out, heard) = channel();
        self.clients.lock().expect("not poisoned").push(out);
        (self.asking.clone(), heard)
    }

    /// Takes requests on `port` of this machine only.
    pub fn listen(&self, port: u16) -> Result<(), String> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port))
            .map_err(|e| format!("driving port {port}: {e}"))?;
        let tx = self.asking.clone();
        let told = self.clients.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let tx = tx.clone();
                let (out, lines) = channel();
                told.lock().expect("not poisoned").push(out.clone());
                let Ok(writer) = stream.try_clone() else {
                    continue;
                };
                std::thread::spawn(move || write(writer, &lines));
                std::thread::spawn(move || read(stream, &tx, &out));
            }
        });
        Ok(())
    }

    /// The requests sent since last asked.
    pub fn take(&self) -> Vec<Asked> {
        let early = self.early.lock().expect("not poisoned").take();
        let rx = self.lines.lock().expect("not poisoned");
        early.into_iter().chain(rx.try_iter()).collect()
    }

    /// Waits up to `most` for a request, returning as soon as one's there.
    pub fn wait(&self, most: Duration) {
        let mut early = self.early.lock().expect("not poisoned");
        if early.is_none() {
            let rx = self.lines.lock().expect("not poisoned");
            *early = rx.recv_timeout(most).ok();
        }
    }

    /// Sends every client a line, forgetting those that have gone.
    pub fn tell(&self, line: &str) {
        let mut clients = self.clients.lock().expect("not poisoned");
        clients.retain(|out| out.send(line.to_string()).is_ok());
    }
}

/// Passes on a client's requests, each with where its reply goes.
fn read(stream: TcpStream, requests: &Sender<Asked>, out: &Sender<String>) {
    for line in BufReader::new(stream).lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        if requests.send((line, out.clone())).is_err() {
            break;
        }
    }
}

/// Writes a client its lines, until it goes.
fn write(mut stream: TcpStream, lines: &Receiver<String>) {
    for line in lines {
        let sent = (stream.write_all(line.as_bytes()))
            .and_then(|_| stream.write_all(b"\n"))
            .and_then(|_| stream.flush());
        if sent.is_err() {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn port() -> u16 {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        listener.local_addr().unwrap().port()
    }

    #[test]
    fn replies_and_tells_what_is_heard() {
        let port = port();
        let remote = Remote::new();
        remote.listen(port).unwrap();
        let stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
        let mut sending = stream.try_clone().unwrap();
        sending.write_all(b"{\"request\":\"ui\"}\n").unwrap();
        let mut replied = false;
        while !replied {
            for (line, tx) in remote.take() {
                assert_eq!(line, "{\"request\":\"ui\"}");
                remote.tell("heard");
                tx.send("replied".into()).unwrap();
                replied = true;
            }
            std::thread::yield_now();
        }
        let mut lines = BufReader::new(stream).lines();
        assert_eq!(lines.next().unwrap().unwrap(), "heard");
        assert_eq!(lines.next().unwrap().unwrap(), "replied");
    }

    #[test]
    fn waiting_ends_with_a_request_that_take_then_gives() {
        let port = port();
        let remote = Remote::new();
        remote.listen(port).unwrap();
        let started = std::time::Instant::now();
        remote.wait(Duration::from_millis(20));
        assert!(started.elapsed() >= Duration::from_millis(20));
        let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
        stream.write_all(b"{}\n").unwrap();
        let started = std::time::Instant::now();
        remote.wait(Duration::from_secs(10));
        assert!(started.elapsed() < Duration::from_secs(10));
        let taken = remote.take();
        assert_eq!(taken.len(), 1);
        assert_eq!(taken[0].0, "{}");
        assert!(remote.take().is_empty());
    }
}
