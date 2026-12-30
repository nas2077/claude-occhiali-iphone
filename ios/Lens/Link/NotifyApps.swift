import Foundation

/// Which apps' phone notifications the glasses show.
///
/// Lens cannot read other apps' notifications; iOS does not allow it. The glasses get them from
/// the phone itself, once the phone is paired with them and "Share System Notifications" is on
/// for them in Bluetooth settings. All Lens does is tell the glasses which apps to let through.
enum NotifyApps {
    struct App: Identifiable, Hashable, Sendable {
        /// The app's identifier, as the phone reports it with each notification.
        let id: String
        let name: String
    }

    /// The apps offered by name. Anything else is covered by "all other apps".
    static let known: [App] = [
        App(id: "com.apple.MobileSMS", name: "Messaggi"),
        App(id: "com.apple.mobilephone", name: "Telefono"),
        App(id: "com.apple.facetime", name: "FaceTime"),
        App(id: "com.microsoft.skype.teams", name: "Teams"),
        App(id: "com.microsoft.Office.Outlook", name: "Outlook"),
        App(id: "com.apple.mobilemail", name: "Mail"),
        App(id: "com.google.Gmail", name: "Gmail"),
        App(id: "com.apple.mobilecal", name: "Calendario"),
        App(id: "com.apple.reminders", name: "Promemoria"),
        App(id: "com.tinyspeck.chatlyio", name: "Slack"),
        App(id: "net.whatsapp.WhatsApp", name: "WhatsApp"),
        App(id: "org.whispersystems.signal", name: "Signal"),
    ]

    /// The apps switched on when notifications are first turned on.
    static let initial: Set<String> = [
        "com.apple.MobileSMS", "com.apple.mobilephone", "com.microsoft.skype.teams", "com.microsoft.Office.Outlook",
    ]

    struct Choice: Equatable, Sendable {
        var on = false
        var apps = NotifyApps.initial
        /// Every app not in `known`.
        var others = false
    }

    /// The list for the glasses: `identifier␟name` a row, `*` for all other apps. Empty is off.
    static func rows(_ choice: Choice) -> [String] {
        guard choice.on else { return [] }
        var rows = known.filter { choice.apps.contains($0.id) }.map { $0.id + GlassesWire.separator + $0.name }
        if choice.others { rows.append("*") }
        return rows
    }
}
