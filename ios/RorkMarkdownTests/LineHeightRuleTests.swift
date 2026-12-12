import RorkMarkdown
import SwiftUI
import Testing

@Test("Each SwiftUI line height maps to the rule that asks for the same distance")
func swiftUILineHeightsMapToRules() {
    #expect(LineHeightRule(.exact(points: 24)) == .exact(points: 24))
    #expect(LineHeightRule(.multiple(factor: 1.4)) == .multiple(factor: 1.4))
    #expect(LineHeightRule(.leading(increase: 6)) == .leading(increase: 6))
    #expect(LineHeightRule(.loose) == .multiple(factor: 1.5))
    #expect(LineHeightRule(.tight) == .multiple(factor: 1))
    #expect(LineHeightRule(.normal) == .multiple(factor: 1.2))
    #expect(LineHeightRule(.variable) == .natural)
}
