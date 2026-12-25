//! A made-up computer: devices, programs and their sound, on a clock of the test or a real one.
#![allow(dead_code)]
use anyhow::{bail, Result};
use spyglass_core::{recording::Job, Rect};
use spyglass_platform::{
    recording::{
        Clock, Device, Encoder, Flow, Packet, Pictures, Program, Session, Sound, SoundSystem,
        Watch, SECOND, SOUND_RATE,
    },
    Writer,
};
use spyglass_recorder::{recording::FPS, Devices};
use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    io::{Read, Write},
    path::Path,
    rc::Rc,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};

pub const RED: [u8; 3] = [200, 30, 40];
pub const BLUE: [u8; 3] = [20, 60, 190];

#[derive(Clone, Default)]
pub struct Time(pub Rc<Cell<i64>>);

impl Time {
    pub fn pass(&self, ms: i64) {
        self.0.set(self.0.get() + ms * SECOND / 1000);
    }
}

impl Clock for Time {
    fn now(&self) -> i64 {
        self.0.get()
    }
}

pub struct Real(pub Instant);

impl Clock for Real {
    fn now(&self) -> i64 {
        (self.0.elapsed().as_nanos() / 100) as i64
    }
}

#[derive(Default)]
pub struct World {
    pub default_speakers: Option<String>,
    pub default_microphone: Option<String>,
    /// Plugged in. A device that is taken out fails and cannot be opened.
    pub plugged: HashSet<String>,
    pub programs: Vec<Program>,
    pub sessions: Vec<Session>,
    pub windowed: Vec<u32>,
    pub titles: HashMap<u32, String>,
    /// How loud a device id, or `app <process>`, plays. Silent ones send nothing.
    pub volume: HashMap<String, i16>,
    pub opened: Vec<String>,
    /// Whether the end of a process can be watched.
    pub watches: bool,
    /// How often the programs were asked for.
    pub listed: usize,
}

impl World {
    pub fn plug(&mut self, id: &str, volume: i16) {
        self.plugged.insert(id.into());
        self.volume.insert(id.into(), volume);
    }

    pub fn run(&mut self, process: u32, parent: u32, file: &str) {
        self.programs.push(Program {
            process,
            parent,
            file: file.into(),
        });
        self.volume.insert(format!("app {process}"), 4_000);
    }
}

#[derive(Clone)]
pub struct System {
    pub world: Rc<RefCell<World>>,
    pub clock: Rc<dyn Clock>,
}

impl System {
    pub fn new(clock: Rc<dyn Clock>) -> Self {
        let mut world = World::default();
        world.plug("speakers", 12_000);
        world.plug("mic", 2_000);
        world.default_speakers = Some("speakers".into());
        world.default_microphone = Some("mic".into());
        Self {
            world: Rc::new(RefCell::new(world)),
            clock,
        }
    }

    fn open(&self, key: String) -> Box<dyn Sound> {
        self.world.borrow_mut().opened.push(key.clone());
        Box::new(Tone {
            next: self.clock.now(),
            system: self.clone(),
            key,
        })
    }
}

struct Alive(Rc<RefCell<World>>, u32);

impl Watch for Alive {
    fn ended(&self) -> bool {
        !self.0.borrow().programs.iter().any(|p| p.process == self.1)
    }
}

/// Pieces of 10 ms of a square wave.
struct Tone {
    system: System,
    key: String,
    next: i64,
}

impl Sound for Tone {
    fn read(&mut self) -> Result<Option<Packet>> {
        let world = self.system.world.borrow();
        if !self.key.starts_with("app ") && !world.plugged.contains(&self.key) {
            bail!("The device was taken out");
        }
        let piece = SECOND / 100;
        if self.next + piece > self.system.clock.now() {
            return Ok(None);
        }
        let time = self.next;
        self.next += piece;
        let volume = world.volume.get(&self.key).copied().unwrap_or(0);
        if volume == 0 {
            return Ok(None);
        }
        let samples = (0..SOUND_RATE as usize / 100)
            .flat_map(|i| {
                let value = if (i / 24) % 2 == 0 { volume } else { -volume };
                [value, value]
            })
            .collect();
        Ok(Some(Packet { time, samples }))
    }
}

impl SoundSystem for System {
    fn default_device(&self, flow: Flow) -> Option<String> {
        let world = self.world.borrow();
        match flow {
            Flow::Speakers => world.default_speakers.clone(),
            Flow::Microphone => world.default_microphone.clone(),
        }
    }

    fn devices(&self, flow: Flow) -> Result<Vec<Device>> {
        let world = self.world.borrow();
        let mut ids: Vec<&String> = world
            .plugged
            .iter()
            .filter(|id| id.starts_with("mic") == (flow == Flow::Microphone))
            .collect();
        ids.sort();
        Ok(ids
            .into_iter()
            .map(|id| Device {
                id: id.clone(),
                name: format!("Test {id}"),
            })
            .collect())
    }

    fn open_device(&self, _: Flow, id: &str) -> Result<Box<dyn Sound>> {
        if !self.world.borrow().plugged.contains(id) {
            bail!("The device is not there");
        }
        Ok(self.open(id.into()))
    }

    fn open_program(&self, process: u32) -> Result<Box<dyn Sound>> {
        Ok(self.open(format!("app {process}")))
    }

    fn watch(&self, process: u32) -> Option<Box<dyn Watch>> {
        self.world.borrow().watches.then(|| {
            let world = self.world.clone();
            Box::new(Alive(world, process)) as Box<dyn Watch>
        })
    }

    fn programs(&self) -> Result<Vec<Program>> {
        self.world.borrow_mut().listed += 1;
        Ok(self.world.borrow().programs.clone())
    }

    fn sessions(&self) -> Result<Vec<Session>> {
        Ok(self.world.borrow().sessions.clone())
    }

    fn windowed(&self) -> Result<Vec<u32>> {
        Ok(self.world.borrow().windowed.clone())
    }

    fn title(&self, process: u32) -> Option<String> {
        self.world.borrow().titles.get(&process).cloned()
    }
}

/// One colour, which changes when the test says so.
pub struct Colour {
    size: (u32, u32),
    rgb: Rc<Cell<[u8; 3]>>,
    last: Option<[u8; 3]>,
    picture: Vec<u8>,
}

impl Colour {
    pub fn new(width: u32, height: u32) -> (Self, Rc<Cell<[u8; 3]>>) {
        let rgb = Rc::new(Cell::new(RED));
        let colour = Self {
            size: (width, height),
            rgb: rgb.clone(),
            last: None,
            picture: Vec::new(),
        };
        (colour, rgb)
    }
}

impl Pictures for Colour {
    fn size(&self) -> (u32, u32) {
        self.size
    }
    fn take(&mut self) -> Result<bool> {
        let rgb = self.rgb.get();
        if self.last.replace(rgb) == Some(rgb) {
            return Ok(false);
        }
        let pixels = self.size.0 as usize * self.size.1 as usize;
        self.picture = [rgb[2], rgb[1], rgb[0], 255].repeat(pixels);
        Ok(true)
    }
    fn read(&mut self, see: &mut dyn FnMut(&[u8], usize)) -> Result<()> {
        see(&self.picture, self.size.0 as usize * 4);
        Ok(())
    }
}

/// The made-up computer with the real encoder of Windows.
pub struct Fake {
    pub system: System,
}

impl Fake {
    pub fn new() -> Self {
        Self {
            system: System::new(Rc::new(Real(Instant::now()))),
        }
    }
}

impl Devices for Fake {
    fn clock(&mut self) -> Rc<dyn Clock> {
        self.system.clock.clone()
    }

    fn sounds(&mut self) -> Result<Rc<dyn SoundSystem>> {
        spyglass_platform::prepare_recording()?;
        Ok(Rc::new(self.system.clone()))
    }

    fn pictures(&mut self, _: Rect) -> Result<Box<dyn Pictures>> {
        Ok(Box::new(Colour::new(128, 96).0))
    }

    fn video_file(
        &mut self,
        job: &Job,
        size: (u32, u32),
        sound: bool,
        hardware: bool,
    ) -> Result<Box<dyn Encoder>> {
        writer(&job.temporary, size, sound, hardware)
    }

    fn audio_file(&mut self, path: &Path) -> Result<Box<dyn Encoder>> {
        Ok(Box::new(Writer::audio(path)?))
    }
}

pub fn writer(
    path: &Path,
    size: (u32, u32),
    sound: bool,
    hardware: bool,
) -> Result<Box<dyn Encoder>> {
    Ok(Box::new(Writer::create(path, size, FPS, sound, hardware)?))
}

/// What the recorder says. It notes when the recording has begun.
#[derive(Default)]
pub struct Said {
    pub bytes: Vec<u8>,
    started: Arc<AtomicBool>,
}

impl Write for Said {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.bytes.extend_from_slice(bytes);
        if bytes.starts_with(br#"{"started""#) {
            self.started.store(true, Ordering::SeqCst);
        }
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl Said {
    pub fn text(self) -> String {
        String::from_utf8(self.bytes).unwrap()
    }

    /// Gives the text and ends `after` the recording began, as the input of a resident that dies.
    pub fn input(&self, text: String, after: Duration) -> std::io::BufReader<Dies> {
        std::io::BufReader::new(Dies {
            text: std::io::Cursor::new(text.into_bytes()),
            after,
            started: self.started.clone(),
        })
    }
}

pub struct Dies {
    text: std::io::Cursor<Vec<u8>>,
    after: Duration,
    started: Arc<AtomicBool>,
}

impl Read for Dies {
    fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
        let n = self.text.read(into)?;
        if n == 0 {
            // Starting an encoder takes seconds on a busy computer.
            let asked = Instant::now();
            while !self.started.load(Ordering::SeqCst) && asked.elapsed().as_secs() < 30 {
                std::thread::sleep(Duration::from_millis(5));
            }
            std::thread::sleep(self.after);
        }
        Ok(n)
    }
}
