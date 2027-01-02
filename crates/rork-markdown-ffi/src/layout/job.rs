//! The exports that lay out blocks of a document in a job.
//!
//! A document gives a job for the blocks that wait, and the host lets the core run it on any thread.
//! The job keeps the objects of its elements until the document takes them or the host frees it.

use std::{mem, ptr, slice};

use rork_markdown_layout::document::{BlockLayoutResult, HeldSelection, LayoutJob};
use rork_markdown_layout::element_layout::ElementLayouts;

use super::document_style::RmdDocumentStyle;
use super::host::{Drawn, DrawnByApp, Fragment, LayoutFunctions, Platform, RmdLayoutCallbacks};
use crate::{
    Function, RMD_INVALID_ARGUMENT, RMD_OK, RMD_PANIC, RmdStatus, guarded, panic_if_selected,
};

/// Some blocks of a document to lay out, and then what came of them.
///
/// `rmd_document_layout_take_job` gives one, which `rmd_document_layout_install` gives back to the
/// document. `rmd_layout_job_free` frees it. One thread at a time can use it. The host never reads
/// its fields.
#[derive(Debug)]
pub struct RmdLayoutJob {
    job: LayoutJob,
    /// The style of all its blocks.
    style: RmdDocumentStyle,
    is_first_screen: bool,
    /// What the app drew itself when the document gave the job.
    drawn_by_app: DrawnByApp,
    /// The selection with an end in the document.
    selection: Option<HeldSelection<Drawn>>,
    results: Vec<BlockLayoutResult<Fragment>>,
}

impl RmdLayoutJob {
    pub(super) const fn new(
        job: LayoutJob,
        style: RmdDocumentStyle,
        is_first_screen: bool,
        drawn_by_app: DrawnByApp,
        selection: Option<HeldSelection<Drawn>>,
    ) -> Self {
        Self {
            job,
            style,
            is_first_screen,
            drawn_by_app,
            selection,
            results: Vec::new(),
        }
    }

    /// Whether the job lays out the first screen of its document.
    pub(super) const fn is_first_screen(&self) -> bool {
        self.is_first_screen
    }

    /// The generation of the document that gave the job.
    pub(super) const fn generation(&self) -> u64 {
        self.job.generation()
    }

    /// Takes what the latest run made of the blocks.
    pub(super) fn take_results(&mut self) -> Vec<BlockLayoutResult<Fragment>> {
        mem::take(&mut self.results)
    }
}

/// Lays out the blocks of a job, until `should_continue` stops it.
///
/// The core asks `should_continue` before each block too. A job that stopped holds the blocks so
/// far, of which the last one can lack elements. A second run starts from the first block and
/// releases the objects of the first one.
///
/// An element whose text the font state refuses, or whose layout panics, takes a simpler style. It
/// gets no text when every style fails.
///
/// The call returns `RMD_INVALID_ARGUMENT` when `job`, `callbacks`, `sources`, `font`,
/// `bullet_bounds` or `make_fragment` is null. A panic outside the layout of an element returns
/// `RMD_PANIC` and leaves the job without results.
///
/// # Safety
///
/// `job` is null or a job from `rmd_document_layout_take_job` that no other call uses, which the
/// callbacks leave alone. `callbacks` is null or points to readable callbacks that keep the
/// promises of their types with its `context` until the call returns. `release` takes each object
/// that `make_fragment` returns, once and on any thread, also after the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_layout_job_run(
    job: Option<&mut RmdLayoutJob>,
    callbacks: Option<&RmdLayoutCallbacks>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let (Some(job), Some(callbacks)) = (job, callbacks) else {
            return RMD_INVALID_ARGUMENT;
        };
        let Some(functions) = LayoutFunctions::new(callbacks) else {
            return RMD_INVALID_ARGUMENT;
        };
        drop(mem::take(&mut job.results));
        panic_if_selected(Function::LayoutJobRun);
        let styles = slice::from_ref(&job.style);
        let mut platform = Platform::of_job(functions, styles, job.drawn_by_app)
            .with_selection(job.selection.clone());
        job.results = job.job.run(&mut ElementLayouts::new(&mut platform));
        RMD_OK
    })
}

/// Frees a job, releases its objects and sets the caller's pointer to null.
///
/// A null `job` returns `RMD_INVALID_ARGUMENT`, and a pointer to a null pointer does nothing and
/// returns `RMD_OK`. If freeing it panics, the call returns `RMD_PANIC` and the pointer is null
/// anyway. The call may run on any thread, and calls `release` there.
///
/// # Safety
///
/// `job` is null or points to a null pointer or to a job from `rmd_document_layout_take_job` that
/// the caller owns and that no other call uses.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_layout_job_free(job: Option<&mut *mut RmdLayoutJob>) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let Some(slot) = job else {
            return RMD_INVALID_ARGUMENT;
        };
        let raw = mem::replace(slot, ptr::null_mut());
        if !raw.is_null() {
            // SAFETY: The caller guarantees that `raw` came from `Box::into_raw` in this library
            // and that nothing else frees or uses it. The caller's pointer is already null.
            let job = unsafe { Box::from_raw(raw) };
            panic_if_selected(Function::LayoutJobFree);
            drop(job);
        }
        RMD_OK
    })
}
