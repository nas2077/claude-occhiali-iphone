import SwiftUI

/// Choose which apps' notifications the glasses show.
struct NotificationsView: View {
    @State private var link = GlassesLink.shared
    @State private var choice = GlassesLink.shared.notifications

    var body: some View {
        Modulo {
            Section {
                Toggle("Mostra le notifiche del telefono", isOn: $choice.on)
            } footer: {
                Text("La prima volta l'iPhone chiede di abbinarsi agli occhiali, poi di lasciargli mostrare le notifiche. Consenti entrambe. Passano direttamente dal telefono agli occhiali.")
            }

            if choice.on {
                Section("App") {
                    ForEach(NotifyApps.known) { app in
                        Toggle(app.name, isOn: Binding(
                            get: { choice.apps.contains(app.id) },
                            set: { on in
                                if on { choice.apps.insert(app.id) } else { choice.apps.remove(app.id) }
                            }
                        ))
                    }
                    Toggle("Tutte le altre app", isOn: $choice.others)
                }

                Section {
                    EmptyView()
                } footer: {
                    Text("Non compare niente? In Impostazioni > Bluetooth, tocca la (i) accanto a io-local (iOrange prima che il firmware cambiasse nome) e attiva Condividi notifiche di sistema. Se non vedi nessuno dei due nomi, spegni e riaccendi l'interruttore qui sopra con gli occhiali collegati.")
                }
            }
        }
        .onBackdrop()
        .navigationTitle("Notifiche").navigationBarTitleDisplayMode(.inline)
        .onChange(of: choice) { _, new in link.notifications = new }
    }
}
