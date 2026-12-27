import SwiftUI

/// Ce que le compte ouvre par-dessus les onglets.
enum AccountAction { case party, recognize, car, devices }

/// La feuille du compte (photo en haut à droite) : amis, stats, écoute à plusieurs, appareils et réglages.
struct AccountSheet: View {
    var open: (Route) -> Void
    var run: (AccountAction) -> Void
    @EnvironmentObject private var auth: AuthManager
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            List {
                if let account = auth.account {
                    Section {
                        HStack(spacing: 14) {
                            Artwork(url: account.avatarURL, cornerRadius: 29, symbol: "person.fill").frame(width: 58, height: 58)
                            VStack(alignment: .leading, spacing: 2) {
                                Text(account.displayName ?? account.username).font(.system(size: 20, weight: .semibold))
                                Text(account.kindLabel).font(Typo.rowSubtitle).foregroundStyle(Tone.secondary)
                            }
                        }
                        .padding(.vertical, 4)
                    }
                }
                Section {
                    row("Amis", icon: "person.2.fill", chevron: true) { open(.friends) }
                    row("Stats et récaps", icon: "chart.bar.fill", chevron: true) { open(.stats) }
                    row("Écoutes récentes", icon: "clock.arrow.circlepath", chevron: true) { open(.recentPlays) }
                }
                Section {
                    row("Écouter ensemble", icon: "person.2.wave.2.fill") { run(.party) }
                    row("Reconnaître un titre", icon: "shazam.logo.fill") { run(.recognize) }
                    row("Mode voiture", icon: "car.fill") { run(.car) }
                    row("Appareils", icon: "laptopcomputer.and.iphone") { run(.devices) }
                }
                Section {
                    NavigationLink { SettingsView() } label: { label("Réglages", icon: "gearshape.fill") }
                }
            }
            .navigationTitle("Compte")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .topBarTrailing) {
                    Button { dismiss() } label: { Image(systemName: "xmark") }.accessibilityLabel("Fermer")
                }
            }
        }
        .tint(Tone.primary)
    }

    private func row(_ title: String, icon: String, chevron: Bool = false, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            HStack {
                label(title, icon: icon)
                Spacer()
                if chevron { Image(systemName: "chevron.right").font(.system(size: 13, weight: .semibold)).foregroundStyle(Tone.tertiary) }
            }
            .contentShape(Rectangle())
        }
        .foregroundStyle(Tone.primary)
    }

    private func label(_ title: String, icon: String) -> some View {
        Label { Text(title).font(Typo.body) } icon: { Image(systemName: icon).foregroundStyle(Tone.accent) }
    }
}
