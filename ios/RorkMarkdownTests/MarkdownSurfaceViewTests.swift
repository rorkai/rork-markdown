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
