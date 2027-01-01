//! The text under a finger, which can move while the finger rests on it.

use std::sync::Arc;

use super::block::CardInsets;
use super::text::{Caret, DocumentText, TextSelection, position};
use super::{
    BlockRequest, DocumentStyle, ElementRequest, FragmentId, Frame, FrameHost, PlacedCard,
};
use crate::content::TextElement;
use crate::element_layout::LaidOutElement;
use crate::table::TableMeasures;

/// The text that a finger landed on, with what its layout depended on then.
///
/// Every scroll and every tap starts with a finger that lands, so nothing is laid out for it. The
/// character under the finger is found only when something asks for it after the text changed, in the
/// element that the reader saw then.
#[derive(Debug)]
pub struct TouchedText {
    x: f64,
    y: f64,
    cards: Vec<PlacedCard>,
    id: FragmentId,
    serial: u64,
    /// Where the fragment started, from the top of the document.
    top: f64,
    element: Arc<TextElement>,
    style: Arc<DocumentStyle>,
    width: f64,
    card_insets: CardInsets,
    source_formulas: Arc<Vec<u32>>,
    /// The measures of its table and the height of the row, for an element of a table.
    row: Option<(Arc<TableMeasures>, f64)>,
    /// The character under the finger, once something asked for it.
    found: Option<Found>,
}

/// A place in an element with its caret, as the reader saw it.
#[derive(Debug)]
struct Found {
    caret: Caret,
    frame: Frame,
    laid_out: Arc<LaidOutElement>,
}

impl TouchedText {
    /// Returns the id of the fragment that the finger landed on.
    #[must_use]
    pub const fn fragment(&self) -> FragmentId {
        self.id
    }

    /// Returns the element that the finger landed on, as the reader saw it.
    #[must_use]
    pub const fn element(&self) -> &Arc<TextElement> {
        &self.element
    }

    /// Lays out the element as the reader saw it, and returns what the host makes of it.
    pub fn lay_out<U>(&self, host: &mut dyn FrameHost<U>) -> U {
        let request = BlockRequest {
            card_insets: self.card_insets.clone(),
            source_formulas: Arc::clone(&self.source_formulas),
            ..BlockRequest::of_element(&self.element, &self.style, self.width).at(self.id)
        };
        let element = ElementRequest {
            block: &request,
            index: self.id.element,
            element: &self.element,
        };
        let (_, value) = match &self.row {
            Some((measures, height)) => host.row(&element, measures, *height),
            None => host.element(&element),
        };
        value
    }
}

impl<T> DocumentText<'_, T> {
    /// Notes the text that lies closest to a point, for [`touched_point`](Self::touched_point).
    ///
    /// The result is `None` in a document that shows no text and for a point that is not finite.
    #[must_use]
    pub fn touched_text(&self, x: f64, y: f64) -> Option<TouchedText> {
        let place = self.closest_fragment(x, y)?;
        let document = self.document;
        let block =
            &document.blocks[document.index_of_version(place.id.block, place.id.version)?];
        let height = place.fragment.metrics.height;
        let measures = block.table.as_ref().map(|table| &table.measures);
        Some(TouchedText {
            x,
            y,
            cards: self.cards.to_vec(),
            id: place.id,
            serial: place.serial,
            top: place.top,
            element: Arc::clone(document.element(place.id)?),
            style: Arc::clone(document.style_of(block)),
            width: block.fragments_width.unwrap_or(document.width),
            card_insets: block.fragments_insets.clone(),
            source_formulas: Arc::clone(&document.source_formulas),
            row: measures.map(|measures| (Arc::clone(measures), height)),
            found: None,
        })
    }

    /// Returns where the point of a touch would be if it had moved along with the character under it,
    /// or `None` once the text before the character changed or the document removed it.
    ///
    /// The element moves as a whole until its text changes. After that, `lay_out` gives the element as
    /// the reader saw it, with [`TouchedText::lay_out`]. It is asked for that once.
    pub fn touched_point(
        &mut self,
        touched: &mut TouchedText,
        lay_out: impl FnOnce(&TouchedText) -> Option<LaidOutElement>,
    ) -> Option<(f64, f64)> {
        let place = self.document.fragment(touched.id)?;
        let moved = place.top - touched.top;
        if place.serial == touched.serial {
            return Some((touched.x, touched.y + moved));
        }
        if touched.found.is_none() {
            let laid_out = Arc::new(lay_out(touched)?);
            let (id, y) = (touched.id, touched.y - touched.top);
            let earlier = DocumentText {
                document: self.document,
                cards: &touched.cards,
                texts: &mut *self.texts,
            };
            let caret = earlier.caret_in(id, &laid_out, touched.x, y);
            let frame = earlier
                .geometry(id, &laid_out)
                .caret_frame(position(caret))?;
            touched.found = Some(Found {
                caret,
                frame,
                laid_out,
            });
        }
        let found = touched.found.as_ref()?;
        let selection = TextSelection {
            start: Some(found.caret.position),
            end: None,
        };
        self.kept_selection(&selection, [Some(&found.laid_out.text), None])?;
        let element = self.texts.laid_out(touched.id)?;
        let frame = self
            .geometry(touched.id, &element)
            .caret_frame(position(found.caret))?;
        let middle = |frame: Frame| f64::midpoint(frame.top, frame.bottom);
        Some((
            touched.x + frame.left - found.frame.left,
            touched.y + moved + middle(frame) - middle(found.frame),
        ))
    }
}
