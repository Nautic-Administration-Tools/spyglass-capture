//! One running copy of each program, and a private line between them. A lock file decides who is
//! first. A local connection with a secret carries one question and one answer, each on one line.
use anyhow::{ensure, Context, Result};
use spyglass_core::files;
use std::{
    fs::{self, File, TryLockError},
    hash::{BuildHasher, Hasher},
    io::{BufRead, BufReader, Read, Write},
    net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

const PATIENCE: Duration = Duration::from_secs(2);
const LONGEST: u64 = 64 * 1024;

/// Keep this alive as long as the program runs.
pub struct First {
    _lock: File,
}

pub enum Claim {
    First(First),
    /// Another copy runs. This is its answer to `question`.
    Answered(String),
}

fn lock_file(folder: &Path, name: &str) -> PathBuf {
    folder.join(format!("{name}.lock"))
}
fn contact_file(folder: &Path, name: &str) -> PathBuf {
    folder.join(format!("{name}.contact"))
}

/// Becomes the one running copy of `name`, or puts `question` to the copy that runs. `answer` runs
/// on another thread, which sleeps until somebody asks. `None` refuses the question.
pub fn claim(
    folder: &Path,
    name: &str,
    question: &str,
    answer: impl Fn(&str) -> Option<String> + Send + 'static,
) -> Result<Claim> {
    fs::create_dir_all(folder)
        .with_context(|| format!("The data folder {} cannot be used", folder.display()))?;
    let lock = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(lock_file(folder, name))
        .context("Could not check whether Spyglass Capture is already running")?;
    let end = Instant::now() + PATIENCE;
    loop {
        match lock.try_lock() {
            Ok(()) => {
                listen(&contact_file(folder, name), answer)
                    .context("Could not open the line between the Spyglass programs")?;
                return Ok(Claim::First(First { _lock: lock }));
            }
            Err(TryLockError::WouldBlock) => match ask(folder, name, question) {
                Ok(answer) => return Ok(Claim::Answered(answer)),
                Err(e) if Instant::now() >= end => {
                    return Err(e)
                        .context("Spyglass Capture is already running, but it does not respond")
                }
                // The other copy may still be starting. When it is just ending, its lock comes free.
                Err(_) => std::thread::sleep(Duration::from_millis(100)),
            },
            Err(TryLockError::Error(e)) => {
                return Err(e)
                    .context("Could not check whether Spyglass Capture is already running")
            }
        }
    }
}

/// Whether a copy of `name` holds its lock now. Creates nothing.
pub fn is_running(folder: &Path, name: &str) -> bool {
    File::options()
        .write(true)
        .open(lock_file(folder, name))
        .is_ok_and(|lock| matches!(lock.try_lock(), Err(TryLockError::WouldBlock)))
}

/// Puts one question to a running program.
pub fn ask(folder: &Path, name: &str, question: &str) -> Result<String> {
    let contact = fs::read_to_string(contact_file(folder, name))?;
    let (port, secret) = contact.split_once(' ').context("no address")?;
    let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port.parse()?));
    let mut stream = TcpStream::connect_timeout(&address, PATIENCE)?;
    stream.set_read_timeout(Some(PATIENCE))?;
    stream.write_all(format!("{secret} {question}\n").as_bytes())?;
    let mut answer = String::new();
    BufReader::new(stream.take(LONGEST)).read_line(&mut answer)?;
    ensure!(answer.ends_with('\n'), "no answer");
    Ok(answer.trim_end().to_owned())
}

fn listen(contact: &Path, answer: impl Fn(&str) -> Option<String> + Send + 'static) -> Result<()> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let secret = secret();
    // In one step, so another start never reads half of it, and with patience for a virus scanner.
    let address = format!("{} {secret}", listener.local_addr()?.port());
    files::write_private(contact, address.as_bytes())?;
    std::thread::Builder::new()
        .name("link".into())
        .stack_size(256 * 1024)
        .spawn(move || {
            for mut stream in listener.incoming().flatten() {
                if let Some(answer) = read(&stream, &secret).and_then(|q| answer(&q)) {
                    let _ = stream.write_all(format!("{answer}\n").as_bytes());
                }
            }
        })?;
    Ok(())
}

fn read(mut stream: &TcpStream, secret: &str) -> Option<String> {
    // For the whole line. A limit for each piece would let a slow visitor stay for ever.
    let end = Instant::now() + PATIENCE;
    let (mut line, mut piece) = (Vec::new(), [0; 1024]);
    while !line.ends_with(b"\n") {
        let left = end.saturating_duration_since(Instant::now());
        // Zero is an error for the system, and it ends the visit too.
        stream.set_read_timeout(Some(left)).ok()?;
        let count = stream.read(&mut piece).ok()?;
        line.extend_from_slice(&piece[..count]);
        if count == 0 || line.len() as u64 > LONGEST {
            return None;
        }
    }
    let line = String::from_utf8(line).ok()?;
    let (given, question) = line.trim_end().split_once(' ')?;
    (given == secret).then(|| question.to_owned())
}

/// Keeps other users of this computer out: `write_private` lets only this user read the contact file. The standard
/// library seeds each `RandomState` from the operating system.
fn secret() -> String {
    let word = || {
        std::collections::hash_map::RandomState::new()
            .build_hasher()
            .finish()
    };
    format!("{:016x}{:016x}", word(), word())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_second_start_asks_the_first() {
        let folder = tempfile::tempdir().unwrap();
        let answer = |q: &str| Some(format!("got {q}"));
        let first = claim(folder.path(), "app", "", answer).unwrap();
        assert!(matches!(first, Claim::First(_)));
        let second = claim(folder.path(), "app", "capture now", |_| None).unwrap();
        assert!(matches!(second, Claim::Answered(a) if a == "got capture now"));
        let other = claim(folder.path(), "studio", "", |_| None).unwrap();
        assert!(
            matches!(other, Claim::First(_)),
            "each program has its own lock"
        );
        drop(first);
        let again = claim(folder.path(), "app", "", |_| None).unwrap();
        assert!(matches!(again, Claim::First(_)));
    }

    /// Quit, and start again at once: the first copy still saves its last capture.
    #[test]
    fn a_start_takes_over_from_a_copy_that_is_just_ending() {
        let folder = tempfile::tempdir().unwrap();
        let first = claim(folder.path(), "app", "", |_| None).unwrap();
        let ending = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(700));
            drop(first);
        });
        let next = claim(folder.path(), "app", "status", |_| None).unwrap();
        assert!(matches!(next, Claim::First(_)));
        ending.join().unwrap();
    }

    #[test]
    fn a_wrong_secret_gets_no_answer() {
        let folder = tempfile::tempdir().unwrap();
        let _first = claim(folder.path(), "app", "", |_| panic!("accepted")).unwrap();
        let file = contact_file(folder.path(), "app");
        let (port, _) = fs::read_to_string(&file)
            .unwrap()
            .split_once(' ')
            .map(own)
            .unwrap();
        fs::write(&file, format!("{port} wrong")).unwrap();
        assert!(ask(folder.path(), "app", "run").is_err());
    }

    /// Any program on this computer can connect. It must not keep the line busy.
    #[test]
    fn a_visitor_that_never_finishes_its_line_is_sent_away() {
        let folder = tempfile::tempdir().unwrap();
        let _first = claim(folder.path(), "app", "", |_| Some("yes".into())).unwrap();
        let contact = fs::read_to_string(contact_file(folder.path(), "app")).unwrap();
        let port: u16 = contact.split_once(' ').unwrap().0.parse().unwrap();
        let mut visitor = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
        let end = Instant::now() + 3 * PATIENCE;
        let drip = std::thread::spawn(move || {
            while Instant::now() < end && visitor.write_all(b"x").is_ok() {
                std::thread::sleep(PATIENCE / 10);
            }
        });
        std::thread::sleep(PATIENCE + PATIENCE / 4);
        assert_eq!(ask(folder.path(), "app", "status").unwrap(), "yes");
        drip.join().unwrap();
    }

    fn own((a, b): (&str, &str)) -> (String, String) {
        (a.into(), b.into())
    }
}
