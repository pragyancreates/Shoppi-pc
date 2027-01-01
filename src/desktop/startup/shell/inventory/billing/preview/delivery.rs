use super::{Preview, Startup, Paper, Path, PathBuf, Reviewed, Source, output, paper, thermal};
use std::{
    io,
    sync::{Arc, atomic::{AtomicBool, Ordering}},
    thread::{Builder, JoinHandle},
};

mod replay;

#[cfg(test)]
mod tests;

pub(super) enum Destination {
    File(PathBuf),
    Roll { root: PathBuf, queue: String, paper: Paper },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Outcome {
    Saved,
    SaveFailed,
    SaveUnconfirmed,
    Queued,
    QueueFailed,
    QueueUnconfirmed,
    Unavailable,
    RenderFailed,
    StartFailed,
}

impl Destination {
    fn selected(&self, path: &Path, name: &str) -> bool {
        match self {
            Self::File(original) => original == path,
            Self::Roll { queue, .. } => queue == name,
        }
    }

    fn uncertain(&self) -> Outcome {
        match self {
            Self::File(_) => Outcome::SaveUnconfirmed,
            Self::Roll { .. } => Outcome::QueueUnconfirmed,
        }
    }

    fn submit(self, bytes: Vec<u8>) -> Outcome {
        match self {
            Self::File(path) => match output::save_bytes(&path, &bytes) {
                Ok(()) => Outcome::Saved,
                Err(_) => Outcome::SaveFailed,
            },
            Self::Roll { root, queue, paper } => {
                match thermal::send_pdf(&root, &queue, paper, &bytes, replay::spool) {
                    Ok(thermal::Status::Accepted) => Outcome::Queued,
                    Ok(thermal::Status::Unconfirmed) => Outcome::QueueUnconfirmed,
                    Err(_) => Outcome::QueueFailed,
                }
            }
        }
    }
}

struct CancelRender(Arc<AtomicBool>);

struct Render {
    _cancel: CancelRender,
    worker: JoinHandle<io::Result<Vec<u8>>>,
}

impl Drop for CancelRender {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
    }
}

enum Job {
    Rendering(Render, Reviewed, Destination),
    Submitted(JoinHandle<Outcome>, Outcome),
}

#[derive(Default)]
pub(super) struct Delivery(Option<Job>);

impl Delivery {
    pub(super) fn busy(&self) -> bool {
        self.0.is_some()
    }

    pub(super) fn start(&mut self, review: &Reviewed, html: String, target: Destination)
        -> Result<(), Outcome>
    {
        self.render(review, target, move |cancel| {
            let cancelled = || cancel.load(Ordering::Acquire);
            if let Some(mode) = crate::desktop::startup::shell::replay_outcome("delivery") {
                return replay::render(&mode, &html, cancelled);
            }
            paper::render_pdf(&html, cancelled)
        })
    }

    fn render(&mut self, review: &Reviewed, target: Destination,
        render: impl FnOnce(Arc<AtomicBool>) -> io::Result<Vec<u8>> + Send + 'static,
    ) -> Result<(), Outcome> {
        if self.busy() {
            return Ok(());
        }
        if let Destination::Roll { paper, .. } = &target
            && (!matches!(review.source, Source::Invoice(_)) || !paper.roll() || *paper != review.paper)
        {
            return Err(Outcome::QueueFailed);
        }
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        let worker = Builder::new().spawn(move || render(flag)).map_err(|_| Outcome::RenderFailed)?;
        self.0 = Some(Job::Rendering(Render { _cancel: CancelRender(cancel), worker }, review.clone(), target));
        Ok(())
    }

    pub(super) fn poll(&mut self, preview: &Preview, s: &Startup) -> Option<Outcome> {
        self.advance(|target| {
            let bill = &s.shell.bill;
            if !target.selected(Path::new(bill.path.text.trim()), bill.queue.text.trim()) {
                return None;
            }
            preview.authorized(s)
        }, Destination::submit)
    }

    fn advance<'a>(&mut self, current: impl FnOnce(&Destination) -> Option<&'a Reviewed>,
        submit: impl FnOnce(Destination, Vec<u8>) -> Outcome + Send + 'static,
    ) -> Option<Outcome> {
        match self.0.as_ref()? {
            Job::Rendering(render, ..) if !render.worker.is_finished() => return None,
            Job::Submitted(worker, _) if !worker.is_finished() => return None,
            _ => {}
        }
        match self.0.take()? {
            Job::Rendering(render, original, target) => {
                let Ok(Ok(bytes)) = render.worker.join() else {
                    return Some(Outcome::RenderFailed);
                };
                if !current(&target).is_some_and(|now| original.allows(now)) {
                    return Some(Outcome::Unavailable);
                }
                // Spawning transfers ownership once. Closing after this point
                // only detaches the result, never recalls or resubmits the job.
                let uncertain = target.uncertain();
                match Builder::new().spawn(move || submit(target, bytes)) {
                    Ok(worker) => {
                        self.0 = Some(Job::Submitted(worker, uncertain));
                        None
                    }
                    Err(_) => Some(Outcome::StartFailed),
                }
            }
            Job::Submitted(worker, uncertain) => Some(worker.join().unwrap_or(uncertain)),
        }
    }
}
