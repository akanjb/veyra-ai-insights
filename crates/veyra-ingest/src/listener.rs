//! What the local receiver (ADR-038) and capture proxy (ADR-039) share: a listener on
//! 127.0.0.1 with its own thread that is turned on and off, and reads with a total deadline.

use std::io::{self, Read};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// How long waking the listener's own thread may take.
const WAKE_TIMEOUT: Duration = Duration::from_secs(10);
/// The pauses after a connection could not be accepted: the first, and the longest.
const ACCEPT_PAUSE: (Duration, Duration) = (Duration::from_millis(50), Duration::from_secs(2));

/// Locks `mutex`, also after a thread panicked while holding it: what the mutexes here
/// guard is valid after every single write.
pub fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A loopback listener that can be turned on and off. Dropping it turns it off.
pub struct LocalListener {
    /// The port asked for; 0 lets the system choose one (tests).
    port: u16,
    /// Held while turning on or off, so the two never overlap. Separate from `running`, so
    /// the state can be read while a request in progress finishes.
    switching: Mutex<()>,
    running: Mutex<Option<Running>>,
}

struct Running {
    address: SocketAddr,
    stop: Arc<AtomicBool>,
    thread: JoinHandle<()>,
}

impl LocalListener {
    pub const fn new(port: u16) -> Self {
        Self {
            port,
            switching: Mutex::new(()),
            running: Mutex::new(None),
        }
    }

    /// Starts listening, unless it already is, and runs `serve` on its own thread, called
    /// `name`, with the listener, its port and the flag that ends it.
    ///
    /// # Errors
    /// Why the port cannot be listened on, for the user.
    pub fn start(
        &self,
        name: &str,
        serve: impl FnOnce(&TcpListener, u16, &AtomicBool) + Send + 'static,
    ) -> Result<(), String> {
        let _switching = lock(&self.switching);
        if self.is_listening() {
            return Ok(());
        }
        // Its thread may have ended by itself.
        self.stop_running();
        let started = TcpListener::bind((Ipv4Addr::LOCALHOST, self.port)).and_then(|listener| {
            let address = listener.local_addr()?;
            let stop = Arc::new(AtomicBool::new(false));
            let flag = Arc::clone(&stop);
            let thread = std::thread::Builder::new()
                .name(name.to_owned())
                .spawn(move || serve(&listener, address.port(), &flag))?;
            Ok(Running {
                address,
                stop,
                thread,
            })
        });
        let running =
            started.map_err(|e| format!("Cannot listen on 127.0.0.1:{}: {e}", self.port))?;
        *lock(&self.running) = Some(running);
        Ok(())
    }

    /// Stops listening. Waits for a request the listener's own thread is answering.
    pub fn stop(&self) {
        let _switching = lock(&self.switching);
        self.stop_running();
    }

    fn stop_running(&self) {
        let running = lock(&self.running).take();
        if let Some(Running {
            address,
            stop,
            thread,
        }) = running
        {
            stop.store(true, Ordering::Release);
            if !thread.is_finished() {
                // Wakes the blocking accept so the thread sees the flag.
                let _ = TcpStream::connect_timeout(&address, WAKE_TIMEOUT);
            }
            let _ = thread.join();
        }
    }

    pub fn is_listening(&self) -> bool {
        lock(&self.running)
            .as_ref()
            .is_some_and(|r| !r.thread.is_finished())
    }

    /// Where tools reach it.
    pub fn endpoint(&self) -> String {
        let port = lock(&self.running)
            .as_ref()
            .map_or(self.port, |r| r.address.port());
        format!("http://127.0.0.1:{port}")
    }
}

impl Drop for LocalListener {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Passes each connection to `answer` until `stop` is set.
pub fn accept(listener: &TcpListener, stop: &AtomicBool, mut answer: impl FnMut(TcpStream)) {
    let (first_pause, longest_pause) = ACCEPT_PAUSE;
    let mut pause = first_pause;
    for stream in listener.incoming() {
        if stop.load(Ordering::Acquire) {
            break;
        }
        if let Ok(stream) = stream {
            pause = first_pause;
            answer(stream);
        } else {
            // For example, no file handles are left: trying at once would only use the CPU.
            std::thread::sleep(pause);
            pause = (pause * 2).min(longest_pause);
        }
    }
}

/// Reads a connection until a deadline for all of it, however slowly the bytes arrive.
pub struct Timed<'a> {
    stream: &'a TcpStream,
    deadline: Instant,
}

impl<'a> Timed<'a> {
    pub fn new(stream: &'a TcpStream, limit: Duration) -> Self {
        Self {
            stream,
            deadline: Instant::now() + limit,
        }
    }
}

impl Read for Timed<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let left = self.deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        self.stream.set_read_timeout(Some(left))?;
        self.stream.read(buffer)
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;
    use std::sync::mpsc;

    use super::{
        AtomicBool, Duration, Instant, LocalListener, Ordering, Read, TcpListener, TcpStream,
        Timed, accept,
    };

    #[test]
    fn a_client_that_trickles_bytes_is_cut_off_at_the_deadline() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (stream, _) = listener.accept().unwrap();
        let writer = std::thread::spawn(move || {
            // Each byte arrives well within a timeout per read.
            while client.write_all(b"x").is_ok() {
                std::thread::sleep(Duration::from_millis(20));
            }
        });
        let started = Instant::now();
        let read = Timed::new(&stream, Duration::from_millis(300)).read_to_end(&mut Vec::new());
        assert!(read.is_err());
        assert!(started.elapsed() < Duration::from_secs(5));
        drop(stream);
        writer.join().unwrap();
    }

    #[test]
    fn its_state_can_be_read_while_it_finishes_a_request() {
        let local = LocalListener::new(0);
        let (entered, enters) = mpsc::channel();
        let (finish, finishes) = mpsc::channel::<()>();
        local
            .start("test", move |listener, _, stop| {
                accept(listener, stop, |_| {
                    let _ = entered.send(());
                    let _ = finishes.recv();
                });
            })
            .unwrap();
        let address = local.endpoint().replace("http://", "");
        let _client = TcpStream::connect(address).unwrap();
        enters.recv().unwrap();
        std::thread::scope(|scope| {
            let stopping = scope.spawn(|| local.stop());
            while local.is_listening() {
                std::thread::yield_now();
            }
            assert!(!stopping.is_finished(), "it still answers the request");
            finish.send(()).unwrap();
        });
        assert!(!local.is_listening());
    }

    #[test]
    fn starts_again_after_its_thread_ended_by_itself() {
        let local = LocalListener::new(0);
        local.start("test", |_, _, _| {}).unwrap();
        while local.is_listening() {
            std::thread::yield_now();
        }
        let served = std::sync::Arc::new(AtomicBool::new(false));
        let flag = std::sync::Arc::clone(&served);
        local
            .start("test", move |listener, _, stop| {
                flag.store(true, Ordering::Release);
                accept(listener, stop, |_| {});
            })
            .unwrap();
        assert!(local.is_listening());
        local.stop();
        assert!(served.load(Ordering::Acquire));
    }
}
