@testable import RorkMarkdown
import Testing

@Test("A parser with math delimiters streams formulas that the consumer applies")
func mathPatchesApply() throws {
    let reply = "> Let $x$ and \\(y\\) hold.\n>\n> $$\n> z^2\n> $$\n\n```math\nv\n```\n"
    let parser = try CoreParser(mathDelimiters: .all)
    var consumer = PatchConsumer()
    for character in reply {
        let text = String(character)
        consumer.append(text)
        if case .patch(let patch) = try parser.append(text[...]) {
            #expect(consumer.receive(patch.bytes).outcome == .applied)
        }
    }
    if case .patch(let patch) = try parser.finish() {
        #expect(consumer.receive(patch.bytes).outcome == .applied)
    }
    let model = PatchTranscript.model(of: consumer)
    let blocks = model.drop { $0 != "\n" }.dropFirst()
    #expect(
        blocks == """
            block 1
              quote 0..43
                paragraph 2..25
                  text 2..6 "Let "
                  inline-math 6..9 values=1,0,0,0
                    replaced 6..7 "\u{2066}"
                    text 7..8 "x"
                    replaced 8..9 "\u{2069}"
                  text 9..14 " and "
                  inline-math 14..19 values=3,0,0,0
                    replaced 14..16 "\u{2066}"
                    text 16..17 "y"
                    replaced 17..19 "\u{2069}"
                  text 19..25 " hold."
                math 30..43 values=2,0,0,0
                  text 35..39 "z^2\\n"
            block 2
              math 45..58 values=5,0,0,0
                text 53..55 "v\\n"

            """
    )
}
