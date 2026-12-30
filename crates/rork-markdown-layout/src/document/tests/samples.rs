//! When a document estimates the heights of its text by the sentence of a script.

use super::*;

const KOREAN: &str = "가나다라마바사아자차카타파하 가나다라마바사아자차카타파하";
const ENGLISH: &str = "Some words that take more than one line of the page here";

impl Page {
    fn heights(&self) -> Vec<f64> {
        self.layout.blocks().map(|block| block.height).collect()
    }
}

#[test]
fn a_frame_asks_only_for_the_scripts_that_it_lays_out() {
    let mut page = Page::of(&format!(
        "{ENGLISH}\n\n{ENGLISH}\n\n{KOREAN}\n\n{ENGLISH}\n"
    ));
    let early = page.heights();
    page.app.time = 3;
    page.layout.layout_from_top(None, &mut page.app);
    assert_eq!(page.app.sampled, [SampledScript::Latin]);
    let heights = page.heights();
    assert_near(heights[2], early[2]);
    assert!(heights[3] > early[3], "{heights:?}");
}

#[test]
fn a_frame_does_not_ask_for_a_script_further_down_in_its_list() {
    let korean = format!("- {KOREAN}\n").repeat(200);
    let mut page = Page::of(&format!("{}{korean}", "- One\n".repeat(50)));
    page.show(0.0);
    assert_eq!(page.app.sampled, []);
    page.show(page.layout.height() / 2.0);
    assert_eq!(page.app.sampled, [SampledScript::Hangul]);
}

#[test]
fn a_new_style_still_learns_the_scripts_that_wait() {
    let korean = format!("{KOREAN}\n\n").repeat(100);
    let mut page = Page::of(&format!("{ENGLISH}\n\n{ENGLISH}\n\n{korean}"));
    page.show_area(0.0..50.0);
    page.layout.did_draw();
    page.change_style(KeptFragments::None, |style| style.body.point_size = 20.0);
    page.app.sampled.clear();
    page.show(page.tops()[50]);
    assert_eq!(page.app.sampled, [SampledScript::Hangul]);
}

#[test]
fn a_text_that_one_job_lays_out_needs_no_sentence() {
    let mut page = Page::of(&format!("{ENGLISH}\n\n{KOREAN}\n"));
    page.finish_every_job();
    assert_eq!(page.app.sampled, []);
}

#[test]
fn a_job_lays_out_the_sentence_for_the_text_that_waits_after_it() {
    let mut page = Page::of(&format!("{KOREAN}\n\n").repeat(50));
    let early = page.heights();
    page.layout.set_visible_area(0.0, 1.0);
    let job = page.take_job();
    page.finish_taken(job.as_ref());
    assert_eq!(page.app.sampled, [SampledScript::Hangul]);
    assert!(page.heights()[49] > early[49]);
    page.finish_every_job();
    assert_eq!(page.app.sampled, [SampledScript::Hangul]);
}

#[test]
fn other_text_in_the_same_layout_has_the_heights_of_a_new_document() {
    let text = format!("{KOREAN}\n\n").repeat(3);
    let new = Page::of(&text).heights();
    let mut page = Page::of(&text);
    page.layout.set_visible_area(0.0, 1.0);
    let job = page.take_job();
    page.finish_taken(job.as_ref());
    assert!(page.heights()[2] > new[2]);

    let mut parser = Parser::with_math(MathDelimiters::ALL);
    let _ = parser.push(text.as_bytes());
    let mut content = DocumentContent::new();
    let change = content.update(&mut parser);
    page.layout
        .apply(&content, &change, true, false, &mut page.app);
    assert_eq!(page.heights(), new);
}

#[test]
fn estimates_above_the_text_in_view_change_with_the_next_job() {
    let mut page = Page::of(&format!("{ENGLISH}\n\n").repeat(200));
    let early = page.heights();
    let top = page.tops()[100];
    page.show(top);
    let heights = page.heights();
    assert_near(page.tops()[100], top);
    assert_near(heights[0], early[0]);
    assert!(heights[199] > early[199]);

    let job = page.take_job();
    page.finish_taken(job.as_ref());
    assert!(page.heights()[0] > early[0]);
    assert_near(page.layout.anchor(), page.tops()[100]);
}
