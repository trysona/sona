import SwiftUI

/// Avatar d'un ami : sa photo, sinon son initiale.
private struct InviteAvatar: View {
    let url: String?
    let name: String

    var body: some View {
        AsyncImage(url: url.flatMap(URL.init(string:))) { image in
            image.resizable().scaledToFill()
        } placeholder: {
            Text(String(name.prefix(1)).uppercased()).font(Typo.rowSubtitle).foregroundStyle(Tone.primary)
        }
        .frame(width: 40, height: 40)
        .background(Tone.surfaceStrong)
        .clipShape(Circle())
    }
}

/// Hôte ou modérateur : choisir les amis à inviter. Ils reçoivent un bandeau dans leur appli.
struct PartyInviteSheet: View {
    let code: String
    @Environment(\.dismiss) private var dismiss
    @State private var friends: [Friend]?
    @State private var invited: Set<Int> = []
    @State private var error: String?

    var body: some View {
        NavigationStack {
            List {
                if let error { Text(error).foregroundStyle(.red) }
                ForEach(friends ?? []) { friend in
                    let name = friend.displayName ?? friend.username
                    HStack(spacing: 12) {
                        InviteAvatar(url: friend.avatarURL, name: name)
                        Text(name)
                        Spacer()
                        Button(invited.contains(friend.accountId) ? "Invité ✓" : "Inviter") {
                            Task { await invite(friend.accountId) }
                        }
                        .buttonStyle(.bordered)
                        .disabled(invited.contains(friend.accountId))
                    }
                }
            }
            .overlay {
                if friends == nil && error == nil { ProgressView() }
                if friends?.isEmpty == true { Text("Aucun ami pour l'instant.").foregroundStyle(Tone.secondary) }
            }
            .navigationTitle("Inviter")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { Button("OK") { dismiss() } }
        }
        .task {
            do { friends = try await APIClient.shared.friends() } catch { self.error = error.localizedDescription }
        }
    }

    private func invite(_ id: Int) async {
        do {
            try await APIClient.shared.inviteFriend(code: code, accountId: id)
            invited.insert(id)
            error = nil
        } catch {
            self.error = error.localizedDescription
        }
    }
}

/// Invitations reçues : un bandeau en haut de l'appli, relu toutes les 5 secondes.
struct PartyInviteBanner: ViewModifier {
    let open: () -> Void
    @State private var invite: PartyInvite?

    func body(content: Content) -> some View {
        content
            .overlay(alignment: .top) {
                if let invite {
                    HStack(spacing: 12) {
                        InviteAvatar(url: invite.avatarURL, name: invite.from)
                        VStack(alignment: .leading) {
                            Text(invite.from).font(Typo.rowSubtitle).bold()
                            Text("t'invite à écouter ensemble").font(Typo.caption).foregroundStyle(Tone.secondary)
                        }
                        Spacer(minLength: 4)
                        Button("Rejoindre") { Task { await join(invite) } }.buttonStyle(.borderedProminent)
                        Button { Task { await decline(invite) } } label: { Image(systemName: "xmark") }
                            .accessibilityLabel("Ignorer")
                    }
                    .padding(12)
                    .glassEffect(.regular, in: .rect(cornerRadius: 20))
                    .padding(.horizontal, 12)
                }
            }
            .task {
                while !Task.isCancelled {
                    if let list = try? await APIClient.shared.partyInvites() {
                        invite = list.first { $0.code != PartyManager.shared.state?.code }
                    }
                    try? await Task.sleep(for: .seconds(5))
                }
            }
    }

    private func join(_ asked: PartyInvite) async {
        invite = nil
        await PartyManager.shared.join(code: asked.code)
        open()
    }

    private func decline(_ asked: PartyInvite) async {
        invite = nil
        try? await APIClient.shared.declineInvite(code: asked.code)
    }
}
