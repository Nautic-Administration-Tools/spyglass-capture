//! `spyglass-recorder`: records for the resident. See `spyglass_core::recording`.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    use spyglass_core::recording::Report;
    let _ = spyglass_platform::enable_high_dpi();
    let report = spyglass_recorder::serve(
        std::io::BufReader::new(std::io::stdin()),
        std::io::stdout(),
        &mut devices::Real,
    );
    match report {
        Some(Report::Failed { .. }) => std::process::ExitCode::FAILURE,
        _ => std::process::ExitCode::SUCCESS,
    }
}

#[cfg(windows)]
mod devices {
    use anyhow::Result;
    use spyglass_core::{recording::Job, Rect};
    use spyglass_platform::{
        recording::{Clock, Encoder, Film, Pictures, SoundSystem},
        CardFilm, ScreenPictures, Shape, SystemClock, SystemSound, Writer,
    };
    use spyglass_recorder::{fit::Fit, recording::FPS, Devices};
    use std::{path::Path, rc::Rc};

    pub struct Real;

    impl Devices for Real {
        fn clock(&mut self) -> Rc<dyn Clock> {
            Rc::new(SystemClock)
        }

        fn sounds(&mut self) -> Result<Rc<dyn SoundSystem>> {
            spyglass_platform::prepare_recording()?;
            Ok(Rc::new(SystemSound::new()?))
        }

        fn pictures(&mut self, area: Rect) -> Result<Box<dyn Pictures>> {
            Ok(Box::new(ScreenPictures::of_area(area, true)?))
        }

        fn fast_film(&mut self, job: &Job, sound: bool) -> Option<Result<Box<dyn Film>>> {
            let film = CardFilm::of_area(job.area, true, |(width, height)| {
                let fit = Fit::of(width, height);
                Shape {
                    path: &job.temporary,
                    size: fit.size,
                    shown: fit.shown,
                    fps: FPS,
                    sound,
                }
            });
            Some(film.map(|film| Box::new(film) as Box<dyn Film>))
        }

        fn video_file(
            &mut self,
            job: &Job,
            size: (u32, u32),
            sound: bool,
            hardware: bool,
        ) -> Result<Box<dyn Encoder>> {
            let writer = Writer::create(&job.temporary, size, FPS, sound, hardware)?;
            Ok(Box::new(writer))
        }

        fn audio_file(&mut self, path: &Path) -> Result<Box<dyn Encoder>> {
            Ok(Box::new(Writer::audio(path)?))
        }
    }
}

#[cfg(not(windows))]
fn main() -> std::process::ExitCode {
    eprintln!("Recording is not available on this system yet");
    std::process::ExitCode::FAILURE
}
