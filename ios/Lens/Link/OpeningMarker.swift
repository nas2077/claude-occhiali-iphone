import Foundation

/// Tells an opening that went wrong from one that was simply short. A file stands for as long as
/// Lens is opening: one still there at the next opening means the last ended without Lens having
/// settled, which only a crash, or iOS ending an app that hangs, does.
struct OpeningMarker {
    let folder: URL
    private var file: URL { folder.appendingPathComponent("opening") }

    /// Call first thing at each opening. Returns whether the last one ended while opening.
    func begin() -> Bool {
        let files = FileManager.default
        let left = files.fileExists(atPath: file.path)
        files.createFile(atPath: file.path, contents: nil)
        return left
    }

    /// It opened: it has stayed up for long enough, or it was put away by hand, or by iOS after a
    /// start in the background. What ends it from here on is no opening gone wrong.
    func settled() {
        try? FileManager.default.removeItem(at: file)
    }
}
