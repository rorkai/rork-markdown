import RorkMarkdown
import Testing
import UIKit

@MainActor
@Test("A drag that starts on the text scrolls the enclosing scroll view")
func dragOnTextScrolls() {
    let scrollView = UIScrollView()
    let surface = MarkdownSurfaceView(frame: CGRect(x: 0, y: 0, width: 200, height: 200))
    scrollView.addSubview(surface)
    #expect(surface.gestureRecognizerShouldBegin(scrollView.panGestureRecognizer))
}

@Test("A unit of a code block scrolled past its end draws no columns")
func unitScrolledPastItsEndDrawsNoColumns() {
    let unit = CGRect(x: 0, y: 0, width: 320, height: 640)
    #expect(MarkdownSurfaceView.codeColumns(of: unit, near: 15_000..<15_320).isEmpty)
    #expect(MarkdownSurfaceView.codeColumns(of: unit, near: 0..<320).map(\.index) == [0])
}
