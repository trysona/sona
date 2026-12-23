import SwiftUI

/// Réglages : le compte, puis une page par sujet (mêmes rubriques que sur le web).
struct SettingsView: View {
    @EnvironmentObject private var auth: AuthManager

    var body: some View {
        Form {
            if let account = auth.account {
                Section {
                    HStack(spacing: 14) {
                        Artwork(url: account.avatarURL, cornerRadius: 10, symbol: "person.fill")
                            .frame(width: 56, height: 56)
                        VStack(alignment: .leading, spacing: 3) {
                            Text(account.name).font(Typo.headline)
                            Text(account.id == nil ? "Jeton administrateur" : account.kindLabel)
                                .font(Typo.rowSubtitle)
                                .foregroundStyle(Tone.secondary)
                        }
                        Spacer()
                        if account.isAdmin {
                            Text("ADMIN")
                                .font(Typo.caption)
                                .padding(.horizontal, 8)
                                .padding(.vertical, 4)
                                .background(Capsule().fill(Tone.surfaceStrong))
                        }
                    }
                    .padding(.vertical, 4)
                }

                Section {
                    NavigationLink { PlaybackSettingsView() } label: {
                        Label("Lecture et téléchargements", systemImage: "play.circle")
                    }
                    NavigationLink { AppearanceView() } label: {
                        Label("Apparence", systemImage: "paintpalette")
                    }
                    NavigationLink { PrivacySettingsView() } label: {
                        Label("Confidentialité et partage", systemImage: "lock")
                    }
                    if account.id != nil {
                        NavigationLink { ServicesSettingsView() } label: {
                            Label("Services (Last.fm)", systemImage: "link.circle")
                        }
                    }
                    NavigationLink { NotificationSettingsView() } label: {
                        Label("Notifications", systemImage: "bell")
                    }
                    NavigationLink { DeviceLinkView() } label: {
                        Label("Connecter un appareil (TV…)", systemImage: "tv")
                    }
                }

                Section {
                    // Dans l'onglet Écouter, pas dans cette feuille : elle n'a pas les pages artiste et album, et
                    // « Voir la page » n'y menait nulle part.
                    Button { AppRouter.shared.pendingURL = URL(string: "encre://exclusives") } label: {
                        Label("Exclus", systemImage: "sparkles")
                    }
                }
            }

            Section {
                NavigationLink { AboutSettingsView() } label: {
                    Label("Application", systemImage: "info.circle")
                }
            }

            Section {
                Button("Se déconnecter", role: .destructive) {
                    Task { await auth.signOut() }
                }
            }
        }
        .navigationTitle("Réglages")
        .navigationBarTitleDisplayMode(.inline)
    }
}

// MARK: - Lecture

private struct PlaybackSettingsView: View {
    @State private var quality = PlaybackQuality.current
    @State private var smartDownloads = SmartDownloads.shared.enabled
    @ObservedObject private var downloads = DownloadManager.shared

    var body: some View {
        Form {
            Section {
                Picker("Qualité audio", selection: $quality) {
                    ForEach(PlaybackQuality.choices, id: \.id) { choice in Text(choice.label).tag(choice.id) }
                }
                .onChange(of: quality) { _, value in
                    guard value != PlaybackQuality.current else { return }
                    PlaybackQuality.set(value)
                    Task { _ = try? await APIClient.shared.updateSettings(quality: value) }
                }
            } footer: {
                Text(PlaybackQuality.choices.first { $0.id == quality }?.detail ?? "")
            }

            Section {
                Toggle("Télécharger en Wi-Fi uniquement", isOn: Binding(
                    get: { downloads.wifiOnly }, set: { downloads.wifiOnly = $0 }
                ))
                Toggle("Téléchargements intelligents", isOn: $smartDownloads)
                    .onChange(of: smartDownloads) { _, value in
                        SmartDownloads.shared.enabled = value
                        if value { SmartDownloads.shared.schedule() }
                    }
            } header: {
                Text("Téléchargements")
            } footer: {
                Text(downloadsSummary + "\nIntelligents : la nuit (Wi-Fi, en charge) et à l'ouverture en Wi-Fi, ton Mix du jour, « En boucle » et tes playlists hors ligne sont téléchargés d'avance.")
            }

            Section {
                NavigationLink { WakeAlarmView() } label: {
                    Label("Réveil musical", systemImage: "alarm")
                }
                NavigationLink { CarModeSettingsView() } label: {
                    Label("Mode voiture", systemImage: "car.fill")
                }
            }
        }
        .navigationTitle("Lecture")
        .navigationBarTitleDisplayMode(.inline)
    }

    private var downloadsSummary: String {
        let count = downloads.items.count
        let titles = count == 1 ? "1 titre" : "\(count) titres"
        return "\(titles) sur l'iPhone · \(downloads.totalBytes.byteLabel)"
    }
}

// MARK: - Confidentialité

private struct PrivacySettingsView: View {
    @EnvironmentObject private var auth: AuthManager
    @State private var shareListening = true
    /// `nil` tant que le serveur n'a pas répondu (ou s'il ne connaît pas le sosie) : section masquée.
    @State private var sosieEnabled: Bool?
    @State private var sosieShowLocation = false
    @State private var errorMessage: String?

    var body: some View {
        Form {
            if let account = auth.account, account.id != nil {
                Section {
                    Toggle("Partager mon écoute avec mes amis", isOn: $shareListening)
                        .onChange(of: shareListening) { _, value in
                            guard value != (account.shareListening ?? true) else { return }
                            Task { await setSharing(value) }
                        }
                } footer: {
                    Text("Tes amis voient ce que tu écoutes en direct et tes dernières écoutes.")
                }

                if sosieEnabled != nil {
                    Section {
                        Toggle("Trouver mon sosie musical", isOn: Binding(
                            get: { sosieEnabled ?? false },
                            set: { value in Task { await setSosie(enabled: value) } }
                        ))
                        Toggle("Montrer ma zone", isOn: Binding(
                            get: { sosieShowLocation },
                            set: { value in Task { await setSosie(showLocation: value) } }
                        ))
                    } header: {
                        Text("Sosie musical")
                    } footer: {
                        Text("Ton pourcentage de goûts en commun est comparé à d’autres utilisateurs qui ont aussi activé l’option. Ta ville approximative n’est montrée qu’à ton sosie, et seulement s’il a activé l’option lui aussi.")
                    }
                }
            }

            Section {
                NavigationLink { PublicLinkView() } label: {
                    Label("Page « J'écoute » publique", systemImage: "globe")
                }
                NavigationLink { ShareLinksView() } label: {
                    Label("Liens de partage", systemImage: "link")
                }
            }

            if let errorMessage {
                Section { Text(errorMessage).foregroundStyle(Tone.danger) }
            }
        }
        .navigationTitle("Confidentialité")
        .navigationBarTitleDisplayMode(.inline)
        .onAppear { shareListening = auth.account?.shareListening ?? true }
        .task { await loadSosie() }
    }

    private func setSharing(_ value: Bool) async {
        do {
            auth.update(try await APIClient.shared.updateMe(shareListening: value))
        } catch {
            errorMessage = error.localizedDescription
            shareListening = !value
        }
    }

    private func loadSosie() async {
        guard let settings = try? await APIClient.shared.getSettings() else { return }
        sosieEnabled = settings.sosieEnabled
        sosieShowLocation = settings.sosieShowLocation ?? false
    }

    private func setSosie(enabled: Bool? = nil, showLocation: Bool? = nil) async {
        do {
            let settings = try await APIClient.shared.updateSettings(sosieEnabled: enabled, sosieShowLocation: showLocation)
            sosieEnabled = settings.sosieEnabled
            sosieShowLocation = settings.sosieShowLocation ?? false
        } catch {
            errorMessage = error.localizedDescription
        }
    }
}

// MARK: - Services

private struct ServicesSettingsView: View {
    @EnvironmentObject private var auth: AuthManager
    @State private var scrobble = true
    @State private var lovedImport: LovedImportStatus?
    @State private var errorMessage: String?

    var body: some View {
        Form {
            Section {
                Toggle("Envoyer mes écoutes sur Last.fm", isOn: $scrobble)
                    .onChange(of: scrobble) { _, value in
                        guard value != auth.account?.scrobbleToLastfm else { return }
                        Task { await setScrobbling(value) }
                    }
            } footer: {
                Text("Chaque morceau écouté au moins à moitié est aussi ajouté à ton profil Last.fm (et donc visible sur Sonar). Un titre ajouté à ta bibliothèque devient un titre aimé ♥ sur Last.fm.")
            }

            Section {
                Button {
                    Task { await startLovedImport() }
                } label: {
                    HStack {
                        Label("Importer mes titres aimés Last.fm", systemImage: "heart")
                        Spacer()
                        if lovedImport?.running == true { ProgressView() }
                    }
                }
                .disabled(lovedImport?.running == true)
            } footer: {
                if let status = lovedImport {
                    if let error = status.error {
                        Text(error).foregroundStyle(Tone.danger)
                    } else if status.running {
                        Text("Import en cours… \(status.done) / \(status.total)")
                    } else if status.total > 0 {
                        Text(lovedSummary(status))
                    }
                }
            }

            if let errorMessage {
                Section { Text(errorMessage).foregroundStyle(Tone.danger) }
            }
        }
        .navigationTitle("Services")
        .navigationBarTitleDisplayMode(.inline)
        .onAppear { scrobble = auth.account?.scrobbleToLastfm ?? true }
        .task {
            // État d'un import déjà lancé, puis suivi tant qu'il tourne.
            lovedImport = try? await APIClient.shared.lovedImportStatus()
            if lovedImport?.total == 0 && lovedImport?.running == false { lovedImport = nil }
            while lovedImport?.running == true {
                try? await Task.sleep(for: .seconds(2))
                guard !Task.isCancelled else { return }
                lovedImport = try? await APIClient.shared.lovedImportStatus()
            }
        }
    }

    private func lovedSummary(_ status: LovedImportStatus) -> String {
        let added = status.added == 1 ? "1 titre ajouté" : "\(status.added) titres ajoutés"
        var text = "\(added) à ta bibliothèque"
        if status.missing > 0 {
            text += status.missing == 1 ? ", 1 introuvable" : ", \(status.missing) introuvables"
        }
        return text + "."
    }

    private func startLovedImport() async {
        do {
            lovedImport = try await APIClient.shared.startLovedImport()
            while lovedImport?.running == true {
                try? await Task.sleep(for: .seconds(2))
                lovedImport = try? await APIClient.shared.lovedImportStatus()
            }
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    private func setScrobbling(_ value: Bool) async {
        do {
            auth.update(try await APIClient.shared.updateMe(scrobbleToLastfm: value))
        } catch {
            errorMessage = error.localizedDescription
            scrobble = !value
        }
    }
}

// MARK: - Notifications

private struct NotificationSettingsView: View {
    @ObservedObject private var notifications = NotificationManager.shared

    var body: some View {
        Form {
            Section {
                Toggle("Récaps de la semaine et du mois", isOn: $notifications.recaps)
                Toggle("Parties lancées par mes amis", isOn: $notifications.friends)
                Toggle("Nouvelles sorties de mes artistes", isOn: $notifications.releases)
            } footer: {
                Text("Récaps le lundi et le 1er du mois à 10 h. Les écoutes ensemble des amis sont signalées quand l'app tourne, même en arrière-plan pendant la lecture.")
            }
        }
        .navigationTitle("Notifications")
        .navigationBarTitleDisplayMode(.inline)
    }
}

// MARK: - Application

private struct AboutSettingsView: View {
    @EnvironmentObject private var auth: AuthManager
    @ObservedObject private var config = APIConfig.shared
    /// Commit déployé sur le serveur : pour vérifier qu'une mise à jour est passée.
    @State private var serverVersion: String?

    /// « v3.1 (279) » : le numéro de version, puis celui de la compilation.
    private static var appVersion: String {
        let info = Bundle.main.infoDictionary
        let version = "v" + (info?["CFBundleShortVersionString"] as? String ?? "?")
        let build = info?["CFBundleVersion"] as? String
        return build.map { "\(version) (\($0))" } ?? version
    }

    var body: some View {
        Form {
            if auth.account?.managesPlayback == true {
                Section {
                    NavigationLink { StreamingHealthView() } label: {
                        Label("Santé de la lecture", systemImage: "waveform.path.ecg")
                    }
                } header: {
                    Text("Administration")
                }
            }

            Section {
                HStack {
                    Text("Version de l'app")
                    Spacer()
                    Text(Self.appVersion)
                        .font(Typo.mono)
                        .foregroundStyle(Tone.secondary)
                }
            } header: {
                Text("Sona")
            }

            Section {
                TextField("https://…", text: $config.baseURLString)
                    .keyboardType(.URL)
                    .autocorrectionDisabled()
                    .textInputAutocapitalization(.never)
                HStack {
                    Text("Version du serveur")
                    Spacer()
                    Text(serverVersion ?? "…")
                        .font(Typo.mono)
                        .foregroundStyle(Tone.secondary)
                }
            } header: {
                Text("Serveur")
            }
        }
        .navigationTitle("Application")
        .navigationBarTitleDisplayMode(.inline)
        .task {
            let health = try? await APIClient.shared.health()
            serverVersion = health?.version ?? (health == nil ? "injoignable" : "ancienne")
        }
    }
}
