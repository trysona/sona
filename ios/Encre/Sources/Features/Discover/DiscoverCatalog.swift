import SwiftUI

/// Une sélection tenue à jour par Deezer, ouverte et lue comme n'importe quelle playlist.
struct Selection: Identifiable, Hashable {
    let id: String
    let title: String
    var route: Route { .playlist(source: "deezer", id: id) }
}

/// D'où viennent les titres d'une station.
enum StationSource: Hashable {
    /// Radio thématique du serveur.
    case radio(String)
    /// Une sélection, mélangée à chaque tirage.
    case selection(String)
    case artist(source: String, id: String)
    /// Tes artistes les plus présents, à tour de rôle.
    case mine
    /// Des artistes proches des tiens, jamais écoutés.
    case discovery
}

/// Une station : un tap la lance, elle ne s'arrête pas.
struct Station: Identifiable, Hashable {
    let id: String
    let title: String
    var overline = "Station de radio"
    var tagline: String?
    var motif: ArtMotif = .pulse
    var hexes: [UInt32] = [0x2A2A33, 0x111116, 0xFFFFFF, 0xBBBBC8]
    /// Station d'artiste : sa pochette à la place du dessin.
    var coverURL: String?
    let source: StationSource

    var colors: [Color] { hexes.map { Color(hex: $0) } }
}

enum DiscoverCatalog {
    static let topFrance = Selection(id: "1109890291", title: "Top France")
    static let friday = Selection(id: "1478649355", title: "Les nouveautés du vendredi")
    static let actuRap = Selection(id: "1071669561", title: "Actu Rap")

    /// La carte de l'année quand ton propre bilan n'est pas encore prêt.
    static let bestOfYear = (year: "2026", selection: Selection(id: "15856105481", title: "Le meilleur du rap français 2026"))

    // MARK: Stations

    static let mine = Station(
        id: "mine", title: "Ta station", tagline: "Tes artistes, et ceux qui leur ressemblent.",
        motif: .pulse, hexes: [0xF0503C, 0xB01E4E, 0xFFB36B, 0xFF7A8A], source: .mine)
    static let discovery = Station(
        id: "discovery", title: "Découverte", overline: "Tes mix sur mesure", tagline: "Des artistes que tu n'as jamais écoutés.",
        motif: .beams, hexes: [0x1B1464, 0x0B3B5C, 0x7B5CFF, 0x2FD6B5], source: .discovery)

    static let moods: [Station] = [
        Station(id: "chill", title: "Détente", tagline: "Des sons apaisants pour souffler un peu.", motif: .breath,
                hexes: [0x57AEF5, 0x3E8FE0, 0xDDF6FF, 0xFFFFFF], source: .selection("1290316405")),
        Station(id: "melancholy", title: "Mélancolie", tagline: "Pour les soirs où ça ne va pas trop.", motif: .heart,
                hexes: [0xE2483A, 0xB92B3C, 0xFFE1D6, 0xFFFFFF], source: .radio("39051")),
        Station(id: "goodmood", title: "Bonne humeur", tagline: "De quoi bien démarrer la journée.", motif: .sun,
                hexes: [0xF4B033, 0xEE8A2B, 0xFFF6DA, 0xFFFFFF], source: .selection("944669465")),
        Station(id: "energy", title: "Énergie", tagline: "Du gros son pour te réveiller.", motif: .bars,
                hexes: [0xD6246E, 0x6A1B9A, 0xFFE24D, 0xFF7A3D], source: .radio("44784")),
        Station(id: "focus", title: "Concentration", tagline: "Pour travailler sans être dérangé.", motif: .waves,
                hexes: [0x1F7A6B, 0x0F4C5C, 0xC9FFE9, 0xFFFFFF], source: .radio("38225")),
        Station(id: "roadtrip", title: "Roadtrip", tagline: "Fenêtres ouvertes, volume à fond.", motif: .road,
                hexes: [0xFF8A4C, 0x5B2A86, 0xFFFFFF, 0xFFE08A], source: .radio("45104")),
        Station(id: "fire", title: "Au coin du feu", tagline: "Au chaud, tout doucement.", motif: .embers,
                hexes: [0x2B0F0A, 0x120505, 0xFFB45E, 0xFF5A2A], source: .radio("39031")),
        Station(id: "acoustic", title: "Pause acoustique", tagline: "Une guitare, une voix, rien d'autre.", motif: .waves,
                hexes: [0xC98A5B, 0x7A4A35, 0xFFF1DE, 0xFFFFFF], source: .radio("38435")),
        Station(id: "sport", title: "Sport", tagline: "Du rap pour ne rien lâcher.", motif: .bars,
                hexes: [0x101820, 0x05080C, 0x8CFF5A, 0x17C3B2], source: .selection("1605267425")),
        Station(id: "party", title: "Faire la fête", tagline: "Tout le monde sur la piste.", motif: .beams,
                hexes: [0x3A0CA3, 0xB5179E, 0xFFD166, 0xFF5D8F], source: .selection("1061059991")),
    ]

    /// L'ambiance proposée en haut de l'accueil, selon l'heure.
    static func mood(at date: Date) -> Station {
        let hour = Calendar.current.component(.hour, from: date)
        let id = switch hour {
        case 5..<10: "goodmood"
        case 10..<14: "energy"
        case 14..<18: "focus"
        case 18..<23: "chill"
        default: "fire"
        }
        return moods.first { $0.id == id } ?? moods[0]
    }

    // MARK: Classements

    struct Chart: Identifiable {
        let selection: Selection
        let badge: String
        let name: String
        let footer: String
        let hexes: [UInt32]
        var id: String { selection.id }
        var colors: [Color] { hexes.map { Color(hex: $0) } }
    }

    static let charts: [Chart] = [
        Chart(selection: topFrance, badge: "Top 100", name: "France", footer: "En ce moment", hexes: [0xE5322D, 0x1B1F8A, 0xFFFFFF, 0x7FA8FF]),
        Chart(selection: Selection(id: "3155776842", title: "Top monde"), badge: "Top 100", name: "Monde", footer: "En ce moment", hexes: [0xEF4136, 0xF9826C, 0xFFFFFF, 0xFFD9D0]),
        Chart(selection: Selection(id: "15856105481", title: "Le meilleur du rap français 2026"), badge: "Le meilleur", name: "Rap français", footer: "2026", hexes: [0x0B2BD8, 0x0A1466, 0x6FB4FF, 0xFFFFFF]),
        Chart(selection: Selection(id: "15856108561", title: "Le meilleur du R&B français 2026"), badge: "Le meilleur", name: "R&B français", footer: "2026", hexes: [0xC2185B, 0x5E1675, 0xFFB3D1, 0xFFFFFF]),
        Chart(selection: Selection(id: "15856110301", title: "Le meilleur du shatta 2026"), badge: "Le meilleur", name: "Shatta", footer: "2026", hexes: [0x0E8F6E, 0x064B4F, 0xC8FF6B, 0xFFFFFF]),
        Chart(selection: Selection(id: "15856107601", title: "Le meilleur de l'afro France 2026"), badge: "Le meilleur", name: "Afro France", footer: "2026", hexes: [0xF08A24, 0x9C2F14, 0xFFE9A8, 0xFFFFFF]),
    ]

    static let rapSelections: [Selection] = [
        actuRap,
        Selection(id: "3272614282", title: "Rapstars"),
        Selection(id: "15856105481", title: "Le meilleur de 2026"),
        Selection(id: "9087294502", title: "Chill Rap FR"),
        Selection(id: "5175061384", title: "Rapstars : années 2010"),
        Selection(id: "1605267425", title: "Rap Training"),
    ]

    // MARK: Genres

    struct Genre: Identifiable {
        let id: String
        let title: String
        let hexes: [UInt32]
        var motif: ArtMotif = .stripes
        /// Radio du serveur ; sinon, la première sélection sert de station.
        var radio: String?
        let selections: [Selection]
        var colors: [Color] { hexes.map { Color(hex: $0) } }
        var station: Station {
            Station(id: "genre-\(id)", title: title, motif: motif, hexes: hexes, source: radio.map { .radio($0) } ?? .selection(selections[0].id))
        }
    }

    /// Une pochette de la sélection, à la place du visuel de Deezer. Le rang dépend du numéro : deux sélections qui
    /// commencent par le même titre n'ont pas la même image.
    static func cover(of album: Album) -> String? {
        let covers = album.tracks.prefix(8).compactMap(\.coverURL)
        guard !covers.isEmpty else { return album.coverURL }
        return covers[(Int(album.sourceId) ?? 0) / 10 % covers.count]
    }

    static func title(ofSelection id: String) -> String? {
        for selection in [topFrance, friday, bestOfYear.selection] where selection.id == id { return selection.title }
        for chart in charts where chart.id == id { return chart.selection.title }
        for genre in genres { for selection in genre.selections where selection.id == id { return selection.title } }
        return nil
    }

    static func isSelection(_ id: String) -> Bool { selectionIds.contains(id) }

    private static let selectionIds: Set<String> = {
        var ids: Set<String> = [topFrance.id, friday.id, bestOfYear.selection.id]
        for chart in charts { ids.insert(chart.id) }
        for genre in genres { for selection in genre.selections { ids.insert(selection.id) } }
        return ids
    }()

    static func chart(_ id: String) -> Chart? { charts.first { $0.id == id } }

    static func genre(_ id: String) -> Genre? { genres.first { $0.id == id } }

    static let genres: [Genre] = [
        Genre(id: "rapfr", title: "Rap français", hexes: [0x2F6BFF, 0x101B6B, 0x9CC8FF, 0xFFFFFF], radio: "39021", selections: rapSelections),
        Genre(id: "rapus", title: "Rap US", hexes: [0xD7263D, 0x4A0D1C, 0xFF9AA2, 0xFFFFFF], radio: "31021", selections: [
            Selection(id: "1996494362", title: "Rap Bangers"), Selection(id: "6682665064", title: "Fresh Rap"),
            Selection(id: "1719648481", title: "Rap Workout"), Selection(id: "4676818664", title: "Rap des années 2000"),
            Selection(id: "1724212365", title: "Rap des années 90"),
        ]),
        Genre(id: "afro", title: "Afro et shatta", hexes: [0xF28C28, 0x9A2A10, 0xFFE08A, 0xFFFFFF], motif: .sun, selections: [
            Selection(id: "1440933255", title: "Hits Afro France"), Selection(id: "1072714781", title: "Soirée Shatta"),
            Selection(id: "9032932862", title: "Soirée Afro"), Selection(id: "15856110301", title: "Shatta 2026"),
            Selection(id: "1257036831", title: "New Afro"), Selection(id: "7437750224", title: "Afro Chill"),
        ]),
        Genre(id: "rnb", title: "R&B", hexes: [0x8E44AD, 0x3B1053, 0xE8B7FF, 0xFFFFFF], motif: .waves, radio: "30881", selections: [
            Selection(id: "1384018035", title: "Hits R&B France"), Selection(id: "1999466402", title: "R&B Hits"),
            Selection(id: "15856108561", title: "R&B français 2026"), Selection(id: "2021225582", title: "Fresh R&B"),
            Selection(id: "3196481502", title: "Chill R&B"),
        ]),
        Genre(id: "pop", title: "Pop", hexes: [0xFF5DA2, 0xB3207A, 0xFFD6EA, 0xFFFFFF], motif: .pulse, radio: "31061", selections: [
            Selection(id: "3155776842", title: "Top monde"), Selection(id: "1036183001", title: "Pop Essentials"),
            Selection(id: "2532117644", title: "Pop Workout"), Selection(id: "2097558104", title: "Party Hits"),
        ]),
        Genre(id: "electro", title: "Électro", hexes: [0x00A7C7, 0x0B2A5B, 0x9BF6FF, 0xFFFFFF], motif: .bars, radio: "30621", selections: [
            Selection(id: "1902101402", title: "Electronic Hits"), Selection(id: "2249258602", title: "New Dance"),
            Selection(id: "12673058961", title: "Afro House"), Selection(id: "9590427822", title: "Deep House"),
            Selection(id: "1371651955", title: "Chill House"),
        ]),
        Genre(id: "chanson", title: "Chanson et variété", hexes: [0x3D5A80, 0x1B263B, 0xE0FBFC, 0xFFFFFF], motif: .waves, radio: "42522", selections: [
            Selection(id: "957995855", title: "Actu Chanson"), Selection(id: "1189520191", title: "Bleu Blanc Hits"),
            Selection(id: "1420459465", title: "Essentiels variété française"), Selection(id: "700895155", title: "Essentiels chanson française"),
        ]),
        Genre(id: "rock", title: "Rock", hexes: [0x8D5524, 0x2C1608, 0xFFD8A8, 0xFFFFFF], radio: "42182", selections: [
            Selection(id: "15980949923", title: "Le meilleur du rock 2026"), Selection(id: "2558770224", title: "Rock the Party"),
            Selection(id: "1402845615", title: "New Alternative"),
        ]),
        Genre(id: "latino", title: "Latino", hexes: [0xE63946, 0x9D0208, 0xFFD166, 0xFFFFFF], motif: .beams, radio: "36791", selections: [
            Selection(id: "178699142", title: "Fuego Latino"), Selection(id: "1273315391", title: "Reggaeton Hits"),
        ]),
        Genre(id: "jazz", title: "Jazz", hexes: [0xB08D3C, 0x3A2A0C, 0xFFEFC2, 0xFFFFFF], motif: .waves, radio: "31031", selections: [
            Selection(id: "1914526462", title: "Chill Jazz"), Selection(id: "1311336155", title: "Jazz Lounge"),
        ]),
        Genre(id: "sport", title: "Sport", hexes: [0x2B3A42, 0x0B1215, 0x8CFF5A, 0x17C3B2], motif: .bars, selections: [
            Selection(id: "1605267425", title: "Rap Training"), Selection(id: "12593959543", title: "Power Sport Hits"),
            Selection(id: "1459249921", title: "La playlist pour courir"), Selection(id: "1719648481", title: "Rap Workout"),
        ]),
        Genre(id: "fete", title: "Fête", hexes: [0x7209B7, 0x3A0CA3, 0xFFD166, 0xFF5D8F], motif: .beams, selections: [
            Selection(id: "1061059991", title: "Soirée au top"), Selection(id: "1072714781", title: "Soirée Shatta"),
            Selection(id: "2097558104", title: "Party Hits"), Selection(id: "1291471565", title: "Dance Party"),
        ]),
    ]
}
