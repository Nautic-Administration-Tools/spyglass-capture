//! Shortcuts that work in every program. Windows delivers them to the thread that registered them,
//! so a thread of our own handles them and any GUI event loop stays out of it.
use super::keys::{self, Keys};
use super::print_screen::print_screen_opens_snipping_tool;
use crate::Hotkeys;
use anyhow::{anyhow, bail, Context, Result};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::thread::JoinHandle;
use windows::Win32::Foundation::{ERROR_HOTKEY_ALREADY_REGISTERED, LPARAM, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, MOD_NOREPEAT, VK_SNAPSHOT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetMessageW, PeekMessageW, PostThreadMessageW, MSG, PM_NOREMOVE, WM_APP, WM_HOTKEY,
};

/// "Look in the command channel." Any other thread message is ignored.
const WM_COMMAND_WAITING: u32 = WM_APP + 1;

const LAST_SLOT: i32 = 0xBFFF;

enum Command {
    Register {
        slot: i32,
        keys: Keys,
        reply: Sender<windows::core::Result<()>>,
    },
    Unregister {
        slot: i32,
        reply: Sender<windows::core::Result<()>>,
    },
    Stop,
}

struct Entry {
    id: u32,
    keys: Keys,
    /// Our number for Windows. A new one for each registration, so that a key can be replaced
    /// without a moment in which neither works.
    slot: i32,
}

pub struct HotkeyThread {
    entries: Vec<Entry>,
    last_slot: i32,
    commands: Sender<Command>,
    presses: Receiver<i32>,
    thread_id: u32,
    thread: Option<JoinHandle<()>>,
}

impl HotkeyThread {
    pub fn start(waker: impl Fn() + Send + 'static) -> Result<Self> {
        let (commands, inbox) = channel();
        let (press, presses) = channel();
        let (ready, started) = channel();
        let thread = std::thread::Builder::new()
            .name("hotkeys".into())
            .spawn(move || run(&ready, &inbox, &press, &waker))
            .context("Could not start the keyboard shortcuts")?;
        let thread_id = started
            .recv()
            .context("Could not start the keyboard shortcuts")?;
        Ok(Self {
            entries: Vec::new(),
            last_slot: 0,
            commands,
            presses,
            thread_id,
            thread: Some(thread),
        })
    }

    /// Not the number of a key that was just released: one of its presses can still be waiting.
    fn next_slot(&mut self) -> i32 {
        loop {
            // Windows accepts up to 0xBFFF from a program.
            self.last_slot = self.last_slot % LAST_SLOT + 1;
            if self.entries.iter().all(|e| e.slot != self.last_slot) {
                return self.last_slot;
            }
        }
    }

    fn send(&self, command: Command) -> Result<()> {
        self.commands
            .send(command)
            .map_err(|_| anyhow!("The keyboard shortcuts have stopped"))?;
        // SAFETY: plain values. The thread made its message queue before it reported its id.
        unsafe { PostThreadMessageW(self.thread_id, WM_COMMAND_WAITING, WPARAM(0), LPARAM(0)) }
            .context("The keyboard shortcuts do not respond")
    }

    fn ask(
        &self,
        command: impl FnOnce(Sender<windows::core::Result<()>>) -> Command,
    ) -> Result<windows::core::Result<()>> {
        let (reply, answer) = channel();
        self.send(command(reply))?;
        answer.recv().context("The keyboard shortcuts have stopped")
    }
}

impl Hotkeys for HotkeyThread {
    /// An id that is already in use moves to the new keys. It keeps the old ones on failure.
    fn register(&mut self, id: u32, text: &str) -> Result<()> {
        let keys = keys::parse(text)?;
        if let Some(entry) = self.entries.iter().find(|e| e.keys == keys) {
            if entry.id == id {
                return Ok(());
            }
            bail!("{text} is already used by another action in Spyglass Capture");
        }
        let slot = self.next_slot();
        if let Err(error) = self.ask(|reply| Command::Register { slot, keys, reply })? {
            if error.code() != ERROR_HOTKEY_ALREADY_REGISTERED.to_hresult() {
                return Err(error).with_context(|| format!("Windows does not accept {text}"));
            }
            let print_screen = keys.key == u32::from(VK_SNAPSHOT.0);
            if print_screen && print_screen_opens_snipping_tool().unwrap_or(false) {
                bail!("{text} is already used by another program. Windows may use it to open Snipping Tool");
            }
            bail!("{text} is already used by another program");
        }
        let old = self.entries.iter().position(|e| e.id == id);
        self.entries.push(Entry { id, keys, slot });
        if let Some(old) = old {
            let slot = self.entries.remove(old).slot;
            self.ask(|reply| Command::Unregister { slot, reply })?
                .context("Windows did not release the previous shortcut")?;
        }
        Ok(())
    }

    /// Does nothing for an unknown id.
    fn unregister(&mut self, id: u32) -> Result<()> {
        let Some(index) = self.entries.iter().position(|e| e.id == id) else {
            return Ok(());
        };
        let slot = self.entries[index].slot;
        self.ask(|reply| Command::Unregister { slot, reply })?
            .context("Windows did not release the shortcut")?;
        self.entries.remove(index);
        Ok(())
    }

    fn pressed(&mut self) -> Vec<u32> {
        // A press of a key that was released in the meantime has no entry any more.
        self.presses
            .try_iter()
            .filter_map(|slot| self.entries.iter().find(|e| e.slot == slot).map(|e| e.id))
            .collect()
    }
}

impl Drop for HotkeyThread {
    fn drop(&mut self) {
        // The thread releases its keys. Do not wait for one that cannot get the message.
        if self.send(Command::Stop).is_ok() {
            if let Some(thread) = self.thread.take() {
                let _ = thread.join();
            }
        }
    }
}

fn run(ready: &Sender<u32>, inbox: &Receiver<Command>, press: &Sender<i32>, waker: &dyn Fn()) {
    let mut message = MSG::default();
    // SAFETY: the first call only creates this thread's message queue.
    unsafe {
        let _ = PeekMessageW(&mut message, None, 0, 0, PM_NOREMOVE);
        if ready.send(GetCurrentThreadId()).is_err() {
            return;
        }
    }
    let mut slots: Vec<i32> = Vec::new();
    // SAFETY (whole loop): `message` is valid, and keys are registered and released on this thread
    // without a window, as Windows requires. The result is zero at WM_QUIT and negative on error.
    'messages: while unsafe { GetMessageW(&mut message, None, 0, 0) }.0 > 0 {
        if message.message == WM_HOTKEY {
            // Negative ids belong to Windows' own snapshot keys.
            let slot = message.wParam.0 as i32;
            if slots.contains(&slot) && press.send(slot).is_ok() {
                waker();
            }
            continue;
        }
        if message.message != WM_COMMAND_WAITING {
            continue;
        }
        for command in inbox.try_iter() {
            match command {
                Command::Register { slot, keys, reply } => {
                    let modifiers = keys.modifiers | MOD_NOREPEAT;
                    let result = unsafe { RegisterHotKey(None, slot, modifiers, keys.key) };
                    if result.is_ok() {
                        slots.push(slot);
                    }
                    let _ = reply.send(result);
                }
                Command::Unregister { slot, reply } => {
                    slots.retain(|s| *s != slot);
                    let _ = reply.send(unsafe { UnregisterHotKey(None, slot) });
                }
                Command::Stop => break 'messages,
            }
        }
    }
    for slot in slots {
        let _ = unsafe { UnregisterHotKey(None, slot) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    // Keys that no keyboard has, with all modifiers, so nobody can miss them for a moment.
    const FIRST: &str = "Ctrl+Alt+Shift+F22";
    const SECOND: &str = "Ctrl+Alt+Shift+F23";

    fn quiet() -> HotkeyThread {
        HotkeyThread::start(|| {}).unwrap()
    }

    /// The message that Windows sends for a press. No real key goes to the user's programs.
    fn pretend_press(keys: &HotkeyThread, id: u32) {
        let slot = keys.entries.iter().find(|e| e.id == id).unwrap().slot;
        // SAFETY: plain values to our own thread.
        unsafe { PostThreadMessageW(keys.thread_id, WM_HOTKEY, WPARAM(slot as usize), LPARAM(0)) }
            .unwrap();
    }

    /// One test, because the keys are shared by the whole computer and tests run side by side.
    #[test]
    fn keys_are_taken_reported_moved_and_released() {
        let (wake, woken) = channel();
        let mut ours = HotkeyThread::start(move || wake.send(()).unwrap()).unwrap();
        let mut other = quiet();
        let wait = || woken.recv_timeout(Duration::from_secs(5)).unwrap();

        ours.register(7, FIRST).unwrap();
        ours.register(7, FIRST).unwrap(); // the same again is fine
        assert!(ours.pressed().is_empty());
        pretend_press(&ours, 7);
        wait();
        assert_eq!(ours.pressed(), [7]);
        assert!(ours.pressed().is_empty());

        let taken = other.register(1, FIRST).unwrap_err().to_string();
        assert!(taken.contains("already used by another program"), "{taken}");
        let twice = ours.register(8, FIRST).unwrap_err().to_string();
        assert!(twice.contains("another action"), "{twice}");

        // A failed move keeps the old key.
        other.register(1, SECOND).unwrap();
        assert!(ours.register(7, SECOND).is_err());
        pretend_press(&ours, 7);
        wait();
        assert_eq!(ours.pressed(), [7]);

        // Unregister, move, and drop all free the key.
        other.unregister(1).unwrap();
        other.unregister(1).unwrap();
        ours.register(7, SECOND).unwrap();
        other.register(1, FIRST).unwrap();
        pretend_press(&ours, 7);
        wait();
        assert_eq!(ours.pressed(), [7]);

        // A press that nobody looked at yet does not become a press of the next key.
        pretend_press(&ours, 7);
        wait();
        ours.unregister(7).unwrap();
        ours.register(9, SECOND).unwrap();
        assert!(ours.pressed().is_empty());
        drop(ours);
        other.register(2, SECOND).unwrap();
    }
}
