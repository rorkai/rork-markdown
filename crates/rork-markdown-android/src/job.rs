//! The functions behind the Kotlin class `CoreJob`, which read and lay out text on another thread.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use rork_markdown_layout::document::{self, BlockLayoutResult, Dropped};
use rork_markdown_layout::element_layout::ElementLayouts;

use crate::document::ReadingJob;
use crate::elements::{Elements, Fragment};
use crate::jni::{NativeMethod, RawEnvironment, Reference};
use crate::{borrow, call, free};

/// Returns the functions that `CoreLibrary` declares for a job.
pub fn functions() -> [NativeMethod; 2] {
    [
        NativeMethod::new(c"jobRun", c"(J)V", run as *const _),
        NativeMethod::new(c"jobFree", c"(J)V", free_job as *const _),
    ]
}

/// The work of another thread for a document.
pub enum Job {
    Reading(Box<ReadingJob>),
    Layout(Box<LayoutJob>),
}

/// A part of a document that another thread lays out.
///
/// It shares the text, the style and the fonts with the document but none of what changes, so the
/// document can change and even close while the job runs.
pub struct LayoutJob {
    pub blocks: document::LayoutJob,
    pub elements: Elements,
    pub results: Vec<BlockLayoutResult<Fragment>>,
    /// Whether the job lays out the first screen of a long text, which shows nothing until then.
    pub is_first_screen: bool,
    /// What the document no longer shows, which goes with the job because freeing it can take long.
    pub dropped: Vec<Dropped<Fragment>>,
    pub is_stopped: Arc<AtomicBool>,
}

impl LayoutJob {
    /// Lays out the text until the document stops the job.
    pub fn run(&mut self) {
        self.results = self
            .blocks
            .run(&mut ElementLayouts::new(&mut self.elements));
    }
}

/// The job of a document that has not come back yet.
///
/// Dropping it stops the job before it starts, or before the next element or table row that it lays
/// out.
pub struct RunningJob(pub Arc<AtomicBool>);

impl Drop for RunningJob {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

unsafe extern "system" fn run(environment: *mut RawEnvironment, _library: Reference, job: i64) {
    // SAFETY: The virtual machine passes the environment of the thread, and `CoreJob` a job that
    // it has not freed and that no other call uses.
    unsafe {
        call(environment, |_| {
            match borrow::<Job>(job) {
                Job::Reading(job) => job.run(),
                Job::Layout(job) => job.run(),
            }
            Ok(())
        });
    }
}

unsafe extern "system" fn free_job(
    environment: *mut RawEnvironment,
    _library: Reference,
    job: i64,
) {
    // SAFETY: As in `run`. `CoreJob` never uses the address again.
    unsafe {
        call(environment, |_| {
            free::<Job>(job);
            Ok(())
        });
    }
}
