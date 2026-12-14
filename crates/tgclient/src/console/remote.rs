//! Console lines from a socket, for driving a running game from scripts. Each
//! line is answered once it has run, with what the console says to it and
//! then an empty line, so a client reading answers in turn knows each
//! command finished before sending the next.

use std::io::{BufRead, BufReader, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::sync::Mutex;
use std::sync::mpsc::{Receiver, Sender, SyncSender, channel, sync_channel};
use std::time::Duration;

use bevy::prelude::*;

/// A line from a client and where its answer goes.
pub type Asked = (String, SyncSender<String>);

/// The lines clients have sent, waiting for the console.
#[derive(Resource)]
pub struct Remote {
    lines: Mutex<Receiver<Asked>>,
    /// A line [`Remote::wait`] took early, for the next [`Remote::take`].
    early: Mutex<Option<Asked>>,
}

impl Remote {
    /// Listens on `port` of this machine only.
    pub fn listen(port: u16) -> Result<Remote, String> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port))
            .map_err(|e| format!("console port {port}: {e}"))?;
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let tx = tx.clone();
                std::thread::spawn(move || {
                    let _ = serve(stream, &tx);
                });
            }
        });
        Ok(Remote {
            lines: Mutex::new(rx),
            early: Mutex::new(None),
        })
    }

    /// The lines sent since last asked.
    pub fn take(&self) -> Vec<Asked> {
        let early = self.early.lock().expect("not poisoned").take();
        let rx = self.lines.lock().expect("not poisoned");
        early.into_iter().chain(rx.try_iter()).collect()
    }

    /// Waits up to `most` for a line, returning as soon as one's there.
    pub fn wait(&self, most: Duration) {
        let mut early = self.early.lock().expect("not poisoned");
        if early.is_none() {
            let rx = self.lines.lock().expect("not poisoned");
            *early = rx.recv_timeout(most).ok();
        }
    }
}

fn serve(stream: TcpStream, lines: &Sender<Asked>) -> std::io::Result<()> {
    let mut out = stream.try_clone()?;
    for line in BufReader::new(stream).lines() {
        let line = line?;
        let (tx, rx) = sync_channel(1);
        if lines.send((line, tx)).is_err() {
            break;
        }
        // The game dropped the line only by ending.
        let Ok(answer) = rx.recv() else { break };
        out.write_all(answer.as_bytes())?;
        out.write_all(b"\n")?;
        out.flush()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_each_line_in_turn() {
        let port = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let remote = Remote::listen(port).unwrap();
        let client = std::thread::spawn(move || {
            let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
            stream.write_all(b"echo a\nzoom\n").unwrap();
            stream.shutdown(std::net::Shutdown::Write).unwrap();
            let mut answers = String::new();
            std::io::Read::read_to_string(&mut stream, &mut answers).unwrap();
            answers
        });
        let mut answered = 0;
        while answered < 2 {
            for (line, tx) in remote.take() {
                let answer = match line.as_str() {
                    "echo a" => "a\n".to_string(),
                    _ => String::new(),
                };
                tx.send(answer).unwrap();
                answered += 1;
            }
            std::thread::yield_now();
        }
        assert_eq!(client.join().unwrap(), "a\n\n\n");
    }

    #[test]
    fn waiting_ends_with_a_line_that_take_then_gives() {
        let port = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let remote = Remote::listen(port).unwrap();
        let started = std::time::Instant::now();
        remote.wait(Duration::from_millis(20));
        assert!(started.elapsed() >= Duration::from_millis(20));
        let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
        stream.write_all(b"echo a\n").unwrap();
        let started = std::time::Instant::now();
        remote.wait(Duration::from_secs(10));
        assert!(started.elapsed() < Duration::from_secs(10));
        let taken = remote.take();
        assert_eq!(taken.len(), 1);
        assert_eq!(taken[0].0, "echo a");
        assert!(remote.take().is_empty());
    }
}
