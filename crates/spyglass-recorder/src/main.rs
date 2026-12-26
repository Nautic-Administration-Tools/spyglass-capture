//! `spyglass-recorder`: records for the resident. See `spyglass_core::recording`.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    use spyglass_core::recording::Report;
    let _ = spyglass_platform::enable_high_dpi();
    let report = spyglass_recorder::serve(
        std::io::BufReader::new(std::io::stdin()),
        std::io::stdout(),
        &mut devices::Real::default(),
    );
    match report {
        Some(Report::Failed { .. }) => std::process::ExitCode::FAILURE,
        _ => std::process::ExitCode::SUCCESS,
    }
}

#[cfg(windows)]
mod devices {
    use anyhow::Result;
    use spyglass_core::{
        recording::Job,
        video::{Camera, Webcam},
    };
    use spyglass_platform::{
        recording::{Clock, Encoder, Film, Inset, Pictures, Rate, SoundSystem},
        CardFilm, ScreenPictures, Shape, SystemClock, SystemSound, Writer,
    };
    use spyglass_recorder::{fit::Fit, Devices};
    use std::{path::Path, rc::Rc};

    #[derive(Default)]
    pub struct Real {
        webcam: Option<Inset>,
    }

    fn rate(job: &Job) -> Rate {
        Rate {
            fps: job.options.frame_rate,
            quality: job.options.quality,
        }
    }

    impl Devices for Real {
        fn clock(&mut self) -> Rc<dyn Clock> {
            Rc::new(SystemClock)
        }

        fn sounds(&mut self) -> Result<Rc<dyn SoundSystem>> {
            spyglass_platform::prepare_recording()?;
            Ok(Rc::new(SystemSound::new()?))
        }

        fn cameras(&mut self) -> Result<Vec<Camera>> {
            spyglass_platform::cameras()
        }

        fn open_webcam(&mut self, webcam: &Webcam) {
            self.webcam = Some(Inset {
                feed: spyglass_platform::open_camera(webcam.camera.clone()),
                corner: webcam.corner,
                size: webcam.size,
            });
        }

        fn webcam_trouble(&self) -> Option<String> {
            self.webcam.as_ref()?.feed.trouble()
        }

        fn pictures(&mut self, job: &Job) -> Result<Box<dyn Pictures>> {
            let pictures =
                ScreenPictures::of_area(job.area, job.options.cursor, self.webcam.as_ref())?;
            Ok(Box::new(pictures))
        }

        fn fast_film(&mut self, job: &Job, sound: bool) -> Option<Result<Box<dyn Film>>> {
            let (cursor, webcam) = (job.options.cursor, self.webcam.as_ref());
            let film = CardFilm::of_area(job.area, cursor, webcam, |(width, height)| {
                let fit = Fit::within(width, height, job.options.size);
                Shape {
                    path: &job.temporary,
                    size: fit.size,
                    shown: fit.shown,
                    rate: rate(job),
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
            let writer = Writer::create(&job.temporary, size, rate(job), sound, hardware)?;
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
