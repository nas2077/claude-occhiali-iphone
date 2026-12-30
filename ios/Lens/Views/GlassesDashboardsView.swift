import SwiftUI

/// The dashboards on the glasses: which one is the home page, and the eight places for them. With
/// one on its way from the creator, the place it is to go.
struct GlassesDashboardsView: View {
    @State private var glasses = GlassesDashboards.shared
    @Environment(\.dismiss) private var dismiss
    @State private var replacing: DashboardWire.Slot?
    @State private var deleting: DashboardWire.Slot?
    @State private var renaming: DashboardWire.Slot?
    @State private var name = ""

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 14) {
                    if let problem = glasses.problem { ProblemBanner(text: problem) }
                    if let said { Text(said).font(.callout).foregroundStyle(Theme.dim).padding(.horizontal, 6) }
                    Panel {
                        if glasses.sending == nil {
                            Button { Task { await glasses.use(0) } } label: { line("Di serie", detail: "Sempre presente", home: glasses.state?.home == 0) }
                                .buttonStyle(.plain)
                            Rule()
                        }
                        ForEach(1...DashboardWire.slots, id: \.self) { id in
                            if id > 1 { Rule() }
                            place(id)
                        }
                    }
                    .disabled(glasses.working || !glasses.canPreview)
                    if let progress = glasses.progress {
                        ProgressView(value: progress) { Text(progress < 0.7 ? "Invio in corso" : "Gli occhiali la stanno salvando. Appena accesi ci vogliono fino a 75 secondi.").font(.footnote) }
                            .padding(.horizontal, 6)
                    }
                    Text("Le schermate restano sugli occhiali e funzionano senza telefono. Puoi sceglierne una anche lì: Impostazioni, Schermata. Per tornare a quella di serie, tieni premuta la rotella mentre apri gli occhiali.")
                        .font(.footnote).foregroundStyle(Theme.dim).padding(.horizontal, 6)
                }
                .padding()
            }
            .background(Theme.ink)
            .navigationTitle(glasses.sending == nil ? "Sugli occhiali" : "Manda agli occhiali")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Chiudi") { dismiss() }.disabled(glasses.progress != nil) } }
        }
        .interactiveDismissDisabled(glasses.progress != nil)
        .confirmationDialog("Sostituire \"\(replacing?.name ?? "")\"?", isPresented: shown($replacing), titleVisibility: .visible, presenting: replacing) { slot in
            Button("Sostituisci", role: .destructive) { Task { await glasses.put(in: slot.id) } }
        }
        .confirmationDialog("Eliminare \"\(deleting?.name ?? "")\" dagli occhiali?", isPresented: shown($deleting), titleVisibility: .visible, presenting: deleting) { slot in
            Button("Elimina", role: .destructive) { Task { await glasses.delete(slot.id) } }
        }
        .alert("Rinomina", isPresented: shown($renaming), presenting: renaming) { slot in
            TextField("Nome", text: $name)
            Button("Rinomina") { Task { await glasses.rename(slot.id, to: name) } }
            Button("Annulla", role: .cancel) {}
        } message: { _ in Text("Da 1 a \(DashboardFiles.maxName) lettere semplici.") }
    }

    /// What is worth saying about how things stand.
    private var said: String? {
        if let sending = glasses.sending { return "Scegli un posto per \"\(sending.name)\". Diventa la pagina iniziale." }
        guard let state = glasses.state else { return nil }
        if state.switchedOff { return "Gli occhiali sono tornati alla schermata di serie: la tua era troppo lenta o li bloccava. Sceglila di nuovo per riprovare." }
        if state.heldBack { return "La schermata di serie resta fino alla prossima accensione degli occhiali, perché la rotella era premuta mentre si aprivano." }
        return nil
    }

    @ViewBuilder
    private func place(_ id: Int) -> some View {
        let slot = glasses.state?.slot(id)
        if glasses.sending != nil {
            Button {
                if let slot { replacing = slot } else { Task { await glasses.put(in: id) } }
            } label: { line(slot?.name ?? "Vuoto", detail: "Posto \(id)", home: glasses.state?.home == id, empty: slot == nil) }
                .buttonStyle(.plain)
        } else if let slot {
            HStack {
                Button { Task { await glasses.use(id) } } label: { line(slot.name, detail: "Posto \(id)", home: glasses.state?.home == id) }
                    .buttonStyle(.plain)
                Menu {
                    Button("Rinomina", systemImage: "pencil") { name = slot.name; renaming = slot }
                    Button("Elimina", systemImage: "trash", role: .destructive) { deleting = slot }
                } label: { Image(systemName: "ellipsis").frame(width: 44, height: 44).contentShape(Rectangle()) }
                    .accessibilityLabel("Altro per \(slot.name)")
            }
        } else {
            line("Vuoto", detail: "Posto \(id)", home: false, empty: true)
        }
    }

    private func line(_ title: String, detail: String, home: Bool, empty: Bool = false) -> some View {
        HStack {
            VStack(alignment: .leading, spacing: 2) {
                Text(title).foregroundStyle(empty ? AnyShapeStyle(Theme.dim) : AnyShapeStyle(.primary))
                Text(detail).font(.footnote).foregroundStyle(Theme.dim)
            }
            Spacer(minLength: 0)
            if home { Text("Pagina iniziale").font(.footnote.weight(.semibold)).foregroundStyle(Theme.signal) }
        }
        .contentShape(Rectangle())
        .accessibilityElement(children: .combine)
    }

    private func shown<T: Sendable>(_ item: Binding<T?>) -> Binding<Bool> {
        Binding(get: { item.wrappedValue != nil }, set: { if !$0 { item.wrappedValue = nil } })
    }
}
