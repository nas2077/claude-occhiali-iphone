import Foundation

/// The pieces of a meeting's sound waiting to go to the relay, oldest first. A piece leaves only
/// when the relay has taken it or has refused it for good. A relay that is down, for however long,
/// loses nothing while the meeting goes on.
@MainActor
final class PieceQueue {
    struct Piece {
        let url: URL
        let seq: Int
        var tries = 0
    }

    private(set) var pieces: [Piece] = []

    func add(_ url: URL, seq: Int) {
        pieces.append(Piece(url: url, seq: seq))
    }

    /// Lets go of what is left, files and all: the meeting is over.
    func discard() {
        for piece in pieces { try? FileManager.default.removeItem(at: piece.url) }
        pieces = []
    }

    /// Sends them one after another until none is left. `pause` is the wait before the same
    /// piece is tried again. `failed` gets the words, and whether the piece is kept.
    func send<Reply>(
        finishing: @MainActor () -> Bool,
        upload: @MainActor (Data, Int) async throws -> Reply,
        pause: @MainActor () async -> Void,
        taken: @MainActor (Reply) async -> Void,
        failed: @MainActor (_ words: String, _ kept: Bool) -> Void,
        counted: @MainActor (Int) -> Void
    ) async {
        while var piece = pieces.first {
            guard let audio = try? Data(contentsOf: piece.url) else {
                pieces.removeFirst()
                continue
            }
            do {
                let reply = try await upload(audio, piece.seq)
                try? FileManager.default.removeItem(at: piece.url)
                pieces.removeFirst()
                await taken(reply)
            } catch {
                // Called off is not refused: the piece is kept and goes again.
                let relayError = RelayCall.calledOff(error) ? .unreachable : error as? RelayError
                piece.tries += 1
                if let relayError, relayError.isTemporary {
                    pieces[0] = piece
                    failed(relayError.localizedDescription, true)
                    // The sending itself was called off: what is left waits for the next time.
                    if Task.isCancelled { break }
                    // While recording, wait and try again; when finishing, do not hold the summary up for long.
                    if finishing(), piece.tries >= 2 { break }
                    await pause()
                } else {
                    try? FileManager.default.removeItem(at: piece.url)
                    pieces.removeFirst()
                    failed(relayError?.localizedDescription ?? error.localizedDescription, false)
                }
            }
            counted(pieces.count)
        }
        counted(pieces.count)
    }
}
