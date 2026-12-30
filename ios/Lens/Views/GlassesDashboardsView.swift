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
                            Button { Task { await glasses.use(0) } } label: { line("Built in", detail: "Always there", home: glasses.state?.home == 0) }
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
                        ProgressView(value: progress) { Text(progress < 0.7 ? "Sending" : "The glasses are storing it. Just after a start that takes up to 75 seconds.").font(.footnote) }
                            .padding(.horizontal, 6)
                    }
                    Text("The dashboards stay on the glasses and work without the phone. You can also choose one there: Settings, Dashboard. To go back to the built-in one, hold the crown while you open the glasses.")
                        .font(.footnote).foregroundStyle(Theme.dim).padding(.horizontal, 6)
                }
                .padding()
            }
            .background(Theme.ink)
            .navigationTitle(glasses.sending == nil ? "On the glasses" : "Send to glasses")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Close") { dismiss() }.disabled(glasses.progress != nil) } }
        }
        .interactiveDismissDisabled(glasses.progress != nil)
        .confirmationDialog("Replace \"\(replacing?.name ?? "")\"?", isPresented: shown($replacing), titleVisibility: .visible, presenting: replacing) { slot in
            Button("Replace", role: .destructive) { Task { await glasses.put(in: slot.id) } }
        }
        .confirmationDialog("Delete \"\(deleting?.name ?? "")\" from the glasses?", isPresented: shown($deleting), titleVisibility: .visible, presenting: deleting) { slot in
            Button("Delete", role: .destructive) { Task { await glasses.delete(slot.id) } }
        }
        .alert("Rename", isPresented: shown($renaming), presenting: renaming) { slot in
            TextField("Name", text: $name)
            Button("Rename") { Task { await glasses.rename(slot.id, to: name) } }
            Button("Cancel", role: .cancel) {}
        } message: { _ in Text("1 to \(DashboardFiles.maxName) plain letters.") }
    }

    /// What is worth saying about how things stand.
    private var said: String? {
        if let sending = glasses.sending { return "Choose a place for \"\(sending.name)\". It becomes the home page." }
        guard let state = glasses.state else { return nil }
        if state.switchedOff { return "The glasses went back to the built-in dashboard: yours was too slow or stopped them. Choose it again to try once more." }
        if state.heldBack { return "The built-in dashboard is shown until the glasses next start, because the crown was held while they were opened." }
        return nil
    }

    @ViewBuilder
    private func place(_ id: Int) -> some View {
        let slot = glasses.state?.slot(id)
        if glasses.sending != nil {
            Button {
                if let slot { replacing = slot } else { Task { await glasses.put(in: id) } }
            } label: { line(slot?.name ?? "Empty", detail: "Place \(id)", home: glasses.state?.home == id, empty: slot == nil) }
                .buttonStyle(.plain)
        } else if let slot {
            HStack {
                Button { Task { await glasses.use(id) } } label: { line(slot.name, detail: "Place \(id)", home: glasses.state?.home == id) }
                    .buttonStyle(.plain)
                Menu {
                    Button("Rename", systemImage: "pencil") { name = slot.name; renaming = slot }
                    Button("Delete", systemImage: "trash", role: .destructive) { deleting = slot }
                } label: { Image(systemName: "ellipsis").frame(width: 44, height: 44).contentShape(Rectangle()) }
                    .accessibilityLabel("More for \(slot.name)")
            }
        } else {
            line("Empty", detail: "Place \(id)", home: false, empty: true)
        }
    }

    private func line(_ title: String, detail: String, home: Bool, empty: Bool = false) -> some View {
        HStack {
            VStack(alignment: .leading, spacing: 2) {
                Text(title).foregroundStyle(empty ? AnyShapeStyle(Theme.dim) : AnyShapeStyle(.primary))
                Text(detail).font(.footnote).foregroundStyle(Theme.dim)
            }
            Spacer(minLength: 0)
            if home { Text("Home page").font(.footnote.weight(.semibold)).foregroundStyle(Theme.signal) }
        }
        .contentShape(Rectangle())
        .accessibilityElement(children: .combine)
    }

    private func shown<T: Sendable>(_ item: Binding<T?>) -> Binding<Bool> {
        Binding(get: { item.wrappedValue != nil }, set: { if !$0 { item.wrappedValue = nil } })
    }
}
