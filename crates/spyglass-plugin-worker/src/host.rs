//! Everything an effect can call. Described for authors in `docs/plugin-authoring.md`.
//!
//! An invalid call stops the effect. There is no function for files, network, time or randomness.
use crate::engine::Failure;
use spyglass_plugin_client::protocol::{Reason, Setting};
use std::{
    sync::atomic::{AtomicBool, AtomicUsize, Ordering},
    time::Instant,
};
use wasmi::{Caller, Engine, Error, Linker, Memory, StoreLimits, StoreLimitsBuilder};

/// The import module. A later interface gets another name, and both can be offered together.
pub const NAMESPACE: &str = "spyglass-0.1";
const MAX_MESSAGE: usize = 200;
const MAX_TABLE: usize = 100_000;

/// The image, which the host keeps outside the memory of the effect.
#[derive(Clone, Copy)]
pub struct Picture<'a> {
    pub input: &'a [u8],
    pub width: usize,
    pub height: usize,
}

impl Picture<'_> {
    pub fn stride(&self) -> usize {
        self.width * 4
    }
}

/// Shared by all threads that work on one image.
pub struct Shared<'a> {
    settings: &'a [(String, Setting)],
    cancelled: &'a (dyn Fn() -> bool + Sync),
    deadline: Instant,
    aborted: AtomicBool,
    height: usize,
    /// In hundredths of a row.
    done: AtomicUsize,
}

impl<'a> Shared<'a> {
    pub fn new(
        settings: &'a [(String, Setting)],
        cancelled: &'a (dyn Fn() -> bool + Sync),
        deadline: Instant,
        height: usize,
    ) -> Self {
        Self {
            settings,
            cancelled,
            deadline,
            aborted: AtomicBool::new(false),
            height,
            done: AtomicUsize::new(0),
        }
    }
    pub fn check(&self) -> Result<(), Failure> {
        if (self.cancelled)() {
            Err(Failure::new(Reason::Cancelled, "cancelled"))
        } else if Instant::now() >= self.deadline {
            Err(Failure::new(Reason::TimeLimit, "time limit reached"))
        } else if self.aborted.load(Ordering::Relaxed) {
            Err(Failure::new(Reason::Crashed, "another part failed"))
        } else {
            Ok(())
        }
    }
    /// Stops the other threads.
    pub fn abort(&self) {
        self.aborted.store(true, Ordering::Relaxed);
    }
    pub fn percent(&self) -> u8 {
        (self.done.load(Ordering::Relaxed) / self.height).min(100) as u8
    }
}

/// What one instance works on: `output` holds the rows from `first`.
pub struct State<'a> {
    picture: Picture<'a>,
    pub shared: &'a Shared<'a>,
    first: usize,
    output: &'a mut [u8],
    written: Vec<bool>,
    missing: usize,
    reported: usize,
    pub limits: StoreLimits,
    pub memory: Option<Memory>,
}

impl<'a> State<'a> {
    pub fn new(
        picture: Picture<'a>,
        shared: &'a Shared<'a>,
        first: usize,
        output: &'a mut [u8],
        memory_limit: usize,
    ) -> Self {
        let rows = output.len() / picture.stride().max(1);
        Self {
            picture,
            shared,
            first,
            output,
            written: vec![false; rows],
            missing: rows,
            reported: 0,
            limits: StoreLimitsBuilder::new()
                .memory_size(memory_limit)
                .table_elements(MAX_TABLE)
                .tables(8)
                .trap_on_grow_failure(true)
                .build(),
            memory: None,
        }
    }

    /// A row that was never written would be transparent, and a redaction would look finished.
    pub fn complete(&self) -> Result<(), Failure> {
        match self.missing {
            0 => Ok(()),
            rows => Err(mistake(format!("{rows} rows were not written"))),
        }
    }

    fn report(&mut self, done: usize) {
        if done > self.reported {
            let new = done - self.reported;
            self.shared.done.fetch_add(new, Ordering::Relaxed);
            self.reported = done;
        }
    }
}

impl From<Failure> for Error {
    fn from(failure: Failure) -> Self {
        Self::host(failure)
    }
}

fn mistake(detail: impl Into<String>) -> Failure {
    Failure::new(Reason::Crashed, detail)
}

/// The memory of the effect together with the host's own data.
fn parts<'c, 'a>(
    caller: &'c mut Caller<'_, State<'a>>,
) -> Result<(&'c mut [u8], &'c mut State<'a>), Failure> {
    caller.data().shared.check()?;
    let memory = caller.data().memory.ok_or_else(|| mistake("no memory"))?;
    Ok(memory.data_and_store_mut(caller))
}

/// WebAssembly has unsigned addresses in signed numbers.
fn range(start: i32, length: usize, limit: usize) -> Option<std::ops::Range<usize>> {
    let start = start as u32 as usize;
    let end = start.checked_add(length)?;
    (end <= limit).then_some(start..end)
}

fn rows_and_bytes(
    y: i32,
    count: i32,
    pointer: i32,
    picture: &Picture,
    memory: usize,
) -> Result<(std::ops::Range<usize>, std::ops::Range<usize>), Failure> {
    let count = count as u32 as usize;
    let rows = range(y, count, picture.height)
        .ok_or_else(|| mistake(format!("rows {}+{count} do not exist", y as u32)))?;
    let bytes = range(pointer, count * picture.stride(), memory)
        .ok_or_else(|| mistake("a row buffer lies outside the memory"))?;
    Ok((rows, bytes))
}

fn text(memory: &[u8], pointer: i32, length: i32) -> Result<&str, Failure> {
    range(pointer, length as u32 as usize, memory.len())
        .and_then(|range| std::str::from_utf8(&memory[range]).ok())
        .ok_or_else(|| mistake("a text lies outside the memory or is not UTF-8"))
}

fn setting<'a>(state: &State<'a>, id: &str) -> Result<&'a Setting, Failure> {
    let mut all = state.shared.settings.iter();
    let found = all.find(|(name, _)| name == id);
    found
        .map(|(_, value)| value)
        .ok_or_else(|| mistake(format!("setting {} does not exist", clean(id))))
}

/// Text from a plugin, made safe for one line in a log.
fn clean(text: &str) -> String {
    let visible = text.chars().map(|c| if c.is_control() { ' ' } else { c });
    visible.take(MAX_MESSAGE).collect()
}

pub fn linker<'a>(engine: &Engine) -> Result<Linker<State<'a>>, Error> {
    let mut linker = <Linker<State<'a>>>::new(engine);
    linker
        .func_wrap(NAMESPACE, "width", |caller: Caller<State>| {
            caller.data().picture.width as i32
        })?
        .func_wrap(NAMESPACE, "height", |caller: Caller<State>| {
            caller.data().picture.height as i32
        })?
        .func_wrap(NAMESPACE, "read_rows", read_rows)?
        .func_wrap(NAMESPACE, "write_rows", write_rows)?
        .func_wrap(NAMESPACE, "progress", progress)?
        .func_wrap(NAMESPACE, "setting_number", setting_number)?
        .func_wrap(NAMESPACE, "setting_text", setting_text)?
        .func_wrap(NAMESPACE, "fail", fail)?;
    Ok(linker)
}

fn read_rows(mut caller: Caller<State>, y: i32, count: i32, to: i32) -> Result<(), Error> {
    let (memory, state) = parts(&mut caller)?;
    let picture = state.picture;
    let (rows, bytes) = rows_and_bytes(y, count, to, &picture, memory.len())?;
    let stride = picture.stride();
    memory[bytes].copy_from_slice(&picture.input[rows.start * stride..rows.end * stride]);
    Ok(())
}

fn write_rows(mut caller: Caller<State>, y: i32, count: i32, from: i32) -> Result<(), Error> {
    let (memory, state) = parts(&mut caller)?;
    let (rows, bytes) = rows_and_bytes(y, count, from, &state.picture, memory.len())?;
    let stride = state.picture.stride();
    if rows.start < state.first || rows.end > state.first + state.written.len() {
        return Err(Error::from(mistake(
            "a write outside the rows of this call",
        )));
    }
    let rows = rows.start - state.first..rows.end - state.first;
    state.output[rows.start * stride..rows.end * stride].copy_from_slice(&memory[bytes]);
    for written in &mut state.written[rows] {
        state.missing -= !*written as usize;
        *written = true;
    }
    state.report((state.written.len() - state.missing) * 100);
    Ok(())
}

fn progress(mut caller: Caller<State>, percent: i32) -> Result<(), Error> {
    let (_, state) = parts(&mut caller)?;
    let percent = percent.clamp(0, 100) as usize;
    state.report(state.written.len() * percent);
    Ok(())
}

fn setting_number(mut caller: Caller<State>, id: i32, length: i32) -> Result<f64, Error> {
    let (memory, state) = parts(&mut caller)?;
    let id = text(memory, id, length)?;
    match setting(state, id)? {
        Setting::Number(number) => Ok(*number),
        Setting::Text(_) => Err(Error::from(mistake(format!(
            "setting {} is a text",
            clean(id)
        )))),
    }
}

/// Copies as much as fits and returns the full length in bytes.
fn setting_text(
    mut caller: Caller<State>,
    id: i32,
    length: i32,
    to: i32,
    room: i32,
) -> Result<i32, Error> {
    let (memory, state) = parts(&mut caller)?;
    let id = text(memory, id, length)?;
    let Setting::Text(value) = setting(state, id)? else {
        let what = format!("setting {} is a number", clean(id));
        return Err(Error::from(mistake(what)));
    };
    let count = value.len().min(room as u32 as usize);
    let target = range(to, count, memory.len())
        .ok_or_else(|| mistake("a text buffer lies outside the memory"))?;
    memory[target].copy_from_slice(&value.as_bytes()[..count]);
    Ok(value.len() as i32)
}

fn fail(mut caller: Caller<State>, message: i32, length: i32) -> Result<(), Error> {
    let (memory, _) = parts(&mut caller)?;
    let message = text(memory, message, length)?;
    let what = format!("reported by the plugin: {}", clean(message));
    Err(Error::from(mistake(what)))
}
