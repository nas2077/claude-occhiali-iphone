import AVFoundation
import SoundAnalysis

/// How much of the sound is somebody speaking, told by something other than the recogniser: only so can the trial
/// tell "nobody spoke" from "it heard nothing of what was said". Loudness cannot, as a tap or a car is loud too.
protocol VoiceMeter: AnyObject, Sendable {
    /// Sound, in order. Returns at once.
    func feed(_ pcm: [Int16])
}

/// Apple's sound classifier, which is part of iOS and runs on the phone. It looks at a second at a time.
final class AppleVoiceMeter: NSObject, VoiceMeter, SNResultsObserving, @unchecked Sendable {
    private let queue = DispatchQueue(label: "lens.voice-meter", qos: .utility)
    private let analyzer: SNAudioStreamAnalyzer
    private let format: AVAudioFormat
    private let heard: @Sendable (Double) -> Void
    private let failed: @Sendable () -> Void
    private var at: AVAudioFramePosition = 0

    /// `heard` is told of each second or so with a voice in it, `failed` if there will be no more of that. Nil where there is none.
    init?(heard: @escaping @Sendable (Double) -> Void, failed: @escaping @Sendable () -> Void) {
        guard let format = AVAudioFormat(commonFormat: .pcmFormatInt16, sampleRate: Double(SilenceGate.rate), channels: 1, interleaved: true),
              let request = try? SNClassifySoundRequest(classifierIdentifier: .version1) else { return nil }
        (self.format, self.heard, self.failed) = (format, heard, failed)
        analyzer = SNAudioStreamAnalyzer(format: format)
        super.init()
        request.windowDuration = CMTime(value: 1, timescale: 1)
        request.overlapFactor = 0
        do { try analyzer.add(request, withObserver: self) } catch { return nil }
    }

    func feed(_ pcm: [Int16]) {
        queue.async { [self] in
            guard !pcm.isEmpty, let buffer = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: AVAudioFrameCount(pcm.count)) else { return }
            buffer.frameLength = buffer.frameCapacity
            pcm.withUnsafeBufferPointer { buffer.int16ChannelData?[0].update(from: $0.baseAddress!, count: pcm.count) }
            analyzer.analyze(buffer, atAudioFramePosition: at)
            at += AVAudioFramePosition(pcm.count)
        }
    }

    func request(_ request: any SNRequest, didProduce result: any SNResult) {
        guard let result = result as? SNClassificationResult, (result.classification(forIdentifier: "speech")?.confidence ?? 0) >= 0.5 else { return }
        heard(result.timeRange.duration.seconds)
    }

    func request(_ request: any SNRequest, didFailWithError error: any Error) { failed() }
}
