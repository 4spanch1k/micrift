import Foundation
import Testing
@testable import MicriftCore

@Test func pointIsClampedAndSnapped() {
    let point = VoicePoint(pitch: 40, formant: -3.3)
    #expect(point.pitch == 12)
    #expect(point.formant == -3.5)
}

@Test func mapCornersAndCentre() {
    let size = CGSize(width: 240, height: 160)
    #expect(VoicePoint(pitch: 0, formant: 0).position(in: size) == CGPoint(x: 120, y: 80))
    #expect(VoicePoint(position: CGPoint.zero, in: size) == VoicePoint(pitch: -12, formant: 8))
}

@Test func positionRoundTripsForEveryPreset() {
    let size = CGSize(width: 548, height: 412)
    for preset in VoicePreset.builtIn {
        let point = VoicePoint(position: preset.point.position(in: size), in: size)
        #expect(VoicePreset.matching(point) == preset)
    }
}
