//! What a video recording costs. Made-up textures go through the whole recorder into a temporary
//! folder, so nothing of the screen or the speakers is used.
//!
//! `cargo run --release -p spyglass-recorder --example video_bench -- WIDTHxHEIGHT moving|still
//! card|memory|processor SECONDS [wait] [folder to keep the video in]`
#[cfg(windows)]
fn main() -> anyhow::Result<()> {
    bench::run()
}

#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
mod bench {
    use anyhow::Result;
    use spyglass_core::{
        recording::{line, Job, Report, Request},
        Rect,
    };
    use spyglass_platform::{
        made_up_film, made_up_pictures, page, recording::*, usage, Shape, SystemClock, Writer,
    };
    use spyglass_recorder::{fit::Fit, recording::FPS, serve, Devices};
    use std::{
        cell::RefCell,
        io::{BufReader, Read, Write},
        path::{Path, PathBuf},
        rc::Rc,
        sync::mpsc,
        time::{Duration, Instant},
    };

    #[derive(Default)]
    struct Seen {
        /// Milliseconds spent on each picture.
        times: Vec<f64>,
        taking: f64,
        /// Duration of each picture.
        durations: Vec<i64>,
        refused: u32,
    }
    type Shared = Rc<RefCell<Seen>>;

    impl Seen {
        fn take<T>(&mut self, work: impl FnOnce() -> T) -> T {
            let t = Instant::now();
            let done = work();
            self.taking += t.elapsed().as_secs_f64() * 1000.0;
            done
        }

        fn wrote(&mut self, t: Instant, done: &Result<bool>, duration: i64) {
            let all = std::mem::take(&mut self.taking) + t.elapsed().as_secs_f64() * 1000.0;
            match done {
                Ok(true) => {
                    self.times.push(all);
                    self.durations.push(duration);
                }
                _ => self.refused += 1,
            }
        }
    }

    struct Source(Box<dyn Pictures>, Shared);
    impl Pictures for Source {
        fn size(&self) -> (u32, u32) {
            self.0.size()
        }
        fn take(&mut self) -> Result<bool> {
            self.1.borrow_mut().take(|| self.0.take())
        }
        fn read(&mut self, see: &mut dyn FnMut(&[u8], usize)) -> Result<()> {
            self.0.read(see)
        }
    }

    struct File(Box<dyn Encoder>, Shared);
    impl Encoder for File {
        fn picture(&mut self, bgra: &[u8], at: i64, duration: i64) -> Result<()> {
            self.0.picture(bgra, at, duration)
        }
        fn picture_with(
            &mut self,
            bytes: usize,
            fill: &mut dyn FnMut(&mut [u8]) -> Result<()>,
            at: i64,
            duration: i64,
        ) -> Result<bool> {
            let t = Instant::now();
            let done = self.0.picture_with(bytes, fill, at, duration);
            self.1.borrow_mut().wrote(t, &done, duration);
            done
        }
        fn repeat(&mut self, at: i64, duration: i64) -> Result<bool> {
            let t = Instant::now();
            let done = self.0.repeat(at, duration);
            self.1.borrow_mut().wrote(t, &done, duration);
            done
        }
        fn keyed(&mut self) -> bool {
            self.0.keyed()
        }
        fn sound(&mut self, samples: &[i16], at: i64) -> Result<()> {
            self.0.sound(samples, at)
        }
        fn finish(self: Box<Self>) -> Result<()> {
            self.0.finish()
        }
    }

    struct Card(Box<dyn Film>, Shared);
    impl Film for Card {
        fn size(&self) -> (u32, u32) {
            self.0.size()
        }
        fn take(&mut self) -> Result<bool> {
            self.1.borrow_mut().take(|| self.0.take())
        }
        fn write(&mut self, at: i64, duration: i64) -> Result<bool> {
            let t = Instant::now();
            let done = self.0.write(at, duration);
            self.1.borrow_mut().wrote(t, &done, duration);
            done
        }
        fn repeat(&mut self, at: i64, duration: i64) -> Result<bool> {
            let t = Instant::now();
            let done = self.0.repeat(at, duration);
            self.1.borrow_mut().wrote(t, &done, duration);
            done
        }
        fn keyed(&mut self) -> bool {
            self.0.keyed()
        }
        fn sound(&mut self, samples: &[i16], at: i64) -> Result<()> {
            self.0.sound(samples, at)
        }
        fn finish(self: Box<Self>) -> Result<()> {
            self.0.finish()
        }
    }

    struct Silent;
    impl SoundSystem for Silent {
        fn default_device(&self, _: Flow) -> Option<String> {
            None
        }
        fn devices(&self, _: Flow) -> Result<Vec<Device>> {
            Ok(Vec::new())
        }
        fn open_device(&self, _: Flow, _: &str) -> Result<Box<dyn Sound>> {
            anyhow::bail!("none")
        }
        fn open_program(&self, _: u32) -> Result<Box<dyn Sound>> {
            anyhow::bail!("none")
        }
        fn programs(&self) -> Result<Vec<Program>> {
            Ok(Vec::new())
        }
        fn sessions(&self) -> Result<Vec<Session>> {
            Ok(Vec::new())
        }
        fn windowed(&self) -> Result<Vec<u32>> {
            Ok(Vec::new())
        }
        fn title(&self, _: u32) -> Option<String> {
            None
        }
    }

    struct Bench {
        size: (u32, u32),
        moving: bool,
        card: bool,
        seen: Shared,
    }

    impl Devices for Bench {
        fn clock(&mut self) -> Rc<dyn Clock> {
            Rc::new(SystemClock)
        }
        fn sounds(&mut self) -> Result<Rc<dyn SoundSystem>> {
            spyglass_platform::prepare_recording()?;
            Ok(Rc::new(Silent))
        }
        fn pictures(&mut self, _: &Job) -> Result<Box<dyn Pictures>> {
            let made = made_up_pictures(self.size, self.moving)?;
            Ok(Box::new(Source(Box::new(made), self.seen.clone())))
        }
        fn fast_film(&mut self, job: &Job, sound: bool) -> Option<Result<Box<dyn Film>>> {
            if !self.card {
                return None;
            }
            let fit = Fit::of(self.size.0, self.size.1);
            let shape = Shape {
                path: &job.temporary,
                size: fit.size,
                shown: fit.shown,
                rate: FPS.into(),
                sound,
            };
            Some(made_up_film(self.size, self.moving, shape).map(|film| {
                println!("encoder: {}", film.encoder());
                Box::new(Card(Box::new(film), self.seen.clone())) as Box<dyn Film>
            }))
        }
        fn video_file(
            &mut self,
            job: &Job,
            size: (u32, u32),
            sound: bool,
            hardware: bool,
        ) -> Result<Box<dyn Encoder>> {
            println!("memory way, hardware encoder allowed: {hardware}");
            let writer = Writer::create(&job.temporary, size, FPS, sound, hardware)?;
            Ok(Box::new(File(Box::new(writer), self.seen.clone())))
        }
        fn audio_file(&mut self, path: &Path) -> Result<Box<dyn Encoder>> {
            Ok(Box::new(Writer::audio(path)?))
        }
    }

    enum Heard {
        Ready,
        Started,
    }

    /// Plays the resident: the request, `Go` a second after `Ready`, and the end of the input
    /// after the wanted length.
    struct Resident {
        text: std::io::Cursor<Vec<u8>>,
        heard: mpsc::Receiver<Heard>,
        wait: bool,
        length: Duration,
        /// When `Go` or the request went, and when the input ended.
        sent: mpsc::Sender<Instant>,
        done: u8,
    }

    impl Read for Resident {
        fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
            loop {
                let n = self.text.read(into)?;
                if n > 0 {
                    return Ok(n);
                }
                let long = Duration::from_secs(60);
                match self.done {
                    0 if self.wait => {
                        let _ = self.heard.recv_timeout(long);
                        let (cpu, _) = usage();
                        std::thread::sleep(Duration::from_secs(2));
                        let load = (usage().0 - cpu) as f64 / 20_000_000.0 * 100.0;
                        println!("cpu while waiting {load:.1} % of a core");
                        let _ = self.sent.send(Instant::now());
                        self.text = std::io::Cursor::new(line(&Request::Go).into_bytes());
                        self.done = 1;
                    }
                    0 | 1 => {
                        let _ = self.heard.recv_timeout(long);
                        // The first second is left out, when the encoder warms up.
                        std::thread::sleep(Duration::from_secs(1));
                        let (cpu, memory) = usage();
                        let from = Instant::now();
                        std::thread::sleep(self.length - Duration::from_secs(1));
                        let (cpu2, memory2) = usage();
                        let passed = from.elapsed().as_nanos() as f64 / 100.0;
                        let load = (cpu2 - cpu) as f64 / passed * 100.0;
                        let most = memory.max(memory2) >> 20;
                        println!("cpu {load:.1} % of a core, private {most} MB");
                        let _ = self.sent.send(Instant::now());
                        self.done = 2;
                        return Ok(0);
                    }
                    _ => return Ok(0),
                }
            }
        }
    }

    struct Output {
        tell: mpsc::Sender<Heard>,
        sent: mpsc::Receiver<Instant>,
        asked: Instant,
        wait: bool,
    }

    impl Write for Output {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            let ms = |from: Instant| from.elapsed().as_secs_f64() * 1000.0;
            if bytes.starts_with(br#""ready""#) {
                println!("start to ready {:.0} ms", ms(self.asked));
                let _ = self.tell.send(Heard::Ready);
            }
            if bytes.starts_with(br#"{"started""#) {
                match self.wait.then(|| self.sent.recv().ok()).flatten() {
                    Some(go) => println!("Go to first picture {:.1} ms", ms(go)),
                    None => println!("start to first picture {:.0} ms", ms(self.asked)),
                }
                let _ = self.tell.send(Heard::Started);
            }
            if bytes.starts_with(br#"{"saved""#) {
                if let Ok(stopped) = self.sent.recv() {
                    println!("time to finish {:.0} ms", ms(stopped));
                }
            }
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    pub fn run() -> Result<()> {
        let args: Vec<String> = std::env::args().skip(1).collect();
        let [size, what, way, seconds, more @ ..] = args.as_slice() else {
            anyhow::bail!(
                "video_bench WIDTHxHEIGHT moving|still card|memory|processor SECONDS [wait] [keep]"
            );
        };
        let (w, h) = size.split_once('x').unwrap_or_default();
        let size: (u32, u32) = (w.parse()?, h.parse()?);
        let wait = more.iter().any(|a| a == "wait");
        let keep = more.iter().find(|a| *a != "wait").map(PathBuf::from);
        let temp = tempfile::tempdir()?;
        let folder = keep.clone().unwrap_or_else(|| temp.path().to_path_buf());
        let name = format!("{}x{}-{what}-{way}", size.0, size.1);
        // The page that the pictures show, to compare a decoded picture with.
        if keep.is_some() {
            let pixels = page(size.0, size.1);
            std::fs::write(folder.join(format!("{}x{}.bgra", size.0, size.1)), pixels)?;
        }
        let job = Job {
            area: Rect::new(0, 0, size.0, size.1),
            folder: folder.clone(),
            stem: name.clone(),
            temporary: folder.join(format!("{name}.recording.mp4")),
            inbox: temp.path().join("inbox"),
            wait,
            processor_only: way == "processor",
            ..Job::default()
        };
        let seen = Shared::default();
        let (tell, heard) = mpsc::channel();
        let (sent, has_sent) = mpsc::channel();
        let input = Resident {
            text: std::io::Cursor::new(line(&Request::Start(job)).into_bytes()),
            heard,
            wait,
            length: Duration::from_secs(seconds.parse()?),
            sent,
            done: 0,
        };
        let output = Output {
            tell,
            sent: has_sent,
            asked: Instant::now(),
            wait,
        };
        let mut devices = Bench {
            size,
            moving: what == "moving",
            card: way == "card",
            seen: seen.clone(),
        };
        let report = serve(BufReader::new(input), output, &mut devices);
        let mut seen = seen.borrow_mut();
        seen.times.sort_by(f64::total_cmp);
        let at = |p: f64| seen.times[((seen.times.len() - 1) as f64 * p) as usize];
        println!(
            "pictures written {}, per picture median {:.2} ms, 95% {:.2} ms, refused {}",
            seen.times.len(),
            at(0.5),
            at(0.95),
            seen.refused
        );
        let frame = SECOND / i64::from(FPS);
        if what == "moving" {
            let late: i64 = seen
                .durations
                .iter()
                .map(|d| (d + frame / 2) / frame - 1)
                .sum();
            println!("frames missed or merged {late}");
        }
        match report {
            Some(Report::Saved { path, ms, .. }) => {
                let kb = std::fs::metadata(&path)?.len() / 1024;
                println!("length {ms} ms, file {kb} KB");
                if keep.is_some() {
                    println!("kept {}", path.display());
                }
            }
            other => println!("{other:?}"),
        }
        Ok(())
    }
}
